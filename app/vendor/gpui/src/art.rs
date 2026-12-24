//! Local patch (Raftmates): pictures that are worked out by a shader for every pixel, and move by themselves.
//!
//! They are quads with a background of their own kind. The numbers a picture needs travel in the fields of a gradient,
//! so the layout that all renderers share stays as it is. The time is one number for the whole window: while things
//! move, the last scene is only presented again, and no view is rendered for it. The drawing is in `tools/art.txt`.

use std::{
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, Instant},
};

use crate::{Background, BackgroundTag, Hsla, LinearColorStop, Rgba};

thread_local! {
    static TIME: Cell<f32> = const { Cell::new(20.0) };
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    static LOOSE: Cell<bool> = const { Cell::new(false) };
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
}
static LOADING: AtomicUsize = AtomicUsize::new(0);
/// As often as moving art is presented. Water needs no more.
const FRAME: Duration = Duration::from_millis(40);
/// Movement comes to rest over the last of these seconds.
const EASE: f32 = 1.5;

/// The clock all art goes by, in seconds. It stands still while nothing moves.
pub fn time() -> f32 {
    TIME.get()
}
/// Lets art move for this long from now. Answers whether it stood still, in which case a view has to be notified to start it.
pub fn keep_moving(long: Duration) -> bool {
    let rested = !moving();
    UNTIL.set(Some(Instant::now() + long));
    rested
}
/// Whether art moves now.
pub fn moving() -> bool {
    UNTIL.get().is_some_and(|u| u > Instant::now())
}
/// Stops all of it where it is.
pub fn rest() {
    UNTIL.set(None);
}
/// Moves the clock on. Called once before every present.
pub(crate) fn advance() -> f32 {
    let now = Instant::now();
    let past = LAST.replace(Some(now)).map_or(0.0, |l| now.duration_since(l).as_secs_f32());
    if let Some(until) = UNTIL.get() {
        let left = until.saturating_duration_since(now).as_secs_f32();
        TIME.set(TIME.get() + past.min(0.1) * (left / EASE).min(1.0));
    }
    TIME.get()
}
/// Images painted by `paint` keep their place between two pixels.
pub fn between_pixels<R>(paint: impl FnOnce() -> R) -> R {
    LOOSE.set(true);
    let result = paint();
    LOOSE.set(false);
    result
}
pub(crate) fn loose() -> bool {
    LOOSE.get()
}
/// Said by a renderer: its shaders for art are being made, and until they are, scenes with art are presented again.
pub fn loading(begins: bool) {
    if begins {
        LOADING.fetch_add(1, Relaxed);
    } else {
        LOADING.fetch_sub(1, Relaxed);
    }
}
/// Whether the shaders for art are still being made.
pub fn is_loading() -> bool {
    LOADING.load(Relaxed) > 0
}
pub(crate) fn interval() -> Option<Duration> {
    (moving() || LOADING.load(Relaxed) > 0).then_some(FRAME)
}

fn make(kind: f32, solid: Hsla, first: [f32; 4], second: [f32; 4], more: f32) -> Background {
    let hold = |[h, s, l, a]: [f32; 4], percentage| LinearColorStop {
        color: Hsla { h, s, l, a },
        percentage,
    };
    Background {
        tag: BackgroundTag::Art,
        solid,
        colors: [hold(first, more), hold(second, kind)],
        ..Default::default()
    }
}

/// A view of the sea. Sizes are in device pixels, counted from the top left corner of what is filled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sea {
    /// Which sea: 0 sunset, 1 aurora, 2 dawn, 3 tropic, 4 ink.
    pub mood: u8,
    /// Where the water begins, 0 at the top and 1 at the bottom.
    pub horizon: f32,
    /// Where the sun or moon stands, from 0 at the left to 1 at the right.
    pub sun: f32,
    /// How large a drawn unit is.
    pub unit: f32,
    /// Something that floats: the middle of its waterline and half its width. No width, nothing there.
    pub float: [f32; 3],
    /// The top fades into `side` over this height.
    pub fade: f32,
    /// The color of what lies above.
    pub side: Hsla,
    /// 1 as it is, less for darker.
    pub light: f32,
    /// 1 as it is, 0 when the sun has not come up yet.
    pub rise: f32,
}
impl From<Sea> for Background {
    fn from(s: Sea) -> Background {
        make(0.0, s.side, [s.horizon, s.sun, s.unit, s.fade], [s.float[1], s.float[2], s.mood as f32 + (1.0 - s.rise.clamp(0.0, 1.0)) * 0.49, s.light], s.float[0])
    }
}

/// A glass ball with currents of color in it, for a round quad. `speed` is 0 for one that stands still.
pub fn marble(base: Hsla, bright: Rgba, dark: Rgba, seed: f32, speed: f32) -> Background {
    make(1.0, base, [seed, bright.r, bright.g, bright.b], [dark.r, dark.g, dark.b, 0.0], speed)
}
/// The app's mark without its raft, for a rounded square quad: what lies behind the raft, or the wave before it.
pub fn mark(front: bool) -> Background {
    make(2.0, crate::black(), [front as u8 as f32, 0.0, 0.0, 0.0], [0.0; 4], 0.0)
}

// ---- what lies on a canvas. Everything is in device pixels from the top left corner of the quad.
/// A piece of a line, straight or bending gently from `a` toward `c` to `b`, with round ends. `dash` is the length of a
/// dash with its gap, below zero for dots, 0 for an unbroken line; `along` is how much of the line came before.
pub fn stroke(ink: Hsla, a: [f32; 2], c: [f32; 2], b: [f32; 2], wide: f32, dash: f32, along: f32) -> Background {
    make(3.0, ink, [a[0], a[1], c[0], c[1]], [b[0], b[1], wide, dash], along)
}
/// An oval (0), diamond (1), triangle (2) or hexagon (3) that fills the quad.
pub fn shape(which: u8, body: Hsla, edge: Hsla, wide: f32, round: f32, dash: f32) -> Background {
    let e = Rgba::from(edge);
    make(4.0, body, [which as f32, wide, round, dash], [e.r, e.g, e.b, e.a], 0.0)
}
/// Dots in rows and columns `step` apart, one of them at `at`.
pub fn dots(ink: Hsla, at: [f32; 2], step: f32, radius: f32) -> Background {
    make(5.0, ink, [at[0], at[1], step, radius], [0.0; 4], 0.0)
}
