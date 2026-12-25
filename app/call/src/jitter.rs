//! Turns packets that arrive when they like into sound without holes, waiting as little as the line allows.

use crate::opus::{Decoder, PACK};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

/// How late packets were lately, in steps of 5 ms. Old ones fade out over some seconds.
struct Lateness { bins: [f32; 80], floor: VecDeque<(u64, i64)>, }
impl Lateness {
    fn add(&mut self, now: u64, time: u64) -> i64 {
        let d = now as i64 - time as i64;
        while self.floor.back().is_some_and(|b| b.1 >= d) { self.floor.pop_back(); }
        self.floor.push_back((now, d));
        while self.floor.front().is_some_and(|b| b.0 + 48_000 * 12 < now) { self.floor.pop_front(); }
        let late = d - self.floor[0].1;
        for b in &mut self.bins { *b *= 0.995; }
        self.bins[((late / 240) as usize).min(79)] += 1.0;
        late
    }
    /// The wait that catches nearly all of them.
    fn wait(&self) -> i64 {
        let all: f32 = self.bins.iter().sum();
        let mut sum = 0.0;
        for (i, b) in self.bins.iter().enumerate() { sum += b; if sum >= all * 0.97 { return (i as i64 + 1) * 240; } }
        80 * 240
    }
}

pub struct Jitter {
    ch: usize,
    dec: Option<Decoder>,
    packets: BTreeMap<u64, Arc<[u8]>>,
    late: Lateness,
    /// Time of the packet to be played next; none while nobody speaks.
    next: Option<u64>,
    last: u64,
    pcm: VecDeque<f32>,
    guessed: u32,
    least: i64,
    pub lost: u32,
    pub played: u32,
}
impl Jitter {
    /// `least`: samples to always wait, more for a film's sound than for a talk.
    pub fn new(ch: usize, least: i64) -> Jitter {
        Jitter { ch, dec: Decoder::new(ch), packets: BTreeMap::new(), late: Lateness { bins: [0.0; 80], floor: VecDeque::new() }, next: None, last: 0, pcm: VecDeque::new(), guessed: 0, least, lost: 0, played: 0 }
    }
    /// `now` counts samples of any clock of this computer.
    pub fn push(&mut self, now: u64, time: u64, d: Arc<[u8]>) {
        if self.last > 0 && time + 48_000 * 20 < self.last { *self = Jitter::new(self.ch, self.least); }
        self.late.add(now, time);
        if self.next.is_some_and(|n| time < n) || self.next.is_none() && self.last > 0 && time < self.last { return; }
        self.packets.insert(time, d);
        while self.packets.len() > 100 { self.packets.pop_first(); }
    }
    pub fn target(&self) -> i64 { (self.late.wait() + 240).clamp(self.least, 48 * 400) }
    /// What is waiting to be heard, in samples.
    pub fn held(&self) -> i64 {
        let q = match (self.next.or(self.packets.keys().next().copied()), self.packets.keys().next_back()) { (Some(a), Some(b)) => (*b + PACK as u64).saturating_sub(a) as i64, _ => 0 };
        q + (self.pcm.len() / self.ch) as i64
    }
    /// Fills `out` (interleaved) and says whether there was anything to hear.
    pub fn pull(&mut self, out: &mut [f32]) -> bool {
        while self.pcm.len() < out.len() { if !self.step() { break; } }
        let any = !self.pcm.is_empty();
        for o in out.iter_mut() { *o = self.pcm.pop_front().unwrap_or(0.0); }
        any
    }
    fn step(&mut self) -> bool {
        let Some(dec) = &mut self.dec else { return false };
        let mut b = Vec::with_capacity(PACK * self.ch);
        let next = match self.next {
            Some(n) => n,
            None => {
                // Somebody starts to speak: gather a little before the first sound.
                let Some(first) = self.packets.keys().next().copied() else { return false };
                let wait = (self.late.wait() + 240).clamp(self.least, 48 * 400);
                let have = self.packets.keys().next_back().unwrap() + PACK as u64 - first;
                if (have as i64) < wait { return false; }
                self.next = Some(first);
                first
            }
        };
        let end = self.packets.keys().next_back().map_or(next, |k| k + PACK as u64);
        let held = end.saturating_sub(next) as i64;
        let target = (self.late.wait() + 240).clamp(self.least, 48 * 400);
        if let Some(d) = self.packets.remove(&next) {
            dec.unpack(&d, &mut b);
            self.guessed = 0;
            self.played += 1;
            // Way behind, as after a stuck line: what is over is not worth hearing any more.
            let mut at = next + PACK as u64;
            if held > target + 48 * 350 { at = end - target as u64 / PACK as u64 * PACK as u64; self.packets = self.packets.split_off(&at); }
            self.next = Some(at);
            if held > target + PACK as i64 { shorter(&mut b, self.ch); } else if held < target - PACK as i64 && held > 0 { longer(&mut b, self.ch); }
        } else if let Some(d) = self.packets.get(&(next + PACK as u64)) {
            dec.rescue(d, &mut b);
            self.lost += 1;
            self.next = Some(next + PACK as u64);
        } else if let Some(first) = self.packets.keys().next().copied() {
            // A longer hole with sound behind it.
            self.lost += 1;
            if self.guessed < 4 && first - next < 48 * 200 { dec.guess(&mut b); self.guessed += 1; self.next = Some(next + PACK as u64); }
            else { self.next = Some(first); self.guessed = 0; return self.step(); }
        } else if self.guessed < 3 {
            // Nothing there: either late, or the speaker stopped. Fade out, and wait for more where it stopped.
            dec.guess(&mut b);
            let (n, g) = (b.len() as f32, self.guessed as f32);
            for (i, s) in b.iter_mut().enumerate() { *s *= (1.0 - (g + i as f32 / n) / 3.0).max(0.0); }
            self.guessed += 1;
        } else {
            self.last = next;
            self.next = None;
            self.guessed = 0;
            return self.packets.keys().next().is_some() && self.step();
        }
        self.pcm.extend(b);
        true
    }
}

/// The distance at which the sound repeats best, between 2.5 and 12 ms.
fn repeat(b: &[f32], ch: usize) -> Option<(usize, f32)> {
    let n = b.len() / ch;
    let m: Vec<f32> = (0..n / 4).map(|i| (0..4 * ch).map(|k| b[i * 4 * ch + k]).sum::<f32>()).collect();
    let w = 60.min(m.len() / 3);
    let mut best = (0, 0.0);
    for lag in 30..=(m.len() - w).min(144) {
        let (mut ab, mut aa, mut bb) = (0.0, 1e-9, 1e-9);
        for i in 0..w { let (x, y) = (m[i], m[i + lag]); ab += x * y; aa += x * x; bb += y * y; }
        let r = ab / f32::sqrt(aa * bb);
        if r > best.1 { best = (lag, r); }
    }
    let quiet = m.iter().map(|x| x * x).sum::<f32>() / (m.len() as f32 * 16.0 * (ch * ch) as f32) < 1e-5;
    (best.1 > 0.6 || quiet).then_some((if quiet { 120 * 4 } else { best.0 * 4 }, best.1))
}
/// Takes out one repetition, so that a queue shrinks without anybody noticing.
pub fn shorter(b: &mut Vec<f32>, ch: usize) {
    let Some((lag, _)) = repeat(b, ch) else { return };
    let n = b.len() / ch;
    if lag * 2 > n { return; }
    let fade = lag.min(n - lag).min(240);
    let mut o = Vec::with_capacity(b.len());
    for i in 0..fade { let t = i as f32 / fade as f32; for c in 0..ch { o.push(b[i * ch + c] * (1.0 - t) + b[(i + lag) * ch + c] * t); } }
    o.extend_from_slice(&b[(fade + lag) * ch..]);
    *b = o;
}
/// Puts one repetition in, to win time when packets come late.
pub fn longer(b: &mut Vec<f32>, ch: usize) {
    let Some((lag, _)) = repeat(b, ch) else { return };
    let n = b.len() / ch;
    if lag * 2 > n { return; }
    let fade = (n - lag).min(lag).min(240);
    // Play up to lag + fade, then slide back by one repetition and go on.
    let mut o = b[..lag * ch].to_vec();
    for i in 0..fade { let t = i as f32 / fade as f32; for c in 0..ch { o.push(b[(lag + i) * ch + c] * (1.0 - t) + b[i * ch + c] * t); } }
    o.extend_from_slice(&b[fade * ch..]);
    *b = o;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opus::Encoder;
    fn tone(t: usize) -> f32 { let t = t as f32 / 48_000.0; ((t * 220.0 * std::f32::consts::TAU).sin() + 0.4 * (t * 660.0 * std::f32::consts::TAU).sin()) * 0.3 }
    /// Loudest jump between two samples: a click shows as a jump much larger than the tone's own.
    fn jump(p: &[f32]) -> f32 { p.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f32::max) }

    #[test]
    fn squeezing_and_stretching_make_no_clicks() {
        let b: Vec<f32> = (0..PACK).map(tone).collect();
        let base = jump(&b);
        let mut s = b.clone();
        shorter(&mut s, 1);
        assert!(s.len() < b.len() && s.len() >= b.len() / 2, "{}", s.len());
        assert!(jump(&s) < base * 1.35, "{} {base}", jump(&s));
        let mut l = b.clone();
        longer(&mut l, 1);
        assert!(l.len() > b.len());
        assert!(jump(&l) < base * 1.35);
        // The ends stay where they were, so neighbours fit on.
        assert!((s[0] - b[0]).abs() < 1e-6 && (s[s.len() - 1] - b[PACK - 1]).abs() < 1e-6 && (l[0] - b[0]).abs() < 1e-6 && (l[l.len() - 1] - b[PACK - 1]).abs() < 1e-6);
    }

    /// Plays 20 s of a tone over a line with these delays, and returns (share that is silent, average wait in ms, lost).
    fn line(loss: f32, jitter_ms: u32, fec: u32) -> (f32, f32, u32, f32) {
        let mut e = Encoder::new(true, 48).unwrap();
        e.loss(fec);
        let mut seed = 99u32;
        let mut dice = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as f32 / u32::MAX as f32 };
        let mut on_way: Vec<(u64, u64, Arc<[u8]>)> = vec![];
        for n in 0..1000usize {
            let pcm: Vec<f32> = (0..PACK).map(|i| tone(n * PACK + i)).collect();
            let d: Arc<[u8]> = e.pack(&pcm).unwrap().into();
            if dice() < loss { continue; }
            on_way.push(((n * PACK) as u64 + 2000 + (dice() * dice() * (jitter_ms * 48) as f32) as u64, (n * PACK) as u64, d));
        }
        on_way.sort_by_key(|p| p.0);
        let mut j = Jitter::new(1, 960);
        let (mut at, mut out, mut held, mut n) = (0, vec![], 0i64, 0);
        for t in 0..2000u64 {
            while at < on_way.len() && on_way[at].0 <= t * 480 { let p = &on_way[at]; j.push(p.0, p.1, p.2.clone()); at += 1; }
            let mut b = [0.0; 480];
            j.pull(&mut b);
            if t > 200 { held += j.held(); n += 1; out.extend_from_slice(&b); }
        }
        let silent = out.chunks(240).filter(|c| c.iter().map(|x| x * x).sum::<f32>() / 240.0 < 1e-4).count() as f32 / (out.len() / 240) as f32;
        (silent, held as f32 / n as f32 / 48.0, j.lost, jump(&out))
    }
    #[test]
    fn a_calm_line_waits_little_and_a_wild_one_stays_whole() {
        let calm = line(0.0, 3, 5);
        println!("calm {calm:?}");
        assert!(calm.0 == 0.0 && calm.1 < 45.0);
        let wild = line(0.05, 80, 15);
        println!("wild {wild:?}");
        assert!(wild.0 < 0.01 && wild.1 < 140.0 && wild.1 > calm.1);
        let awful = line(0.15, 40, 25);
        println!("awful {awful:?}");
        assert!(awful.0 < 0.02);
    }
    #[test]
    fn silence_costs_nothing_and_speech_starts_again() {
        let mut e = Encoder::new(true, 48).unwrap();
        let mut j = Jitter::new(1, 960);
        let mut heard = vec![];
        for t in 0..600u64 {
            // Speaks for a second, rests for a second.
            if t % 2 == 0 && (t / 100) % 2 == 0 { let at = (t * 480) as usize; let p: Vec<f32> = (0..PACK).map(|i| tone(at + i)).collect(); j.push(t * 480 + 1000, t * 480, e.pack(&p).unwrap().into()); }
            let mut b = [0.0; 480];
            heard.push(j.pull(&mut b));
        }
        let on = heard.iter().filter(|h| **h).count();
        assert!((300..345).contains(&on), "{on}");
    }
}
