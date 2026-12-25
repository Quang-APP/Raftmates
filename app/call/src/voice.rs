//! What a member hears and what they say.

use crate::jitter::Jitter;
use crate::opus::{Encoder, PACK};
use crate::wire::Leg;
use nnnoiseless::DenoiseState;
use sonora::config::*;
use sonora::{AudioProcessing, Config, StreamConfig};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// 10 ms, the step everything runs in.
pub const STEP: usize = 480;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize, Default)]
pub enum Filter { Off, #[default] Normal, Strong }

/// How the microphone is treated.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Mic {
    pub filter: Filter,
    pub echo: bool,
    /// Brings quiet and loud speakers to the same loudness.
    pub level: bool,
    pub gain: f32,
    /// Only while a key is held.
    pub push: bool,
    /// Speech starts at this loudness (dB below full); none finds it by itself.
    pub gate: Option<f32>,
}
impl Default for Mic { fn default() -> Mic { Mic { filter: Filter::Normal, echo: true, level: true, gain: 1.0, push: false, gate: None } } }

/// The microphone's way: echo out, noise out, even loudness, then packets, but only while somebody speaks.
pub struct Mouth {
    mic: Mic,
    apm: AudioProcessing,
    rnn: Box<DenoiseState<'static>>,
    enc: Option<Encoder>,
    pack: Vec<f32>,
    /// The last moments before speech was noticed, so that no first letter gets lost.
    before: VecDeque<Vec<f32>>,
    time: u64,
    open: u32,
    floor: f32,
    fade: f32,
    pub mute: bool,
    pub held: bool,
    /// Loudness after the filters, 0..1, for the meter.
    pub loud: f32,
    pub speaking: bool,
}
fn apm(m: &Mic) -> AudioProcessing {
    let noise = match m.filter { Filter::Off => None, Filter::Normal => Some(NoiseSuppressionLevel::High), Filter::Strong => Some(NoiseSuppressionLevel::Moderate) };
    let c = Config {
        high_pass_filter: Some(HighPassFilter::default()),
        echo_canceller: m.echo.then(EchoCanceller::default),
        noise_suppression: noise.map(|level| NoiseSuppression { level, ..Default::default() }),
        gain_controller2: Some(GainController2 { adaptive_digital: m.level.then(|| AdaptiveDigital { max_gain_db: 30.0, initial_gain_db: 8.0, ..Default::default() }), ..Default::default() }),
        ..Default::default()
    };
    AudioProcessing::builder().config(c).capture_config(StreamConfig::new(48_000, 1)).render_config(StreamConfig::new(48_000, 1)).build()
}
impl Mouth {
    pub fn new(mic: Mic) -> Mouth {
        Mouth { apm: apm(&mic), mic, rnn: DenoiseState::new(), enc: Encoder::new(true, 56), pack: vec![], before: VecDeque::new(), time: 0, open: 0, floor: -60.0, fade: 0.0, mute: false, held: false, loud: 0.0, speaking: false }
    }
    pub fn set(&mut self, mic: Mic) { if (mic.filter, mic.echo, mic.level) != (self.mic.filter, self.mic.echo, self.mic.level) { self.apm = apm(&mic); } self.mic = mic; }
    pub fn loss(&self, percent: u32) { if let Some(e) = &self.enc { e.loss(percent); } }
    /// What the loudspeaker plays at the same time, so that it can be taken out of the microphone.
    pub fn played(&mut self, b: &[f32]) { let mut o = [0.0; STEP]; let _ = self.apm.process_render_f32(&[b], &mut [&mut o]); }
    /// Takes 10 ms of the microphone; hands out packets with their time.
    pub fn hear(&mut self, raw: &[f32], out: &mut impl FnMut(u64, Vec<u8>)) {
        let mut b = [0.0f32; STEP];
        let raw: Vec<f32> = raw.iter().map(|x| (x * self.mic.gain).clamp(-1.0, 1.0)).collect();
        if self.apm.process_capture_f32(&[&raw], &mut [&mut b]).is_err() { b.copy_from_slice(&raw); }
        let voiced = if self.mic.filter == Filter::Off { None } else {
            // The small network was trained on whole numbers of 16 bits. It also tells how much this sounds like a voice.
            let (mut i, mut o) = ([0.0; STEP], [0.0; STEP]);
            for (i, b) in i.iter_mut().zip(&b) { *i = b * 32767.0; }
            let v = self.rnn.process_frame(&mut o, &i);
            if self.mic.filter == Filter::Strong { for (b, o) in b.iter_mut().zip(&o) { *b = (o / 32767.0).clamp(-1.0, 1.0); } }
            Some(v)
        };
        let db = 10.0 * (b.iter().map(|x| x * x).sum::<f32>() / STEP as f32 + 1e-9).log10();
        self.loud = ((db + 60.0) / 55.0).clamp(0.0, 1.0);
        // The room's own noise: follows down at once and up slowly.
        self.floor = if db < self.floor { self.floor * 0.7 + db * 0.3 } else { (self.floor + 0.03).min(-28.0) };
        let talks = match (self.mic.push, self.mic.gate) {
            (true, _) => self.held,
            (_, Some(g)) => db > g,
            _ => db > (self.floor + 9.0).max(-52.0) && voiced.is_none_or(|v| v > 0.35 || self.open > 0 && v > 0.12),
        } && !self.mute;
        // Stays open for a while after the last word, and shuts at once when muted.
        if talks { self.open = if self.mic.push { 8 } else { 45 }; } else if self.mute { self.open = 0; } else { self.open = self.open.saturating_sub(1); }
        let on = self.open > 0;
        self.pack.extend_from_slice(&b);
        self.time += STEP as u64;
        self.speaking = on;
        if self.pack.len() < PACK { return; }
        let mut p = std::mem::take(&mut self.pack);
        let time = self.time - PACK as u64;
        let to = if on { 1.0 } else { 0.0 };
        let from = self.fade;
        if on && from == 0.0 {
            let n = self.before.len() as u64;
            for (i, mut b) in std::mem::take(&mut self.before).into_iter().enumerate() {
                if i == 0 { for (k, s) in b.iter_mut().enumerate() { *s *= k as f32 / PACK as f32; } }
                if let Some(d) = self.enc.as_mut().and_then(|e| e.pack(&b)) { out(time - (n - i as u64) * PACK as u64, d); }
            }
        } else if from != to { for (k, s) in p.iter_mut().enumerate() { *s *= from + (to - from) * k as f32 / PACK as f32; } }
        self.fade = to;
        if on || from > 0.0 { if let Some(d) = self.enc.as_mut().and_then(|e| e.pack(&p)) { out(time, d); } }
        else if !self.mute { self.before.push_back(p); if self.before.len() > 2 { self.before.pop_front(); } } else { self.before.clear(); }
    }
}

struct Voice { talk: Jitter, tv: Jitter, vol: f32, tv_vol: f32, loud: f32 }
/// Everything this computer plays: the voices, the sounds of watched screens, and small effects.
#[derive(Default)]
pub struct Ears { who: HashMap<Leg, Voice>, vol: HashMap<Leg, (f32, f32)>, pub deaf: bool, pub gain: f32, extra: Vec<(Arc<[f32]>, usize, f32)>, hold: f32 }
impl Ears {
    pub fn new() -> Ears { Ears { gain: 1.0, hold: 1.0, ..Default::default() } }
    pub fn push(&mut self, leg: &str, tv: bool, now: u64, time: u64, d: Arc<[u8]>) {
        if !self.who.contains_key(leg) {
            let (vol, tv_vol) = self.vol.get(leg).copied().unwrap_or((1.0, 1.0));
            // A film is judged by its smoothness, a talk by how fast the answer comes.
            self.who.insert(leg.into(), Voice { talk: Jitter::new(1, 48 * 25), tv: Jitter::new(2, 48 * 80), vol, tv_vol, loud: 0.0 });
        }
        let v = self.who.get_mut(leg).unwrap();
        if tv { v.tv.push(now, time, d) } else { v.talk.push(now, time, d) }
    }
    pub fn leave(&mut self, leg: &str) { self.who.remove(leg); }
    pub fn volume(&mut self, leg: &str, vol: f32, tv: f32) { self.vol.insert(leg.into(), (vol, tv)); if let Some(v) = self.who.get_mut(leg) { v.vol = vol; v.tv_vol = tv; } }
    /// Plays a short sound (one channel, 48 kHz) over the talk.
    pub fn effect(&mut self, s: Arc<[f32]>, vol: f32) { if self.extra.len() < 12 { self.extra.push((s, 0, vol)); } }
    /// The next 10 ms, two channels side by side.
    pub fn pull(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let n = out.len() / 2;
        let (mut one, mut two) = (vec![0.0; n], vec![0.0; n * 2]);
        for v in self.who.values_mut() {
            let mut sum = 0.0;
            if v.talk.pull(&mut one) { for (i, s) in one.iter().enumerate() { sum += s * s; out[i * 2] += s * v.vol; out[i * 2 + 1] += s * v.vol; } }
            let l = ((10.0 * (sum / n as f32 + 1e-9).log10() + 55.0) / 45.0).clamp(0.0, 1.0);
            v.loud = l.max(v.loud * 0.86);
            if v.tv.pull(&mut two) { for (o, s) in out.iter_mut().zip(&two) { *o += s * v.tv_vol; } }
        }
        self.extra.retain_mut(|(s, at, vol)| { for o in out.chunks_exact_mut(2) { let Some(x) = s.get(*at) else { return false }; *at += 1; o[0] += x * *vol; o[1] += x * *vol; } true });
        // Several loud ones at once are turned down together instead of being cut off.
        let peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs())) * self.gain;
        let want = if peak > 0.95 { 0.95 / peak } else { 1.0 };
        let from = self.hold;
        self.hold = if want < from { want } else { (from + 0.01).min(want) };
        let g = if self.deaf { 0.0 } else { self.gain };
        for (i, o) in out.chunks_exact_mut(2).enumerate() { let h = if want < from { want } else { from + (self.hold - from) * i as f32 / n as f32 }; for s in o { *s = (*s * h * g).clamp(-1.0, 1.0); } }
    }
    pub fn loud(&self) -> impl Iterator<Item = (&Leg, f32)> { self.who.iter().map(|v| (v.0, v.1.loud)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Something voice-like: a buzzing source through moving resonances, in syllables.
    pub fn talk(t: usize) -> f32 {
        let s = t as f32 / 48_000.0;
        let f = 130.0 + 25.0 * (s * 2.3).sin();
        let mut v = 0.0;
        for h in 1..24 { let hz = f * h as f32; let a = [(600.0 + 250.0 * (s * 3.1).sin(), 120.0), (1500.0 + 500.0 * (s * 2.2).cos(), 200.0), (2600.0, 300.0)].iter().map(|(c, w)| (-((hz - c) / w).powi(2) / 2.0).exp()).sum::<f32>() + 0.05; v += a * (std::f32::consts::TAU * hz * s + h as f32).sin(); }
        v * 0.08 * (0.5 + 0.5 * (s * 4.0 * std::f32::consts::TAU).sin()).powf(0.7)
    }
    fn noise(seed: &mut u32) -> f32 { *seed ^= *seed << 13; *seed ^= *seed >> 17; *seed ^= *seed << 5; *seed as f32 / u32::MAX as f32 * 2.0 - 1.0 }
    fn power(b: &[f32]) -> f32 { 10.0 * (b.iter().map(|x| x * x).sum::<f32>() / b.len().max(1) as f32 + 1e-12).log10() }

    #[test]
    fn silence_and_noise_send_nothing_but_speech_goes_out_whole() {
        let mut m = Mouth::new(Mic::default());
        let mut seed = 5;
        let mut sent = vec![];
        for n in 0..1200usize {
            // Four seconds of a noisy room, four of speech, four of the room again.
            let b: Vec<f32> = (0..STEP).map(|i| noise(&mut seed) * 0.004 + if (400..800).contains(&n) { talk(n * STEP + i) } else { 0.0 }).collect();
            m.hear(&b, &mut |t, _| sent.push(t / 48));
        }
        let room = sent.iter().filter(|t| **t > 1000 && **t < 3900 || **t > 8700).count();
        let speech = sent.iter().filter(|t| (4000..8000).contains(*t)).count();
        println!("room {room}, speech {speech} of 200, first {:?}", sent.iter().find(|t| **t > 3900));
        assert!(room < 12 && speech > 185);
        assert!(sent.windows(2).all(|w| w[0] < w[1]));
    }
    #[test]
    fn mute_stops_at_once_and_a_held_key_opens() {
        let mut m = Mouth::new(Mic { push: true, ..Default::default() });
        let mut n = 0;
        let mut run = |m: &mut Mouth, steps: usize| { let mut c = 0; for _ in 0..steps { let b: Vec<f32> = (0..STEP).map(|i| talk(n * STEP + i)).collect(); n += 1; m.hear(&b, &mut |_, _| c += 1); } c };
        assert_eq!(run(&mut m, 100), 0);
        m.held = true;
        assert!(run(&mut m, 100) >= 50);
        m.held = false;
        assert!(run(&mut m, 100) <= 6);
        m.held = true;
        run(&mut m, 20);
        m.mute = true;
        assert!(run(&mut m, 50) <= 2);
    }
    #[test]
    fn the_loudspeaker_is_taken_out_of_the_microphone() {
        let run = |echo: bool| {
            let mut m = Mouth::new(Mic { echo, filter: Filter::Off, level: false, gate: Some(-90.0), ..Default::default() });
            let mut d = crate::opus::Decoder::new(1).unwrap();
            let mut far: Vec<f32> = vec![0.0; 1800];
            let mut out = vec![];
            for n in 0..800usize {
                let f: Vec<f32> = (0..STEP).map(|i| talk(n * STEP + i) * 1.5).collect();
                m.played(&f);
                far.extend_from_slice(&f);
                let at = far.len() - STEP - 1800;
                // Comes back a little later, quieter and once more from the wall.
                let b: Vec<f32> = (0..STEP).map(|i| far[at + i] * 0.35 + if at + i > 700 { far[at + i - 700] * 0.12 } else { 0.0 }).collect();
                m.hear(&b, &mut |_, p| { let mut o = vec![]; d.unpack(&p, &mut o); out.extend(o); });
            }
            power(&out[out.len() / 2..])
        };
        let (with, without) = (run(true), run(false));
        println!("echo {without:.1} dB, after {with:.1} dB");
        assert!(with < without - 22.0);
    }
    #[test]
    fn the_filters_quieten_the_room_and_keep_the_voice() {
        for (f, least) in [(Filter::Normal, 10.0), (Filter::Strong, 18.0)] {
            let mut m = Mouth::new(Mic { filter: f, echo: false, level: false, gate: Some(-99.0), ..Default::default() });
            let mut d = crate::opus::Decoder::new(1).unwrap();
            let (mut seed, mut out) = (3, vec![]);
            for n in 0..1000usize {
                let b: Vec<f32> = (0..STEP).map(|i| noise(&mut seed) * 0.02 + if (n / 200) % 2 == 1 { talk(n * STEP + i) } else { 0.0 }).collect();
                m.hear(&b, &mut |_, p| { let mut o = vec![]; d.unpack(&p, &mut o); out.extend(o); });
            }
            let part = |a: usize, b: usize| power(&out[(a * STEP).min(out.len())..(b * STEP).min(out.len())]);
            let (room, voice) = (part(850, 990), part(620, 780));
            let clean = power(&(620 * STEP..780 * STEP).map(talk).collect::<Vec<_>>());
            let raw = 20.0 * (0.02f32 / 3f32.sqrt()).log10();
            println!("{f:?}: room {raw:.1} -> {room:.1} dB, voice {clean:.1} -> {voice:.1} dB");
            assert!(room < raw - least && voice > clean - 7.0);
        }
    }
    #[test]
    fn many_loud_ones_do_not_crackle() {
        let mut e = Ears::new();
        let mut enc: Vec<Encoder> = (0..5).map(|_| Encoder::new(true, 56).unwrap()).collect();
        let mut top = 0.0f32;
        for n in 0..200u64 {
            if n % 2 == 0 { for (k, c) in enc.iter_mut().enumerate() { let p: Vec<f32> = (0..PACK).map(|i| talk(n as usize * STEP + i + k * 5000) * 3.0).collect(); e.push(&format!("m{k}"), false, n * 480, n * 480, c.pack(&p).unwrap().into()); } }
            let mut o = [0.0; STEP * 2];
            e.pull(&mut o);
            top = o.iter().fold(top, |a, b| a.max(b.abs()));
        }
        assert!(top > 0.5 && top <= 1.0);
        assert!(e.loud().filter(|l| l.1 > 0.2).count() == 5);
        e.leave("m0");
        e.deaf = true;
        let mut o = [0.0; STEP * 2];
        e.pull(&mut o);
        assert!(o.iter().all(|x| *x == 0.0) && e.loud().count() == 4);
    }
}
