//! The small sounds of the app. None is a file: each is worked out from a few waves when it is first heard, so they cost no space
//! and no memory while it is quiet. They play on a thread of their own, one at a time.

use std::{f32::consts::TAU, sync::atomic::{AtomicU64, Ordering::Relaxed}, time::{SystemTime, UNIX_EPOCH}};

use raftmates_core::lang::t;

pub const RATE: usize = 48_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound { Off, Kalimba, Drop, Bell, Wood, Pearls, Sonar, Conch, Wave }
pub const SOUNDS: [Sound; 9] = [Sound::Off, Sound::Kalimba, Sound::Drop, Sound::Bell, Sound::Wood, Sound::Pearls, Sound::Sonar, Sound::Conch, Sound::Wave];
impl Sound {
    pub fn key(self) -> &'static str { match self { Sound::Off => "off", Sound::Kalimba => "kalimba", Sound::Drop => "drop", Sound::Bell => "bell", Sound::Wood => "wood", Sound::Pearls => "pearls", Sound::Sonar => "sonar", Sound::Conch => "conch", Sound::Wave => "wave" } }
    pub fn name(self) -> &'static str { match self { Sound::Off => t("None", "Không"), Sound::Kalimba => "Kalimba", Sound::Drop => t("Drop", "Giọt nước"), Sound::Bell => t("Buoy bell", "Chuông phao"), Sound::Wood => t("Knock", "Gõ mạn bè"), Sound::Pearls => t("Pearls", "Chuỗi ngọc"), Sound::Sonar => "Sonar", Sound::Conch => t("Conch", "Tù và ốc"), Sound::Wave => t("Wave", "Sóng vỗ") } }
}
/// What a sound is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum When { Mine, Chat, News, Done }
pub const WHENS: [When; 4] = [When::Mine, When::Chat, When::News, When::Done];
impl When {
    pub fn key(self) -> &'static str { match self { When::Mine => "mine", When::Chat => "chat", When::News => "news", When::Done => "done" } }
    pub fn own(self) -> Sound { match self { When::Mine => Sound::Kalimba, When::Chat => Sound::Wood, When::News => Sound::Drop, When::Done => Sound::Pearls } }
    /// The one chosen for it, by its key.
    pub fn of(self, chosen: Option<&String>) -> Sound { chosen.and_then(|k| SOUNDS.into_iter().find(|s| s.key() == k)).unwrap_or(self.own()) }
}
/// How loud: 0 is the middle, 1 soft, 2 loud.
fn loud(volume: u8) -> f32 { match volume { 1 => 0.35, 2 => 1.0, _ => 0.62 } }

/// Several things often happen together: only the first of them is heard.
pub fn tell(s: Sound, volume: u8) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    if s == Sound::Off || now.saturating_sub(LAST.load(Relaxed)) < 1500 { return; }
    LAST.store(now, Relaxed);
    play(s, volume);
}
/// Plays it now, in place of one that is still sounding.
pub fn play(s: Sound, volume: u8) {
    static TURN: AtomicU64 = AtomicU64::new(0);
    let mine = TURN.fetch_add(1, Relaxed) + 1;
    if s == Sound::Off || cfg!(test) { return; }
    let _ = std::thread::Builder::new().name("sound".into()).spawn(move || { let x = make(s, loud(volume)); out::play(&x, &move || TURN.load(Relaxed) != mine); });
}

/// One channel of samples, made to be heard once now.
pub fn once(x: std::sync::Arc<[f32]>, much: f32) {
    if cfg!(test) { return; }
    let _ = std::thread::Builder::new().name("sound".into()).spawn(move || out::play(&both(&x, much), &|| false));
}
fn both(x: &[f32], much: f32) -> Vec<i16> { x.iter().flat_map(|v| { let v = (v * much * 32_000.) as i16; [v, v] }).collect() }
/// Rings again and again, until it is told to stop.
pub fn ring(x: Option<std::sync::Arc<[f32]>>, much: f32) {
    static TURN: AtomicU64 = AtomicU64::new(0);
    let mine = TURN.fetch_add(1, Relaxed) + 1;
    let Some(x) = x.filter(|_| !cfg!(test)) else { return };
    let _ = std::thread::Builder::new().name("ring".into()).spawn(move || {
        let x = both(&x, much);
        let over = || TURN.load(Relaxed) != mine;
        while !over() { out::play(&x, &over); for _ in 0..12 { if over() { return; } std::thread::sleep(std::time::Duration::from_millis(50)); } }
    });
}

struct Tape { l: Vec<f32>, r: Vec<f32>, seed: u32 }
impl Tape {
    fn new(secs: f32) -> Tape { let n = (secs * RATE as f32) as usize; Tape { l: vec![0.; n], r: vec![0.; n], seed: 0x2545_f491 } }
    /// One tone: from when, how high (it may glide there from another height in `bend` seconds), how loud, how long it rings, and where from left (-1) to right (1).
    fn tone(&mut self, at: f32, from: f32, hz: f32, bend: f32, amp: f32, ring: f32, side: f32) {
        let (start, mut phase) = ((at * RATE as f32) as usize, 0.0f32);
        let (gl, gr) = ((0.5 - side * 0.5).sqrt(), (0.5 + side * 0.5).sqrt());
        for i in start..self.l.len() {
            let t = (i - start) as f32 / RATE as f32;
            let e = (-t / ring).exp();
            if e < 0.0004 { break; }
            let f = if bend > 0. { hz + (from - hz) * (-t / bend).exp() } else { hz };
            phase = (phase + f / RATE as f32).fract();
            let v = (phase * TAU).sin() * amp * e * (t / 0.0015).min(1.);
            self.l[i] += v * gl; self.r[i] += v * gr;
        }
    }
    fn hiss(&mut self) -> f32 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5; self.seed as f32 / u32::MAX as f32 * 2. - 1. }
    /// A knock's own noise: short, and only what lies around one height.
    fn knock(&mut self, at: f32, hz: f32, amp: f32, ring: f32) {
        let start = (at * RATE as f32) as usize;
        let (mut a, mut b) = (0., 0.);
        let k = (TAU * hz / RATE as f32).min(1.);
        for i in start..self.l.len() {
            let e = (-((i - start) as f32) / RATE as f32 / ring).exp();
            if e < 0.001 { break; }
            let x = self.hiss();
            a += k * (x - a); b += k * 0.4 * (a - b);
            let v = (a - b) * amp * e * ((i - start) as f32 / 24.).min(1.);
            self.l[i] += v; self.r[i] += v;
        }
    }
    /// The air around it: four short echoes that feed themselves, and two that smear them.
    fn air(&mut self, much: f32) {
        for (c, side) in [(&mut self.l, 0usize), (&mut self.r, 23)] {
            let mut wet = vec![0.0f32; c.len()];
            for (d, fb) in [(1557usize, 0.80f32), (1617, 0.79), (1491, 0.81), (1422, 0.82)] {
                let d = d + side;
                let (mut line, mut low) = (vec![0.0f32; d], 0.0f32);
                for i in 0..c.len() { let y = line[i % d]; low += 0.55 * (y - low); line[i % d] = c[i] + low * fb; wet[i] += y * 0.25; }
            }
            for d in [225usize + side, 556 + side] { let mut line = vec![0.0f32; d]; for (i, w) in wet.iter_mut().enumerate() { let y = line[i % d]; let x = *w + y * 0.5; line[i % d] = x; *w = y - x * 0.5; } }
            for (x, w) in c.iter_mut().zip(wet) { *x += w * much; }
        }
    }
}

/// The sound as pairs of samples, left and right.
pub fn make(s: Sound, gain: f32) -> Vec<i16> {
    let mut x;
    match s {
        Sound::Off => return vec![],
        // Two tines plucked by the thumb: the tone, its octave below, and the bright ping that dies at once.
        Sound::Kalimba => {
            x = Tape::new(1.5);
            for (at, hz, a, side) in [(0.0, 587.33, 0.8, -0.25), (0.13, 880.0, 1.0, 0.25)] {
                x.tone(at, 0., hz, 0., a, 0.34, side); x.tone(at, 0., hz * 2.0, 0., a * 0.10, 0.18, side);
                x.tone(at, 0., hz * 5.42, 0., a * 0.16, 0.035, side); x.tone(at, 0., hz * 0.5, 0., a * 0.18, 0.16, side); x.knock(at, 1800., a * 0.35, 0.006);
            }
            x.air(0.30);
        }
        // A drop falls into still water: the bubble it traps sings higher as it closes.
        Sound::Drop => {
            x = Tape::new(1.0);
            x.tone(0., 420., 1180., 0.045, 1.0, 0.060, -0.2); x.knock(0., 2600., 0.25, 0.004);
            x.tone(0.155, 640., 1620., 0.034, 0.55, 0.045, 0.3);
            x.air(0.42);
        }
        // Struck twice, as a ship's bell is.
        Sound::Bell => {
            x = Tape::new(2.4);
            for (at, a) in [(0.0, 1.0), (0.27, 0.72)] {
                for (k, v, r) in [(0.5, 0.22, 0.90), (1.0, 0.80, 0.62), (1.183, 0.34, 0.50), (1.506, 0.28, 0.36), (2.0, 0.40, 0.30), (2.514, 0.20, 0.17), (3.01, 0.16, 0.11), (4.1, 0.10, 0.05)] { x.tone(at, 0., 740. * k, 0., a * v, r, (k - 1.6) * 0.2); x.tone(at, 0., 740. * k * 1.0016, 0., a * v * 0.35, r, (1.6 - k) * 0.2); }
                x.knock(at, 3200., a * 0.30, 0.005);
            }
            x.air(0.22);
        }
        // Knuckles on a log.
        Sound::Wood => {
            x = Tape::new(0.7);
            for (at, k, a) in [(0.0, 1.0, 0.85), (0.115, 1.19, 1.0)] {
                for (hz, v, r) in [(392., 1.0, 0.045), (815., 0.55, 0.026), (1360., 0.30, 0.015), (2140., 0.12, 0.008)] { x.tone(at, hz * k * 1.08, hz * k, 0.006, a * v, r, 0.); }
                x.knock(at, 1500., a * 0.9, 0.007);
            }
            x.air(0.20);
        }
        // Five glass beads going up.
        Sound::Pearls => {
            x = Tape::new(1.7);
            for (n, hz) in [784.0f32, 987.77, 1174.66, 1567.98, 1975.53].into_iter().enumerate() {
                let (at, a, side) = (n as f32 * 0.062, 0.55 + n as f32 * 0.09, n as f32 * 0.2 - 0.4);
                let ring = if n == 4 { 0.42 } else { 0.20 };
                x.tone(at, 0., hz, 0., a, ring, side); x.tone(at, 0., hz * 2.756, 0., a * 0.13, ring * 0.3, side); x.tone(at, 0., hz * 0.5, 0., a * 0.10, ring * 0.6, side); x.knock(at, 4200., a * 0.10, 0.003);
            }
            x.air(0.40);
        }
        // One ping and what comes back from below.
        Sound::Sonar => {
            x = Tape::new(2.2);
            for (at, a, side) in [(0.0, 1.0, 0.0), (0.42, 0.24, 0.6), (0.84, 0.08, -0.6)] { x.tone(at, 1075., 1046.5, 0.05, a, 0.24, side); x.tone(at, 0., 523.25, 0., a * 0.20, 0.17, side); }
            x.air(0.55);
        }
        // Blown, not struck: it swells, wavers and carries some breath.
        Sound::Conch => {
            x = Tape::new(1.9);
            let (mut p, mut breath) = (0.0f32, 0.0f32);
            for i in 0..(1.15 * RATE as f32) as usize {
                let t = i as f32 / RATE as f32;
                let up = (t / 0.13).min(1.); let down = ((1.15 - t) / 0.40).clamp(0., 1.);
                let e = up * up * (3. - 2. * up) * down * down;
                p = (p + 233.08 * (0.94 + 0.06 * (t / 0.10).min(1.) + 0.004 * (t * 5.2 * TAU).sin() * (t * 2.).min(1.)) / RATE as f32).fract();
                let a = p * TAU;
                breath += 0.10 * (x.hiss() - breath);
                let v = e * (a.sin() + 0.52 * e * (2. * a).sin() + 0.30 * e * e * (3. * a).sin() + 0.14 * e * e * (4. * a).sin() + 0.06 * e * e * (5. * a).sin() + breath * 0.22);
                x.l[i] += v; x.r[i] += v;
            }
            x.air(0.45);
        }
        // A wave comes up the sand and runs back.
        Sound::Wave => {
            x = Tape::new(2.2);
            let (mut a, mut b, mut c, mut d) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for i in 0..x.l.len() {
                let t = i as f32 / RATE as f32;
                let e = if t < 0.55 { (t / 0.55).powf(2.2) } else { (-(t - 0.55) / 0.42).exp() } * ((2.2 - t) / 0.3).min(1.);
                let k = 0.03 + 0.26 * e;
                let (m, n) = (x.hiss(), x.hiss());
                a += k * (m - a); b += k * (n - b); c += 0.012 * (a - c); d += 0.012 * (b - d);
                let pan = (t - 0.6).clamp(-0.5, 0.5);
                x.l[i] += (a - c) * e * (1. - pan); x.r[i] += (b - d) * e * (1. + pan);
            }
        }
    }
    // Each as loud to the ear as the others, never above the top, and no click at its end.
    let level = heard(&x.l).max(heard(&x.r)).max(1e-6);
    let peak = x.l.iter().chain(&x.r).fold(0.0f32, |a, v| a.max(v.abs())).max(1e-6);
    // One that is held seems louder than one that rings out.
    let g = (if s == Sound::Conch { 0.085 } else { 0.13 } / level).min(0.86 / peak) * gain;
    let n = x.l.len();
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n { let f = ((n - i) as f32 / 2400.).min(1.) * g * i16::MAX as f32; out.push((x.l[i] * f) as i16); out.push((x.r[i] * f) as i16); }
    out
}
/// How loud its loudest 100 ms are, with the low notes the ear hardly notices taken down.
fn heard(x: &[f32]) -> f32 {
    let (mut low, mut sum, mut top) = (0.0f32, 0.0f32, 0.0f32);
    for (i, v) in x.iter().enumerate() {
        low += 0.045 * (v - low);
        let h = v - low * 0.8;
        sum += h * h;
        if i % 4800 == 4799 { top = top.max(sum); sum = 0.; }
    }
    (top.max(sum) / 4800.).sqrt()
}

#[cfg(target_os = "linux")]
mod out {
    use std::{ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void}, io::Write, process::{Command, Stdio}};
    /// Through the system's own library when there is one, which every desktop has; it isn't needed to start the app.
    pub fn play(x: &[i16], stop: &dyn Fn() -> bool) { if alsa(x, stop).is_none() { other(x); } }
    fn alsa(x: &[i16], stop: &dyn Fn() -> bool) -> Option<()> {
        unsafe {
            let lib = libc::dlopen(c"libasound.so.2".as_ptr(), libc::RTLD_NOW);
            if lib.is_null() { return None; }
            macro_rules! f { ($n:literal, $t:ty) => {{ let p = libc::dlsym(lib, $n.as_ptr()); if p.is_null() { return None; } std::mem::transmute::<*mut c_void, $t>(p) }} }
            let open = f!(c"snd_pcm_open", unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int);
            let set = f!(c"snd_pcm_set_params", unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int);
            let write = f!(c"snd_pcm_writei", unsafe extern "C" fn(*mut c_void, *const c_void, c_ulong) -> c_long);
            let recover = f!(c"snd_pcm_recover", unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int);
            let end = f!(c"snd_pcm_drain", unsafe extern "C" fn(*mut c_void) -> c_int);
            let close = f!(c"snd_pcm_close", unsafe extern "C" fn(*mut c_void) -> c_int);
            let mut pcm = std::ptr::null_mut();
            if open(&mut pcm, c"default".as_ptr(), 0, 0) < 0 { return None; }
            // 2 is 16 bits little end first, 3 is left and right in turn; 80 ms are kept ready.
            let mut ok = set(pcm, 2, 3, 2, super::RATE as c_uint, 1, 80_000) >= 0;
            if ok {
                for part in x.chunks(960) {
                    if stop() { break; }
                    let mut left = part;
                    while !left.is_empty() {
                        let n = write(pcm, left.as_ptr().cast(), (left.len() / 2) as c_ulong);
                        if n < 0 { if recover(pcm, n as c_int, 1) < 0 { ok = false; break; } } else { left = &left[(n as usize * 2).min(left.len())..]; }
                    }
                    if !ok { break; }
                }
                end(pcm);
            }
            close(pcm);
            ok.then_some(())
        }
    }
    fn other(x: &[i16]) {
        let raw: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
        for (app, args) in [("pw-cat", &["-p", "--format=s16", "--rate=48000", "--channels=2", "-"][..]), ("pacat", &["--format=s16le", "--rate=48000", "--channels=2"]), ("aplay", &["-q", "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "2"])] {
            let Ok(mut c) = Command::new(app).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { continue };
            let sent = c.stdin.take().is_some_and(|mut i| i.write_all(&raw).is_ok());
            if c.wait().is_ok_and(|s| s.success()) && sent { return; }
        }
    }
}
#[cfg(windows)]
mod out {
    #[link(name = "winmm")]
    unsafe extern "system" { fn PlaySoundW(what: *const u8, module: *mut std::ffi::c_void, how: u32) -> i32; }
    /// Through a stream of its own, of the kind that leaves the music of others as loud as it is.
    /// The easy way below may count as an alarm, and Windows turns everything else down for those.
    pub fn play(x: &[i16], stop: &dyn Fn() -> bool) {
        if stop() { return; }
        let l: Vec<f32> = x.iter().map(|v| *v as f32 / 32768.).collect();
        let n = l.len();
        let (at, off) = (std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)), std::sync::atomic::Ordering::Relaxed);
        let a2 = at.clone();
        let gone = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let g2 = gone.clone();
        let fill = move |b: &mut [f32]| { let i = a2.fetch_add(b.len(), off).min(n); let k = b.len().min(n - i); b[..k].copy_from_slice(&l[i..i + k]); b[k..].fill(0.); };
        if let Ok(_on) = raftmates_call::device::play("", Box::new(fill), Box::new(move |_| g2.store(true, off))) {
            // A little longer than the sound, for what still waits in the device.
            while at.load(off) < n + super::RATE / 10 * 2 && !stop() && !gone.load(off) { std::thread::sleep(std::time::Duration::from_millis(15)); }
            return;
        }
        let f = super::wav(x);
        // Waits here until it ends or another begins, since the system reads it while it sounds. In memory, and no beep if it can't.
        unsafe { PlaySoundW(f.as_ptr(), std::ptr::null_mut(), 0x0004 | 0x0002); }
    }
}
#[cfg(not(any(windows, target_os = "linux")))]
mod out { pub fn play(_: &[i16], _: &dyn Fn() -> bool) {} }

/// The samples as a file the system can read.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn wav(x: &[i16]) -> Vec<u8> {
    let n = (x.len() * 2) as u32;
    let mut f = Vec::with_capacity(44 + n as usize);
    f.extend(b"RIFF"); f.extend((36 + n).to_le_bytes()); f.extend(b"WAVEfmt "); f.extend(16u32.to_le_bytes()); f.extend(1u16.to_le_bytes()); f.extend(2u16.to_le_bytes());
    f.extend((RATE as u32).to_le_bytes()); f.extend((RATE as u32 * 4).to_le_bytes()); f.extend(4u16.to_le_bytes()); f.extend(16u16.to_le_bytes()); f.extend(b"data"); f.extend(n.to_le_bytes());
    for v in x { f.extend(v.to_le_bytes()); }
    f
}
#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use super::*;
    #[test]
    fn every_sound_is_short_even_and_clean() {
        for s in SOUNDS.into_iter().skip(1) {
            let x = make(s, 1.);
            let top = x.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!(top > 5000 && top < 29_000, "{s:?} peaks at {top}");
            assert!(x.len() <= RATE * 2 * 24 / 10, "{s:?} is too long");
            assert!(x[..2].iter().chain(&x[x.len() - 2..]).all(|v| v.abs() < 60), "{s:?} clicks");
            let mid = x.iter().map(|v| *v as f64).sum::<f64>() / x.len() as f64;
            assert!(mid.abs() < 60., "{s:?} leans to {mid}");
            // Its loudest part comes within the first second, and the soft one is softer.
            let at = x.iter().position(|v| v.unsigned_abs() == top).unwrap();
            assert!(at < RATE * 2, "{s:?} is loudest at {at}");
            let soft = make(s, loud(1)).iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!((soft as f32) < top as f32 * 0.4);
            if let Ok(d) = std::env::var("RAFTMATES_WAV") { std::fs::write(format!("{d}/{}.wav", s.key()), wav(&x)).unwrap(); }
        }
        assert!(make(Sound::Off, 1.).is_empty());
    }
    #[test]
    fn a_wrong_choice_falls_back() {
        assert_eq!(When::News.of(None), Sound::Drop);
        assert_eq!(When::News.of(Some(&"trumpet".to_string())), Sound::Drop);
        assert_eq!(When::News.of(Some(&"off".to_string())), Sound::Off);
    }
}
