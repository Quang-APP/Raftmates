//! One call as the app sees it: join, speak, show, watch, leave.

use crate::av1::{Decoder, Encoder, is_key};
use crate::device::{self, Running};
use crate::engine::{self, Cmd, Dial, Frame, Line, Link, Out, Setup};
use crate::opus;
use crate::voice::{Ears, Mic, Mouth, STEP};
use crate::wire::{Kind, Leg};
use crate::yuv::{self, Shown, Yuv};
use crate::{camera, screen};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

/// Never lets one thread's fault take the others along.
fn get<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Options {
    pub mic: Mic,
    /// Empty: whatever the system uses.
    pub input: String,
    pub output: String,
    pub camera: String,
    pub volume: f32,
}
/// As a device: none is opened. For checks that must not listen to the room they run in.
pub const NOTHING: &str = "-";
impl Default for Options { fn default() -> Options { Options { mic: Mic::default(), input: String::new(), output: String::new(), camera: String::new(), volume: 1.0 } } }

/// How a screen is shown.
#[derive(Clone, PartialEq, Debug)]
pub struct Share { pub source: String, pub fps: u32, pub height: usize, /** Rather fluent than sharp, for games and films. */ pub smooth: bool, pub sound: bool, /** Only the sound of this one goes along, not that of the whole computer. */ pub program: Option<device::Program> }

#[derive(Debug, Clone)]
pub enum Event {
    Signal { to: Leg, d: String },
    /// Packets for the group's server to hand on.
    Pass(Vec<u8>),
    Link { leg: Leg, link: Link },
    Health { leg: Leg, ms: u32, loss: f32, up: u32, down: u32 },
    /// A new picture of this member lies ready. My own pictures come under my own leg.
    Picture { leg: Leg, kind: Kind },
    Watched { leg: Leg, screen: bool, camera: bool },
    App { leg: Leg, d: serde_json::Value },
    Bye { leg: Leg },
    Strict,
    /// The microphone or the loudspeaker doesn't work; `ok` says it does again.
    Mic { ok: bool, why: String },
    Speaker { ok: bool, why: String },
    /// Showing began, or ended by itself, or could not begin.
    Showing { kind: Kind, on: bool, why: String },
}
pub type Tell = Arc<dyn Fn(Event) + Send + Sync>;

struct Slot { data: Vec<u8>, stride: usize, w: usize, h: usize, n: u64, over: bool }
struct Eye { tx: mpsc::SyncSender<(Arc<[u8]>, bool)>, full: Arc<AtomicBool> }
struct Shared {
    me: Leg,
    born: Instant,
    line: Line,
    tell: Tell,
    ears: Mutex<Ears>,
    mouth: Mutex<Mouth>,
    /// What was just played, for taking it out of the microphone again.
    far: Mutex<VecDeque<Vec<f32>>>,
    shown: Mutex<HashMap<(Leg, Kind), (u64, Arc<Shown>)>>,
    eyes: Mutex<HashMap<(Leg, Kind), Eye>>,
    count: AtomicU64,
    loss: Mutex<HashMap<Leg, f32>>,
}
impl Shared {
    fn now(&self) -> u64 { (self.born.elapsed().as_micros() as u64 * 48) / 1000 }
    fn put(&self, leg: &str, kind: Kind, p: Shown) {
        let n = self.count.fetch_add(1, Relaxed) + 1;
        get(&self.shown).insert((leg.into(), kind), (n, Arc::new(p)));
        (self.tell)(Event::Picture { leg: leg.into(), kind });
    }
}
enum Care { Options(Box<Options>), Mic, Speaker }

pub struct Call {
    s: Arc<Shared>,
    care: mpsc::Sender<Care>,
    options: Mutex<Options>,
    screen: Mutex<Option<Show>>,
    camera: Mutex<Option<Show>>,
    watch: Mutex<HashMap<Leg, (bool, bool, u32)>>,
}
/// Something being shown; ends when dropped.
struct Show { stop: Arc<AtomicBool>, slot: Arc<(Mutex<Slot>, Condvar)>, _parts: Arc<Mutex<Vec<Running>>> }
impl Drop for Show { fn drop(&mut self) { self.stop.store(true, Relaxed); self.slot.1.notify_all(); } }

impl Call {
    pub fn join(setup: Setup, options: Options, tell: Tell) -> Call {
        let me = setup.me.clone();
        // The engine speaks before everything else stands, so its first words wait in a box.
        let boxed: Arc<Mutex<Option<std::sync::Weak<Shared>>>> = Default::default();
        let (b2, t2) = (boxed.clone(), tell.clone());
        let line = engine::start(setup, Arc::new(move |o| { let s = get(&b2).as_ref().and_then(|w| w.upgrade()); heard(s, &t2, o) }));
        let s = Arc::new(Shared {
            me, born: Instant::now(), line, tell, ears: Mutex::new(Ears::new()), mouth: Mutex::new(Mouth::new(options.mic)), far: Default::default(), shown: Default::default(), eyes: Default::default(), count: AtomicU64::new(0), loss: Default::default(),
        });
        *get(&boxed) = Some(Arc::downgrade(&s));
        get(&s.ears).gain = options.volume;
        let (care, rx) = mpsc::channel();
        let (s2, c2, o) = (Arc::downgrade(&s), care.clone(), options.clone());
        let _ = std::thread::Builder::new().name("call-care".into()).spawn(move || tend(s2, c2, rx, o));
        Call { s, care, options: Mutex::new(options), screen: Default::default(), camera: Default::default(), watch: Default::default() }
    }
    pub fn me(&self) -> &str { &self.s.me }
    pub fn members(&self, l: Vec<Leg>) { self.s.line.send(Cmd::Members(l)); }
    pub fn signal(&self, from: Leg, d: String) { self.s.line.send(Cmd::Signal { from, d }); }
    /// Whether the group's server hands packets on, and what it handed on.
    pub fn pass(&self, on: bool) { self.s.line.send(Cmd::Pass(on)); }
    pub fn passed(&self, d: Vec<u8>) { self.s.line.send(Cmd::Passed(d)); }
    pub fn mute(&self, on: bool) { get(&self.s.mouth).mute = on; }
    pub fn deafen(&self, on: bool) { get(&self.s.ears).deaf = on; }
    /// The key to speak is held.
    pub fn hold(&self, on: bool) { get(&self.s.mouth).held = on; }
    pub fn set(&self, o: Options) {
        get(&self.s.mouth).set(o.mic);
        get(&self.s.ears).gain = o.volume;
        let mut old = get(&self.options);
        if (&old.input, &old.output) != (&o.input, &o.output) { let _ = self.care.send(Care::Options(Box::new(o.clone()))); }
        *old = o;
    }
    /// How loud a member's voice and the sound of their screen are here; 1 is as it came.
    pub fn volume(&self, leg: &str, voice: f32, tv: f32) { get(&self.s.ears).volume(leg, voice, tv); }
    pub fn effect(&self, samples: Arc<[f32]>, volume: f32) { get(&self.s.ears).effect(samples, volume); }
    /// Tells all members something that has to arrive.
    pub fn say(&self, d: serde_json::Value) { self.s.line.send(Cmd::App(d)); }
    /// Tells them something that is worthless a moment later.
    pub fn hint(&self, d: serde_json::Value) { self.s.line.send(Cmd::Fast(d)); }
    /// Who speaks how loud, 0 to 1; I come under my own leg.
    pub fn loud(&self) -> Vec<(Leg, f32)> {
        let mut v: Vec<_> = get(&self.s.ears).loud().map(|(l, x)| (l.clone(), x)).collect();
        let m = get(&self.s.mouth);
        v.push((self.s.me.clone(), if m.speaking { m.loud.max(0.12) } else { 0.0 }));
        v
    }
    /// What the microphone hears, speech or not, and whether that would be sent.
    pub fn level(&self) -> (f32, bool) { let m = get(&self.s.mouth); (m.loud, m.speaking) }
    pub fn picture(&self, leg: &str, kind: Kind) -> Option<(u64, Arc<Shown>)> { get(&self.s.shown).get(&(leg.to_string(), kind)).cloned() }
    pub fn watch(&self, leg: &str, screen: bool, camera: bool, height: u32) {
        let mut w = get(&self.watch);
        if w.get(leg).copied().unwrap_or_default() == (screen, camera, height) { return; }
        w.insert(leg.into(), (screen, camera, height));
        for (k, on) in [(Kind::Screen, screen), (Kind::Camera, camera)] { if !on { get(&self.s.eyes).remove(&(leg.to_string(), k)); get(&self.s.shown).remove(&(leg.to_string(), k)); } }
        self.s.line.send(Cmd::Watch { leg: leg.into(), screen, camera, height });
    }
    pub fn share(&self, what: Option<Share>) {
        let mut at = get(&self.screen);
        *at = None;
        let Some(w) = what else { get(&self.s.shown).remove(&(self.s.me.clone(), Kind::Screen)); (self.s.tell)(Event::Showing { kind: Kind::Screen, on: false, why: String::new() }); return };
        *at = Some(show(&self.s, Kind::Screen, w));
    }
    pub fn camera(&self, on: bool) {
        let mut at = get(&self.camera);
        *at = None;
        if !on { get(&self.s.shown).remove(&(self.s.me.clone(), Kind::Camera)); (self.s.tell)(Event::Showing { kind: Kind::Camera, on: false, why: String::new() }); return; }
        let id = get(&self.options).camera.clone();
        *at = Some(show(&self.s, Kind::Camera, Share { source: id, fps: 30, height: 720, smooth: true, sound: false, program: None }));
    }
    /// The most to be used for a screen and for a camera, in kb/s.
    pub fn most(&self, screen: u32, camera: u32) { self.s.line.send(Cmd::Most { screen, camera }); }
}
impl Drop for Call { fn drop(&mut self) { *get(&self.screen) = None; *get(&self.camera) = None; self.s.line.send(Cmd::Stop); } }

/// What the engine reports goes to the right place.
fn heard(s: Option<Arc<Shared>>, tell: &Tell, o: Out) {
    match o {
        Out::Signal { to, d } => tell(Event::Signal { to, d }),
        Out::Pass(d) => tell(Event::Pass(d)),
        Out::Link { leg, link } => tell(Event::Link { leg, link }),
        Out::Watched { leg, screen, camera } => tell(Event::Watched { leg, screen, camera }),
        Out::App { leg, d } => tell(Event::App { leg, d }),
        Out::Strict => tell(Event::Strict),
        Out::Bye { leg } => {
            if let Some(s) = s { get(&s.ears).leave(&leg); get(&s.eyes).retain(|k, _| k.0 != leg); get(&s.shown).retain(|k, _| k.0 != leg); get(&s.loss).remove(&leg); }
            tell(Event::Bye { leg });
        }
        Out::Health { leg, ms, loss, up, down } => {
            if let Some(s) = s { let worst = { let mut l = get(&s.loss); l.insert(leg.clone(), loss); l.values().fold(0.0f32, |a, b| a.max(*b)) }; get(&s.mouth).loss((worst * 130.0) as u32 + 4); }
            tell(Event::Health { leg, ms, loss, up, down });
        }
        Out::Sound { leg, tv, time, data, .. } => if let Some(s) = s { let now = s.now(); get(&s.ears).push(&leg, tv, now, time, data); },
        Out::Picture { leg, kind, whole, data } => if let Some(s) = s { see(&s, leg, kind, whole, data); },
    }
}

// ---- watching
fn see(s: &Arc<Shared>, leg: Leg, kind: Kind, whole: bool, data: Arc<[u8]>) {
    let mut eyes = get(&s.eyes);
    let e = eyes.entry((leg.clone(), kind)).or_insert_with(|| {
        let (tx, rx) = mpsc::sync_channel(24);
        let full = Arc::new(AtomicBool::new(false));
        let (w, f2) = (Arc::downgrade(s), full.clone());
        let _ = std::thread::Builder::new().name("call-view".into()).stack_size(2 << 20).spawn(move || view(w, rx, f2, leg, kind));
        Eye { tx, full }
    });
    if e.tx.try_send((data, whole)).is_err() { e.full.store(true, Relaxed); }
}
/// Unpacks one stream on a thread of its own, until nobody watches it any more.
fn view(s: std::sync::Weak<Shared>, rx: mpsc::Receiver<(Arc<[u8]>, bool)>, full: Arc<AtomicBool>, leg: Leg, kind: Kind) {
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let Some(mut d) = Decoder::new(if kind == Kind::Screen { (cores as u32 / 2).clamp(1, 4) } else { 1 }) else { return };
    // Nothing can be seen before the first picture that stands on its own.
    let mut lost = true;
    while let Ok((data, whole)) = rx.recv() {
        let Some(s) = s.upgrade() else { return };
        let key = is_key(&data);
        if key { lost = false; } else if !whole || full.swap(false, Relaxed) { lost = true; }
        if lost { s.line.send(Cmd::Fresh { leg: leg.clone(), kind }); continue; }
        let mut p = Shown::default();
        match d.unpack(&data, &mut p) {
            // The watch may have ended while this was being unpacked.
            Ok(true) => if get(&s.eyes).contains_key(&(leg.clone(), kind)) { s.put(&leg, kind, p); },
            Ok(false) => {}
            Err(()) => { lost = true; s.line.send(Cmd::Fresh { leg: leg.clone(), kind }); }
        }
    }
}

// ---- showing
fn show(s: &Arc<Shared>, kind: Kind, w: Share) -> Show {
    let stop = Arc::new(AtomicBool::new(false));
    let slot = Arc::new((Mutex::new(Slot { data: vec![], stride: 0, w: 0, h: 0, n: 0, over: false }), Condvar::new()));
    let parts: Arc<Mutex<Vec<Running>>> = Default::default();
    let me = Show { stop: stop.clone(), slot: slot.clone(), _parts: parts.clone() };
    let s = Arc::downgrade(s);
    let _ = std::thread::Builder::new().name("call-show".into()).stack_size(8 << 20).spawn(move || {
        let tell = match s.upgrade() { Some(s) => s.tell.clone(), None => return };
        let gone = { let (tell, stop, slot) = (tell.clone(), stop.clone(), slot.clone()); move |why: String| if !stop.swap(true, Relaxed) { get(&slot.0).over = true; slot.1.notify_all(); tell(Event::Showing { kind, on: false, why }); } };
        let put = slot.clone();
        // Opening can take as long as the person thinks about the system's question.
        let r = match kind {
            Kind::Screen => screen::watch(&w.source, w.fps, Box::new(move |p| {
                let mut x = get(&put.0);
                let n = p.w * p.h * 4;
                x.data.resize(n, 0);
                if p.stride == p.w * 4 { x.data.copy_from_slice(&p.data[..n]); } else { for (o, r) in x.data.chunks_exact_mut(p.w * 4).zip(p.data.chunks(p.stride)) { o.copy_from_slice(&r[..p.w * 4]); } }
                (x.stride, x.w, x.h, x.n) = (p.w * 4, p.w, p.h, x.n + 1);
                put.1.notify_all();
            }), Box::new(gone)),
            // A camera's picture travels in the same box, already in the encoder's form.
            Kind::Camera => camera::open(&w.source, Box::new(move |p| {
                let mut x = get(&put.0);
                x.data.clear();
                for b in [&p.y, &p.u, &p.v] { x.data.extend_from_slice(b); }
                (x.stride, x.w, x.h, x.n) = (0, p.w, p.h, x.n + 1);
                put.1.notify_all();
            }), Box::new(gone)),
        };
        match r {
            Ok(r) => { if stop.load(Relaxed) { return; } get(&parts).push(r); }
            Err(why) => { if !stop.swap(true, Relaxed) { tell(Event::Showing { kind, on: false, why }); } return; }
        }
        if w.sound && let Some(x) = s.upgrade() {
            let (line, mut enc, mut b, mut quiet) = (x.line.clone(), opus::Encoder::new(false, 128), Vec::with_capacity(opus::PACK * 2), 0u32);
            let mut t = x.now();
            if let Ok(r) = device::overhear(w.program.clone(), Box::new(move |p| {
                b.extend_from_slice(p);
                if b.len() < opus::PACK * 2 { return; }
                quiet = if b.iter().all(|x| x.abs() < 2e-5) { quiet + 1 } else { 0 };
                if quiet < 15 && let Some(d) = enc.as_mut().and_then(|e| e.pack(&b)) { line.send(Cmd::Sound { tv: true, time: t, data: d }); }
                t += opus::PACK as u64;
                b.clear();
            })) { get(&parts).push(r); }
        }
        tell(Event::Showing { kind, on: true, why: String::new() });
        pack(s, kind, w, &stop, &slot);
    });
    me
}
/// How large and how often, for what the lines carry: text stays readable at the cost of movement, a film the other way round.
fn plan(kind: Kind, smooth: bool, kbps: u32, height: usize, fps: u32) -> (usize, u32) {
    let (h, f) = match (kind, smooth) {
        (Kind::Camera, _) => match kbps { 0..240 => (240, 15), 240..600 => (360, 24), 600..1000 => (480, 30), _ => (720, 30) },
        (_, true) => match kbps { 0..500 => (360, 24), 500..1300 => (540, 30), 1300..2800 => (720, fps), _ => (height, fps) },
        (_, false) => match kbps { 0..250 => (540, 4), 250..700 => (720, 8), 700..1500 => (height.min(1080), 12), 1500..2500 => (height, 20), _ => (height, fps) },
    };
    (h.min(height), f.min(fps))
}
fn pack(s: std::sync::Weak<Shared>, kind: Kind, w: Share, stop: &AtomicBool, slot: &(Mutex<Slot>, Condvar)) {
    let Some(dial): Option<Arc<Dial>> = s.upgrade().map(|s| s.line.dial(kind).clone()) else { return };
    let me = s.upgrade().map(|s| s.me.clone()).unwrap_or_default();
    let born = Instant::now();
    let (mut enc, mut raw, mut small, mut y): (Option<Encoder>, Vec<u8>, Vec<u8>, Yuv) = (None, vec![], vec![], Yuv::default());
    let (mut seen, mut dims) = (0, (0, 0, 0));
    let (mut again, mut next, mut mirror) = (0u32, Instant::now(), Instant::now());
    let (mut size, mut since) = (0, Instant::now());
    while !stop.load(Relaxed) {
        // Waiting comes first, so that what is taken after it is the newest there is.
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
        let fresh = {
            let g = get(&slot.0);
            let (mut g, _) = slot.1.wait_timeout_while(g, Duration::from_millis(100), |x| x.n == seen && !x.over && !stop.load(Relaxed) && !dial.fresh.load(Relaxed)).unwrap_or_else(|e| e.into_inner());
            if g.over || stop.load(Relaxed) { return; }
            let new = g.n != seen && ((g.w, g.h, g.stride) != dims || g.data != raw);
            seen = g.n;
            if new { dims = (g.w, g.h, g.stride); std::mem::swap(&mut raw, &mut g.data); }
            new
        };
        if dims.0 < 2 || dims.1 < 2 { continue; }
        let t = Instant::now();
        let (kbps, watchers) = (dial.kbps.load(Relaxed), dial.watchers.load(Relaxed));
        // My own small picture; also the only work there is while nobody looks.
        let own = fresh && t >= mirror;
        if watchers == 0 { enc = None; if !own { next = t + Duration::from_millis(40); continue; } }
        again = if fresh { 0 } else { again + 1 };
        // A still picture gets a little sharper each time it is sent, and after that costs nothing.
        let key = dial.fresh.swap(false, Relaxed);
        if watchers > 0 && !fresh && !key && enc.is_some() && again > 8 { continue; }
        let most = match dial.height.load(Relaxed) as usize { 0 => w.height, h => w.height.min(h.max(if kind == Kind::Screen { 540 } else { 180 })) };
        let (want, fps) = plan(kind, w.smooth, kbps, most, w.fps);
        // Sizes jump only when the line stays that way for a while, since each jump costs a whole new picture.
        if size == 0 || enc.is_none() || since.elapsed() > Duration::from_secs(if want < size { 2 } else { 6 }) { if want != size { since = t; } size = want; }
        next = (next + Duration::from_secs_f64(1.0 / fps.max(1) as f64)).max(t);
        let want = size;
        let (iw, ih) = (dims.0, dims.1);
        let (tw, th) = yuv::fit(iw, ih, want);
        if kind == Kind::Screen {
            if (tw, th) == (iw, ih) || (tw, th) == (iw & !1, ih & !1) { yuv::from_bgra(&raw, dims.2, tw, th, &mut y); }
            else { yuv::shrink(&raw, dims.2, iw, ih, tw, th, &mut small); yuv::from_bgra(&small, tw * 4, tw, th, &mut y); }
        } else {
            let full = (iw * ih, iw / 2 * (ih / 2));
            let (a, b) = raw.split_at(full.0);
            let (b, c) = b.split_at(full.1);
            y.size(tw, th);
            if (tw, th) == (iw, ih) { y.y.copy_from_slice(a); y.u.copy_from_slice(b); y.v.copy_from_slice(c); }
            else { yuv::plane(a, iw, ih, &mut y.y, tw, th); yuv::plane(b, iw / 2, ih / 2, &mut y.u, tw / 2, th / 2); yuv::plane(c, iw / 2, ih / 2, &mut y.v, tw / 2, th / 2); }
        }
        if own { mirror = t + Duration::from_millis(if kind == Kind::Camera { 40 } else { 200 }); let mut p = Shown::default(); yuv::show(&y, &mut p); match s.upgrade() { Some(s) => s.put(&me, kind, p), None => return } }
        if watchers == 0 { enc = None; continue; }
        if enc.as_ref().is_none_or(|e| (e.w, e.h) != (tw, th)) { enc = Encoder::new(kind, tw, th, kbps.max(100)); }
        let Some(e) = enc.as_mut() else { continue };
        e.rate(kbps);
        if let Some(p) = e.pack(&y, born.elapsed().as_millis() as i64, key) {
            let Some(s) = s.upgrade() else { return };
            s.line.send(Cmd::Picture(Frame { kind, key: p.key, spare: p.spare, at: t, data: p.data.into() }));
        }
    }
}

// ---- microphone and loudspeaker
/// Keeps both running for as long as the call lasts, whatever is plugged in or pulled out.
fn tend(s: std::sync::Weak<Shared>, care: mpsc::Sender<Care>, rx: mpsc::Receiver<Care>, mut o: Options) {
    let (mut mic, mut ear): (Option<Running>, Option<Running>) = (None, None);
    let (mut bad_mic, mut bad_ear) = (false, false);
    loop {
        {
            let Some(x) = s.upgrade() else { return };
            if ear.is_none() && o.output != NOTHING {
                let (w, c) = (s.clone(), care.clone());
                let f = move |b: &mut [f32]| {
                    let Some(s) = w.upgrade() else { return b.fill(0.0) };
                    get(&s.ears).pull(b);
                    let one: Vec<f32> = b.chunks_exact(2).map(|s| (s[0] + s[1]) * 0.5).collect();
                    let mut far = get(&s.far);
                    far.push_back(one);
                    while far.len() > 60 { far.pop_front(); }
                };
                // A device that was chosen but is not there now gives way to the usual one.
                let open = |id: &str| device::play(id, Box::new(f.clone()), { let c = c.clone(); Box::new(move |_| { let _ = c.send(Care::Speaker); }) });
                match open(&o.output).or_else(|e| if o.output.is_empty() { Err(e) } else { open("") }) {
                    Ok(r) => { ear = Some(r); if bad_ear { bad_ear = false; (x.tell)(Event::Speaker { ok: true, why: String::new() }); } }
                    Err(why) => if !bad_ear { bad_ear = true; (x.tell)(Event::Speaker { ok: false, why }); },
                }
            }
            if mic.is_none() && o.input != NOTHING {
                let (w, c) = (s.clone(), care.clone());
                let f = move |b: &[f32]| {
                    let Some(s) = w.upgrade() else { return };
                    let far: Vec<_> = get(&s.far).drain(..).collect();
                    let mut m = get(&s.mouth);
                    for x in &far { if x.len() == STEP { m.played(x); } }
                    m.hear(b, &mut |time, data| s.line.send(Cmd::Sound { tv: false, time, data }));
                };
                let open = |id: &str| device::record(id, Box::new(f.clone()), { let c = c.clone(); Box::new(move |_| { let _ = c.send(Care::Mic); }) });
                match open(&o.input).or_else(|e| if o.input.is_empty() { Err(e) } else { open("") }) {
                    Ok(r) => { mic = Some(r); if bad_mic { bad_mic = false; (x.tell)(Event::Mic { ok: true, why: String::new() }); } }
                    Err(why) => if !bad_mic { bad_mic = true; (x.tell)(Event::Mic { ok: false, why }); },
                }
            }
        }
        match rx.recv_timeout(if mic.is_none() || ear.is_none() { Duration::from_millis(1500) } else { Duration::from_secs(5) }) {
            Ok(Care::Options(n)) => { if n.input != o.input { mic = None; } if n.output != o.output { ear = None; } o = *n; }
            Ok(Care::Mic) => { mic = None; std::thread::sleep(Duration::from_millis(150)); }
            Ok(Care::Speaker) => { ear = None; std::thread::sleep(Duration::from_millis(150)); }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Hear yourself before the others do: the microphone with all its filters, played back a moment later.
pub struct Rehearsal { mouth: Arc<Mutex<Mouth>>, ears: Arc<Mutex<Ears>>, _parts: Vec<Running> }
impl Rehearsal {
    pub fn new(o: &Options, back: bool) -> Result<Rehearsal, String> {
        let (mouth, ears) = (Arc::new(Mutex::new(Mouth::new(Mic { echo: false, push: false, ..o.mic }))), Arc::new(Mutex::new(Ears::new())));
        get(&ears).gain = o.volume;
        let born = Instant::now();
        let (m, e) = (mouth.clone(), ears.clone());
        let mut parts = vec![device::record(&o.input, Box::new(move |b| {
            let mut out = vec![];
            get(&m).hear(b, &mut |t, d| out.push((t, d)));
            // Half a second later, so that nobody is confused by their own voice.
            if back { let now = born.elapsed().as_micros() as u64 * 48 / 1000; for (t, d) in out { get(&e).push("me", true, now, t, d.into()); } }
        }), Box::new(|_| {}))?];
        if back { let e = ears.clone(); parts.push(device::play(&o.output, Box::new(move |b| get(&e).pull(b)), Box::new(|_| {}))?); }
        Ok(Rehearsal { mouth, ears, _parts: parts })
    }
    pub fn level(&self) -> (f32, bool) { let m = get(&self.mouth); (m.loud, m.speaking) }
    pub fn set(&self, o: &Options) { get(&self.mouth).set(Mic { echo: false, push: false, ..o.mic }); get(&self.ears).gain = o.volume; }
}
