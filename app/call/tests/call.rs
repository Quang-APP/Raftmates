//! Whole calls with real sound and a real screen, when there are any:
//! `RAFTMATES_SOUND=1 RAFTMATES_SCREEN=1 cargo test -p raftmates-call --test call`.
//! It wants the two loudspeakers of the test beside this one, and `sink_name=talk` for what is spoken.
#![cfg(target_os = "linux")]
use raftmates_call::call::*;
use raftmates_call::engine::{Link, Setup};
use raftmates_call::wire::*;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Calls = Arc<Mutex<HashMap<Leg, Arc<Call>>>>;
fn join(all: &Calls, said: &Arc<Mutex<Vec<(Leg, Event)>>>, me: &str, input: &str, output: &str) {
    let (a, s, n) = (all.clone(), said.clone(), me.to_string());
    let o = Options { input: input.into(), output: output.into(), ..Options::default() };
    let c = Arc::new(Call::join(Setup { own: true, stun: vec![], ..Setup::new(me.into()) }, o, Arc::new(move |e| {
        if let Event::Signal { to, d } = &e { let c = a.lock().unwrap().get(to).cloned(); if let Some(c) = c { c.signal(n.clone(), d.clone()); } return; }
        s.lock().unwrap().push((n.clone(), e));
    })));
    all.lock().unwrap().insert(me.into(), c);
    let l = all.lock().unwrap();
    for c in l.values() { c.members(l.keys().cloned().collect()); }
}
fn until(what: &str, secs: u64, mut ok: impl FnMut() -> bool) -> Duration { let t = Instant::now(); while !ok() { assert!(t.elapsed() < Duration::from_secs(secs), "waited too long for {what}"); std::thread::sleep(Duration::from_millis(5)); } t.elapsed() }

#[test]
fn two_talk_and_one_shows_the_screen() {
    if std::env::var("RAFTMATES_SOUND").is_err() || std::env::var("RAFTMATES_SCREEN").is_err() { return; }
    let (all, said): (Calls, Arc<Mutex<Vec<(Leg, Event)>>>) = Default::default();
    join(&all, &said, "ann", "talk.monitor", "other");
    join(&all, &said, "bob", "other.monitor", "out");
    let get = |n: &str| all.lock().unwrap()[n].clone();
    println!("linked after {:?}", until("the link", 8, || said.lock().unwrap().iter().filter(|(_, e)| matches!(e, Event::Link { link: Link::Direct, .. })).count() >= 2));
    assert!(!said.lock().unwrap().iter().any(|(_, e)| matches!(e, Event::Mic { ok: false, .. } | Event::Speaker { ok: false, .. })));
    // Ann speaks: a made-up voice, since a plain tone would be taken for noise.
    let raw: Vec<u8> = (0..48_000 * 6).flat_map(|i| { let t = i as f32 / 48_000.0; let pitch = 130.0 + 25.0 * (t * 2.1).sin(); let v: f32 = (1..14).map(|k| (t * pitch * k as f32 * std::f32::consts::TAU).sin() * (-((k as f32 * pitch - 600.0 - 300.0 * (t * 3.0).sin()) / 420.0).powi(2)).exp()).sum(); let v = v * (0.5 + 0.5 * (t * 4.0 * std::f32::consts::TAU).sin()).powi(2); let v = (v * 9000.0).clamp(-30000.0, 30000.0) as i16; [v.to_le_bytes(), v.to_le_bytes()].concat() }).collect();
    std::fs::write("/tmp/raftmates-voice.raw", raw).unwrap();
    let mut c = std::process::Command::new("pacat").args(["--device=talk", "--format=s16le", "--rate=48000", "--channels=2", "/tmp/raftmates-voice.raw"]).spawn().unwrap();
    let mut top = 0f32;
    println!("bob hears ann after {:?}", until("ann's voice", 5, || { top = top.max(get("bob").loud().iter().find(|l| l.0 == "ann").map_or(0.0, |l| l.1)); top > 0.05 }));
    get("ann").mute(true);
    until("quiet", 3, || get("bob").loud().iter().find(|l| l.0 == "ann").is_none_or(|l| l.1 < 0.02));
    let _ = c.kill();
    let _ = c.wait();
    // Bob shows the screen; nothing travels before Ann looks.
    let id = raftmates_call::screen::sources()[0].id.clone();
    get("bob").share(Some(Share { source: id, fps: 30, height: 1080, smooth: false, sound: true, program: None }));
    until("bob's own picture", 5, || get("bob").picture("bob", Kind::Screen).is_some());
    assert!(get("ann").picture("bob", Kind::Screen).is_none());
    get("ann").watch("bob", true, false, 0);
    println!("ann sees bob's screen after {:?}", until("the screen", 5, || get("ann").picture("bob", Kind::Screen).is_some()));
    std::thread::sleep(Duration::from_secs(3));
    let n = get("ann").picture("bob", Kind::Screen).unwrap();
    let size = raftmates_call::screen::sources()[0].clone();
    println!("{} pictures, {} x {}", n.0, n.1.w, n.1.h);
    assert_eq!((n.1.w, n.1.h), (size.w & !1, size.h & !1));
    if let Ok(p) = std::env::var("RAFTMATES_OUT") { let (a, b) = (get("ann").picture("bob", Kind::Screen).unwrap().1, get("bob").picture("bob", Kind::Screen).unwrap().1); for (n, s) in [("ann", a), ("bob", b)] { let mut f = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", s.w, s.h).into_bytes(); let mut px = raftmates_call::yuv::to_bgra(&s); for p in px.chunks_exact_mut(4) { p.swap(0, 2); } f.extend(px); std::fs::write(format!("{p}/{n}.pam"), f).unwrap(); } }
    get("ann").watch("bob", false, false, 0);
    until("nobody looking", 3, || said.lock().unwrap().iter().rev().find_map(|(l, e)| match e { Event::Watched { screen, .. } if l == "bob" => Some(!screen), _ => None }) == Some(true));
    assert!(get("ann").picture("bob", Kind::Screen).is_none());
    get("bob").share(None);
    drop(all.lock().unwrap().remove("bob"));
    until("the goodbye", 3, || said.lock().unwrap().iter().any(|(l, e)| l == "ann" && matches!(e, Event::Bye { .. })));
}
