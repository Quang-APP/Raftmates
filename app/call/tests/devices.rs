//! With a real sound server, when there is one: `RAFTMATES_SOUND=1 cargo test -p raftmates-call --test devices`.
//! It wants two make-believe loudspeakers: `pactl load-module module-null-sink sink_name=out` and `sink_name=other`.
#![cfg(target_os = "linux")]
use raftmates_call::device::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn tone(hz: f32) -> Play { let mut t = 0u64; Box::new(move |b| for s in b.chunks_exact_mut(2) { let v = (t as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * 0.4; t += 1; s[0] = v; s[1] = v; }) }
/// How strong a tone is in what was heard.
fn part(b: &[f32], hz: f32) -> f32 { let (mut s, mut c) = (0.0, 0.0); for (i, x) in b.iter().enumerate() { let a = i as f32 * hz * std::f32::consts::TAU / 48_000.0; s += x * a.sin(); c += x * a.cos(); } (s * s + c * c).sqrt() * 2.0 / b.len() as f32 }

#[test]
fn plays_records_and_overhears_others_but_not_itself() {
    if std::env::var("RAFTMATES_SOUND").is_err() { return; }
    println!("{:?}\n{:?}", list(false), list(true));
    assert!(list(false).iter().any(|d| d.id == "out") && list(true).iter().all(|d| !d.id.ends_with(".monitor")));
    let heard: Arc<Mutex<Vec<f32>>> = Default::default();
    let h = heard.clone();
    let t = Instant::now();
    let _r = record("out.monitor", Box::new(move |b| { assert_eq!(b.len(), 480); h.lock().unwrap().extend_from_slice(b) }), Box::new(|_| {})).unwrap();
    let _p = play("out", tone(440.0), Box::new(|_| {})).unwrap();
    while heard.lock().unwrap().iter().all(|x| x.abs() < 0.05) { assert!(t.elapsed() < Duration::from_secs(3), "nothing was heard"); std::thread::sleep(Duration::from_millis(1)); }
    println!("first sound after {:?}", t.elapsed());
    std::thread::sleep(Duration::from_millis(700));
    let b = heard.lock().unwrap().clone();
    let b = &b[b.len() - 24_000..];
    println!("440 Hz: {:.3}", part(b, 440.0));
    assert!(part(b, 440.0) > 0.3);
    // Another program plays something else on the same loudspeaker.
    let raw: Vec<u8> = (0..48_000 * 4).flat_map(|i| { let v = ((i as f32 * 1000.0 * std::f32::consts::TAU / 48_000.0).sin() * 9000.0) as i16; [v.to_le_bytes(), v.to_le_bytes()].concat() }).collect();
    std::fs::write("/tmp/raftmates-other.raw", raw).unwrap();
    let mut c = std::process::Command::new("pacat").args(["--device=out", "--format=s16le", "--rate=48000", "--channels=2", "/tmp/raftmates-other.raw"]).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let tv: Arc<Mutex<Vec<f32>>> = Default::default();
    let h = tv.clone();
    let o = overhear(None, Box::new(move |b| h.lock().unwrap().extend(b.chunks_exact(2).map(|s| s[0])))).unwrap();
    std::thread::sleep(Duration::from_millis(1800));
    drop(o);
    let b = tv.lock().unwrap().clone();
    let b = &b[b.len() - 24_000..];
    println!("overheard: 1000 Hz {:.3}, own 440 Hz {:.3}", part(b, 1000.0), part(b, 440.0));
    // Only one program: the one that plays, one that started it, and one that has nothing to do with it.
    let only = |pid: u32, name: &str| {
        let tv: Arc<Mutex<Vec<f32>>> = Default::default();
        let h = tv.clone();
        let o = overhear(Some(Program { pid, name: name.into() }), Box::new(move |b| h.lock().unwrap().extend(b.chunks_exact(2).map(|s| s[0])))).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        drop(o);
        let b = tv.lock().unwrap().clone();
        part(&b[b.len() - 12_000..], 1000.0)
    };
    let mut idle = std::process::Command::new("sleep").arg("5").spawn().unwrap();
    let (it, other) = (only(c.id(), ""), only(idle.id(), "Krita"));
    println!("only the player {it:.3}, only another {other:.3}");
    assert!(it > 0.2 && other < 0.001);
    let _ = idle.kill();
    let _ = idle.wait();
    let _ = c.kill();
    let _ = c.wait();
    assert!(part(b, 1000.0) > 0.2 && part(b, 440.0) < 0.01);
    assert!(record("no-such-thing", Box::new(|_| {}), Box::new(|_| {})).is_err());
}
