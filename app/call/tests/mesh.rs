//! Several members in one call on this computer, with the group's server replaced by a few lines.

use raftmates_call::engine::*;
use raftmates_call::net::Rough;
use raftmates_call::wire::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Lines = Arc<Mutex<HashMap<Leg, Line>>>;
struct Room { lines: Lines, seen: Arc<Mutex<Vec<(Leg, Instant, Out)>>>, setup: Setup }
impl Room {
    fn new(rough: Option<Rough>) -> Room { Room { lines: Default::default(), seen: Default::default(), setup: Setup { me: String::new(), stun: vec![], own: true, rough, walls: Default::default() } } }
    fn wall(&self, a: &str, b: &str) { self.setup.walls.lock().unwrap().insert((a.into(), b.into())); }
    fn join(&self, me: &str) {
        let (lines, seen, name) = (self.lines.clone(), self.seen.clone(), me.to_string());
        let l = start(Setup { me: me.into(), ..self.setup.clone() }, Arc::new(move |o| {
            if let Out::Signal { to, d } = &o { let l = lines.lock().unwrap().get(to).cloned(); if let Some(l) = l { l.send(Cmd::Signal { from: name.clone(), d: d.clone() }); } return; }
            seen.lock().unwrap().push((name.clone(), Instant::now(), o));
        }));
        self.lines.lock().unwrap().insert(me.into(), l);
        self.list();
    }
    fn list(&self) { let l = self.lines.lock().unwrap(); let all: Vec<Leg> = l.keys().cloned().collect(); for x in l.values() { x.send(Cmd::Members(all.clone())); } }
    fn line(&self, me: &str) -> Line { self.lines.lock().unwrap()[me].clone() }
    fn wait(&self, what: &str, secs: u64, ok: impl Fn(&[(Leg, Instant, Out)]) -> bool) -> Duration {
        let t = Instant::now();
        while !ok(&self.seen.lock().unwrap()) { if t.elapsed() > Duration::from_secs(secs) { panic!("waited too long for {what}"); } std::thread::sleep(Duration::from_millis(5)); }
        t.elapsed()
    }
    fn linked(&self, me: &str, to: &str, how: Link, secs: u64) -> Duration {
        self.wait(&format!("{me} to reach {to} {how:?}"), secs, |s| s.iter().rev().find_map(|(l, _, o)| match o { Out::Link { leg, link } if l == me && leg == to => Some(*link == how), _ => None }) == Some(true))
    }
}

#[test]
fn five_find_each_other_and_talk() {
    let r = Room::new(None);
    let who = ["a1", "b2", "c3", "d4", "e5"];
    let t = Instant::now();
    for w in who { r.join(w); }
    for a in who { for b in who { if a != b { r.linked(a, b, Link::Direct, 10); } } }
    println!("five members, twenty links: {:?}", t.elapsed());
    for n in 0..20u64 { r.line("c3").send(Cmd::Sound { tv: false, time: n * 960, data: vec![n as u8; 80] }); std::thread::sleep(Duration::from_millis(5)); }
    for a in ["a1", "b2", "d4", "e5"] {
        r.wait("sound", 5, |s| s.iter().filter(|(l, _, o)| l == a && matches!(o, Out::Sound { leg, tv: false, .. } if leg == "c3")).count() == 20);
    }
    r.line("a1").send(Cmd::App(serde_json::json!({"e": "🎉"})));
    r.wait("the emoji", 5, |s| s.iter().filter(|(_, _, o)| matches!(o, Out::App { leg, d } if leg == "a1" && d["e"] == "🎉")).count() == 4);
    r.line("b2").send(Cmd::Stop);
    r.wait("the goodbye", 3, |s| s.iter().filter(|(_, _, o)| matches!(o, Out::Bye { leg } if leg == "b2")).count() == 4);
}

/// Made-up AV1: a stream that the packer accepts, with a counter inside.
fn unit(n: u32, key: bool, size: usize) -> Vec<u8> {
    let mut v = vec![0x12, 0];
    if key { v.extend([0x0a, 1, 0x20]); }
    let mut body = n.to_be_bytes().to_vec();
    body.resize(size, n as u8);
    v.push(0x32);
    let mut l = body.len();
    loop { let b = (l & 127) as u8; l >>= 7; v.push(b | if l > 0 { 128 } else { 0 }); if l == 0 { break; } }
    v.extend(body);
    v
}
/// Sends pictures as an encoder would, at the rate the engine asks for.
fn film(l: &Line, kind: Kind, secs: f32, fps: u32) -> u32 {
    let mut n = 0;
    let end = Instant::now() + Duration::from_secs_f32(secs);
    while Instant::now() < end {
        let d = l.dial(kind);
        let kbps = d.kbps.load(std::sync::atomic::Ordering::Relaxed).max(50);
        let key = d.fresh.swap(false, std::sync::atomic::Ordering::Relaxed) || n == 0;
        let size = (kbps * 125 / fps) as usize * if key { 4 } else { 1 };
        l.send(Cmd::Picture(Frame { kind, key, spare: !key && n % 2 == 1, at: Instant::now(), data: unit(n, key, size).into() }));
        n += 1;
        std::thread::sleep(Duration::from_secs_f32(1.0 / fps as f32));
    }
    n
}

#[test]
fn a_screen_reaches_only_those_who_watch() {
    let r = Room::new(None);
    for w in ["a", "b", "c"] { r.join(w); }
    r.linked("a", "b", Link::Direct, 10);
    r.linked("a", "c", Link::Direct, 10);
    r.line("b").send(Cmd::Watch { leg: "a".into(), screen: true, camera: false, height: 1080 });
    r.wait("the watcher", 3, |s| s.iter().any(|(l, _, o)| l == "a" && matches!(o, Out::Watched { leg, screen: true, .. } if leg == "b")));
    let n = film(&r.line("a"), Kind::Screen, 4.0, 30);
    std::thread::sleep(Duration::from_millis(300));
    let s = r.seen.lock().unwrap();
    let got = |w: &str| s.iter().filter(|(l, _, o)| l == w && matches!(o, Out::Picture { whole: true, .. })).count();
    println!("{n} pictures made, {} arrived, now {} kb/s", got("b"), r.line("a").screen.kbps.load(std::sync::atomic::Ordering::Relaxed));
    assert!(got("b") as u32 > n * 9 / 10 && got("c") == 0);
    assert!(r.line("a").screen.kbps.load(std::sync::atomic::Ordering::Relaxed) > 2500, "a free line should be used");
}

#[test]
fn behind_strict_networks_a_third_passes_things_on() {
    let r = Room::new(None);
    r.wall("a", "b");
    for w in ["a", "b", "c"] { r.join(w); }
    r.linked("a", "c", Link::Direct, 10);
    r.linked("b", "c", Link::Direct, 10);
    let t = r.linked("a", "b", Link::Through("c".into()), 20);
    r.linked("b", "a", Link::Through("c".into()), 5);
    println!("found the way round in {t:?}");
    for n in 0..50u64 { r.line("a").send(Cmd::Sound { tv: false, time: n * 960, data: vec![n as u8; 80] }); std::thread::sleep(Duration::from_millis(10)); }
    r.wait("sound the long way", 5, |s| s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Sound { leg, .. } if leg == "a")).count() > 45);
    r.line("b").send(Cmd::Watch { leg: "a".into(), screen: true, camera: false, height: 1080 });
    r.wait("the watcher", 3, |s| s.iter().any(|(l, _, o)| l == "a" && matches!(o, Out::Watched { leg, screen: true, .. } if leg == "b")));
    film(&r.line("a"), Kind::Screen, 3.0, 30);
    r.wait("pictures the long way", 3, |s| s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Picture { .. })).count() > 60);
}

#[test]
fn a_poor_line_gets_less_and_still_flows() {
    let r = Room::new(Some(Rough { loss: 0.02, delay: Duration::from_millis(40), jitter: Duration::from_millis(12), kbps: 1500 }));
    for w in ["a", "b"] { r.join(w); }
    r.linked("a", "b", Link::Direct, 10);
    r.line("b").send(Cmd::Watch { leg: "a".into(), screen: true, camera: false, height: 1080 });
    r.wait("the watcher", 3, |s| s.iter().any(|(l, _, o)| l == "a" && matches!(o, Out::Watched { leg, screen: true, .. } if leg == "b")));
    let l = r.line("a");
    let voice = std::thread::spawn({ let l = l.clone(); move || for n in 0..600u64 { l.send(Cmd::Sound { tv: false, time: n * 960, data: vec![n as u8; 80] }); std::thread::sleep(Duration::from_millis(20)); } });
    let n = film(&l, Kind::Screen, 12.0, 30);
    voice.join().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let s = r.seen.lock().unwrap();
    let pics = s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Picture { whole: true, .. })).count();
    let voice = s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Sound { .. })).count();
    let kbps = r.line("a").screen.kbps.load(std::sync::atomic::Ordering::Relaxed);
    for (l, _, o) in s.iter() { if let Out::Health { .. } = o { println!("{l} {o:?}"); } }
    println!("{n} pictures made, {pics} whole; {voice} of 600 voice packets; {kbps} kb/s");
    assert!(voice > 575 && pics as u32 > n * 6 / 10 && kbps < 1600);
}

#[test]
fn comes_back_after_the_line_was_gone() {
    let r = Room::new(None);
    for w in ["a", "b"] { r.join(w); }
    r.linked("a", "b", Link::Direct, 10);
    // b's program ends without a goodbye and comes back under the same name.
    r.lines.lock().unwrap().remove("b");
    r.join("b");
    r.wait("b to be heard again", 12, |s| s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Link { leg, link: Link::Direct } if leg == "a")).count() >= 2);
    r.linked("a", "b", Link::Direct, 5);
}
