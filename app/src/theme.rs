//! Colours, fonts and motion. Two palettes; one switch.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};

use gpui::*;

pub const SANS: &str = "Be Sans";
pub const SHOW: &str = "Be Display";
pub const MONO: &str = "Be Mono";
pub const ICONS: &str = "Be Icons";
/// The height of the bar at the top of the window, which is also what moves it.
pub const BAR: f32 = 48.0;
pub const SIDE: f32 = 236.0;

macro_rules! theme { ($($f:ident $light:literal $dark:literal),+ $(,)?) => {
    #[derive(Clone, Copy)]
    pub struct Theme { pub dark: bool, $(pub $f: Hsla),+ }
    impl Theme { fn make(dark: bool) -> Theme { Theme { dark, $($f: rgb(if dark { $dark } else { $light }).into()),+ } } }
} }
theme! {
    bg 0xffffff 0x0f1817, bg2 0xf3f7f6 0x14201e, bg3 0xe6edeb 0x1d2d2a, card 0xffffff 0x182624, line 0xdfe7e5 0x223330, line2 0xc5d2ce 0x35504b,
    ink 0x12211f 0xe6f0ee, ink2 0x465a56 0xadc0bc, ink3 0x647872 0x879c97,
    hot 0xff6b35 0xff6b35, hot2 0xff824f 0xff824f, hot_soft 0xffe9df 0x3b2018, on_hot 0x1e0d05 0x1e0d05, hot_text 0xb83f12 0xff9a73,
    water 0x0b736d 0x5fd4c8, water_soft 0xdcf0ed 0x15403c, bad 0xc22f28 0xff8d85, bad_soft 0xfde8e6 0x3b1c1a, warn 0x8a5a00 0xffcf7a, warn_soft 0xfff2d9 0x362a12,
    good 0x1d8a60 0x4fd09a, gold 0xd99b0c 0xffd166,
    side 0x0f3d3a 0x0a2321, side2 0x185550 0x123633, side3 0x1f6761 0x194642, side_ink 0xe6f3f0 0xe6f3f0, side_dim 0xa3c8c2 0x8fb5af,
    w1 0x2a958b 0x1f6f68, w2 0x207a72 0x185952, w3 0x185f59 0x124641,
}

static DARK: AtomicBool = AtomicBool::new(false);
/// 0 follows the system, 1 light, 2 dark.
pub static CHOICE: AtomicU8 = AtomicU8::new(0);
static CALM: AtomicBool = AtomicBool::new(false);
thread_local! { static BOTH: [Theme; 2] = [Theme::make(false), Theme::make(true)]; }

pub fn th() -> Theme { BOTH.with(|b| b[DARK.load(Relaxed) as usize]) }
pub fn set_dark(system: WindowAppearance) {
    let sys = matches!(system, WindowAppearance::Dark | WindowAppearance::VibrantDark);
    DARK.store(match CHOICE.load(Relaxed) { 1 => false, 2 => true, _ => sys }, Relaxed);
}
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
