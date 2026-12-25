//! Icons that move when their button is touched, part by part: a bell swings, a bin opens, a check draws itself.
//!
//! At rest an icon is a letter of the icon font, which costs nothing. For the half second that it moves it is drawn as lines from
//! `assets/icons.bin` (made by tools/icons.py), and then it is a letter again.

use std::{cell::{Cell, RefCell}, collections::HashMap, f32::consts::PI, rc::Rc, sync::LazyLock, time::Instant};

use gpui::{prelude::*, *};

use crate::{icons::Icon, theme::calm};

// ---- the lines
#[derive(Default)]
struct Part { filled: bool, closed: bool, wide: f32, runs: Vec<Vec<(f32, f32)>> }
static LINES: LazyLock<HashMap<char, Vec<Part>>> = LazyLock::new(|| {
    let mut b = include_bytes!("../assets/icons.bin").as_slice();
    let mut take = |n: usize| { let (a, z) = b.split_at(n); b = z; a };
    let n = u16::from_le_bytes(take(2).try_into().unwrap());
    (0..n).map(|_| {
        let c = char::from_u32(u32::from_le_bytes(take(4).try_into().unwrap())).unwrap();
        let parts = (0..take(1)[0]).map(|_| {
            let h = take(3);
            let (kind, wide, runs) = (h[0], h[1] as f32, h[2]);
            Part { filled: kind == 2, closed: kind != 0, wide, runs: (0..runs).map(|_| {
                let n = u16::from_le_bytes(take(2).try_into().unwrap()) as usize;
                take(n * 4).chunks_exact(4).map(|p| (i16::from_le_bytes([p[0], p[1]]) as f32 / 16., i16::from_le_bytes([p[2], p[3]]) as f32 / 16.)).collect()
            }).collect() }
        }).collect();
        (c, parts)
    }).collect()
});

// ---- how a part can move. Places are on the 256 x 256 board of the icon.
#[derive(Clone, Copy)]
enum How {
    /// Swings about a point and comes to rest: degrees, x, y.
    Swing(f32, f32, f32),
    /// Tips over and back: degrees, x, y.
    Tip(f32, f32, f32),
    /// Turns once by an angle that leaves it looking the same: degrees, x, y.
    Spin(f32, f32, f32),
    /// Goes there and springs back.
    Go(f32, f32),
    /// Leaves in that direction and comes in from the other side.
    Pass(f32, f32),
    /// Draws itself.
    Draw,
    /// Pops up from a point.
    Pop(f32, f32),
    /// Grows or shrinks for a moment: across, down, about x, y.
    Beat(f32, f32, f32, f32),
    /// Waves like cloth held at x.
    Wave(f32, f32),
    /// Goes round once in a small circle.
    Round(f32),
}
use How::*;
/// Which parts (one bit each), how, after how long, for how long.
type Step = (u32, How, f32, f32);
const ALL: u32 = !0;

fn steps(i: Icon) -> &'static [Step] {
    macro_rules! s { ($($m:expr, $h:expr, $d:expr, $l:expr);* $(;)?) => { { const S: &[Step] = &[$(($m, $h, $d, $l)),*]; S } } }
    match i {
        Icon::BELL | Icon::BELL_SLASH => s![2, Swing(17., 128., 30.), 0., 0.85; 1, Swing(24., 128., 60.), 0.07, 0.78],
        Icon::BELL_FILL => s![ALL, Swing(17., 128., 30.), 0., 0.85],
        Icon::TRASH => s![0b10001, Tip(-24., 40., 56.), 0., 0.62; 0b10001, Go(0., -12.), 0., 0.62; 0b00010, Draw, 0.1, 0.3; 0b00100, Draw, 0.18, 0.3],
        Icon::GEAR | Icon::GEAR_SIX => s![ALL, Spin(120., 128., 128.), 0., 0.75],
        Icon::MAGNIFYING_GLASS => s![ALL, Round(20.), 0., 0.6],
        Icon::HOUSE => s![ALL, Draw, 0., 0.55; ALL, Go(0., -10.), 0.35, 0.35],
        Icon::TRAY => s![2, Go(0., 22.), 0., 0.6],
        Icon::LIST_CHECKS => s![0b001000, Draw, 0.16, 0.2; 0b000010, Draw, 0., 0.24; 0b010000, Draw, 0.26, 0.2; 0b000001, Draw, 0.1, 0.24; 0b100000, Draw, 0.36, 0.2; 0b000100, Draw, 0.2, 0.24],
        Icon::KANBAN => s![0b00001, Draw, 0., 0.5; 0b00110, Draw, 0.18, 0.28; 0b11000, Draw, 0.28, 0.28],
        Icon::ARROWS_CLOCKWISE => s![ALL, Spin(180., 128., 128.), 0., 0.62],
        Icon::ARROW_CLOCKWISE => s![ALL, Spin(360., 128., 128.), 0., 0.7],
        Icon::ARROW_COUNTER_CLOCKWISE => s![ALL, Spin(-360., 128., 128.), 0., 0.7],
        Icon::FOLDER => s![1, Beat(1., 0.8, 128., 208.), 0., 0.55; 2, Go(0., -14.), 0.05, 0.5],
        Icon::FOLDER_OPEN => s![2, Beat(1., 0.7, 128., 208.), 0., 0.6],
        Icon::PENCIL_SIMPLE => s![ALL, Swing(-13., 44., 212.), 0., 0.7; ALL, Go(18., -4.), 0., 0.6],
        Icon::HAND => s![ALL, Swing(14., 128., 220.), 0., 0.8],
        Icon::CURSOR => s![ALL, Go(-14., -14.), 0., 0.5],
        Icon::ERASER => s![ALL, Go(-22., 6.), 0., 0.6; ALL, Swing(-8., 110., 200.), 0., 0.6],
        Icon::PEN_NIB | Icon::HIGHLIGHTER => s![ALL, Swing(-13., 44., 212.), 0., 0.7; ALL, Go(16., -4.), 0., 0.6],
        Icon::PENCIL_LINE => s![0b1110, Go(26., 0.), 0., 0.6; 1, Draw, 0.1, 0.4],
        Icon::COPY => s![1, Go(16., -16.), 0., 0.55; 2, Go(-12., 12.), 0., 0.55],
        Icon::COPY_SIMPLE => s![2, Go(16., -16.), 0., 0.55; 1, Go(-12., 12.), 0., 0.55],
        Icon::LINK | Icon::LINK_BREAK => s![1, Go(16., -16.), 0., 0.5; 2, Go(-16., 16.), 0., 0.5],
        Icon::LINK_SIMPLE => s![2, Go(17., -17.), 0., 0.55; 4, Go(-17., 17.), 0., 0.55; 1, Beat(1.25, 1.25, 128., 128.), 0., 0.55],
        Icon::DOWNLOAD_SIMPLE => s![0b101, Pass(0., 60.), 0., 0.5; 2, Go(0., 8.), 0.3, 0.32],
        Icon::UPLOAD_SIMPLE => s![0b101, Pass(0., -60.), 0., 0.5],
        Icon::SIGN_OUT => s![0b110, Pass(56., 0.), 0., 0.52],
        Icon::ARROW_RIGHT | Icon::CARET_RIGHT | Icon::CARET_RIGHT_BOLD => s![ALL, Go(26., 0.), 0., 0.5],
        Icon::ARROW_LEFT | Icon::CARET_LEFT => s![ALL, Go(-26., 0.), 0., 0.5],
        Icon::ARROW_UP | Icon::CARET_UP => s![ALL, Go(0., -26.), 0., 0.5],
        Icon::ARROW_DOWN | Icon::CARET_DOWN | Icon::CARET_DOWN_BOLD => s![ALL, Go(0., 26.), 0., 0.5],
        Icon::ARROW_UP_RIGHT => s![ALL, Pass(60., -60.), 0., 0.5],
        Icon::ARROW_BEND_DOWN_LEFT => s![2, Draw, 0., 0.36; 1, Draw, 0.26, 0.2],
        Icon::PLUS | Icon::PLUS_BOLD => s![ALL, Spin(90., 128., 128.), 0., 0.45],
        Icon::X | Icon::X_BOLD => s![ALL, Spin(90., 128., 128.), 0., 0.45],
        Icon::CHECK | Icon::CHECK_BOLD => s![ALL, Draw, 0., 0.36],
        Icon::CHECK_SQUARE => s![1, Draw, 0.12, 0.3; 2, Beat(0.9, 0.9, 128., 128.), 0., 0.4],
        Icon::CALENDAR_BLANK => s![0b010, Go(0., -14.), 0.08, 0.45; 0b100, Go(0., -14.), 0., 0.45; 0b1000, Draw, 0.1, 0.35],
        Icon::CALENDAR_CHECK => s![0b010, Go(0., -14.), 0.08, 0.45; 0b100, Go(0., -14.), 0., 0.45; 0b10000, Draw, 0.16, 0.32],
        Icon::CALENDAR_X => s![0b010, Go(0., -14.), 0.08, 0.45; 0b100, Go(0., -14.), 0., 0.45; 0b10000, Draw, 0.12, 0.24; 0b100000, Draw, 0.28, 0.24],
        Icon::CLOCK | Icon::CLOCK_COUNTDOWN => s![2, Spin(360., 128., 128.), 0., 0.75],
        Icon::HOURGLASS_MEDIUM => s![ALL, Spin(180., 128., 128.), 0., 0.65],
        Icon::STAR | Icon::STAR_FILL => s![ALL, Spin(72., 128., 134.), 0., 0.62; ALL, Beat(1.14, 1.14, 128., 134.), 0., 0.62],
        Icon::EYE => s![ALL, Beat(1., 0.08, 128., 128.), 0., 0.42],
        Icon::EYE_SLASH => s![1, Draw, 0., 0.36],
        Icon::SMILEY => s![0b0110, Beat(1., 0.1, 128., 108.), 0.04, 0.3; 0b1000, Beat(1.2, 1.3, 128., 150.), 0.08, 0.5; 0b1110, Swing(9., 128., 128.), 0., 0.7],
        Icon::SMILEY_STICKER => s![0b1100, Beat(1., 0.1, 128., 108.), 0.04, 0.3; 0b0001, Beat(1.2, 1.3, 128., 150.), 0.08, 0.5],
        Icon::USER | Icon::USER_CIRCLE => s![0b01, Go(0., -12.), 0., 0.5; 0b110, Go(0., 8.), 0.05, 0.5],
        Icon::USER_PLUS => s![0b0011, Spin(90., 224., 136.), 0., 0.5; 0b0100, Go(0., -9.), 0.04, 0.5],
        Icon::USERS => s![0b0011, Go(-10., 0.), 0., 0.5; 0b1100, Go(12., 0.), 0.05, 0.5],
        Icon::USERS_THREE => s![0b010001, Go(12., -6.), 0.05, 0.5; 0b100010, Go(-12., -6.), 0.05, 0.5; 0b000100, Go(0., -10.), 0., 0.5],
        Icon::ROBOT => s![0b1100000, Beat(1., 0.1, 128., 108.), 0.05, 0.3; 0b0010000, Swing(26., 128., 56.), 0., 0.8; 0b0001110, Beat(1.12, 1., 128., 164.), 0.15, 0.4],
        Icon::PAPERCLIP => s![ALL, Draw, 0., 0.55],
        Icon::KEYBOARD => s![0b000100, Draw, 0.04, 0.28; 0b000010, Draw, 0.14, 0.28; 0b111000, Draw, 0.24, 0.22],
        Icon::DOTS_THREE | Icon::DOTS_THREE_BOLD => s![0b100, Go(0., -30.), 0., 0.4; 0b001, Go(0., -30.), 0.09, 0.4; 0b010, Go(0., -30.), 0.18, 0.4],
        Icon::SLIDERS_HORIZONTAL => s![0b001, Go(38., 0.), 0., 0.6; 0b010, Go(-38., 0.), 0.05, 0.6],
        Icon::FUNNEL_SIMPLE => s![0b010, Draw, 0., 0.3; 0b001, Draw, 0.1, 0.28; 0b100, Draw, 0.2, 0.24],
        Icon::ROWS => s![2, Go(0., -12.), 0., 0.5; 1, Go(0., 12.), 0.04, 0.5],
        Icon::SQUARES_FOUR => s![0b0001, Pop(80., 80.), 0., 0.36; 0b0010, Pop(176., 80.), 0.06, 0.36; 0b0100, Pop(80., 176.), 0.12, 0.36; 0b1000, Pop(176., 176.), 0.18, 0.36],
        Icon::STACK_SIMPLE => s![1, Go(0., -14.), 0., 0.55; 2, Go(0., 12.), 0.04, 0.55],
        Icon::STACK => s![0b100, Go(0., -14.), 0., 0.55; 0b001, Go(0., 12.), 0.04, 0.55],
        Icon::LIST_BULLETS | Icon::LIST_NUMBERS | Icon::TEXT_ALIGN_LEFT => s![0b001, Draw, 0., 0.26; 0b010, Draw, 0.07, 0.26; 0b100, Draw, 0.14, 0.26; 0b1000, Draw, 0.21, 0.26; 0b110000, Draw, 0.2, 0.26],
        Icon::FILE_TEXT => s![0b0100, Draw, 0.05, 0.26; 0b1000, Draw, 0.16, 0.26; 0b0010, Tip(8., 208., 88.), 0., 0.5],
        Icon::FLAG => s![2, Wave(22., 48.), 0., 0.9],
        Icon::FLAG_CHECKERED => s![ALL, Wave(20., 48.), 0., 0.9],
        Icon::FLAG_FILL => s![ALL, Wave(20., 48.), 0., 0.9],
        Icon::FLAG_BANNER => s![ALL, Wave(20., 232.), 0., 0.9],
        Icon::TAG => s![ALL, Swing(18., 84., 84.), 0., 0.85],
        Icon::LOCK_SIMPLE | Icon::LOCK => s![2, Go(0., -20.), 0., 0.5; 1, Go(0., 5.), 0.2, 0.35],
        Icon::KEY => s![ALL, Swing(-20., 160., 96.), 0., 0.8],
        Icon::PUSH_PIN | Icon::PUSH_PIN_FILL => s![ALL, Go(-16., 16.), 0., 0.5],
        Icon::GLOBE => s![2, Beat(0.1, 1., 128., 128.), 0., 0.6],
        Icon::DATABASE => s![0b001, Go(0., -12.), 0., 0.5; 0b100, Go(0., 10.), 0.04, 0.5],
        Icon::HARD_DRIVES => s![0b0100, Beat(0.1, 0.1, 180., 80.), 0., 0.3; 0b1000, Beat(0.1, 0.1, 180., 176.), 0.16, 0.3],
        Icon::CLOUD | Icon::CLOUD_CHECK => s![ALL, Go(14., 0.), 0., 0.6],
        Icon::CLOUD_SLASH => s![1, Draw, 0., 0.36; 0b1110, Go(8., 0.), 0., 0.55],
        Icon::SUN => s![0b111111101, Spin(90., 128., 128.), 0., 0.75; 0b10, Beat(0.84, 0.84, 128., 128.), 0., 0.6],
        Icon::MOON => s![ALL, Swing(-20., 128., 128.), 0., 0.85],
        Icon::DESKTOP | Icon::MONITOR => s![1, Beat(1.08, 1.08, 128., 120.), 0., 0.5; 0b110, Draw, 0.1, 0.3],
        Icon::PALETTE => s![0b00100, Pop(84., 100.), 0.04, 0.32; 0b00010, Pop(128., 76.), 0.1, 0.32; 0b10000, Pop(172., 100.), 0.16, 0.32; 0b01000, Pop(84., 156.), 0.22, 0.32; ALL, Swing(-9., 128., 128.), 0., 0.7],
        Icon::SPARKLE => s![1, Beat(0.72, 0.72, 112., 136.), 0., 0.55; 0b01010, Spin(90., 176., 40.), 0.04, 0.5; 0b10100, Spin(90., 224., 88.), 0.12, 0.5],
        Icon::TRANSLATE => s![0b001100, Draw, 0., 0.22; 0b010000, Draw, 0.1, 0.26; 0b100000, Draw, 0.18, 0.24; 0b000001, Draw, 0.26, 0.3; 0b000010, Draw, 0.44, 0.16],
        Icon::GITHUB_LOGO => s![4, Swing(16., 104., 208.), 0., 0.8; 1, Go(0., -6.), 0., 0.5],
        Icon::CHATS | Icon::CHATS_CIRCLE => s![1, Go(-10., -8.), 0., 0.5; 2, Go(10., 8.), 0.05, 0.5],
        Icon::ARROW_BEND_UP_LEFT => s![ALL, Go(-22., 0.), 0., 0.5],
        Icon::ARROW_BEND_UP_RIGHT => s![ALL, Go(22., 0.), 0., 0.5],
        Icon::CHAT_CIRCLE => s![ALL, Swing(-14., 40., 216.), 0., 0.7; ALL, Beat(1.08, 1.08, 40., 216.), 0., 0.5],
        Icon::PAPER_PLANE_TILT | Icon::PAPER_PLANE_TILT_FILL => s![ALL, Pass(170., -170.), 0., 0.6],
        Icon::AT => s![ALL, Spin(360., 128., 128.), 0., 0.7],
        Icon::QUESTION => s![0b11, Swing(18., 128., 180.), 0., 0.8],
        Icon::INFO | Icon::WARNING_CIRCLE | Icon::WARNING => s![0b110, Go(0., -14.), 0., 0.55],
        Icon::WARNING_FILL | Icon::LIGHTNING_FILL => s![ALL, Beat(1.14, 1.14, 128., 140.), 0., 0.5],
        Icon::LIGHTNING => s![ALL, Draw, 0., 0.5],
        Icon::PROHIBIT | Icon::PROHIBIT_INSET => s![1, Draw, 0.08, 0.32; 2, Beat(0.9, 0.9, 128., 128.), 0., 0.45],
        Icon::CODE | Icon::CODE_BLOCK => s![1, Go(-18., 0.), 0., 0.5; 2, Go(18., 0.), 0., 0.5],
        Icon::QUOTES => s![1, Go(0., -16.), 0., 0.5; 2, Go(0., -16.), 0.08, 0.5],
        Icon::ROAD_HORIZON => s![0b00100, Draw, 0.04, 0.16; 0b01000, Draw, 0.14, 0.16; 0b10000, Draw, 0.24, 0.16; 0b100000, Draw, 0., 0.4],
        Icon::BOAT => s![ALL, Swing(11., 128., 210.), 0., 1.0; ALL, Go(0., -8.), 0., 0.6],
        Icon::TREE_STRUCTURE => s![1, Pop(40., 128.), 0., 0.3; 0b01000, Draw, 0.1, 0.16; 0b110000, Draw, 0.18, 0.26; 0b00010, Pop(184., 72.), 0.28, 0.32; 0b00100, Pop(184., 184.), 0.34, 0.32],
        Icon::SIDEBAR_SIMPLE => s![1, Go(34., 0.), 0., 0.55],
        Icon::ARROWS_OUT_LINE_HORIZONTAL => s![0b00110, Go(-22., 0.), 0., 0.55; 0b11000, Go(22., 0.), 0., 0.55],
        Icon::ARROWS_IN_LINE_HORIZONTAL => s![0b00110, Go(18., 0.), 0., 0.55; 0b11000, Go(-18., 0.), 0., 0.55],
        Icon::CELL_SIGNAL_FULL => s![0b10000, Pop(40., 200.), 0., 0.28; 0b01000, Pop(80., 200.), 0.06, 0.28; 0b00100, Pop(120., 200.), 0.12, 0.28; 0b00001, Pop(160., 200.), 0.18, 0.28; 0b00010, Pop(200., 200.), 0.24, 0.28],
        Icon::IMAGE => s![2, Go(0., -20.), 0., 0.6; 0b1100, Go(0., 8.), 0.04, 0.5],
        Icon::VIDEO_CAMERA => s![2, Go(12., 0.), 0., 0.5; 1, Go(-6., 0.), 0., 0.5],
        Icon::CIRCLE_HALF | Icon::CIRCLE_HALF_TILT => s![ALL, Spin(360., 128., 128.), 0., 0.7],
        Icon::CIRCLE | Icon::CIRCLE_FILL => s![ALL, Beat(0.8, 0.8, 128., 128.), 0., 0.45],
        Icon::CIRCLE_DASHED | Icon::USER_CIRCLE_DASHED => s![ALL, Spin(360., 128., 128.), 0., 0.8],
        Icon::PLAY | Icon::PLAY_FILL => s![ALL, Go(22., 0.), 0., 0.5],
        Icon::FLOPPY_DISK => s![0b010, Go(0., 14.), 0., 0.5; 0b100, Draw, 0.12, 0.28],
        Icon::FIRE | Icon::HEART => s![ALL, Beat(1.16, 1.16, 128., 150.), 0., 0.5],
        Icon::HAND_WAVING => s![ALL, Swing(18., 128., 220.), 0., 0.9],
        Icon::MICROPHONE | Icon::MICROPHONE_FILL | Icon::MICROPHONE_SLASH | Icon::MICROPHONE_SLASH_FILL | Icon::EAR => s![ALL, Swing(12., 128., 232.), 0., 0.7],
        Icon::HEADPHONES => s![ALL, Beat(1.1, 1.1, 128., 128.), 0., 0.5],
        Icon::SPEAKER_SLASH | Icon::SPEAKER_SLASH_FILL | Icon::SPEAKER_LOW | Icon::WAVEFORM | Icon::GAUGE | Icon::LIGHTNING_SLASH | Icon::EYE_FILL => s![ALL, Beat(1.14, 1.14, 128., 128.), 0., 0.5],
        Icon::VIDEO_CAMERA_FILL | Icon::VIDEO_CAMERA_SLASH => s![ALL, Go(10., 0.), 0., 0.5],
        Icon::PHONE | Icon::PHONE_CALL | Icon::PHONE_CALL_FILL | Icon::PHONE_X | Icon::PHONE_DISCONNECT_FILL => s![ALL, Swing(16., 128., 128.), 0., 0.8],
        Icon::SCREENCAST | Icon::SCREENCAST_FILL | Icon::MONITOR_ARROW_UP | Icon::PICTURE_IN_PICTURE | Icon::APP_WINDOW => s![ALL, Go(0., -12.), 0., 0.5],
        Icon::HAND_PALM | Icon::HAND_PALM_FILL => s![ALL, Swing(14., 128., 226.), 0., 0.8],
        Icon::MUSIC_NOTE | Icon::MUSIC_NOTES => s![ALL, Swing(12., 128., 60.), 0., 0.7],
        Icon::CROWN => s![ALL, Swing(-10., 128., 200.), 0., 0.8; 0b111, Go(0., -12.), 0.05, 0.5],
        // Anything else draws itself, one part shortly after the other.
        _ => s![0x11111111, Draw, 0., 0.32; 0x22222222, Draw, 0.07, 0.32; 0x44444444, Draw, 0.14, 0.32; 0x88888888u32, Draw, 0.21, 0.32],
    }
}

// ---- curves of time, all from 0 to 1
fn smooth(x: f32) -> f32 { x * x * (3. - 2. * x) }
/// Quickly out, a moment there, and back past the place once before it rests.
fn spring(x: f32) -> f32 {
    if x < 0.32 { let u = x / 0.32; 1. - (1. - u).powi(3) } else { let u = (x - 0.32) / 0.68; (u * PI * 1.5).cos() * (1. - u).powi(2) }
}
fn back(x: f32) -> f32 { let u = x - 1.; 1. + 2.4 * u * u * u + 1.4 * u * u }
/// A turn that starts softly and settles a little past the end.
fn turn(x: f32) -> f32 { if x < 0.72 { 1.05 * smooth(x / 0.72) } else { 1. + 0.05 * (1. - smooth((x - 0.72) / 0.28)) } }

/// Where a point of the part goes, how much of the part is drawn, and how clear it is.
struct At { m: [f32; 6], wave: Option<(f32, f32, f32)>, drawn: f32, ghost: bool, clear: f32 }
impl At {
    fn new() -> At { At { m: [1., 0., 0., 1., 0., 0.], wave: None, drawn: 1., ghost: false, clear: 1. } }
    fn then(&mut self, n: [f32; 6]) { let m = self.m; self.m = [n[0] * m[0] + n[2] * m[1], n[1] * m[0] + n[3] * m[1], n[0] * m[2] + n[2] * m[3], n[1] * m[2] + n[3] * m[3], n[0] * m[4] + n[2] * m[5] + n[4], n[1] * m[4] + n[3] * m[5] + n[5]]; }
    fn rotate(&mut self, deg: f32, x: f32, y: f32) { let (s, c) = (deg * PI / 180.).sin_cos(); self.then([c, s, -s, c, x - c * x + s * y, y - s * x - c * y]); }
    fn scale(&mut self, a: f32, b: f32, x: f32, y: f32) { self.then([a, 0., 0., b, x - a * x, y - b * y]); }
    fn step(&mut self, how: How, x: f32) {
        match how {
            Swing(d, a, b) => self.rotate(d * (x * PI * 3.5).sin() * (1. - x).powf(1.4), a, b),
            Tip(d, a, b) => self.rotate(d * spring(x), a, b),
            Spin(d, a, b) => self.rotate(d * turn(x), a, b),
            Go(a, b) => { let k = spring(x); self.then([1., 0., 0., 1., a * k, b * k]); }
            Pass(a, b) => {
                let (k, clear) = if x < 0.45 { let u = x / 0.45; (u * u, 1. - u * u) } else { let u = (x - 0.45) / 0.55; (-(1. - u).powi(3) * 0.8, (u * 2.).min(1.)) };
                self.then([1., 0., 0., 1., a * k, b * k]); self.clear *= clear;
            }
            Draw => { self.drawn = 1. - (1. - x).powf(2.2); self.ghost = true; }
            Pop(a, b) => { let k = back(x).max(0.); self.scale(k, k, a, b); }
            Beat(a, b, p, q) => { let k = spring(x); self.scale(1. + (a - 1.) * k, 1. + (b - 1.) * k, p, q); }
            Wave(k, at) => self.wave = Some((k * (x * PI).sin(), at, x * PI * 3.)),
            Round(r) => { let (s, c) = (turn(x) * 2. * PI).sin_cos(); self.then([1., 0., 0., 1., r * s, r * (c - 1.)]); }
        }
    }
    fn put(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let m = self.m;
        let (a, b) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
        match self.wave { Some((k, at, t)) => { let far = (a - at).abs() / 180.; (a, b + k * far * (far * 4. - t).sin()) } None => (a, b) }
    }
}

/// How long an icon moves, in seconds.
fn length(i: Icon) -> f32 { steps(i).iter().fold(0., |a, s| a.max(s.2 + s.3)) }
/// Draws an icon as it is `t` seconds after it was touched.
fn draw(i: Icon, t: f32, b: Bounds<Pixels>, ink: Hsla, w: &mut Window) {
    let Some(parts) = LINES.get(&i.0) else { return };
    for (n, part) in parts.iter().enumerate() {
        let mut at = At::new();
        for (_, how, after, long) in steps(i).iter().filter(|s| s.0 >> n & 1 == 1) { at.step(if part.filled && matches!(how, Draw) { Beat(0.8, 0.8, 128., 128.) } else { *how }, ((t - after) / long).clamp(0., 1.)); }
        if at.ghost && at.drawn < 1. { stroke(part, &at, 1., b, ink.opacity(0.28 * at.clear), w); }
        stroke(part, &at, at.drawn, b, ink.opacity(at.clear), w);
    }
}
fn stroke(part: &Part, at: &At, much: f32, b: Bounds<Pixels>, ink: Hsla, w: &mut Window) {
    if much <= 0. || ink.a <= 0. { return; }
    let k = b.size.width.as_f32() / 256.;
    let to = |p: (f32, f32)| { let (x, y) = at.put(p); point(b.origin.x + px(x * k), b.origin.y + px(y * k)) };
    let mut p = if part.filled { PathBuilder::fill().with_style(PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero })) }
        else { PathBuilder::stroke(px(1.)).with_style(PathStyle::Stroke(StrokeOptions { line_width: part.wide * k, line_cap: LineCap::Round, line_join: LineJoin::Round, miter_limit: 4. })) };
    for r in &part.runs {
        if part.filled || much >= 1. {
            for (n, x) in r.iter().enumerate() { if n == 0 { p.move_to(to(*x)) } else { p.line_to(to(*x)) } }
            if part.closed { p.close(); }
            continue;
        }
        let far = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).hypot(a.1 - b.1);
        let ring = part.closed.then(|| r[0]);
        let mut left = much * r.iter().zip(r.iter().skip(1).copied().chain(ring)).map(|(a, b)| far(*a, b)).sum::<f32>();
        p.move_to(to(r[0]));
        for (a, z) in r.iter().zip(r.iter().skip(1).copied().chain(ring)) {
            let d = far(*a, z);
            if d >= left { let u = left / d.max(0.001); p.line_to(to((a.0 + (z.0 - a.0) * u, a.1 + (z.1 - a.1) * u))); break; }
            left -= d; p.line_to(to(z));
        }
    }
    if let Ok(p) = p.build() { w.paint_path(p, ink); }
}

/// A line through some points, or the beginning of it: `much` from 0 to 1.
pub fn line(pts: &[Point<Pixels>], much: f32, wide: f32, ink: Hsla, w: &mut Window) {
    if much <= 0. || pts.len() < 2 { return; }
    let far = |a: &Point<Pixels>, b: &Point<Pixels>| (a.x - b.x).as_f32().hypot((a.y - b.y).as_f32());
    let mut left = much * pts.windows(2).map(|p| far(&p[0], &p[1])).sum::<f32>();
    let mut p = PathBuilder::stroke(px(wide)).with_style(PathStyle::Stroke(StrokeOptions { line_width: wide, line_cap: LineCap::Round, line_join: LineJoin::Round, miter_limit: 4. }));
    p.move_to(pts[0]);
    for x in pts.windows(2) {
        let d = far(&x[0], &x[1]);
        if d >= left { let u = left / d.max(0.001); p.line_to(point(x[0].x + (x[1].x - x[0].x) * u, x[0].y + (x[1].y - x[0].y) * u)); break; }
        left -= d; p.line_to(x[1]);
    }
    if let Ok(p) = p.build() { w.paint_path(p, ink); }
}

// ---- the element
type Paint = Box<dyn Fn(f32, Bounds<Pixels>, &mut Window)>;
/// Something that rests until what it stands on is touched or pressed, and then moves for a moment.
pub struct Live { id: ElementId, long: f32, size: f32, rest: Option<AnyElement>, paint: Paint, since: Option<Instant> }
#[derive(Default)]
pub struct Touch { over: Cell<bool>, since: Cell<Option<Instant>> }
thread_local! { static MOVED: RefCell<u32> = const { RefCell::new(0) }; }
/// How many pictures of moving icons were drawn so far, for the tests.
#[cfg(test)]
pub fn moved() -> u32 { MOVED.with(|m| *m.borrow()) }

/// An icon of the icon font.
pub fn icon(i: Icon, size: f32) -> Live {
    Live { id: ElementId::NamedInteger("ic".into(), i.0 as u64), long: length(i), size, rest: Some(SharedString::from(i.0.to_string()).into_any_element()), since: None,
        paint: Box::new(move |t, b, w| { let ink = w.text_style().color; draw(i, t, b, ink, w); }) }
}
/// Something drawn by hand: `paint` gets the seconds since it was touched, or `long` while it rests. `since` starts it by itself.
pub fn live(name: &'static str, size: f32, long: f32, since: Option<Instant>, paint: impl Fn(f32, Bounds<Pixels>, &mut Window) + 'static) -> Live {
    Live { id: ElementId::Name(name.into()), long, size, rest: None, paint: Box::new(paint), since }
}

impl Element for Live {
    type RequestLayoutState = ();
    type PrepaintState = Option<(Hitbox, Rc<Touch>)>;
    fn id(&self) -> Option<ElementId> { Some(self.id.clone()) }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, w: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let l = match &mut self.rest {
            Some(r) => r.request_layout(w, cx),
            None => { let mut s = Style::default(); s.size = size(px(self.size).into(), px(self.size).into()); s.flex_shrink = 0.; w.request_layout(s, [], cx) }
        };
        (l, ())
    }
    fn prepaint(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), w: &mut Window, cx: &mut App) -> Self::PrepaintState {
        if let Some(r) = &mut self.rest { r.prepaint(w, cx); }
        // Only buttons and short rows: a whole issue row or card would set all its icons going at once.
        let on = w.pressable().filter(|h| !calm() && h.bounds.size.height <= px(52.) && h.bounds.size.width <= px(460.))?;
        let touch = w.with_element_state(id?, |s: Option<Rc<Touch>>, _| { let s = s.unwrap_or_default(); (s.clone(), s) });
        Some((on, touch))
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), on: &mut Self::PrepaintState, w: &mut Window, cx: &mut App) {
        let own = self.since.filter(|_| !calm());
        let mut since = own;
        if let Some((on, touch)) = on.take() {
            let over = on.is_hovered(w);
            if over && !touch.over.replace(over) { touch.since.set(Some(Instant::now())); }
            touch.over.set(over);
            since = since.max(touch.since.get());
            let view = w.current_view();
            let (h, t) = (on.clone(), touch.clone());
            w.on_mouse_event(move |_: &MouseMoveEvent, phase, w, cx| if phase == DispatchPhase::Capture && h.is_hovered(w) != t.over.get() { cx.notify(view); });
            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| if phase == DispatchPhase::Capture && e.button == MouseButton::Left && on.is_hovered(w) { touch.since.set(Some(Instant::now())); cx.notify(view); });
        }
        let t = since.map_or(self.long, |s| s.elapsed().as_secs_f32());
        // The board of an icon is a square of its size, in the middle of the letter.
        let b = Bounds::centered_at(b.center(), size(px(self.size), px(self.size)));
        if t < self.long {
            MOVED.with(|m| *m.borrow_mut() += 1);
            w.request_animation_frame();
            (self.paint)(t, b, w);
        } else if let Some(r) = &mut self.rest { r.paint(w, cx); } else { (self.paint)(self.long, b, w); }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use super::*;
    #[test]
    fn every_icon_has_lines_and_ends_where_it_began() {
        let all: Vec<Icon> = include_str!("icons.rs").lines().filter_map(|l| l.split("u{").nth(1)?.split('}').next().and_then(|x| u32::from_str_radix(x, 16).ok()).and_then(char::from_u32)).map(Icon).collect();
        assert!(all.len() > 190 && all.len() == LINES.len());
        for i in all {
            let parts = &LINES[&i.0];
            assert!(!parts.is_empty() && length(i) > 0.2 && length(i) <= 1.1, "{i:?}");
            // Icons that share steps may have fewer parts than the steps name, but something has to move.
            assert!(steps(i).iter().any(|s| s.0.trailing_zeros() < parts.len() as u32), "{i:?}");
            for (n, part) in parts.iter().enumerate() {
                assert!(part.runs.iter().all(|r| r.len() > 1 && r.iter().all(|p| (-8.0..=264.).contains(&p.0) && (-8.0..=264.).contains(&p.1))), "{i:?}");
                for k in 0..=20 {
                    let t = length(i) * k as f32 / 20.;
                    let mut at = At::new();
                    for (_, how, after, long) in steps(i).iter().filter(|s| s.0 >> n & 1 == 1) { at.step(*how, ((t - after) / long).clamp(0., 1.)); }
                    let (x, y) = at.put(part.runs[0][0]);
                    assert!(x.is_finite() && y.is_finite() && (0.0..=1.).contains(&at.drawn) && (0.0..=1.).contains(&at.clear), "{i:?} at {t}");
                }
            }
        }
    }
    #[test]
    fn steps_that_leave_a_mark_leave_none_at_the_end() {
        for how in [Swing(20., 9., 9.), Tip(20., 9., 9.), Go(20., 9.), Pass(20., 9.), Draw, Pop(9., 9.), Beat(2., 2., 9., 9.), Wave(20., 9.), Round(20.), Spin(360., 9., 9.)] {
            let mut at = At::new(); at.step(how, 1.);
            let (x, y) = at.put((100., 60.));
            assert!((x - 100.).abs() < 0.1 && (y - 60.).abs() < 0.1 && at.drawn == 1. && at.clear == 1., "{x} {y}");
        }
    }
}
