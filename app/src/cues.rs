//! The sounds of a call: small signs that somebody comes, goes or shows something, and the fun ones that everybody hears.
//! None is a file. Each is worked out from waves when it is first wanted, for one channel at 48 kHz.

use std::{cell::RefCell, collections::HashMap, f32::consts::TAU, sync::Arc};

use raftmates_core::lang::t;

const RATE: f32 = 48_000.;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cue { Join, Leave, Mute, Unmute, Live, Over, Hand, Calling, Ring }
/// Name, picture, English, Vietnamese.
pub const FUN: [(&str, &str, &str, &str); 12] = [
    ("clap", "👏", "Applause", "Vỗ tay"), ("tada", "🎉", "Ta-da", "Tèn ten"), ("rim", "🥁", "Ba-dum-tss", "Tùng chát"), ("horn", "📢", "Air horn", "Còi hơi"),
    ("sad", "🎺", "Sad trombone", "Kèn buồn"), ("cricket", "🦗", "Crickets", "Dế kêu"), ("quack", "🦆", "Quack", "Cạp cạp"), ("boing", "🐸", "Boing", "Bật lò xo"),
    ("coin", "🪙", "Coin", "Nhặt xu"), ("level", "🏆", "Level up", "Lên cấp"), ("wrong", "❌", "Wrong", "Sai rồi"), ("wow", "👻", "Spooky", "Rùng rợn"),
];
pub fn fun_name(key: &str) -> Option<(&'static str, &'static str)> { FUN.iter().find(|f| f.0 == key).map(|f| (f.1, t(f.2, f.3))) }

struct Reel { x: Vec<f32>, seed: u32 }
impl Reel {
    fn new(secs: f32) -> Reel { Reel { x: vec![0.; (secs * RATE) as usize], seed: 0x9e37_79b9 } }
    fn hiss(&mut self) -> f32 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5; self.seed as f32 / u32::MAX as f32 * 2. - 1. }
    /// A wave from `at` on for `long` seconds: `f(seconds in, 0..1 of the way)` gives its pitch and loudness, `shape` its form over one turn.
    fn wave(&mut self, at: f32, long: f32, shape: fn(f32) -> f32, f: impl Fn(f32, f32) -> (f32, f32)) {
        let (from, n) = ((at * RATE) as usize, (long * RATE) as usize);
        let mut turn = 0f32;
        for i in 0..n {
            let (s, q) = (i as f32 / RATE, i as f32 / n as f32);
            let (hz, amp) = f(s, q);
            turn = (turn + hz / RATE).fract();
            // Begins and ends without a click.
            let edge = (s / 0.004).min((long - s) / 0.012).clamp(0., 1.);
            if let Some(o) = self.x.get_mut(from + i) { *o += shape(turn) * amp * edge; }
        }
    }
    /// A struck tone that rings out.
    fn note(&mut self, at: f32, hz: f32, amp: f32, ring: f32) { self.wave(at, ring * 5., |t| (t * TAU).sin() + 0.28 * (t * TAU * 2.).sin() + 0.09 * (t * TAU * 3.).sin(), move |s, _| (hz, amp * (-s / ring).exp())); }
    /// Noise through a gentle filter around `hz`.
    fn wind(&mut self, at: f32, long: f32, hz: f32, wide: f32, f: impl Fn(f32, f32) -> f32) {
        let (from, n) = ((at * RATE) as usize, (long * RATE) as usize);
        let (w, q) = (2. * (std::f32::consts::PI * hz / RATE).sin(), wide);
        let (mut low, mut band) = (0f32, 0f32);
        for i in 0..n {
            let (s, p) = (i as f32 / RATE, i as f32 / n as f32);
            let h = self.hiss();
            low += w * band; band += w * (h - low - q * band);
            let edge = (s / 0.002).min((long - s) / 0.01).clamp(0., 1.);
            if let Some(o) = self.x.get_mut(from + i) { *o += band * f(s, p) * edge; }
        }
    }
    fn done(mut self) -> Arc<[f32]> {
        let top = self.x.iter().fold(0f32, |a, x| a.max(x.abs())).max(1e-6);
        let k = (0.55 / top).min(4.);
        for x in &mut self.x { *x = (*x * k).tanh(); }
        self.x.into()
    }
}
fn sine(t: f32) -> f32 { (t * TAU).sin() }
fn saw(t: f32) -> f32 { let mut s = 0.; for k in 1..9 { s += (t * TAU * k as f32).sin() / k as f32; } s * 0.6 }
fn reed(t: f32) -> f32 { let mut s = 0.; for k in 1..14 { let f = if (3..7).contains(&k) { 1. } else { 0.5 }; s += (t * TAU * k as f32).sin() * f / (k as f32).sqrt(); } s * 0.35 }

pub fn cue(c: Cue) -> Arc<[f32]> {
    thread_local! { static MADE: RefCell<HashMap<Cue, Arc<[f32]>>> = RefCell::default(); }
    MADE.with(|m| m.borrow_mut().entry(c).or_insert_with(|| make_cue(c)).clone())
}
/// How loud a sign is beside a voice.
pub fn level(c: Cue) -> f32 { match c { Cue::Mute | Cue::Unmute => 0.16, Cue::Calling => 0.22, Cue::Ring => 0.5, _ => 0.26 } }
fn make_cue(c: Cue) -> Arc<[f32]> {
    let mut r = Reel::new(match c { Cue::Ring => 2.2, Cue::Calling => 1.6, Cue::Live | Cue::Hand => 0.9, _ => 0.6 });
    match c {
        Cue::Join => { r.note(0., 523.25, 0.5, 0.07); r.note(0.09, 783.99, 0.6, 0.09); }
        Cue::Leave => { r.note(0., 659.25, 0.5, 0.07); r.note(0.1, 440., 0.6, 0.09); }
        Cue::Mute => { r.note(0., 392., 0.6, 0.035); r.note(0.06, 311.1, 0.5, 0.04); }
        Cue::Unmute => { r.note(0., 392., 0.5, 0.035); r.note(0.06, 523.25, 0.6, 0.04); }
        Cue::Live => for (i, hz) in [523.25, 659.25, 987.77].into_iter().enumerate() { r.note(i as f32 * 0.08, hz, 0.5, 0.12); },
        Cue::Over => for (i, hz) in [783.99, 587.33].into_iter().enumerate() { r.note(i as f32 * 0.1, hz, 0.5, 0.08); },
        Cue::Hand => { r.note(0., 880., 0.5, 0.1); r.note(0.12, 1174.66, 0.5, 0.14); }
        Cue::Calling => for at in [0., 0.42] { r.wave(at, 0.34, sine, |_, q| (440., 0.4 * (q * std::f32::consts::PI).sin())); r.wave(at, 0.34, sine, |_, q| (554.37, 0.3 * (q * std::f32::consts::PI).sin())); },
        Cue::Ring => for (at, hz) in [(0., 659.25), (0.16, 783.99), (0.32, 987.77), (0.48, 783.99), (0.8, 659.25), (0.96, 783.99), (1.12, 1174.66)] { r.note(at, hz, 0.5, 0.16); r.note(at, hz * 2., 0.1, 0.05); },
    }
    r.done()
}
pub fn fun(key: &str) -> Option<Arc<[f32]>> {
    thread_local! { static MADE: RefCell<HashMap<&'static str, Arc<[f32]>>> = RefCell::default(); }
    let key = FUN.iter().find(|f| f.0 == key)?.0;
    Some(MADE.with(|m| m.borrow_mut().entry(key).or_insert_with(|| make_fun(key)).clone()))
}
fn make_fun(key: &str) -> Arc<[f32]> {
    let mut r = Reel::new(match key { "clap" | "sad" => 2.8, "cricket" => 2.4, "wow" => 2.2, "horn" | "tada" => 1.7, "rim" | "level" => 1.5, _ => 0.9 });
    match key {
        "clap" => for i in 0..190 {
            // Many hands: each a short crack at a pitch of its own, thick in the middle and thinning out.
            let (a, b, c) = (r.hiss() * 0.5 + 0.5, r.hiss(), r.hiss());
            let at = 0.02 + 2.5 * (i as f32 / 190.).powf(0.9) + a * 0.05;
            let loud = (at / 0.35).min(1.) * ((2.65 - at) / 1.3).clamp(0., 1.);
            r.wind(at, 0.045, 1250. + 650. * b, 0.55, move |s, _| loud * (0.6 + 0.3 * c) * (-s / 0.009).exp());
        },
        "tada" => for (at, long, ring) in [(0., 0.16, 0.09), (0.19, 1.45, 0.55)] { for hz in [392., 523.25, 659.25, 783.99, 1046.5] { r.wave(at, long, saw, move |s, _| (hz * (1. + 0.004 * (s * 34.).sin()), 0.17 * (s / 0.02).min(1.) * (-s / ring).exp())); } },
        "rim" => {
            for (at, hz) in [(0., 190.), (0.17, 140.)] { r.wave(at, 0.3, sine, move |s, _| (hz * (1. + 0.6 * (-s / 0.02).exp()), 0.9 * (-s / 0.07).exp())); r.wind(at, 0.06, 1800., 0.8, |s, _| 0.5 * (-s / 0.015).exp()); }
            r.wind(0.42, 1.05, 7200., 0.9, |s, _| 0.75 * (-s / 0.28).exp()); r.wind(0.42, 0.9, 4300., 0.5, |s, _| 0.35 * (-s / 0.2).exp());
        }
        "horn" => for (at, long) in [(0., 0.17), (0.22, 0.17), (0.44, 1.1)] { for (hz, a) in [(415., 0.34), (523., 0.3), (622., 0.26), (418., 0.3)] { r.wave(at, long, saw, move |s, q| (hz * (1. - 0.12 * (-s / 0.02).exp()), a * (1. - (q - 0.75).max(0.) * 3.).max(0.))); } },
        "sad" => for (i, (hz, long)) in [(311.1, 0.4), (293.7, 0.4), (277.2, 0.4), (261.6, 1.35)].into_iter().enumerate() {
            let last = i == 3;
            r.wave(i as f32 * 0.45, long, reed, move |s, q| (hz * (1. + if last { 0.03 * (s * 5.5 * TAU).sin() - 0.05 * q } else { 0. }), 0.55 * (s / 0.05).min(1.) * (1. - q).powf(0.4)));
        },
        "cricket" => for i in 0..3 { for k in 0..5 { r.wave(0.1 + i as f32 * 0.72 + k as f32 * 0.058, 0.044, sine, move |_, q| (4350. + 60. * k as f32, 0.4 * (q * std::f32::consts::PI).sin())); } },
        "quack" => for (at, hz) in [(0., 330.), (0.3, 300.)] { r.wave(at, 0.24, reed, move |_, q| (hz * (1.12 - 0.35 * q), 0.8 * (q * std::f32::consts::PI).sin().powf(0.5))); },
        "boing" => r.wave(0., 0.85, |t| sine(t) + 0.4 * sine(t * 2.), |s, q| (170. + 260. * q + 55. * (s * (26. - 12. * q) * TAU).sin() * (1. - q), 0.8 * (1. - q).powf(1.3))),
        "coin" => { r.wave(0., 0.075, |t| if t < 0.5 { 0.7 } else { -0.7 }, |_, _| (987.77, 0.4)); r.wave(0.075, 0.7, |t| if t < 0.5 { 0.7 } else { -0.7 }, |s, _| (1318.5, 0.4 * (-s / 0.18).exp())); }
        "level" => { for (i, hz) in [523.25, 659.25, 783.99, 1046.5, 1318.5].into_iter().enumerate() { r.wave(i as f32 * 0.09, 0.12, |t| sine(t) + 0.3 * sine(t * 3.), move |_, q| (hz, 0.5 * (1. - q * 0.6))); } for hz in [1046.5, 1318.5, 1567.98] { r.note(0.48, hz, 0.35, 0.2); } }
        "wrong" => for (at, long) in [(0., 0.2), (0.27, 0.5)] { r.wave(at, long, saw, |_, q| (155., 0.6 * (1. - q * 0.3))); r.wave(at, long, saw, |_, q| (164., 0.5 * (1. - q * 0.3))); },
        _ => { r.wave(0., 2.1, sine, |s, q| (520. + 210. * (q * std::f32::consts::PI).sin() + 14. * (s * 6. * TAU).sin(), 0.5 * (q * std::f32::consts::PI).sin().powf(0.7))); r.wave(0., 2.1, sine, |s, q| (524. + 214. * (q * std::f32::consts::PI).sin() - 14. * (s * 5.1 * TAU).sin(), 0.3 * (q * std::f32::consts::PI).sin())); }
    }
    r.done()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use super::*;
    #[test]
    fn every_sound_is_short_and_clean() {
        let all = FUN.iter().map(|f| (f.0.to_string(), fun(f.0).unwrap())).chain([Cue::Join, Cue::Leave, Cue::Mute, Cue::Unmute, Cue::Live, Cue::Over, Cue::Hand, Cue::Calling, Cue::Ring].map(|c| (format!("{c:?}"), cue(c))));
        for (name, x) in all {
            let top = x.iter().fold(0f32, |a, v| a.max(v.abs()));
            assert!(x.iter().all(|v| v.is_finite()) && (0.3..=0.8).contains(&top), "{name} {top}");
            assert!(x.len() < 144_000 && x[0].abs() < 0.05 && x.last().unwrap().abs() < 0.02, "{name}");
            // Nothing pushes the loudspeaker to one side for long.
            assert!((x.iter().sum::<f32>() / x.len() as f32).abs() < 0.02, "{name}");
        }
        assert!(fun("nothing").is_none() && fun_name("clap").is_some());
    }
}
