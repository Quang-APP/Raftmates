//! The group's raft: whoever is online is on board, it hops when work gets done, and progress is a trip down the river.

use std::{f32::consts::PI, sync::Arc, time::{Duration, Instant}};

use raftmates_core::User;
use gpui::{prelude::*, *};

use crate::{sea::{self, Pic, View}, theme::*, ui::*};

pub const TALL: f32 = 152.0;
/// The raft in the sidebar: its waterline from the top, and how wide it is.
const WATER: f32 = 113.0;
const WIDE: f32 = 112.0;

fn path(f: impl FnOnce(&mut PathBuilder), color: impl Into<Background>, w: &mut Window) { let mut p = PathBuilder::fill(); f(&mut p); if let Ok(p) = p.build() { w.paint_path(p, color); } }
fn round(x: f32, y: f32, wide: f32, high: f32, r: f32, c: Hsla, w: &mut Window) { w.paint_quad(fill(Bounds::new(point(px(x), px(y)), size(px(wide), px(high))), c).corner_radii(px(r))); }
fn drop(x: f32, y: f32, r: f32, c: Hsla, w: &mut Window) { round(x - r, y - r, r * 2., r * 2., r, c, w); }

/// The sea at the foot of the sidebar.
pub fn home_view() -> View { View { horizon: 0.58, sun: 0.86, unit: 0.34, raft: Some((0.45, WATER / TALL, WIDE)), fade: 0.36, ..View::new(mood()) } }

#[derive(Default)]
pub struct Raft { crew: Vec<(Arc<User>, String, bool)>, came: Vec<(raftmates_core::Id, Instant)>, hop: Option<Instant>, hops: u32, beat: Option<Task<()>> }
impl Raft {
    pub fn aboard(&mut self, on: Vec<(Arc<User>, String, bool)>, cx: &mut Context<Self>) {
        for (u, ..) in &on { if !self.crew.iter().any(|c| c.0.id == u.id) { self.came.push((u.id, Instant::now())); } }
        self.came.retain(|c| c.1.elapsed() < Duration::from_secs(2) && on.iter().any(|o| o.0.id == c.0));
        self.crew = on;
        self.wake(cx);
    }
    /// Everybody comes aboard again, one jump each.
    pub fn greet(&mut self, cx: &mut Context<Self>) { self.came = self.crew.iter().map(|c| (c.0.id, Instant::now())).collect(); self.wake(cx); }
    pub fn hop(&mut self, cx: &mut Context<Self>) { self.hop = Some(Instant::now()); self.hops += 1; self.wake(cx); }
    /// The water moves for a while after something happens, then rests, so an idle window costs nothing.
    fn wake(&mut self, cx: &mut Context<Self>) {
        stir(14);
        cx.notify();
        if self.beat.is_some() || calm() { return; }
        self.beat = Some(cx.spawn(async move |r, cx| loop {
            let ms = r.update(cx, |r: &mut Raft, cx| {
                cx.notify();
                let quick = r.hop.is_some_and(|h| h.elapsed() < Duration::from_millis(1900)) || r.came.iter().any(|c| c.1.elapsed() < Duration::from_millis(900));
                if quick && !calm() { 16 } else if art::moving() { 50 } else { r.beat = None; 0 }
            }).unwrap_or(0);
            if ms == 0 { break; }
            cx.background_executor().timer(Duration::from_millis(ms)).await;
        }));
    }
}
impl Render for Raft {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = th();
        let hop = self.hop.map(|h| h.elapsed().as_secs_f32()).filter(|x| *x < 1.9 && !calm());
        let up = hop.filter(|x| *x < 0.62).map_or(0., |x| (x / 0.62 * PI).sin() * 20.);
        let v = home_view();
        let n = self.crew.len().min(6);
        let face = if n > 4 { 20. } else { 24. };
        let mut crew = row().absolute().left_0().w(relative(0.9)).top(px(WATER - face - 5. + v.bob() - up)).justify_center();
        for (i, (u, words, edit)) in self.crew.iter().take(6).enumerate() {
            let came = self.came.iter().find(|x| x.0 == u.id).map(|x| (x.1.elapsed().as_secs_f32() / 0.55).min(1.)).unwrap_or(1.);
            let words = words.clone();
            crew = crew.child(div().id(i).relative().rounded_full().border_2().border_color(if *edit { c.hot } else { c.side }).when(i > 0, |d| d.ml(px(-6.))).mt(px((1. - back(came)) * -34.)).opacity(came.min(1.)).child(face_of(Some(u), face, 1.)).tooltip(tip(words, "")));
        }
        if self.crew.len() > n { crew = crew.child(div().pl(px(5.)).text_color(white()).text_size(px(11.)).child(format!("+{}", self.crew.len() - n))); }
        let fish = (self.hops % 5 == 0 && self.hops > 0).then_some(hop).flatten();
        div().id("raft").size_full().relative().overflow_hidden().font_family(SANS).on_mouse_move(cx.listener(|r, _, _, cx| if r.beat.is_none() { r.wake(cx); }))
            .child(canvas(|_, _, _| (), move |b, _, w, cx| {
                v.paint(b, up, w, cx);
                let (x, y) = (f32::from(b.left()) + f32::from(b.size.width) * 0.45, f32::from(b.top()) + WATER);
                if let Some(t) = hop && t > 0.5 { let q = (t - 0.5) / 0.7; if q < 1. { for i in 0..11 { let a = -PI * (0.1 + 0.08 * i as f32); let v = 34. + ((i * 13) % 22) as f32; drop(x + a.cos() * v * 1.5 * q * 1.4, y + a.sin() * v * q + 60. * q * q, 2.6 * (1. - q) + 0.6, rgb(0xe4fbf6).into(), w); } } }
                if let Some(t) = fish { let q = (t / 1.5).min(1.); if q < 1. { let (fx, fy) = (f32::from(b.left()) + 26. + q * 190., y + 10. - (q * PI).sin() * 50.); drop(fx, fy, 6., rgb(0xff6b35).into(), w); path(|p| { p.move_to(point(px(fx - 4.), px(fy))); p.line_to(point(px(fx - 13.), px(fy - 6.))); p.line_to(point(px(fx - 13.), px(fy + 6.))); p.close(); }, Hsla::from(rgb(0xff6b35)), w); drop(fx + 2.5, fy - 1.5, 1.2, rgb(0x1e0d05).into(), w); } }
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
    div().w_full().h(px(high)).relative().with_spring("river", SpringAnimation::new(SpringConfig::new(70., 15., 1.)).to(done).from(0f32), move |d, x| d.child(canvas(|_, _, _| (), move |b, _, w, cx| {
        let (l, t, wide) = (f32::from(b.left()), f32::from(b.top()), f32::from(b.size.width));
        if wide < if small { 13. } else { 60. } { return; }
        let (y, h) = if small { (t, 8.) } else { (t + 42., 16.) };
        round(l, y, wide, h, h / 2., c.bg3, w);
        let end = |p: f32| wide * p.clamp(0., 1.);
        if doing > 0. { round(l, y, end(x + doing).max(h), h, h / 2., c.water.opacity(0.32), w); }
        if x > 0.002 { round(l, y, end(x).max(h), h, h / 2., if x >= 0.999 { c.good } else { c.water }, w); }
        if let Some(q) = time { let bx = l + end(q).clamp(6., wide - 6.); if small { round(bx - 1., y - 2., 2., 12., 1., c.hot, w); } else { round(bx - 1., y - 20., 2., 12., 1., c.hot, w); path(|p| { p.move_to(point(px(bx - 4.), px(y - 9.))); p.line_to(point(px(bx + 4.), px(y - 9.))); p.line_to(point(px(bx + 7.), px(y + 5.))); p.line_to(point(px(bx - 7.), px(y + 5.))); p.close(); }, c.hot, w); round(bx - 6., y - 4., 12., 3., 0., white(), w); } }
        if !small { let rx = (l + end(x)).clamp(l + 26., l + wide - 26.); sea::stand(Pic::Raft, 0, point(px(rx), px(y + 5.)), 46., w, cx); }
    }).size_full()))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Scene { Calm, Bottle, Island, Net }
/// Small pictures for empty screens.
pub fn scene(k: Scene) -> impl IntoElement {
    let (pic, wide, foot) = match k { Scene::Calm => (Pic::Raft, 118., 0.80), Scene::Bottle => (Pic::Bottle, 92., 0.80), Scene::Island => (Pic::Island, 136., 0.80), Scene::Net => (Pic::Ring, 86., 0.82) };
    sea::view(View { horizon: 0.55, sun: 0.82, unit: 0.42, raft: Some((0.46, foot, wide)), pic, round: Corners::all(px(18.)), ..View::new(mood()) }).w(px(290.)).h(px(168.))
}
