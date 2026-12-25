//! What is painted rather than drawn: the seas, the raft on them, the app's mark and the faces of people without a picture.
//! The shaders for it are in tools/art.txt; the raft was rendered once and is a picture.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use gpui::{prelude::*, *};
use raftmates_core::shrink;

use crate::theme::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pic { Raft, Mark, Island, Bottle, Ring }
impl Pic {
    fn data(self) -> &'static [u8] { match self { Pic::Raft => include_bytes!("../assets/art/raft.webp"), Pic::Mark => include_bytes!("../assets/art/mark.webp"), Pic::Island => include_bytes!("../assets/art/island.webp"), Pic::Bottle => include_bytes!("../assets/art/bottle.webp"), Pic::Ring => include_bytes!("../assets/art/ring.webp") } }
    /// Height for a width of 1.
    pub fn tall(self) -> f32 { match self { Pic::Raft => 679. / 720., Pic::Mark => 344. / 300., Pic::Island => 248. / 300., Pic::Bottle => 136. / 230., Pic::Ring => 134. / 220. } }
}
/// How the light of each sea falls on things: a factor for red, green and blue, and how much of their colour is left.
const LIGHT: [([f32; 3], f32); 5] = [([1., 1., 1.], 1.), ([0.42, 0.52, 0.78], 1.), ([1.04, 0.97, 1.0], 0.95), ([1.06, 1.06, 1.04], 1.), ([0.80, 0.80, 0.78], 0.45)];

/// The picture at exactly this many pixels, in the light of a sea, ready for the screen.
fn make(p: Pic, mood: u8, wide: u32) -> Option<RenderImage> {
    let i = image::load_from_memory(p.data()).ok()?.into_rgba8();
    let small = shrink::resize(&i, wide, (wide as f32 * p.tall()).round() as u32);
    // An empty edge, so that nothing of a neighbour in the graphics memory shows when it stands between two pixels.
    let mut i = image::RgbaImage::new(small.width() + 2, small.height() + 2);
    image::imageops::replace(&mut i, &small, 1, 1);
    let (f, color) = LIGHT[mood.min(4) as usize];
    for q in i.chunks_exact_mut(4) {
        let v = [q[0] as f32, q[1] as f32, q[2] as f32];
        let lamp = mood == 1 && v[0] > 225. && v[1] > 200. && v[2] < 120.;
        let grey = v[0] * 0.3 + v[1] * 0.59 + v[2] * 0.11;
        let out = |k: usize| if lamp { v[k] } else { ((grey + (v[k] - grey) * color) * f[k]).min(255.) } as u8;
        (q[0], q[1], q[2]) = (out(2), out(1), out(0));
    }
    Some(RenderImage::new(vec![image::Frame::new(i)]))
}
type Kept = HashMap<(Pic, u8, u32), Option<Arc<RenderImage>>>;
thread_local! { static KEPT: RefCell<Kept> = RefCell::default(); }
/// The picture, once it is there: the first time somebody asks for a size, it is made on the side and the windows are drawn again.
pub fn pic(p: Pic, mood: u8, wide: f32, w: &Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = (p, mood, (wide * w.scale_factor()).round().clamp(8., 1400.) as u32);
    if let Some(i) = KEPT.with(|k| k.borrow().get(&key).cloned()) { return i; }
    KEPT.with(|k| { let mut k = k.borrow_mut(); if k.len() > 40 { k.retain(|_, v| v.is_none()); } k.insert(key, None) });
    let job = cx.background_executor().spawn(async move { make(key.0, key.1, key.2) });
    cx.spawn(async move |cx| { let i = job.await.map(Arc::new); KEPT.with(|k| k.borrow_mut().insert(key, i)); cx.update(|cx| cx.refresh_windows()); }).detach();
    None
}
/// Paints a picture `wide` across with the middle of its foot at `foot`.
pub fn stand(p: Pic, mood: u8, foot: Point<Pixels>, wide: f32, w: &mut Window, cx: &mut App) {
    if let Some(i) = pic(p, mood, wide, w, cx) { let b = Bounds::new(point(foot.x - px(wide / 2.), foot.y - px(wide * p.tall())), size(px(wide), px(wide * p.tall()))); let all = b.dilate(px(1. / w.scale_factor())); let _ = art::between_pixels(|| w.paint_image(b, all, Corners::default(), i, 0, false)); }
}

/// Like `stand`, for something that grows or shrinks: it is drawn from the smallest of these widths that is large enough.
fn stand_from(p: Pic, mood: u8, foot: Point<Pixels>, wide: f32, from: &[f32], w: &mut Window, cx: &mut App) {
    let i = from.iter().filter(|f| **f >= wide - 0.5).chain(from.iter()).find_map(|f| pic(p, mood, *f, w, cx));
    if let Some(i) = i { let k = wide / (i.size(0).width.0 as f32 - 2.) * i.size(0).width.0 as f32; let b = Bounds::new(point(foot.x - px(k / 2.), foot.y - px(wide * p.tall())), size(px(k), px(k * p.tall()))); let _ = art::between_pixels(|| w.paint_image(b, b, Corners::default(), i, 0, false)); }
}

/// A view of the sea, and where on it the raft floats: the middle of its waterline in parts of the view, and its width in pixels.
#[derive(Clone, Copy)]
pub struct View { pub mood: u8, pub horizon: f32, pub sun: f32, pub unit: f32, pub raft: Option<(f32, f32, f32)>, pub pic: Pic, pub fade: f32, pub round: Corners<Pixels>, pub light: f32, pub rise: f32, pub from: Option<[f32; 4]> }
impl View {
    pub fn new(mood: u8) -> View { View { mood, horizon: 0.56, sun: 0.8, unit: 1., raft: None, pic: Pic::Raft, fade: 0., round: Corners::default(), light: 1., rise: 1., from: None } }
    /// How far the raft is lifted by the water now.
    pub fn bob(self) -> f32 { let t = art::time(); ((t * 1.4).sin() * 3. + (t * 0.83).sin() * 1.4) * self.unit }
    /// `up` lifts the raft out of the water.
    pub fn paint(self, b: Bounds<Pixels>, up: f32, w: &mut Window, cx: &mut App) {
        let k = w.scale_factor();
        let (wide, high) = (f32::from(b.size.width), f32::from(b.size.height));
        let bob = self.bob();
        let float = self.raft.map_or([0.; 3], |(x, y, r)| [wide * x * k, (high * y + bob * 0.6) * k, r / 2. * k * (1. - up / 60.).max(0.3) * if self.pic == Pic::Raft { 1. } else { -0.96 }]);
        let sea = art::Sea { mood: self.mood, horizon: self.horizon, sun: self.sun, unit: self.unit * k, float, fade: self.fade, side: th().side, light: self.light, rise: self.rise };
        w.paint_quad(fill(b, Background::from(sea)).corner_radii(self.round));
        // The picture ends a little below the waterline, where it fades.
        if let Some((x, y, r)) = self.raft {
            let foot = b.origin + point(px(wide * x), px(high * y + if self.pic == Pic::Island { 0. } else { bob } - up + r * 0.035));
            match &self.from { Some(f) => stand_from(self.pic, self.mood, foot, r, f, w, cx), None => stand(self.pic, self.mood, foot, r, w, cx) }
        }
        // By lamplight a bright day would dazzle.
        if dark() && self.mood >= 2 { let night = |a: f32| Hsla { a, ..black() }; w.paint_quad(fill(b, linear_gradient(180., linear_color_stop(night(0.34 * (1. - self.fade / 0.36).max(0.)), 0.), linear_color_stop(night(0.34), 0.4))).corner_radii(self.round)); }
    }
}
/// A view that fills its place.
pub fn view(v: View) -> Canvas<()> { canvas(|_, _, _| (), move |b, _, w, cx| v.paint(b, 0., w, cx)) }

/// The app's mark, `s` across. Its waves move with the rest of the water.
pub fn logo(s: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, w, cx| {
        let r = px(s * 0.232);
        w.paint_quad(fill(b, art::mark(false)).corner_radii(r));
        let t = art::time();
        stand(Pic::Mark, 0, b.origin + point(px(s * 0.475), px(s * (0.855 + 0.006 * (t * 1.1).sin()))), s * 0.665, w, cx);
        w.paint_quad(fill(b, art::mark(true)).corner_radii(r));
        w.paint_quad(outline(b, white().opacity(0.14), BorderStyle::Solid).corner_radii(r));
    }).flex_none().size(px(s))
}

/// The ground of a face without a picture: a glass ball in the person's colour, no two the same.
pub fn ball(color: Hsla, seed: u32, speed: f32) -> Background {
    let turn = |h: f32, s: f32, l: f32| Hsla { h: (color.h + h).rem_euclid(1.), s: (color.s * s).min(1.), l: l.clamp(0., 1.), a: 1. }.to_rgb();
    let way = if seed & 1 == 0 { 1. } else { -1. };
    art::marble(color, turn(0.085 * way, 1.1, color.l + (1. - color.l) * 0.48), turn(-0.10 * way, 1., color.l * 0.52), (seed % 997) as f32 / 97., speed)
}

#[cfg(test)]
mod tests {
    use super::{Pic, make};
    #[test]
    fn pictures_are_what_the_code_says() {
        for p in [Pic::Raft, Pic::Mark, Pic::Island, Pic::Bottle, Pic::Ring] {
            let i = image::load_from_memory(p.data()).unwrap();
            assert!((i.height() as f32 / i.width() as f32 - p.tall()).abs() < 0.002);
            for mood in 0..5 { let r = make(p, mood, 90).unwrap(); assert_eq!(r.size(0).width.0, 92, "with its empty edge"); assert!(r.as_bytes(0).unwrap()[..92 * 4].iter().all(|b| *b == 0)); }
        }
    }
}
