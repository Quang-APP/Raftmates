//! The group's raft: whoever is online is on board, it hops when work gets done, and progress is a trip down the river.

use std::{f32::consts::PI, sync::Arc, time::{Duration, Instant}};

use raftmates_core::User;
use gpui::{prelude::*, *};

use crate::{theme::*, ui::*};

pub const TALL: f32 = 104.0;

fn path(f: impl FnOnce(&mut PathBuilder), color: impl Into<Background>, w: &mut Window) { let mut p = PathBuilder::fill(); f(&mut p); if let Ok(p) = p.build() { w.paint_path(p, color); } }
/// Water from a wavy top edge down to the bottom of `b`.
pub fn wave(b: Bounds<Pixels>, top: f32, high: f32, long: f32, shift: f32, color: Hsla, w: &mut Window) {
    path(|p| {
        let (x0, n) = (f32::from(b.left()), (f32::from(b.size.width) / 8.).ceil() as i32);
        let y = |x: f32| b.top() + px(top + (x / long * 2. * PI + shift).sin() * high);
        p.move_to(point(b.left(), b.bottom()));
        for i in 0..=n { let x = (i as f32 * 8.).min(f32::from(b.size.width)); p.line_to(point(px(x0 + x), y(x))); }
        p.line_to(point(b.right(), b.bottom()));
        p.close();
    }, color, w);
}
fn round(x: f32, y: f32, wide: f32, high: f32, r: f32, c: Hsla, w: &mut Window) { w.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(wide), px(high))), c).corner_radii(px(r))); }
/// The logs, `wide` across, with their top at `y`.
pub fn logs(x: f32, y: f32, wide: f32, w: &mut Window) {
    let u = wide / 150.;
    let c = |h: u32| -> Hsla { rgb(h).into() };
    round(x + 8. * u, y + 2. * u, 134. * u, 10. * u, 5. * u, c(0xe8b583), w);
    round(x + 10. * u, y + 18. * u, 130. * u, 10. * u, 5. * u, c(0xb87b47), w);
    round(x + 2. * u, y + 9. * u, 146. * u, 11. * u, 5.5 * u, c(0xd29a63), w);
    for k in [33., 115.] { round(x + k * u, y + 1. * u, 2.6 * u, 28. * u, 1.3 * u, c(0x7d4f2a), w); }
}
/// The two sails and the mast; `(x, y)` is the foot of the mast.
pub fn sails(x: f32, y: f32, u: f32, gold: bool, w: &mut Window) {
    let at = |a: f32, b: f32| point(px(x + a * u), px(y + b * u));
    path(|p| { p.move_to(at(2., -34.)); p.cubic_bezier_to(at(27., -4.), at(17., -29.), at(26., -18.)); p.line_to(at(2., -4.)); p.close(); }, Hsla::from(rgb(if gold { 0xffd166 } else { 0xff6b35 })), w);
    path(|p| { p.move_to(at(-2., -27.)); p.line_to(at(-2., -4.)); p.line_to(at(-19., -4.)); p.cubic_bezier_to(at(-2., -27.), at(-18., -15.), at(-11., -23.)); p.close(); }, Hsla::from(rgb(0xffd9c9)), w);
    round(x - 1.2 * u, y - 36. * u, 2.4 * u, 37. * u, 1.2 * u, rgb(0x7d4f2a).into(), w);
}
fn drop(x: f32, y: f32, r: f32, c: Hsla, w: &mut Window) { round(x - r, y - r, r * 2., r * 2., r, c, w); }

#[derive(Default)]
pub struct Raft { crew: Vec<(Arc<User>, String, bool)>, came: Vec<(raftmates_core::Id, Instant)>, hop: Option<Instant>, hops: u32, awake: Option<Instant>, clock: f32, last: Option<Instant>, beat: Option<Task<()>> }
impl Raft {
    pub fn aboard(&mut self, on: Vec<(Arc<User>, String, bool)>, cx: &mut Context<Self>) {
        for (u, ..) in &on { if !self.crew.iter().any(|c| c.0.id == u.id) { self.came.push((u.id, Instant::now())); } }
        self.came.retain(|c| c.1.elapsed() < Duration::from_secs(2) && on.iter().any(|o| o.0.id == c.0));
        self.crew = on;
        self.wake(cx);
    }
    pub fn hop(&mut self, cx: &mut Context<Self>) { self.hop = Some(Instant::now()); self.hops += 1; self.wake(cx); }
    /// The water moves for a while after something happens, then rests, so an idle window costs nothing.
    fn wake(&mut self, cx: &mut Context<Self>) {
        self.awake = Some(Instant::now());
        cx.notify();
        if self.beat.is_some() || calm() { return; }
        self.beat = Some(cx.spawn(async move |r, cx| loop {
            let ms = r.update(cx, |r: &mut Raft, cx| {
                cx.notify();
                let quick = r.hop.is_some_and(|h| h.elapsed() < Duration::from_millis(1900)) || r.came.iter().any(|c| c.1.elapsed() < Duration::from_millis(900));
                if r.awake.is_none_or(|a| a.elapsed() > Duration::from_secs(14)) || calm() { r.beat = None; return 0; }
                if quick { 16 } else { 50 }
            }).unwrap_or(0);
            if ms == 0 { break; }
            cx.background_executor().timer(Duration::from_millis(ms)).await;
        }));
    }
}
impl Render for Raft {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let dt = self.last.map_or(0., |l| now.duration_since(l).as_secs_f32().min(0.1));
        self.last = Some(now);
        // The water comes to rest slowly.
        let left = self.awake.map_or(0., |a| 14. - a.elapsed().as_secs_f32()).clamp(0., 3.) / 3.;
        self.clock += dt * left;
        let (c, k) = (th(), self.clock);
        let hop = self.hop.map(|h| h.elapsed().as_secs_f32()).filter(|x| *x < 1.9 && !calm());
        let up = hop.filter(|x| *x < 0.62).map_or(0., |x| (x / 0.62 * PI).sin() * 20.);
        let bob = (k * 1.7).sin() * 1.8;
        let n = self.crew.len().min(6);
        let base = TALL - 47.;
        let mut crew = row().absolute().left_0().right_0().top(px(base - 24. + bob - up)).justify_center();
        for (i, (u, words, edit)) in self.crew.iter().take(6).enumerate() {
            let came = self.came.iter().find(|x| x.0 == u.id).map(|x| (x.1.elapsed().as_secs_f32() / 0.55).min(1.)).unwrap_or(1.);
            let words = words.clone();
            crew = crew.child(div().id(i).relative().rounded_full().border_2().border_color(if *edit { c.hot } else { c.side }).when(i > 0, |d| d.ml(px(-5.))).mt(px((1. - back(came)) * -34.)).opacity(came.min(1.)).child(avatar(Some(u), 24.)).tooltip(tip(words, "")));
        }
        if self.crew.len() > n { crew = crew.child(div().pl(px(5.)).text_color(c.side_dim).text_size(px(11.)).child(format!("+{}", self.crew.len() - n))); }
        let fish = (self.hops % 5 == 0 && self.hops > 0).then_some(hop).flatten();
        div().id("raft").size_full().relative().overflow_hidden().font_family(SANS).on_mouse_move(cx.listener(|r, _, _, cx| if r.beat.is_none() { r.wake(cx); }))
            .child(canvas(|_, _, _| (), move |b, _, w, _| {
                wave(b, base + 5., 3., 150., k * 0.9 + 2., c.w3, w);
                let x = f32::from(b.center().x) - 72.;
                logs(x, f32::from(b.top()) + base + bob - up, 144., w);
                if let Some(t) = hop && t > 0.5 { let q = (t - 0.5) / 0.7; if q < 1. { for i in 0..11 { let a = -PI * (0.1 + 0.08 * i as f32); let v = 34. + ((i * 13) % 22) as f32; drop(x + 72. + a.cos() * v * 1.5 * q * 1.4, f32::from(b.top()) + base + 16. + a.sin() * v * q + 60. * q * q, 2.6 * (1. - q) + 0.6, rgb(0xbfe8e2).into(), w); } } }
                if let Some(t) = fish { let q = (t / 1.5).min(1.); if q < 1. { let (fx, fy) = (f32::from(b.left()) + 26. + q * 190., f32::from(b.top()) + base + 14. - (q * PI).sin() * 50.); drop(fx, fy, 6., rgb(0xff6b35).into(), w); path(|p| { let s = if q < 0.5 { -1. } else { -1. }; p.move_to(point(px(fx + s * 4.), px(fy))); p.line_to(point(px(fx + s * 13.), px(fy - 6.))); p.line_to(point(px(fx + s * 13.), px(fy + 6.))); p.close(); }, Hsla::from(rgb(0xff6b35)), w); drop(fx + 2.5, fy - 1.5, 1.2, rgb(0x1e0d05).into(), w); } }
                wave(b, base + 18., 3., 120., -k * 1.1, c.w2, w);
                wave(b, base + 28., 3.4, 170., k * 1.3 + 1., c.w1, w);
            }).absolute().inset_0())
            .child(crew)
    }
}

/// Splashes over the whole window.
#[derive(Default)]
pub struct Fx { at: Point<Pixels>, big: bool, start: Option<Instant> }
impl Fx { pub fn burst(&mut self, at: Point<Pixels>, big: bool, cx: &mut Context<Self>) { (self.at, self.big, self.start) = (at, big, Some(Instant::now())); cx.notify(); } }
impl Render for Fx {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (at, big) = (self.at, self.big);
        let long = if big { 2.4 } else { 0.75 };
        let q = self.start.map(|s| s.elapsed().as_secs_f32() / long).filter(|q| *q < 1.);
        match q { Some(_) => w.request_animation_frame(), None => self.start = None }
        div().size_full().when_some(q, |d, q| d.child(canvas(|_, _, _| (), move |b, _, w, _| {
            const COLORS: [u32; 5] = [0xff6b35, 0x5fd4c8, 0xffd166, 0xff9a73, 0x2fa79c];
            let n = if big { 70 } else { 16 };
            let (ox, oy) = if big { (f32::from(b.center().x), f32::from(b.bottom()) * 0.62) } else { (f32::from(at.x), f32::from(at.y)) };
            for i in 0..n {
                let (a, v) = if big { (-PI / 2. + (i as f32 / n as f32 - 0.5) * 2.6, 200. + ((i * 97) % 340) as f32) } else { (i as f32 / n as f32 * 2. * PI, 24. + ((i * 31) % 30) as f32) };
                let e = out(q);
                let fall = if big { 420. * q * q } else { 26. * q * q };
                let (x, y) = (ox + a.cos() * v * e, oy + a.sin() * v * e + fall);
                let k: Hsla = Hsla::from(rgb(COLORS[i % 5])).opacity((1. - q).powf(0.6));
                if i % 3 == 0 { let s = if big { 11. } else { 7. }; round(x, y, s * (0.3 + 0.7 * (q * 9. + i as f32).cos().abs()), 3.5, 1.5, k, w); } else { drop(x, y, if big { 4. } else { 2.8 } * (1. - q * 0.5), k, w); }
            }
        }).size_full()))
    }
}

/// Progress as a trip: the raft is the work done and the buoy is today, so a raft behind its buoy is late.
pub fn river(done: f32, doing: f32, time: Option<f32>, small: bool) -> impl IntoElement {
    let c = th();
    let high = if small { 8. } else { 64. };
    div().w_full().h(px(high)).relative().with_spring("river", SpringAnimation::new(SpringConfig::new(70., 15., 1.)).to(done).from(0f32), move |d, x| d.child(canvas(|_, _, _| (), move |b, _, w, _| {
        let (l, t, wide) = (f32::from(b.left()), f32::from(b.top()), f32::from(b.size.width));
        if wide < if small { 13. } else { 60. } { return; }
        let (y, h) = if small { (t, 8.) } else { (t + 42., 16.) };
        round(l, y, wide, h, h / 2., c.bg3, w);
        let end = |p: f32| wide * p.clamp(0., 1.);
        if doing > 0. { round(l, y, end(x + doing).max(h), h, h / 2., c.water.opacity(0.32), w); }
        if x > 0.002 { round(l, y, end(x).max(h), h, h / 2., if x >= 0.999 { c.good } else { c.water }, w); }
        if let Some(q) = time { let bx = l + end(q).clamp(6., wide - 6.); if small { round(bx - 1., y - 2., 2., 12., 1., c.hot, w); } else { round(bx - 1., y - 20., 2., 12., 1., c.hot, w); path(|p| { p.move_to(point(px(bx - 4.), px(y - 9.))); p.line_to(point(px(bx + 4.), px(y - 9.))); p.line_to(point(px(bx + 7.), px(y + 5.))); p.line_to(point(px(bx - 7.), px(y + 5.))); p.close(); }, c.hot, w); round(bx - 6., y - 4., 12., 3., 0., white(), w); } }
        if !small { let rx = (l + end(x)).clamp(l + 26., l + wide - 26.); sails(rx, y - 3., 0.86, x >= 0.999, w); logs(rx - 25., y - 6., 50., w); }
    }).size_full()))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Scene { Calm, Bottle, Island, Net }
/// Small pictures for empty screens.
pub fn scene(k: Scene) -> impl IntoElement {
    let c = th();
    canvas(|_, _, _| (), move |b, _, w, _| {
        let (l, t) = (f32::from(b.left()), f32::from(b.top()));
        let at = |x: f32, y: f32| point(px(l + x), px(t + y));
        let k2 = |h: u32| -> Hsla { rgb(h).into() };
        drop(l + 166., t + 36., 17., c.gold.opacity(0.85), w);
        wave(b, 92., 4., 110., 0.4, c.water.opacity(0.3), w);
        match k {
            Scene::Calm => { sails(l + 108., t + 82., 1.25, false, w); logs(l + 62., t + 80., 92., w); }
            Scene::Island => {
                path(|p| { p.move_to(at(58., 100.)); p.cubic_bezier_to(at(156., 100.), at(74., 62.), at(140., 60.)); p.close(); }, k2(0xe8b583), w);
                let mut s = PathBuilder::stroke(px(4.5)); s.move_to(at(108., 74.)); s.curve_to(at(102., 34.), at(114., 52.)); if let Ok(s) = s.build() { w.paint_path(s, k2(0x7d4f2a)); }
                for (dx, dy, cx, cy) in [(-34., 10., -20., -14.), (34., 8., 20., -16.), (-20., 26., -24., 6.), (24., 24., 26., 4.), (4., -20., -6., -14.)] { path(|p| { p.move_to(at(102., 34.)); p.curve_to(at(102. + dx, 34. + dy), at(102. + cx, 34. + cy)); p.curve_to(at(102., 34.), at(102. + cx * 0.6, 40. + cy * 0.4)); p.close(); }, k2(0x1d9a6c), w); }
            }
            Scene::Bottle => { round(l + 72., t + 66., 62., 27., 13., c.water.opacity(0.55), w); round(l + 130., t + 73., 18., 13., 3., c.water.opacity(0.55), w); round(l + 146., t + 74., 8., 11., 2., k2(0xb87b47), w); round(l + 86., t + 73., 32., 13., 2., k2(0xfff3da), w); }
            Scene::Net => { let mut s = PathBuilder::stroke(px(1.6)); s.move_to(at(78., 34.)); s.cubic_bezier_to(at(144., 34.), at(80., 96.), at(142., 96.)); s.close(); for i in 1..5 { let x = 78. + i as f32 * 13.2; s.move_to(at(x, 34.)); s.line_to(at(x + (111. - x) * 0.35, 34. + 44. - (x - 111.).abs() * 0.5)); } for (y, a, z) in [(48., 82., 140.), (62., 91., 131.)] { s.move_to(at(a, y)); s.line_to(at(z, y)); } if let Ok(s) = s.build() { w.paint_path(s, c.water); } round(l + 72., t + 20., 4.5, 72., 2., k2(0x7d4f2a), w); round(l + 72., t + 31., 76., 4.5, 2., k2(0x7d4f2a), w); }
        }
        wave(b, 104., 3.5, 90., 2., c.water.opacity(0.45), w);
    }).w(px(220.)).h(px(130.))
}
/// The app's mark.
pub fn logo(size: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, w, _| {
        let (l, t, u) = (f32::from(b.left()), f32::from(b.top()), size / 32.);
        round(l, t, size, size, 8. * u, rgb(0x0f3d3a).into(), w);
        sails(l + 16. * u, t + 22.5 * u, 0.5 * u, false, w);
        round(l + 6. * u, t + 21. * u, 20. * u, 3.2 * u, 1.6 * u, rgb(0xe8b583).into(), w);
        round(l + 5. * u, t + 25. * u, 22. * u, 2.6 * u, 1.3 * u, rgb(0x2a958b).into(), w);
    }).flex_none().size(px(size))
}
