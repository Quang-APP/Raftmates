//! Several members in one call on this computer, with the group's server replaced by a few lines.

use raftmates_call::engine::*;
use raftmates_call::net::Rough;
use raftmates_call::wire::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Lines = Arc<Mutex<HashMap<Leg, Line>>>;
struct Room { /** What a line to the server carries, in kb/s. */ narrow: f64, passes: Arc<Mutex<Vec<(Instant, Leg, usize)>>>, lines: Lines, seen: Arc<Mutex<Vec<(Leg, Instant, Out)>>>, setup: Setup }
impl Room {
    fn new(rough: Option<Rough>) -> Room { Room { narrow: 1e6, passes: Default::default(), lines: Default::default(), seen: Default::default(), setup: Setup { me: String::new(), stun: vec![], own: true, rough, walls: Default::default() } } }
    fn wall(&self, a: &str, b: &str) { self.setup.walls.lock().unwrap().insert((a.into(), b.into())); }
    fn join(&self, me: &str) {
        let (narrow, free) = (self.narrow, Mutex::new(Instant::now()));
        let (lines, seen, name, passes) = (self.lines.clone(), self.seen.clone(), me.to_string(), self.passes.clone());
        let l = start(Setup { me: me.into(), ..self.setup.clone() }, Arc::new(move |o| {
            if let Out::Signal { to, d } = &o { let l = lines.lock().unwrap().get(to).cloned(); if let Some(l) = l { l.send(Cmd::Signal { from: name.clone(), d: d.clone() }); } return; }
            // The server's part: each bundle is taken apart and goes on with the name of who sent it, 30 ms later.
            if let Out::Pass(d) = &o {
                passes.lock().unwrap().push((Instant::now(), name.clone(), d.len()));
                // As the app's connection does it: what would wait longer than this is thrown away.
                let wait = { let (mut f, now) = (free.lock().unwrap(), Instant::now()); if *f > now + Duration::from_millis(600) { return; } *f = (*f).max(now) + Duration::from_secs_f64(d.len() as f64 * 0.008 / narrow); *f - now + Duration::from_millis(30) };
                for (to, packets) in open_bag(d) {
                    let mut b = Bag::default();
                    for p in packets { b.put(&name, p); }
                    let (l, d) = (lines.lock().unwrap().get(to).cloned(), b.close());
                    if let Some(l) = l { std::thread::spawn(move || { std::thread::sleep(wait); l.send(Cmd::Passed(d)); }); }
                }
                return;
            }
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

/// How many bundles a second, over the last while.
fn pace(r: &Room, last: Duration) -> f32 { let t = Instant::now() - last; r.passes.lock().unwrap().iter().filter(|x| x.0 > t).count() as f32 / last.as_secs_f32() }

#[test]
fn two_alone_behind_strict_networks_talk_through_the_server() {
    let r = Room::new(None);
    r.wall("a", "b");
    for w in ["a", "b"] { r.join(w); }
    // An older server: nothing to be done, and nothing is sent there.
    std::thread::sleep(Duration::from_millis(2500));
    assert!(r.passes.lock().unwrap().is_empty());
    for w in ["a", "b"] { r.line(w).send(Cmd::Pass(true)); }
    let t = r.linked("a", "b", Link::Server, 6);
    r.linked("b", "a", Link::Server, 3);
    println!("through the server after {t:?}, {} bundles", r.passes.lock().unwrap().len());
    std::thread::sleep(Duration::from_secs(8));
    let quiet = pace(&r, Duration::from_secs(5));
    for n in 0..400u64 { r.line("a").send(Cmd::Sound { tv: false, time: n * 960, data: vec![n as u8; 120] }); std::thread::sleep(Duration::from_millis(20)); }
    let talk = pace(&r, Duration::from_secs(6));
    r.wait("sound through the server", 3, |s| s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Sound { leg, .. } if leg == "a")).count() >= 398);
    r.line("b").send(Cmd::Watch { leg: "a".into(), screen: true, camera: false, height: 1080 });
    r.wait("the watcher", 3, |s| s.iter().any(|(l, _, o)| l == "a" && matches!(o, Out::Watched { leg, screen: true, .. } if leg == "b")));
    let n = film(&r.line("a"), Kind::Screen, 10.0, 20);
    let show = pace(&r, Duration::from_secs(6));
    std::thread::sleep(Duration::from_millis(500));
    let s = r.seen.lock().unwrap();
    let pics = s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Picture { whole: true, .. })).count();
    for (l, _, o) in s.iter() { if let Out::Health { .. } = o { println!("{l} {o:?}"); } }
    println!("bundles a second: {quiet} quiet, {talk} with one talking, {show} with a screen; {pics} of {n} pictures at {} kb/s", r.line("a").screen.kbps.load(std::sync::atomic::Ordering::Relaxed));
    assert!(quiet < 5.0 && talk < 16.0 && show < 30.0, "too much for a day");
    assert!(pics as u32 > n * 7 / 10);
    drop(s);
    // The day's share is used up: that is said at once. With the next day it goes on.
    for w in ["a", "b"] { r.line(w).send(Cmd::Pass(false)); }
    r.linked("a", "b", Link::Lost, 1);
    let was = r.passes.lock().unwrap().len();
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(was, r.passes.lock().unwrap().len());
    for w in ["a", "b"] { r.line(w).send(Cmd::Pass(true)); }
    r.linked("a", "b", Link::Server, 15);
}

#[test]
fn a_narrow_way_through_the_server_keeps_the_voice() {
    let mut r = Room::new(None);
    r.narrow = 500.0;
    r.wall("a", "b");
    for w in ["a", "b"] { r.join(w); r.line(w).send(Cmd::Pass(true)); }
    r.linked("a", "b", Link::Server, 6);
    r.line("b").send(Cmd::Watch { leg: "a".into(), screen: true, camera: false, height: 1080 });
    r.wait("the watcher", 3, |s| s.iter().any(|(l, _, o)| l == "a" && matches!(o, Out::Watched { leg, screen: true, .. } if leg == "b")));
    let l = r.line("a");
    let voice = std::thread::spawn({ let l = l.clone(); move || for n in 0..1000u64 { l.send(Cmd::Sound { tv: false, time: n * 960, data: vec![n as u8; 80] }); std::thread::sleep(Duration::from_millis(20)); } });
    let n = film(&l, Kind::Screen, 20.0, 15);
    voice.join().unwrap();
    std::thread::sleep(Duration::from_millis(900));
    let s = r.seen.lock().unwrap();
    let pics = s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Picture { whole: true, .. })).count();
    let voice = s.iter().filter(|(l, _, o)| l == "b" && matches!(o, Out::Sound { .. })).count();
    for (l, _, o) in s.iter() { if let Out::Health { .. } = o && l == "a" { println!("{l} {o:?}"); } }
    println!("{n} pictures made, {pics} whole; {voice} of 1000 voice packets; {} kb/s", l.screen.kbps.load(std::sync::atomic::Ordering::Relaxed));
    assert!(voice > 900 && pics > 100);
}
