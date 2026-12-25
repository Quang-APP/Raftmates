//! The heart of a call: keeps a connection to every other member and passes sound and pictures along. One thread, no locks.

use crate::net::{Got, Late, Net, Rough, look, stand_in};
use crate::router::{self, Doors};
use crate::wire::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use str0m::bwe::{Bitrate, BweKind};
use str0m::channel::{ChannelConfig, ChannelId, Reliability};
use str0m::config::{DtlsCert, Fingerprint};
use str0m::media::{Frequency, KeyframeRequestKind, MediaKind, MediaTime, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event as Ev, IceConnectionState, IceCreds, Input, Output, Rtc};

/// How far the connection to a member has come.
#[derive(Clone, Debug, PartialEq)]
pub enum Link { Finding, Direct, Through(Leg), /** By way of the group's server, since nothing else is left. */ Server, Lost }
impl Link { pub fn on(&self) -> bool { !matches!(self, Link::Finding | Link::Lost) } }

/// What the engine reports. Sound and pictures come still packed.
#[derive(Debug, Clone)]
pub enum Out {
    /// To be handed to the member by the group's server.
    Signal { to: Leg, d: String },
    /// Packets for the group's server to hand on.
    Pass(Vec<u8>),
    Link { leg: Leg, link: Link },
    /// How well the connection does: there and back in ms, share of lost packets, kb/s out and in.
    Health { leg: Leg, ms: u32, loss: f32, up: u32, down: u32 },
    Sound { leg: Leg, tv: bool, seq: u64, time: u64, data: Arc<[u8]> },
    Picture { leg: Leg, kind: Kind, whole: bool, data: Arc<[u8]> },
    /// Whether the member looks at our screen or camera.
    Watched { leg: Leg, screen: bool, camera: bool },
    App { leg: Leg, d: serde_json::Value },
    Bye { leg: Leg },
    /// This network gives every destination another address, so some members may only be reached through others.
    Strict,
}

/// One packed picture on its way out.
#[derive(Clone)]
pub struct Frame { pub kind: Kind, pub key: bool, /// Nothing later builds on it, so a slow line can skip it.
    pub spare: bool, pub at: Instant, pub data: Arc<[u8]> }

pub enum Cmd {
    Members(Vec<Leg>),
    Signal { from: Leg, d: String },
    /// Whether the group's server hands packets on.
    Pass(bool),
    /// What it handed on.
    Passed(Vec<u8>),
    /// A packed 20 ms of the microphone (`tv` false) or of the shared screen's sound; `time` counts 1/48000 s.
    Sound { tv: bool, time: u64, data: Vec<u8> },
    Picture(Frame),
    Watch { leg: Leg, screen: bool, camera: bool, height: u32 },
    /// The decoder lost its thread and needs a fresh start.
    Fresh { leg: Leg, kind: Kind },
    App(serde_json::Value),
    /// Newer ones make older ones worthless, like a pointer: may get lost.
    Fast(serde_json::Value),
    /// The most this side wants to send for a screen and for a camera, in kb/s.
    Most { screen: u32, camera: u32 },
    Stop,
}
enum In { Net(Got), /** The router lets others in here: outside address, and the socket it leads to. */ Door(SocketAddr, SocketAddr), Cmd(Cmd), Names(Vec<Vec<SocketAddr>>) }

/// Turned by the engine, read by whoever makes the pictures.
#[derive(Default)]
pub struct Dial { pub kbps: AtomicU32, pub fresh: AtomicBool, pub watchers: AtomicU32, pub height: AtomicU32 }

#[derive(Clone)]
pub struct Setup {
    pub me: Leg,
    pub stun: Vec<String>,
    /// Only for tests: stay on this computer, make the line worse, and pretend these members can't be reached.
    pub own: bool,
    pub rough: Option<Rough>,
    pub walls: Arc<std::sync::Mutex<HashSet<(Leg, Leg)>>>,
}
impl Setup {
    pub fn new(me: Leg) -> Setup { Setup { me, stun: crate::net::STUN.map(String::from).to_vec(), own: false, rough: None, walls: Default::default() } }
}

#[derive(Clone)]
pub struct Line { tx: mpsc::Sender<In>, pub screen: Arc<Dial>, pub camera: Arc<Dial> }
impl Line {
    pub fn send(&self, c: Cmd) { let _ = self.tx.send(In::Cmd(c)); }
    pub fn dial(&self, k: Kind) -> &Arc<Dial> { match k { Kind::Screen => &self.screen, Kind::Camera => &self.camera } }
}

pub fn start(setup: Setup, out: Arc<dyn Fn(Out) + Send + Sync>) -> Line {
    let (tx, rx) = mpsc::channel();
    let line = Line { tx: tx.clone(), screen: Default::default(), camera: Default::default() };
    let dials = [line.screen.clone(), line.camera.clone()];
    let _ = std::thread::Builder::new().name("call".into()).stack_size(4 << 20).spawn(move || Engine::new(setup, out, tx, dials).run(rx));
    line
}

/// The numbers str0m gives the two codecs.
const OPUS: u8 = 111;
const AV1: u8 = 45;
const VOICE: &str = "a";
const TV: &str = "s";
fn mid(k: Kind) -> Mid { match k { Kind::Screen => "v".into(), Kind::Camera => "c".into() } }
/// Every stream has a fixed number, another for each end, so nothing needs to be agreed on.
fn ssrc(lead: bool, m: &str) -> (u32, u32) { let b = if lead { 0x1000 } else { 0x2000 } + m.as_bytes()[0] as u32 * 4; (b, b + 1) }
/// The channels: nothing lost, newest only, and packets for others.
const SURE: u16 = 1;
const QUICK: u16 = 3;
const PASS: u16 = 5;

/// What one member gets of one picture stream.
#[derive(Default)]
struct Feed { want: bool, open: bool, key: bool, debt: f64, at: Option<Instant>, starved: bool }

struct Peer {
    rtc: Rtc,
    g: String,
    of: Option<String>,
    lead: bool,
    chans: [ChannelId; 3],
    heard: bool,
    said: Instant,
    since: Instant,
    up: bool,
    direct: bool,
    helped: bool,
    link: Link,
    lost: Option<Instant>,
    gone: Option<Instant>,
    bye: bool,
    due: Instant,
    feeds: [Feed; 2],
    height: u32,
    can: f64,
    links: Vec<Leg>,
    /// Whom this member's packets last came through.
    via: Option<Leg>,
    watch: Option<(bool, bool, u32)>,
    asked: [Option<Instant>; 2],
    bytes: (u64, u64, Option<Instant>),
    rate: f64,
    road: Road,
    todo: VecDeque<Vec<u8>>,
}

/// How the way through the server does. It runs over ordinary connections, which lose nothing and only get slower, so what the packets report
/// says little; instead each bundle carries a number and a time, and what the other side saw of ours.
#[derive(Default)]
struct Road { n: u32, high: u32, count: u32, time: u32, at: Option<Instant>, was: (u32, u32), best: Option<f64>, slow: f64, cut: Option<Instant>, grew: Option<Instant>, can: f64 }
const ROAD: u8 = 255;
impl Road {
    fn note(&mut self, now: u32) -> [u8; 25] {
        self.n += 1;
        let mut b = [ROAD; 25];
        let hold = self.at.map_or(0, |t| t.elapsed().as_millis() as u32);
        for (i, v) in [self.n, now, self.high, self.time, hold, self.count].iter().enumerate() { b[1 + i * 4..5 + i * 4].copy_from_slice(&v.to_be_bytes()); }
        b
    }
    /// What the line can carry, once it is known anew.
    fn heard(&mut self, d: &[u8], ms: u32, rate: f64) -> Option<f64> {
        let v: Vec<u32> = d.get(1..25)?.chunks_exact(4).map(|b| u32::from_be_bytes(b.try_into().unwrap())).collect();
        let now = Instant::now();
        (self.high, self.time, self.at, self.count) = (v[0], v[1], Some(now), self.count + 1);
        if v[2] == self.was.0 || v[2] == 0 { return None; }
        let lost = (v[2].wrapping_sub(self.was.0)).saturating_sub(v[5].wrapping_sub(self.was.1));
        let first = self.was.0 == 0;
        self.was = (v[2], v[5]);
        let trip = ms.wrapping_sub(v[3]).wrapping_sub(v[4]) as f64;
        if trip > 60_000.0 { return None; }
        let best = self.best.map_or(trip, |b| (b + 0.5).min(trip));
        self.best = Some(best);
        self.slow = self.slow * 0.6 + (trip - best) * 0.4;
        if self.can == 0.0 { self.can = 500.0; }
        let was = self.can;
        if (lost > 0 && !first || self.slow > 250.0) && self.cut.is_none_or(|t| now - t > Duration::from_millis(1000 + trip as u64)) {
            self.can = (self.can.min(rate.max(100.0)) * 0.7).max(80.0);
            self.cut = Some(now);
        } else if self.slow < 120.0 && rate > self.can * 0.5 && self.cut.is_none_or(|t| now - t > Duration::from_secs(3)) {
            let secs = self.grew.map_or(0.3, |t| (now - t).as_secs_f64().min(1.0));
            self.can = (self.can * (1.0 + 0.08 * secs)).min(1500.0);
        }
        self.grew = Some(now);
        (was != self.can || first).then_some(self.can)
    }
}
impl Peer {
    /// How a member is reached who can't be reached directly.
    fn round(&self) -> Link { self.via.clone().map_or(Link::Server, Link::Through) }
}

struct Engine {
    s: Setup,
    out: Arc<dyn Fn(Out) + Send + Sync>,
    net: Net,
    late: Option<Late>,
    cert: Option<DtlsCert>,
    own: Vec<Candidate>,
    peers: HashMap<Leg, Peer>,
    /// Which member an address belongs to, so that most packets find their way at once.
    from: HashMap<SocketAddr, Leg>,
    dials: [Arc<Dial>; 2],
    most: [u32; 2],
    began: Instant,
    told: Vec<Leg>,
    strict: bool,
    keyed: [Option<Instant>; 2],
    fast: Vec<(Leg, bool, Vec<u8>)>,
    /// The server hands packets on; what waits to be taken there, and until when.
    pass: bool,
    bag: Bag,
    bag_due: Option<Instant>,
    doors: Option<Doors>,
    tx: mpsc::Sender<In>,
}

impl Engine {
    fn new(s: Setup, out: Arc<dyn Fn(Out) + Send + Sync>, tx: mpsc::Sender<In>, dials: [Arc<Dial>; 2]) -> Engine {
        let (t, door) = (tx.clone(), tx.clone());
        let net = Net::open(s.own, move |g| { let _ = t.send(In::Net(g)); });
        if !s.stun.is_empty() { look(s.stun.clone(), move |a| { let _ = tx.send(In::Names(a)); }); }
        let own = net.local().filter_map(|a| Candidate::host(a, Protocol::Udp).ok()).collect();
        let late = s.rough.map(|r| Late::new(r, &net));
        let cert = str0m::crypto::from_feature_flags().dtls_provider.generate_certificate();
        Engine { s, out, net, late, cert, own, peers: HashMap::new(), from: HashMap::new(), dials, most: [6000, 1200], began: Instant::now(), told: vec![], strict: false, keyed: [None; 2], fast: vec![], pass: false, bag: Bag::default(), bag_due: None, doors: None, tx: door }
    }
    fn run(mut self, rx: mpsc::Receiver<In>) {
        let mut house = Instant::now();
        loop {
            let now = Instant::now();
            if now >= house { self.house(now); house = now + Duration::from_millis(100); }
            self.net.tick(now);
            let legs: Vec<Leg> = self.peers.iter().filter(|p| p.1.due <= now).map(|p| p.0.clone()).collect();
            for leg in legs { self.poll(&leg, now); }
            while let Some((leg, passed, d)) = self.fast.pop() { self.passed(&leg, passed, d); }
            if self.bag_due.is_some_and(|t| t <= Instant::now()) { self.carry(); }
            let next = self.peers.values().map(|p| p.due).chain(self.net.due()).chain(self.bag_due).fold(house, |a, b| a.min(b));
            let mut m = match rx.recv_timeout(next.saturating_duration_since(Instant::now())) { Ok(m) => Some(m), Err(mpsc::RecvTimeoutError::Timeout) => None, Err(_) => return };
            // A picture comes as a burst of packets: take what is there before turning the wheel again.
            for _ in 0..64 {
                match m { None => break, Some(In::Net(g)) => self.got(g), Some(In::Door(out, base)) => self.outside(out, base), Some(In::Names(n)) => self.net.helpers(n, Instant::now()), Some(In::Cmd(Cmd::Stop)) => { self.stop(); return } Some(In::Cmd(c)) => self.cmd(c) }
                m = rx.try_recv().ok();
            }
        }
    }
    fn say(&self, o: Out) { (self.out)(o) }

    // -- members ------------------------------------------------------------------------------------------------------------------

    fn meet(&mut self, leg: &str) {
        let now = Instant::now();
        let lead = self.s.me.as_str() < leg;
        let mut c = Rtc::builder().clear_codecs().enable_opus(true, false).enable_av1(true).enable_bwe(Some(Bitrate::kbps(1500)))
            .set_reordering_size_audio(0).set_reordering_size_video(60).set_send_buffer_video(2000).set_stats_interval(Some(Duration::from_secs(1)));
        c.set_initial_stun_rto(Duration::from_millis(250));
        c.set_max_stun_rto(Duration::from_millis(1200));
        c.set_max_stun_retransmits(14);
        if let Some(k) = &self.cert { c = c.set_dtls_cert(k.clone()); }
        let mut rtc = c.build(now);
        for c in &self.own { rtc.add_local_candidate(c.clone()); }
        let mut d = rtc.direct_api();
        d.set_ice_controlling(lead);
        d.enable_twcc_feedback();
        let chan = |label: &str, id: u16, sure: bool| ChannelConfig { label: label.into(), ordered: sure, reliability: if sure { Reliability::Reliable } else { Reliability::MaxRetransmits { retransmits: 0 } }, negotiated: Some(id), protocol: String::new() };
        let chans = [d.create_data_channel(chan("sure", SURE, true)), d.create_data_channel(chan("quick", QUICK, false)), d.create_data_channel(chan("pass", PASS, false))];
        for m in [VOICE, TV, "v", "c"] {
            let sound = m == VOICE || m == TV;
            d.declare_media(m.into(), if sound { MediaKind::Audio } else { MediaKind::Video });
            let (a, b) = ssrc(!lead, m);
            d.expect_stream_rx(a.into(), (!sound).then(|| b.into()), m.into(), None);
            if sound { d.declare_stream_tx(ssrc(lead, m).0.into(), None, m.into(), None); }
        }
        self.peers.insert(leg.to_string(), Peer {
            rtc, g: token(4), of: None, lead, chans, heard: false, said: now, since: now, up: false, direct: false, helped: false, link: Link::Finding, lost: None, gone: None, bye: false, due: now, feeds: Default::default(), height: 0,
            can: 1500.0, links: vec![], via: None, watch: None, asked: [None; 2], bytes: (0, 0, None), rate: 0.0, road: Road::default(), todo: VecDeque::new(),
        });
        self.hello(leg);
        self.say(Out::Link { leg: leg.into(), link: Link::Finding });
    }
    fn hello(&mut self, leg: &str) {
        let c = self.own.iter().map(|c| c.to_sdp_string()).collect();
        let Some(p) = self.peers.get_mut(leg) else { return };
        p.said = Instant::now();
        let d = p.rtc.direct_api();
        let k = d.local_ice_credentials();
        let h = Hello { g: p.g.clone(), of: p.of.clone(), k: Some([k.ufrag, k.pass, d.local_dtls_fingerprint().to_string()]), c };
        self.say(Out::Signal { to: leg.into(), d: serde_json::to_string(&h).unwrap_or_default() });
    }
    /// Starts the connection to a member over, keeping what they want to see.
    fn over(&mut self, leg: &str) {
        let Some(old) = self.peers.remove(leg) else { return };
        self.from.retain(|_, l| l != leg);
        self.meet(leg);
        if let Some(p) = self.peers.get_mut(leg) { p.watch = old.watch; p.gone = old.gone; p.links = old.links; }
    }
    fn signal(&mut self, leg: Leg, d: &str) {
        let Ok(h) = serde_json::from_str::<Hello>(d) else { return };
        if leg == self.s.me || h.c.len() > 32 { return; }
        if !self.peers.contains_key(&leg) {
            if self.peers.len() >= 24 { return; }
            self.meet(&leg);
            // Members normally come from the server's list; without being on it soon, this one is dropped again.
            if let Some(p) = self.peers.get_mut(&leg) { p.gone = Some(Instant::now()); }
        }
        let p = &self.peers[&leg];
        if let Some(k) = h.k {
            match &p.of {
                Some(g) if *g == h.g => { if h.of.as_deref() != Some(&p.g) && p.said.elapsed() > Duration::from_millis(700) { self.hello(&leg); } }
                // They started over, so the old keys are worthless and this side starts over too.
                Some(_) => { if h.of.as_deref() == Some(&p.g) || h.of.is_none() || p.since.elapsed() > Duration::from_secs(3) { self.over(&leg); self.accept(&leg, &h.g, k); self.hello(&leg); } }
                None => {
                    if h.of.as_deref().is_some_and(|o| o != p.g) { return; }
                    self.accept(&leg, &h.g, k);
                    if h.of.is_none() { self.hello(&leg); }
                }
            }
        }
        let wall = self.s.own && { let w = self.s.walls.lock().unwrap(); w.contains(&(self.s.me.clone(), leg.clone())) || w.contains(&(leg.clone(), self.s.me.clone())) };
        let own = self.s.own;
        let Some(p) = self.peers.get_mut(&leg) else { return };
        if p.of.as_deref() == Some(h.g.as_str()) && !wall {
            for c in h.c.iter().filter_map(|c| Candidate::from_sdp_string(c).ok()) {
                // Nobody gets this computer to knock on its own doors.
                if c.addr().ip().is_loopback() && !own { continue; }
                p.rtc.add_remote_candidate(c);
            }
            p.due = Instant::now();
        }
    }
    fn accept(&mut self, leg: &str, g: &str, [ufrag, pass, print]: [String; 3]) {
        let Some(p) = self.peers.get_mut(leg) else { return };
        let Ok(print) = print.parse::<Fingerprint>() else { return };
        p.of = Some(g.into());
        p.heard = true;
        p.since = Instant::now();
        let mut d = p.rtc.direct_api();
        d.set_remote_ice_credentials(IceCreds { ufrag, pass });
        d.set_remote_fingerprint(print);
        let _ = d.start_dtls(p.lead);
        d.start_sctp(p.lead);
        p.due = Instant::now();
    }
    fn members(&mut self, legs: Vec<Leg>) {
        let now = Instant::now();
        for l in &legs { if *l != self.s.me && !self.peers.contains_key(l) { self.meet(l); } }
        for (l, p) in self.peers.iter_mut() { if legs.contains(l) { p.gone = None; } else if p.gone.is_none() { p.gone = Some(now); } }
    }
    fn drop_peer(&mut self, leg: &str) {
        if self.peers.remove(leg).is_none() { return; }
        self.from.retain(|_, l| l != leg);
        self.say(Out::Bye { leg: leg.into() });
        self.share_out();
        self.tell_links();
    }
    /// What needs a look ten times a second.
    fn house(&mut self, now: Instant) {
        let mut drop = vec![];
        let mut over = vec![];
        let mut hello = vec![];
        let mut help = vec![];
        for (l, p) in &mut self.peers {
            // The server's list can blink while someone's line to it breaks; the call itself goes on as long as it works.
            if p.bye || p.gone.is_some_and(|g| now - g > if p.up && p.lost.is_none() { Duration::from_secs(25) } else { Duration::from_secs(6) }) { drop.push(l.clone()); continue; }
            if !p.heard && now - p.said > Duration::from_secs(2) { hello.push(l.clone()); }
            if p.heard && !p.up && !p.helped && now - p.since > Duration::from_millis(1500) { help.push(l.clone()); }
            // The side that leads starts over first, so that both don't do it at once.
            let slow = if p.lead { 0 } else { 4 };
            if p.lost.is_some_and(|t| now - t > Duration::from_secs(4 + slow)) || p.heard && !p.up && now - p.since > Duration::from_secs(18 + slow) || !p.rtc.is_alive() { over.push(l.clone()); }
        }
        for l in drop { self.drop_peer(&l); }
        for l in hello { self.hello(&l); }
        for l in help { self.help(&l); }
        for l in over { self.over(&l); }
    }
    /// No direct way after a while: also try through a member who reaches both or through the server, and ask the router to let them in.
    fn help(&mut self, leg: &str) {
        if self.doors.is_none() && !self.s.own {
            let tx = self.tx.clone();
            self.doors = Some(router::open(self.net.local().collect(), move |out, base| { let _ = tx.send(In::Door(out, base)); }));
        }
        let me = stand_in(&self.s.me);
        let Some(p) = self.peers.get_mut(leg) else { return };
        p.helped = true;
        p.due = Instant::now();
        if let (Ok(a), Ok(b)) = (Candidate::relayed(me, me, Protocol::Udp), Candidate::relayed(stand_in(leg), stand_in(leg), Protocol::Udp)) { p.rtc.add_local_candidate(a); p.rtc.add_remote_candidate(b); }
    }
    fn stop(&mut self) {
        let legs: Vec<Leg> = self.peers.keys().cloned().collect();
        for l in &legs { self.note(l, &Note::Bye); }
        // Once more, since nobody is left to send it again.
        for _ in 0..3 { let now = Instant::now(); for l in &legs { self.poll(l, now); } std::thread::sleep(Duration::from_millis(15)); }
    }

    // -- packets ------------------------------------------------------------------------------------------------------------------

    fn got(&mut self, g: Got) {
        if let Some(a) = self.net.answer(&g.data) {
            if let Some((out, base)) = a { self.outside(out, base); }
            if !self.strict && self.net.strict() { self.strict = true; self.say(Out::Strict); }
            return;
        }
        self.feed(None, g.from, g.at, &g.data);
    }
    /// Another address under which one of our sockets can be reached.
    fn outside(&mut self, out: SocketAddr, base: SocketAddr) {
        let Ok(c) = Candidate::server_reflexive(out, base, Protocol::Udp) else { return };
        for (l, p) in &mut self.peers {
            p.rtc.add_local_candidate(c.clone());
            p.due = Instant::now();
            let h = Hello { g: p.g.clone(), of: p.of.clone(), k: None, c: vec![c.to_sdp_string()] };
            (self.out)(Out::Signal { to: l.clone(), d: serde_json::to_string(&h).unwrap_or_default() });
        }
        self.own.push(c);
    }
    /// Gives a packet to the member it came from.
    fn feed(&mut self, known: Option<&str>, from: SocketAddr, at: SocketAddr, data: &[u8]) {
        let now = Instant::now();
        let Ok(contents) = data.try_into() else { return };
        let input = Input::Receive(now, Receive { proto: Protocol::Udp, source: from, destination: at, contents });
        let leg = match known {
            Some(l) => l.to_string(),
            None => match self.from.get(&from).filter(|l| self.peers.get(*l).is_some_and(|p| p.rtc.accepts(&input))) {
                Some(l) => l.clone(),
                None => { let Some(l) = self.peers.iter().find(|p| p.1.rtc.accepts(&input)).map(|p| p.0.clone()) else { return }; if self.from.len() > 512 { self.from.clear(); } self.from.insert(from, l.clone()); l }
            },
        };
        let Some(p) = self.peers.get_mut(&leg) else { return };
        if !p.rtc.accepts(&input) { return; }
        let _ = p.rtc.handle_input(input);
        p.due = now;
        // Its own answers and what it brought should not wait for the rest of the burst.
        if p.rtc.is_connected() { return; }
        self.poll(&leg, now);
    }
    /// A packet for someone else, or for us through someone else.
    fn passed(&mut self, by: &str, passed: bool, d: Vec<u8>) {
        let Some((leg, packet)) = unwrap(&d) else { return };
        if passed {
            if !self.peers.contains_key(leg) { return; }
            let leg = leg.to_string();
            if let Some(p) = self.peers.get_mut(&leg) { p.via = Some(by.into()); }
            let me = stand_in(&self.s.me);
            self.feed(Some(&leg), stand_in(&leg), me, packet);
        } else if self.peers.get(leg).is_some_and(|p| p.up && p.direct) {
            let leg = leg.to_string();
            let mut b = vec![1];
            b.extend(wrap(by, packet));
            self.write(&leg, 2, &b);
        }
    }
    /// A packet goes into the next bundle for the server. Each bundle counts against what the group has for free in a day, so sound waits for its
    /// neighbours, and what is in no hurry waits for the sound.
    fn pack(&mut self, leg: &str, d: &[u8]) {
        let (up, looks) = self.peers.get(leg).map_or((false, false), |p| (p.up, p.watch.is_some_and(|w| w.0 || w.1)));
        let wait = match (up, d) {
            (false, _) => 15,
            // Reports about what arrived (205/15), about sound sent, and "are you there": all of that has time.
            (_, [128..=191, 205, ..]) if d[0] & 31 == 15 => if looks { 400 } else { 1000 },
            (_, [128..=191, 200..=204, ..]) | (_, [0..=3, ..]) => 1000,
            _ => 90,
        };
        let t = Instant::now() + Duration::from_millis(wait);
        self.bag_due = Some(self.bag_due.map_or(t, |b| b.min(t)));
        self.bag.put(leg, d);
        if self.bag.size > 60_000 { self.carry(); }
    }
    fn carry(&mut self) {
        self.bag_due = None;
        if self.bag.size == 0 { return; }
        let ms = self.began.elapsed().as_millis() as u32;
        for l in self.bag.legs() { if let Some(p) = self.peers.get_mut(&l) { self.bag.put(&l, &p.road.note(ms)); } }
        {
            let b = self.bag.close(); self.say(Out::Pass(b)); }
    }
    /// What the server handed on from others.
    fn handed(&mut self, d: &[u8]) {
        let me = stand_in(&self.s.me);
        for (leg, packets) in open_bag(d) {
            let Some(p) = self.peers.get_mut(leg) else { continue };
            p.via = None;
            if !p.heard { continue; }
            // They have given up on a direct way, so there is nothing to wait for here either.
            if !p.helped { self.help(leg); }
            for d in packets {
                if d.first() == Some(&ROAD) {
                    let ms = self.began.elapsed().as_millis() as u32;
                    if let Some(p) = self.peers.get_mut(leg) && let Some(can) = p.road.heard(d, ms, p.rate) && p.link == Link::Server { p.can = can; self.share_out(); }
                    continue;
                }
                self.feed(Some(leg), stand_in(leg), me, d);
            }
        }
    }
    /// The member who can pass packets on to `leg`: the one they last came through, or whoever says they reach them.
    fn way(&self, leg: &str) -> Option<Leg> {
        let ok = |l: &str| l != leg && self.peers.get(l).is_some_and(|p| p.up && p.direct && p.links.iter().any(|x| x == leg));
        self.peers.get(leg)?.via.as_ref().filter(|v| ok(v)).cloned().or_else(|| { let mut v: Vec<&Leg> = self.peers.keys().filter(|l| ok(l)).collect(); v.sort(); v.first().map(|l| l.to_string()) })
    }
    fn write(&mut self, leg: &str, chan: usize, d: &[u8]) -> bool {
        let Some(p) = self.peers.get_mut(leg) else { return false };
        p.due = Instant::now();
        let id = p.chans[chan];
        p.up && p.rtc.channel(id).is_some_and(|mut c| c.write(false, d).unwrap_or(false))
    }
    fn note(&mut self, leg: &str, n: &Note) {
        let d = serde_json::to_vec(n).unwrap_or_default();
        if !self.write(leg, 0, &d) && let Some(p) = self.peers.get_mut(leg) && p.todo.len() < 200 { p.todo.push_back(d); }
    }
    fn tell_links(&mut self) {
        let mut l: Vec<Leg> = self.peers.iter().filter(|p| p.1.up && p.1.direct).map(|p| p.0.clone()).collect();
        l.sort();
        if l == self.told { return; }
        self.told = l.clone();
        for leg in self.peers.keys().cloned().collect::<Vec<_>>() { self.note(&leg, &Note::Links { l: l.clone() }); }
    }

    /// Lets a member's connection do what it has to do until it only waits.
    fn poll(&mut self, leg: &str, now: Instant) {
        let me = stand_in(&self.s.me);
        let mut first = true;
        loop {
            let Some(p) = self.peers.get_mut(leg) else { return };
            if first { first = false; if p.rtc.handle_input(Input::Timeout(now)).is_err() { p.due = now + Duration::from_millis(50); } }
            match p.rtc.poll_output() {
                Ok(Output::Timeout(t)) => { p.due = t.max(now + Duration::from_micros(500)); return; }
                Ok(Output::Transmit(t)) => {
                    let (from, to) = (t.source, t.destination);
                    if from == me || to == stand_in(leg) {
                        if from != me || to != stand_in(leg) { continue; }
                        if let Some(by) = self.way(leg) { let mut b = vec![0]; b.extend(wrap(leg, &t.contents)); self.write(&by, 2, &b); }
                        else if self.pass { self.pack(leg, &t.contents); }
                    } else if let Some(l) = &mut self.late { l.send(from, to, &t.contents) } else { self.net.send(from, to, &t.contents) }
                }
                Ok(Output::Event(e)) => self.event(leg, e, now),
                Err(_) => { p.rtc.disconnect(); p.due = now + Duration::from_millis(50); return; }
            }
        }
    }
    fn event(&mut self, leg: &str, e: Ev, now: Instant) {
        let me = stand_in(&self.s.me);
        let Some(p) = self.peers.get_mut(leg) else { return };
        match e {
            Ev::ChannelOpen(id, _) if id == p.chans[0] => {
                p.up = true;
                p.lost = None;
                let todo = std::mem::take(&mut p.todo);
                let watch = p.watch;
                if p.link == Link::Finding { p.direct = true; }
                let link = if p.direct { Link::Direct } else { p.round() };
                p.link = link.clone();
                if link == Link::Server { p.can = 500.0; }
                self.say(Out::Link { leg: leg.into(), link });
                for d in todo { self.write(leg, 0, &d); }
                if let Some((s, c, h)) = watch { self.note(leg, &Note::Watch { s, c, h }); }
                let l = self.told.clone();
                self.note(leg, &Note::Links { l });
                self.tell_links();
            }
            Ev::IceConnectionStateChange(s) => {
                let dead = s == IceConnectionState::Disconnected;
                if dead && p.lost.is_none() && p.up { p.lost = Some(now); p.link = Link::Lost; self.say(Out::Link { leg: leg.into(), link: Link::Lost }); }
                else if !dead && p.lost.is_some() { p.lost = None; let l = if p.direct { Link::Direct } else { p.round() }; p.link = l.clone(); self.say(Out::Link { leg: leg.into(), link: l }); }
            }
            Ev::MediaData(m) => {
                let k: &str = &m.mid;
                let o = match k {
                    VOICE | TV => Out::Sound { leg: leg.into(), tv: k == TV, seq: **m.seq_range.start(), time: m.time.rebase(Frequency::FORTY_EIGHT_KHZ).numer(), data: m.data },
                    _ => Out::Picture { leg: leg.into(), kind: if k == "v" { Kind::Screen } else { Kind::Camera }, whole: m.contiguous, data: m.data },
                };
                self.say(o);
            }
            Ev::ChannelData(d) => {
                if d.id == p.chans[2] { if d.data.len() > 2 && d.data.len() < 4000 { self.fast.push((leg.into(), d.data[0] == 1, d.data[1..].to_vec())); } }
                else if d.id == p.chans[1] { if let Ok(v) = serde_json::from_slice(&d.data) { self.say(Out::App { leg: leg.into(), d: v }); } }
                else if let Ok(n) = serde_json::from_slice::<Note>(&d.data) {
                    match n {
                        Note::Bye => p.bye = true,
                        Note::Links { l } => p.links = l.into_iter().take(64).collect(),
                        Note::App { d } => self.say(Out::App { leg: leg.into(), d }),
                        Note::Watch { s, c, h } => {
                            for (i, want) in [(0, s), (1, c)] { let f = &mut p.feeds[i]; if want && !f.want { f.key = true; f.debt = 0.0; f.starved = false; } f.want = want; }
                            p.height = h;
                            self.say(Out::Watched { leg: leg.into(), screen: s, camera: c });
                            self.share_out();
                        }
                    }
                }
            }
            Ev::KeyframeRequest(r) => { let i = (&*r.mid == "c") as usize; p.feeds[i].key = true; self.key(i, now); }
            Ev::EgressBitrateEstimate(BweKind::Twcc { estimate, .. }) => { if p.link != Link::Server { p.can = estimate.as_f64() / 1000.0; self.share_out(); } }
            Ev::PeerStats(s) => {
                let secs = p.bytes.2.map_or(1.0, |t| (now - t).as_secs_f64().max(0.2));
                let (up, down) = ((s.peer_bytes_tx - p.bytes.0) as f64 * 0.008 / secs, (s.peer_bytes_rx - p.bytes.1) as f64 * 0.008 / secs);
                p.rate = up;
                p.bytes = (s.peer_bytes_tx, s.peer_bytes_rx, Some(now));
                let mut link = None;
                if let Some(c) = &s.selected_candidate_pair && p.up {
                    let direct = c.local.addr != me && c.remote.addr != stand_in(leg);
                    let l = if direct { Link::Direct } else { p.round() };
                    if p.direct != direct || l != p.link && p.lost.is_none() { p.direct = direct; p.link = l.clone(); link = Some(l); }
                }
                if link == Some(Link::Server) { p.can = if p.road.can > 0.0 { p.road.can } else { 500.0 }; }
                let loss = s.egress_loss_fraction.unwrap_or(0.0).max(s.ingress_loss_fraction.unwrap_or(0.0));
                self.say(Out::Health { leg: leg.into(), ms: s.rtt.map_or(0, |r| r.as_millis() as u32), loss, up: up as u32, down: down as u32 });
                if let Some(link) = link { self.say(Out::Link { leg: leg.into(), link }); self.tell_links(); }
            }
            _ => {}
        }
    }

    // -- sound and pictures -------------------------------------------------------------------------------------------------------

    fn cmd(&mut self, c: Cmd) {
        let now = Instant::now();
        match c {
            Cmd::Members(l) => self.members(l),
            Cmd::Signal { from, d } => self.signal(from, &d),
            Cmd::Pass(on) => {
                self.pass = on;
                if on { return; }
                self.bag.close();
                self.bag_due = None;
                // Whoever was reached that way is lost at once; from here on every other way is tried again.
                let gone: Vec<Leg> = self.peers.iter().filter(|p| p.1.up && p.1.link == Link::Server && p.1.lost.is_none() && self.way(p.0).is_none()).map(|p| p.0.clone()).collect();
                for l in gone { if let Some(p) = self.peers.get_mut(&l) { p.lost = Some(now); p.link = Link::Lost; } self.say(Out::Link { leg: l, link: Link::Lost }); }
            }
            Cmd::Passed(d) => self.handed(&d),
            Cmd::Sound { tv, time, data } => {
                let data: Arc<[u8]> = data.into();
                for p in self.peers.values_mut().filter(|p| p.up && (!tv || p.feeds[0].want)) {
                    let Some(w) = p.rtc.writer(if tv { TV } else { VOICE }.into()) else { continue };
                    let _ = w.write(OPUS.into(), now, MediaTime::new(time, Frequency::FORTY_EIGHT_KHZ), data.clone());
                    p.due = now;
                }
            }
            Cmd::Picture(f) => self.picture(f, now),
            Cmd::Watch { leg, screen, camera, height } => {
                if let Some(p) = self.peers.get_mut(&leg) { p.watch = Some((screen, camera, height)); if p.up { self.note(&leg, &Note::Watch { s: screen, c: camera, h: height }); } }
            }
            Cmd::Fresh { leg, kind } => {
                let i = kind as usize;
                if let Some(p) = self.peers.get_mut(&leg) && p.asked[i].is_none_or(|t| now - t > Duration::from_millis(300)) {
                    p.asked[i] = Some(now);
                    if let Some(s) = p.rtc.direct_api().stream_rx_by_mid(mid(kind), None) { s.request_keyframe(KeyframeRequestKind::Pli); }
                    p.due = now;
                }
            }
            Cmd::App(d) => for l in self.peers.keys().cloned().collect::<Vec<_>>() { self.note(&l, &Note::App { d: d.clone() }); },
            Cmd::Fast(d) => { let b = serde_json::to_vec(&d).unwrap_or_default(); for l in self.peers.keys().cloned().collect::<Vec<_>>() { self.write(&l, 1, &b); } }
            Cmd::Most { screen, camera } => { self.most = [screen, camera]; self.share_out(); }
            Cmd::Stop => {}
        }
    }
    /// Asks the encoder for a picture that stands on its own, at most once a second however many ask.
    fn key(&mut self, i: usize, now: Instant) {
        if self.keyed[i].is_some_and(|t| now - t < Duration::from_millis(1000)) { return; }
        self.keyed[i] = Some(now);
        self.dials[i].fresh.store(true, Relaxed);
    }
    fn picture(&mut self, f: Frame, now: Instant) {
        let i = f.kind as usize;
        let m = mid(f.kind);
        let target = self.dials[i].kbps.load(Relaxed) as f64;
        let time = MediaTime::new((f.at.saturating_duration_since(self.began).as_micros() as u64 * 9) / 100, Frequency::NINETY_KHZ);
        let mut key = false;
        for p in self.peers.values_mut().filter(|p| p.up) {
            let both = p.feeds[1 - i].want && self.dials[1 - i].kbps.load(Relaxed) > 0;
            let share = part(p.can, i, both, self.most);
            let feed = &mut p.feeds[i];
            if !feed.want { continue; }
            // What the line has carried away since the last picture, and what is still on its way.
            let gone = feed.at.map_or(0.0, |t| (now - t).as_secs_f64()) * share;
            feed.at = Some(now);
            feed.debt = (feed.debt - gone).max(0.0);
            if feed.starved && feed.debt < share * 0.1 { feed.starved = false; feed.key = true; }
            if feed.debt > share * 0.8 + 60.0 && !f.key { feed.starved = true; }
            if feed.starved { continue; }
            if feed.key && !f.key { key = true; continue; }
            if f.spare && share < target * 0.85 && !f.key { continue; }
            if !feed.open {
                let (a, b) = ssrc(p.lead, &m);
                p.rtc.direct_api().declare_stream_tx(a.into(), Some(b.into()), m, None);
                feed.open = true;
            }
            let Some(w) = p.rtc.writer(m) else { continue };
            if w.write(AV1.into(), f.at, time, f.data.clone()).is_ok() { feed.key = false; feed.debt += f.data.len() as f64 * 0.008; }
            p.due = now;
        }
        if key { self.key(i, now); }
    }
    /// Sets how much the encoders may use, from what every watcher's line can carry.
    fn share_out(&mut self) {
        let mut height = 0;
        for i in 0..2 {
            let mut v: Vec<f64> = vec![];
            for p in self.peers.values().filter(|p| p.up && p.feeds[i].want) { v.push(part(p.can, i, p.feeds[1 - i].want, self.most)); height = height.max(p.height); }
            v.sort_by(f64::total_cmp);
            // The slowest one sets the pace, unless it is far behind the others: then it gets half of the pictures.
            let kbps = match v.len() { 0 => 0.0, n => (v[0] * 0.92).max(v[n / 2] * 0.55) }.min(self.most[i] as f64);
            let d = &self.dials[i];
            d.kbps.store(kbps as u32, Relaxed);
            d.watchers.store(v.len() as u32, Relaxed);
            d.height.store(height, Relaxed);
        }
        for p in self.peers.values_mut().filter(|p| p.up) {
            let want: u32 = (0..2).filter(|i| p.feeds[*i].want && self.dials[*i].watchers.load(Relaxed) > 0).map(|i| self.most[i]).sum();
            p.rtc.bwe().set_bitrate(Bitrate::ZERO, Bitrate::kbps(want as u64 + 100));
        }
    }
}
/// What of a line goes to the screen (0) or the camera (1), in kb/s, after the voice.
fn part(can: f64, i: usize, both: bool, most: [u32; 2]) -> f64 {
    let can = (can - 50.0).max(60.0);
    if !both { return can; }
    let cam = (can * 0.25).min(most[1] as f64 * 0.6);
    if i == 1 { cam } else { can - cam }
}
