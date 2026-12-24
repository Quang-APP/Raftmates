//! The first two seconds: the light comes up over the sea, the raft sails in, its name rises out of the water, and then the whole
//! scene shrinks into the corner of the sidebar where the raft lives. Nothing waits for it: the data is read meanwhile, any key
//! or click ends it, and a computer that can't draw it smoothly doesn't see it.

use std::time::Instant;

use raftmates_core::engine::Phase;
use gpui::{prelude::*, *};

use crate::{app::Shell, auth::door_view, raft::{TALL, home_view}, sea::View, theme::*, ui::*};

/// When the scene has been told, in seconds, and how long the way home takes.
const TOLD: f32 = 1.95;
const HOME: f32 = 0.82;
const WORD: &str = "Raftmates";

pub struct Splash { asked: Instant, began: Option<Instant>, left: Option<f32>, frames: u32, hurry: bool, asked_for: bool, goal: Goal }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Goal { Side, Door, Away }

/// From 0 to 1 between two moments.
fn over(t: f32, from: f32, long: f32) -> f32 { ((t - from) / long).clamp(0., 1.) }
fn quint(x: f32) -> f32 { 1. - (1. - x).powi(5) }
fn glide(x: f32) -> f32 { if x < 0.5 { 16. * x.powi(5) } else { 1. - (-2. * x + 2.).powi(5) / 2. } }
fn mix(a: f32, b: f32, x: f32) -> f32 { a + (b - a) * x }

impl Splash {
    pub fn new() -> Splash { Splash { asked: Instant::now(), began: None, left: None, frames: 0, hurry: false, asked_for: false, goal: Goal::Away } }
    pub fn skip(&mut self) { self.hurry = true; }
    /// The scene `t` seconds after it began.
    fn scene(t: f32, wide: f32, high: f32) -> View {
        let u = (high / 820.).clamp(0.6, 1.9) * mix(1.16, 1., quint(over(t, 0., 2.4)));
        let raft = (wide * 0.40).min(high * 0.46).min(460.);
        let sail = quint(over(t, 0.05, 1.9));
        View { horizon: mix(0.60, 0.565, quint(over(t, 0., 2.4))), sun: 0.705, unit: u, raft: Some((mix(0.24, 0.5, sail), 0.655, raft * mix(0.90, 1., sail))), light: mix(0.42, 1., smooth(over(t, 0., 1.3))), rise: out(over(t, 0.10, 1.55)), from: Some([raft, raft * 0.62, raft * 0.38, 112.]), ..View::new(mood()) }
    }
}
fn smooth(x: f32) -> f32 { x * x * (3. - 2. * x) }

/// One picture of it, or nothing when it is over. Tells the app when it lands.
pub fn step(shell: &mut Shell, w: &mut Window, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let (phase, slim, name, again) = { let b = shell.be.read(cx); (b.e.phase, b.prefs.slim, b.s().ws().map(|w| w.name.to_string()), b.replay) };
    if again { shell.be.update(cx, |be, _| be.replay = false); if !calm() { shell.splash = Some(Splash { asked_for: true, ..Splash::new() }); } }
    let s = shell.splash.as_mut()?;
    // A film of it is made picture by picture.
    let film = std::env::var_os("RAFTMATES_FILM").is_some();
    if s.began.is_none() && (!art::is_loading() || s.asked.elapsed().as_millis() > 900) && w.is_window_active() | (s.asked.elapsed().as_millis() > 700) { s.began = Some(Instant::now()); s.frames = 0; }
    let t = match s.began { None => 0., Some(_) if film => s.frames as f32 / 60., Some(b) => b.elapsed().as_secs_f32() };
    s.frames += 1;
    stir(14);
    // Fewer than 24 pictures a second would only be a delay.
    if !film && !s.asked_for && s.left.is_none() && t > 0.45 && (s.frames as f32) < t * 24. { s.hurry = true; }
    if s.left.is_none() && (t >= TOLD || s.hurry) {
        s.goal = match phase { Phase::Ready if !slim => Goal::Side, Phase::Out => Goal::Door, _ => Goal::Away };
        s.left = Some(t);
    }
    let long = if s.hurry { HOME * 0.55 } else { HOME };
    let p = s.left.map_or(0., |l| over(t, l, long));
    if p >= 1. {
        shell.splash = None;
        shell.be.update(cx, |be, cx| { be.landed = true; be.raft.update(cx, |r, cx| r.greet(cx)); cx.notify(); });
        return None;
    }
    w.request_animation_frame();
    let (began, goal, left) = (s.began.is_some(), s.goal, s.left);
    let c = th();
    let size_ = w.viewport_size();
    let (wide, high) = (size_.width.as_f32(), size_.height.as_f32());
    let q = glide(p);
    let told = Splash::scene(left.map_or(t, |l| l + (t - l) * 0.4), wide, high);
    // Where the scene stands now, and what it has become.
    let (at, v) = match goal {
        _ if p <= 0. => ([0., 0., wide, high], told),
        Goal::Away => ([0., high * q, wide, high], told),
        Goal::Side | Goal::Door => {
            let (end, to) = if goal == Goal::Side { (home_view(), [0., high - TALL, SIDE, TALL]) } else { (door_view(wide, high), [0., 0., wide, high]) };
            let (a, b) = (told.raft.unwrap_or_default(), end.raft.unwrap_or_default());
            let fade = if end.fade > 0. { end.fade * smooth(over(q, 0.72, 0.28)) } else { 0. };
            let small = if goal == Goal::Side { told.from } else { Some([told.from.map_or(0., |f| f[0]), b.2, 0., 0.]) };
            ([mix(0., to[0], q), mix(0., to[1], q), mix(wide, to[2], q), mix(high, to[3], q)],
                View { horizon: mix(told.horizon, end.horizon, q), sun: mix(told.sun, end.sun, q), unit: (told.unit.ln() * (1. - q) + end.unit.ln() * q).exp(), raft: Some((mix(a.0, b.0, q), mix(a.1, b.1, q), mix(a.2, b.2, q))), light: told.light.max(q), rise: told.rise.max(q), fade, from: small, round: Corners::all(px(if goal == Goal::Side { (q * std::f32::consts::PI).sin() * 30. } else { 0. })), ..told })
        }
    };
    // Behind the scene the empty rooms of the app, which light up as it leaves.
    let veil = (1. - over(q, 0.25, 0.75)).powi(2);
    let dusk = if began { 1. - smooth(over(t, 0., 1.15)) } else { 1. };
    let word = 1. - over(p, 0., 0.42);
    let em = (wide * 0.052).clamp(30., 74.);
    let ink: Hsla = if v.mood == 4 { rgb(0x1c2423).into() } else { white() };
    let mut letters = row().justify_center().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(em)).line_height(px(em * 1.3)).text_color(ink);
    for (n, l) in WORD.chars().enumerate() {
        let x = over(t, 0.72 + n as f32 * 0.052, 0.74);
        letters = letters.child(div().relative().top(px((1. - quint(x)) * em * 0.85)).opacity(smooth((x * 1.7).min(1.))).child(l.to_string()));
    }
    let below = over(t, 1.32, 0.55);
    Some(div().id("splash").absolute().inset_0().overflow_hidden().occlude().cursor_default()
        .on_mouse_down(MouseButton::Left, cx.listener(|s, _, _, cx| { if let Some(x) = &mut s.splash { x.skip(); } cx.notify(); }))
        .when(goal == Goal::Side && p > 0. && veil > 0., |d| d.child(div().absolute().inset_0().flex().opacity(veil).child(div().w(px(SIDE)).h_full().bg(c.side)).child(div().flex_1().h_full().bg(c.bg))))
        .child(canvas(|_, _, _| (), move |b, _, w, cx| {
            let r = Bounds::new(b.origin + point(px(at[0]), px(at[1])), size(px(at[2]), px(at[3])));
            if goal == Goal::Side && p > 0. { w.paint_drop_shadows(r, v.round, &[BoxShadow { color: black().opacity(0.34 * (q * std::f32::consts::PI).sin()), offset: point(px(0.), px(10.)), blur_radius: px(36.), spread_radius: px(0.), inset: false }]); }
            v.paint(r, 0., w, cx);
        }).absolute().inset_0())
        .when(word > 0. && dusk < 1., |d| d.child(col().absolute().left_0().right_0().top(px(high * 0.755 - (1. - word) * 26. + high * q * if goal == Goal::Away { 1. } else { 0. })).opacity(word * word).child(div().w_full().overflow_hidden().child(letters))
            .when_some(name.filter(|_| goal != Goal::Door), |d, n| d.child(row().justify_center().pt(px(6.)).opacity(quint(below) * 0.86).text_size(px(15.)).font_family(SANS).font_weight(FontWeight::MEDIUM).text_color(ink).child(div().relative().top(px((1. - quint(below)) * 10.)).child(n))))))
        .when(dusk > 0., |d| d.child(div().absolute().inset_0().bg(of(mood(), true).side.opacity(dusk))))
        .into_any_element())
}
