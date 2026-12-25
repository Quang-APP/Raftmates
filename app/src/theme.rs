//! Colours, fonts and motion. Five looks, each light and dark.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use gpui::*;

pub const SANS: &str = "Be Sans";
pub const SHOW: &str = "Be Display";
pub const MONO: &str = "Be Mono";
pub const ICONS: &str = "Be Icons";
/// The height of the bar at the top of the window, which is also what moves it.
pub const BAR: f32 = 48.0;
pub const SIDE: f32 = 236.0;

macro_rules! theme { ($($f:ident $([$light:literal $dark:literal])+),+ $(,)?) => {
    #[derive(Clone, Copy)]
    pub struct Theme { pub dark: bool, $(pub $f: Hsla),+ }
    impl Theme { fn make(look: usize, dark: bool) -> Theme { Theme { dark, $($f: { let (l, d) = [$(($light, $dark)),+][look]; rgb(if dark { d } else { l }).into() }),+ } } }
} }
// One pair for each look: light, dark. Written by tools/themes.py.
theme! {
    bg [0xffffff 0x0f1817] [0xffffff 0x13151f] [0xffffff 0x1c1318] [0xffffff 0x0d181c] [0xfdfbf6 0x181611],
    bg2 [0xf3f7f6 0x14201e] [0xf4f6fb 0x191d2a] [0xf9f5f7 0x251920] [0xf2f7f9 0x112026] [0xf6f2ea 0x201d16],
    bg3 [0xe6edeb 0x1d2d2a] [0xe8ebf3 0x23283a] [0xf0e9ed 0x33242c] [0xe4edf1 0x192c35] [0xece6db 0x2d2920],
    card [0xffffff 0x182624] [0xffffff 0x1e2231] [0xffffff 0x2c1e26] [0xffffff 0x15252d] [0xfffefa 0x26221b],
    line [0xdfe7e5 0x223330] [0xe2e5ee 0x292e41] [0xebe2e7 0x3a2932] [0xdde7eb 0x1e323b] [0xe6dfd2 0x332f25],
    line2 [0xc5d2ce 0x35504b] [0xc9cede 0x404866] [0xd8cad1 0x5b414f] [0xc2d2d9 0x2e4f5d] [0xd1c8b8 0x50493a],
    ink [0x12211f 0xe6f0ee] [0x181d2d 0xe9edf9] [0x271921 0xf5eaef] [0x0e2028 0xe4f0f5] [0x211d15 0xf0ede7],
    ink2 [0x465a56 0xadc0bc] [0x4e546b 0xb4bad1] [0x634e59 0xc9b5bf] [0x415964 0xa9bfca] [0x5a5549 0xc0bbb0],
    ink3 [0x647872 0x879c97] [0x6b728a 0x8e96ae] [0x816c77 0xa68f9b] [0x5e7783 0x829ba7] [0x787267 0x9c968a],
    hot [0xff6b35 0xff6b35] [0x35dfa4 0x35dfa4] [0xff7a96 0xff7a96] [0xffb21a 0xffb21a] [0xc93a2e 0xcd4034],
    hot2 [0xff824f 0xff824f] [0x4beeb2 0x4beeb2] [0xff95a8 0xff95a8] [0xfec773 0xfec773] [0xd94a3c 0xdd4f42],
    hot_soft [0xffe9df 0x3b2018] [0xd4f6e5 0x0e3325] [0xffe6e9 0x402026] [0xfdeace 0x39280b] [0xffe6e2 0x41211d],
    on_hot [0x1e0d05 0x1e0d05] [0x03170f 0x03170f] [0x2b0711 0x2b0711] [0x241500 0x241500] [0xffffff 0xffffff],
    hot_text [0xb83f12 0xff9a73] [0x067a55 0x5fe9b8] [0xb8305a 0xff9db2] [0x8a5400 0xffc65c] [0xb02e24 0xff9c90],
    water [0x0b736d 0x5fd4c8] [0x5e52b3 0xb6b4ff] [0x824b8a 0xe99df5] [0x026b9e 0x78c7fd] [0x68635f 0xc3bcb7],
    water_soft [0xdcf0ed 0x15403c] [0xe8e9ff 0x343061] [0xf5e5f7 0x472c4c] [0xdaeefd 0x123c56] [0xecebe9 0x3a3736],
    bad [0xc22f28 0xff8d85] [0xc22f28 0xff8d85] [0xc22f28 0xff8d85] [0xc22f28 0xff8d85] [0xc22f28 0xff8d85],
    bad_soft [0xfde8e6 0x3b1c1a] [0xfde8e6 0x3b1c1a] [0xfde8e6 0x3b1c1a] [0xfde8e6 0x3b1c1a] [0xfde8e6 0x3b1c1a],
    warn [0x8a5a00 0xffcf7a] [0x8a5a00 0xffcf7a] [0x8a5a00 0xffcf7a] [0x8a5a00 0xffcf7a] [0x8a5a00 0xffcf7a],
    warn_soft [0xfff2d9 0x362a12] [0xfff2d9 0x362a12] [0xfff2d9 0x362a12] [0xfff2d9 0x362a12] [0xfff2d9 0x362a12],
    good [0x1d8a60 0x4fd09a] [0x1d8a60 0x4fd09a] [0x1d8a60 0x4fd09a] [0x1d8a60 0x4fd09a] [0x1d8a60 0x4fd09a],
    gold [0xd99b0c 0xffd166] [0xd99b0c 0xffd166] [0xd99b0c 0xffd166] [0xd99b0c 0xffd166] [0xd99b0c 0xffd166],
    side [0x0f3d3a 0x0a2321] [0x2c2f60 0x191b37] [0x4d2348 0x2c1429] [0x00385b 0x042034] [0x373431 0x201e1c],
    side2 [0x185550 0x123633] [0x3e4283 0x272a53] [0x6a3263 0x43203f] [0x014f7b 0x06324f] [0x4e4a45 0x312f2c],
    side3 [0x1f6761 0x194642] [0x4c509e 0x34376a] [0x803e78 0x572b51] [0x026094 0x094165] [0x5e5a54 0x403d39],
    side_ink [0xe6f3f0 0xe6f3f0] [0xecefff 0xecefff] [0xfaeaf7 0xfaeaf7] [0xe3f2ff 0xe3f2ff] [0xf0efee 0xf0efee],
    side_dim [0xa3c8c2 0x8fb5af] [0xb4bbed 0xa1a8da] [0xdaafd3 0xc79cc0] [0x9ac5e7 0x86b2d5] [0xc1beba 0xaeaba7],
}
/// The looks, in the order of the palettes and of the seas in tools/art.py.
pub const LOOKS: [(&str, &str); 5] = [("Sunset", "Hoàng hôn"), ("Aurora", "Cực quang"), ("Dawn", "Bình minh"), ("Tropic", "Nhiệt đới"), ("Ink", "Thủy mặc")];

static DARK: AtomicBool = AtomicBool::new(false);
/// 0 follows the system, 1 light, 2 dark.
pub static CHOICE: AtomicU8 = AtomicU8::new(0);
static CALM: AtomicBool = AtomicBool::new(false);
/// Which of the looks, and which sea lies behind the raft: 0 the one of the look, 1 by the time of day, from 2 on always this one.
pub static LOOK: AtomicU8 = AtomicU8::new(0);
pub static SCENE: AtomicU8 = AtomicU8::new(0);
thread_local! { static ALL: [[Theme; 2]; 5] = std::array::from_fn(|l| [Theme::make(l, false), Theme::make(l, true)]); }

pub fn th() -> Theme { of(LOOK.load(Relaxed), dark()) }
pub fn of(look: u8, dark: bool) -> Theme { ALL.with(|a| a[look.min(4) as usize][dark as usize]) }
pub fn dark() -> bool { DARK.load(Relaxed) }
/// The sea of now.
pub fn mood() -> u8 {
    match SCENE.load(Relaxed) { 0 => LOOK.load(Relaxed).min(4), 1 => by_hour(raftmates_core::date::local(raftmates_core::date::now()).hour as u8), n => (n - 2).min(4) }
}
pub fn by_hour(h: u8) -> u8 { match h { 5..=7 => 2, 8..=15 => 3, 16..=18 => 0, _ => 1 } }
pub fn set_dark(system: WindowAppearance) {
    let sys = matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark);
    DARK.store(match CHOICE.load(Relaxed) { 1 => false, 2 => true, _ => sys }, Relaxed);
}
/// Lets water, faces and signs move for this many seconds from now, unless they are to keep still.
pub fn stir(secs: u64) { if !calm() { art::keep_moving(std::time::Duration::from_secs(secs)); } }
/// Less movement: things appear where they end up.
pub fn calm() -> bool { CALM.load(Relaxed) }
pub fn set_calm(on: bool) { CALM.store(on, Relaxed); }

/// `#ff6b35`, as the server stores colours.
pub fn hex(s: &str) -> Hsla { u32::from_str_radix(s.trim_start_matches('#'), 16).map_or_else(|_| th().ink3, |n| rgb(n).into()) }
/// A label's own colour, dark or light enough to read on the page.
pub fn readable(c: Hsla) -> Hsla { let mut c = c; if th().dark { c.l = c.l.max(0.68); } else { c.l = c.l.min(0.36); } c }
pub fn on(c: Hsla) -> Hsla {
    let r = c.to_rgb();
    let f = |x: f32| if x <= 0.04 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    if 0.2126 * f(r.r) + 0.7152 * f(r.g) + 0.0722 * f(r.b) > 0.2 { rgb(0x10201e).into() } else { white() }
}

/// Fast at first, then settling: how everything here moves.
pub fn out(x: f32) -> f32 { 1.0 - (1.0 - x).powi(4) }
/// Goes a little past the end and comes back.
pub fn back(x: f32) -> f32 { let c = 1.9; 1.0 + (c + 1.0) * (x - 1.0).powi(3) + c * (x - 1.0).powi(2) }

#[cfg(test)]
mod tests {
    use super::{LOOKS, by_hour, of};
    use gpui::{Hsla, white};
    fn light(c: Hsla) -> f32 { let r = c.to_rgb(); let f = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }; 0.2126 * f(r.r) + 0.7152 * f(r.g) + 0.0722 * f(r.b) }
    fn contrast(a: Hsla, b: Hsla) -> f32 { let (a, b) = (light(a), light(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) }
    #[test]
    fn every_look_can_be_read() {
        for look in 0..5 { for dark in [false, true] {
            let c = of(look, dark);
            for (name, ink, on, least) in [("ink", c.ink, c.bg, 7.), ("ink on a card", c.ink, c.card, 7.), ("second ink", c.ink2, c.bg, 4.5), ("second ink on grey", c.ink2, c.bg3, 4.5), ("faint ink", c.ink3, c.bg, 4.), ("button", c.on_hot, c.hot, 4.5), ("hot words", c.hot_text, c.bg, 4.5), ("hot words on their ground", c.hot_text, c.hot_soft, 4.2), ("second colour", c.water, c.bg, 4.5), ("second colour on its ground", c.water, c.water_soft, 4.2), ("bad", c.bad, c.bg, 4.5), ("bad on its ground", c.bad, c.bad_soft, 4.2), ("warning", c.warn, c.warn_soft, 4.2), ("sidebar", c.side_ink, c.side, 7.), ("chosen in the sidebar", white(), c.side3, 4.5), ("faint in the sidebar", c.side_dim, c.side, 4.5)] {
                let k = contrast(ink, on);
                assert!(k >= least, "{}, dark: {dark}: {name} has {k:.2}, not {least}", LOOKS[look as usize].0);
            }
        } }
    }
    #[test]
    fn the_sea_follows_the_day() {
        assert_eq!([0, 4, 5, 7, 8, 15, 16, 18, 19, 23].map(by_hour), [1, 1, 2, 2, 3, 3, 0, 0, 1, 1]);
    }
}
