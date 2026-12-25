//! How the things on a canvas are drawn: only what is in sight, and only as fine as it can be seen.

use std::{cell::{Cell, OnceCell}, rc::Rc, sync::Arc};

use raftmates_core::{board::{Curve, Item, P, Rect, What, p, thin, unpack}, link, store::Store, *};
use gpui::*;

use crate::{icons::Icon, media, theme::*, ui::draw_sign};

/// Where I look: the place at the top left corner, and how large things are.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cam { pub x: f32, pub y: f32, pub z: f32 }
impl Cam {
    pub fn to(&self, q: P) -> P { p((q.x - self.x) * self.z, (q.y - self.y) * self.z) }
    pub fn of(&self, q: P) -> P { p(q.x / self.z + self.x, q.y / self.z + self.y) }
    pub fn rect(&self, r: Rect) -> Rect { let a = self.to(p(r.x, r.y)); Rect { x: a.x, y: a.y, w: r.w * self.z, h: r.h * self.z } }
    /// What a window of this size shows.
    pub fn sight(&self, w: f32, h: f32) -> Rect { Rect { x: self.x, y: self.y, w: w / self.z, h: h / self.z } }
    /// Larger or smaller, while the place under `at` stays there.
    pub fn zoom(&self, at: P, z: f32) -> Cam { let q = self.of(at); Cam { x: q.x - at.x / z, y: q.y - at.y / z, z } }
}

/// The colours, in the order of `COLORS` in server/src/worker/mcp.ts: soft and strong by day, soft and strong at night.
pub const TONES: [([u32; 4], &str, &str); 12] = [
    ([0xffe88f, 0xc98f00, 0x5e4d14, 0xf2c53d], "Yellow", "Vàng"), ([0xffd2a8, 0xd9660b, 0x613c1c, 0xff9a4a], "Orange", "Cam"), ([0xffc3bb, 0xd23a30, 0x622b27, 0xff7f75], "Red", "Đỏ"),
    ([0xffc8df, 0xcb3a94, 0x5c2a47, 0xf486c7], "Pink", "Hồng"), ([0xdccfff, 0x7449d6, 0x413267, 0xb196ff], "Purple", "Tím"), ([0xbfdcff, 0x2674d6, 0x21406a, 0x74b5ff], "Blue", "Xanh dương"),
    ([0xb0eae4, 0x0c8a85, 0x154c48, 0x45d3c9], "Teal", "Xanh ngọc"), ([0xc0ecc1, 0x26873f, 0x234d2f, 0x64d688], "Green", "Xanh lá"), ([0xdff0a0, 0x6d8a05, 0x445116, 0xb9d840], "Lime", "Vàng chanh"),
    ([0xead4be, 0x8c5730, 0x4e3826, 0xd3a071], "Brown", "Nâu"), ([0xe0e6e4, 0x61706d, 0x36433f, 0xa3b3af], "Gray", "Xám"), ([0x263330, 0x12211f, 0xe6f0ee, 0xe6f0ee], "Black", "Đen"),
];
pub const YELLOW: u8 = 0;
pub const BLUE: u8 = 5;
fn tone(c: u8, n: usize) -> Hsla { rgb(TONES[c as usize % 12].0[n + if dark() { 2 } else { 0 }]).into() }
pub fn soft(c: u8) -> Hsla { tone(c, 0) }
pub fn strong(c: Option<u8>) -> Hsla { c.map_or(th().ink, |c| tone(c, 1)) }
/// Words on a soft colour.
fn words_on(c: Hsla) -> Hsla { if c.l > 0.5 { rgb(0x1c2926).into() } else { rgb(0xf3f8f7).into() } }
/// The usual colour of its kind.
pub fn own_tone(i: &Item) -> Option<u8> { i.c.or(match i.t { What::Note => Some(YELLOW), What::Shape => Some(BLUE), _ => None }) }
/// Body, edge and words of a note or a shape.
pub fn dress(i: &Item) -> (Hsla, Hsla, Hsla) {
    let k = own_tone(i);
    match (i.t, i.l) {
        (What::Note, _) => { let b = soft(k.unwrap_or(0)); (b, transparent_black(), words_on(b)) }
        (What::Shape, 1) => (transparent_black(), strong(k), th().ink),
        (What::Shape, 2) => { let b = strong(k); (b, b, on(b)) }
        (What::Shape, _) => { let b = soft(k.unwrap_or(BLUE)); (b, strong(k), words_on(b)) }
        (What::Pic | What::Card, _) => (th().card, th().line2, th().ink),
        _ => (transparent_black(), transparent_black(), strong(k)),
    }
}
pub fn width_of(i: &Item) -> f32 { match (i.t, &*i.k) { (What::Pen, "mark") => [16., 26., 40.][i.s.min(2) as usize], (What::Pen, _) => [3., 6., 11.][i.s.min(2) as usize], _ => [2., 4., 7.][i.s.min(2) as usize] } }
/// How long a dash is with its gap, below zero for dots.
fn dash_of(i: &Item, wide: f32) -> f32 { match i.d { 1 => (wide * 4.5).max(7.), 2 => -(wide * 2.3).max(4.), _ => 0. } }

// ---- words
pub struct Words { pub size: f32, pub lead: f32, pub lines: Vec<(SharedString, f32)>, pub tall: f32, pub wide: f32 }
/// Where in a thing its words stand: the box, and how far down in it (0 at its top, 0.5 in the middle).
pub fn word_box(i: &Item) -> (Rect, f32) {
    let r = i.rect();
    let inset = |x: f32, y: f32| Rect { x: r.x + x, y: r.y + y, w: (r.w - 2. * x).max(8.), h: (r.h - 2. * y).max(8.) };
    match i.t {
        What::Note => (inset(16., 14.), 0.),
        What::Shape => match &*i.k {
            "oval" => (inset(r.w * 0.146 + 4., r.h * 0.146 + 2.), 0.5), "diamond" => (inset(r.w * 0.25, r.h * 0.25), 0.5), "hex" => (inset(r.w * 0.14 + 4., 6.), 0.5),
            "tri" => (Rect { x: r.x + r.w * 0.25, y: r.y + r.h * 0.46, w: (r.w * 0.5).max(8.), h: (r.h * 0.5).max(8.) }, 0.5), "pill" => (inset((r.h.min(r.w) * 0.3).max(8.), 6.), 0.5), _ => (inset(12., 8.), 0.5),
        },
        _ => (r, 0.),
    }
}
pub fn side_of(i: &Item) -> f32 { [0., 0.5, 1.][i.al.min(2) as usize] }
pub fn weight_of(i: &Item) -> FontWeight { match i.t { What::Note | What::Shape => FontWeight::MEDIUM, What::Text if i.fs >= 30. => FontWeight::BOLD, _ => FontWeight::NORMAL } }
fn run(len: usize, weight: FontWeight, color: Hsla, family: &'static str) -> TextRun { TextRun { len, font: Font { weight, ..font(family) }, color, background_color: None, underline: None, strikethrough: None } }
pub const LEAD: f32 = 1.32;
/// Breaks the words into lines once, at their real size. Drawn larger or smaller, they break in the same places.
fn break_up(s: &Str, size: f32, wrap: Option<f32>, weight: FontWeight, w: &Window) -> Words {
    let mut lines = vec![];
    let text = w.text_system();
    for l in text.shape_text(SharedString::from(s.to_string()), px(size), &[run(s.len(), weight, black(), SANS)], wrap.map(|w| px(w + 0.5)), None).unwrap_or_default() {
        let mut from = (0, px(0.));
        for b in l.wrap_boundaries() { let g = &l.runs()[b.run_ix].glyphs[b.glyph_ix]; lines.push((SharedString::from(l.text[from.0..g.index].trim_end().to_string()), f32::from(g.position.x - from.1))); from = (g.index, g.position.x); }
        lines.push((SharedString::from(l.text[from.0..].to_string()), f32::from(l.width() - from.1)));
    }
    let lead = size * LEAD;
    Words { size, lead, tall: lead * lines.len() as f32, wide: lines.iter().map(|l| l.1).fold(0., f32::max), lines }
}
/// The sizes a note or a shape tries for its words, the largest that fits wins.
const FIT: [f32; 11] = [36., 31., 27., 24., 21., 18., 16., 14.5, 13., 11.5, 10.];
pub fn lay_words(i: &Item, w: &Window) -> Words {
    let (b, _) = word_box(i);
    let weight = weight_of(i);
    match i.t {
        What::Note | What::Shape if i.fs == 0. => {
            let l = if i.t == What::Shape { &FIT[4..] } else { &FIT[..] };
            // Long words that would break in the middle are a reason to go smaller, too.
            let fits = |x: &Words| x.tall <= b.h + 1. && (x.size < 14. || !x.lines.windows(2).any(|p| { let (a, b) = (&p[0].0, &p[1].0); a.chars().last().is_some_and(char::is_alphanumeric) && b.chars().next().is_some_and(char::is_alphanumeric) && !i.txt.contains(&format!("{a} ")) && !i.txt.contains(&format!("{a}\n")) }));
            let (mut lo, mut hi) = (0, l.len() - 1);
            while lo < hi { let m = (lo + hi) / 2; if fits(&break_up(&i.txt, l[m], Some(b.w), weight, w)) { hi = m; } else { lo = m + 1; } }
            break_up(&i.txt, l[lo], Some(b.w), weight, w)
        }
        What::Text => break_up(&i.txt, size_of(i), (&*i.k == "box").then_some(b.w), weight, w),
        What::Line => break_up(&i.txt, size_of(i), Some(260.), weight, w),
        _ => break_up(&i.txt, size_of(i), Some(b.w), weight, w),
    }
}
pub fn size_of(i: &Item) -> f32 { if i.fs > 0. { i.fs } else if i.t == What::Line { 14. } else { 20. } }
/// A size that letters are kept in: any while things rest, only some while they grow, so that not every picture makes new letters.
fn letters(size: f32, moving: bool) -> f32 { if !moving { return (size * 4.).round() / 4.; } let s = if size < 24. { 1. } else if size < 48. { 2. } else if size < 96. { 4. } else { 8. }; ((size / s).floor() * s).max(3.) }

// ---- a thing, ready to be drawn
pub struct Thing {
    pub item: Arc<Item>,
    /// All that it covers.
    pub r: Rect,
    pub curve: Option<Curve>,
    pub words: Rc<OnceCell<Words>>,
    /// What a pen drew, as points on the canvas: fine, and coarser and coarser for when it is small.
    pub ink: Option<Rc<[Vec<P>; 4]>>,
}
/// The points of a stroke, spread over the box it has now.
fn points(i: &Item) -> [Vec<P>; 4] {
    let l = unpack(&i.p);
    let Some(b) = Rect::all(l.iter().map(|q| Rect { x: q.x, y: q.y, w: 0., h: 0. })) else { return Default::default() };
    let (kx, ky) = (if b.w > 0.5 { i.w / b.w } else { 1. }, if b.h > 0.5 { i.h / b.h } else { 1. });
    let l: Vec<P> = l.iter().map(|q| p(i.x + (q.x - b.x) * kx, i.y + (q.y - b.y) * ky)).collect();
    let (a, b, c) = (thin(&l, 2.), thin(&l, 7.), thin(&l, 22.));
    [l, a, b, c]
}
impl Thing {
    pub fn new(item: Arc<Item>, was: Option<&Thing>, curve: Option<Curve>) -> Thing {
        let same_words = was.filter(|w| w.item.txt == item.txt && w.item.w == item.w && w.item.h == item.h && w.item.fs == item.fs && w.item.k == item.k && w.item.t == item.t);
        let ink = (item.t == What::Pen).then(|| match was { Some(w) if w.item.p == item.p && w.item.rect() == item.rect() && w.ink.is_some() => w.ink.clone().unwrap(), _ => Rc::new(points(&item)) });
        let r = match &curve { Some(c) => c.rect().grow(width_of(&item) * 3. + 10.), None if item.t == What::Pen => item.rect().grow(width_of(&item) / 2. + 1.), None => item.rect() };
        Thing { r, curve, words: same_words.map_or_else(Rc::default, |w| w.words.clone()), ink, item }
    }
    pub fn words(&self, w: &Window) -> &Words { self.words.get_or_init(|| lay_words(&self.item, w)) }
}

// ---- brushes. They take window pixels.
pub struct Brush { pub o: Point<Pixels>, pub cam: Cam, pub s: f32, /** Things are growing or shrinking right now. */ pub moving: bool, /** How many things may still get their words laid out in this picture. */ pub left: Cell<i32>, pub crowd: bool, pub pictures: bool }
impl Brush {
    pub fn at(&self, q: P) -> Point<Pixels> { let q = self.cam.to(q); point(self.o.x + px(q.x), self.o.y + px(q.y)) }
    pub fn bounds(&self, r: Rect) -> Bounds<Pixels> { Bounds::new(self.at(p(r.x, r.y)), size(px(r.w * self.cam.z), px(r.h * self.cam.z))) }
}
fn quad(b: Bounds<Pixels>, r: f32, body: impl Into<Background>, wide: f32, edge: Hsla, style: BorderStyle, w: &mut Window) { w.paint_quad(PaintQuad { bounds: b, corner_radii: Corners::all(px(r)), background: body.into(), border_widths: Edges::all(px(wide)), border_color: edge.into(), border_style: style, ..fill(b, black()) }) }
/// A line from `a` toward `c` to `b`, cut into pieces that bend gently and cover little.
#[allow(clippy::too_many_arguments)]
pub fn stroke(a: P, c: P, b: P, wide: f32, ink: Hsla, dash: f32, along: f32, seen: &Rect, w: &mut Window) -> f32 {
    let (u, v) = (c - a, b - c);
    let (lu, lv, chord) = (u.len(), v.len(), (b - a).len());
    let long = (lu + lv + chord) / 2.;
    let r = Rect::of(a, b).with(&Rect::of(c, c)).grow(wide / 2. + 1.);
    if !r.meets(seen) { return along + long; }
    let bent = lu > 0.5 && lv > 0.5 && (u.x * v.x + u.y * v.y) < 0.62 * lu * lv;
    if long > 1.5 && (bent || long > 150. && r.w.min(r.h) > 24. || long > 2400.) {
        let (l, m) = ((a + c) * 0.5, (c + b) * 0.5);
        let q = (l + m) * 0.5;
        let along = stroke(a, l, q, wide, ink, dash, along, seen, w);
        return stroke(q, m, b, wide, ink, dash, along, seen, w);
    }
    let s = w.scale_factor();
    let (x, y) = ((r.x * s).floor(), (r.y * s).floor());
    let (x2, y2) = ((r.right() * s).ceil(), (r.foot() * s).ceil());
    let t = |q: P| [q.x * s - x, q.y * s - y];
    let b2 = Bounds::new(point(px(x / s), px(y / s)), size(px((x2 - x) / s), px((y2 - y) / s)));
    w.paint_quad(fill(b2, art::stroke(ink, t(a), t(c), t(b), wide * s, dash * s, along * s)));
    along + long
}
fn window_rect(b: Bounds<Pixels>) -> Rect { Rect { x: b.origin.x.into(), y: b.origin.y.into(), w: b.size.width.into(), h: b.size.height.into() } }
fn pt(q: Point<Pixels>) -> P { p(q.x.into(), q.y.into()) }
/// A smooth line through points of the window.
pub fn scribble(l: &[P], wide: f32, ink: Hsla, seen: &Rect, w: &mut Window) {
    match l { [] => {} [a] => { stroke(*a, *a, *a, wide, ink, 0., 0., seen, w); } [a, b] => { stroke(*a, (*a + *b) * 0.5, *b, wide, ink, 0., 0., seen, w); }
        _ => { let mut from = l[0]; for n in 1..l.len() - 1 { let to = if n + 2 == l.len() { l[n + 1] } else { (l[n] + l[n + 1]) * 0.5 }; stroke(from, l[n], to, wide, ink, 0., 0., seen, w); from = to; } }
    }
}
/// The same as one see-through piece, so that it does not get darker where it crosses itself.
pub fn marker(l: &[P], wide: f32, ink: Hsla, w: &mut Window) {
    let Some(first) = l.first() else { return };
    let at = |q: P| point(px(q.x), px(q.y));
    let mut b = PathBuilder::stroke(px(wide)).with_style(PathStyle::Stroke(StrokeOptions { line_width: wide, line_cap: LineCap::Round, line_join: LineJoin::Round, miter_limit: 4. }));
    b.move_to(at(*first));
    if l.len() == 1 { b.line_to(at(*first + p(0.1, 0.))); }
    for n in 1..l.len().saturating_sub(1) { b.curve_to(at((l[n] + l[n + 1]) * 0.5), at(l[n])); }
    if l.len() > 1 { b.line_to(at(l[l.len() - 1])); }
    if let Ok(x) = b.build() { w.paint_path(x, ink); }
}
/// The tip of an arrow.
fn tip(at: P, way: P, size: f32, wide: f32, ink: Hsla, seen: &Rect, w: &mut Window) {
    for k in [0.5f32, -0.5] { let q = at - way * size + way.side() * (size * k * 1.15); stroke(at, (at + q) * 0.5, q, wide, ink, 0., 0., seen, w); }
}
pub fn ground(b: Bounds<Pixels>, cam: &Cam, w: &mut Window) {
    let c = th();
    let s = w.scale_factor();
    let mut step = 24. * cam.z;
    while step < 15. { step *= 4.; }
    let first = p(-(cam.x * cam.z).rem_euclid(step), -(cam.y * cam.z).rem_euclid(step));
    w.paint_quad(fill(b, if c.dark { c.bg } else { c.bg2 }));
    w.paint_quad(fill(b, art::dots(c.line2.opacity(if c.dark { 0.75 } else { 0.95 }), [first.x * s, first.y * s], step * s, (cam.z.clamp(0.7, 1.4)) * s * 0.95)));
}

impl Brush {
    fn text(&self, words: &Words, b: Rect, side: f32, down: f32, weight: FontWeight, ink: Hsla, w: &mut Window, cx: &mut App) {
        let z = self.cam.z;
        let real = words.size * z;
        let at = self.at(p(b.x, b.y + ((b.h - words.tall) * down).max(0.)));
        let (wide, lead) = (b.w * z, words.lead * z);
        let view = w.content_mask().bounds;
        for (n, (l, long)) in words.lines.iter().enumerate() {
            let y = at.y + px(n as f32 * lead);
            if y > view.bottom() { break; }
            if l.is_empty() || y + px(lead) < view.top() { continue; }
            if real < 3.4 {
                // Too small to read: a bar stands for a line.
                if real < 0.9 { continue; }
                let long = (long * z).min(wide);
                w.paint_quad(fill(Bounds::new(point(at.x + px((wide - long) * side), y + px(lead * 0.28)), size(px(long), px((lead * 0.42).max(0.6)))), ink.opacity(0.34)).corner_radii(px(lead * 0.2)));
                continue;
            }
            let line = w.text_system().shape_line(l.clone(), px(letters(real, self.moving)), &[run(l.len(), weight, ink, SANS)], None);
            let x = at.x + px((wide - f32::from(line.width())) * side);
            let _ = line.paint(point(x, y), px(lead), TextAlign::Left, None, w, cx);
        }
    }
    fn one(&self, s: &str, size: f32, weight: FontWeight, ink: Hsla, family: &'static str, at: Point<Pixels>, most: f32, w: &mut Window, cx: &mut App) -> f32 {
        if size < 2.6 { w.paint_quad(fill(Bounds::new(at + point(px(0.), px(size * 0.4)), gpui::size(px((s.chars().count() as f32 * size * 0.5).min(most)), px(size * 0.5))), ink.opacity(0.3))); return 0.; }
        let size = letters(size, self.moving);
        let mut s = s.to_string();
        let shape = |s: &str, w: &Window| w.text_system().shape_line(SharedString::from(s.to_string()), px(size), &[run(s.len(), weight, ink, family)], None);
        let mut l = shape(&s, w);
        if f32::from(l.width()) > most {
            let end = l.closest_index_for_x(px((most - size * 0.8).max(0.)));
            s.truncate((0..=end.min(s.len())).rev().find(|n| s.is_char_boundary(*n)).unwrap_or(0));
            s = format!("{}…", s.trim_end());
            l = shape(&s, w);
        }
        let _ = l.paint(at, px(size * 1.35), TextAlign::Left, None, w, cx);
        l.width().into()
    }
    /// Draws one thing. `editing` leaves its words to the field that lies over it.
    pub fn thing(&self, x: &Thing, editing: bool, s: &Store, w: &mut Window, cx: &mut App) {
        let (i, z, c) = (&*x.item, self.cam.z, th());
        let seen = window_rect(w.content_mask().bounds);
        let b = self.bounds(i.rect());
        let (body, edge, ink) = dress(i);
        let near = !self.crowd && z * i.w.abs() > 40.;
        match i.t {
            What::Note => {
                if near { w.paint_drop_shadows(b, Corners::all(px(3. * z)), &[BoxShadow { color: black().opacity(if c.dark { 0.34 } else { 0.13 }), offset: point(px(0.), px(3. * z.min(1.5))), blur_radius: px(9. * z.min(1.5)), spread_radius: px(-1.), inset: false }]); }
                w.paint_quad(fill(b, body).corner_radii(px((3. * z).min(5.))));
            }
            What::Shape => {
                let wide = (width_of(i) * z).max(0.8);
                match &*i.k {
                    "oval" | "diamond" | "tri" | "hex" => {
                        let k = match &*i.k { "oval" => 0, "diamond" => 1, "tri" => 2, _ => 3 };
                        let s = self.s;
                        w.paint_quad(fill(b, art::shape(k, body, edge, wide * s, 9. * z * s, dash_of(i, wide) * s)));
                    }
                    k => { let r = if k == "pill" { (i.h.min(i.w) * z) / 2. } else { (9. * z).min(i.h.min(i.w) * z / 2.) }; quad(b, r, body, wide, edge, if i.d == 0 { BorderStyle::Solid } else { BorderStyle::Dashed }, w); }
                }
            }
            What::Frame => {
                let e = i.c.map_or(c.line2, |k| strong(Some(k)).opacity(0.75));
                let inside = i.c.map_or(c.card, |k| c.card.blend(soft(k).opacity(0.28)));
                quad(b, (10. * z).min(12.), inside, 1.2, e, BorderStyle::Solid, w);
                if !editing && f32::from(b.size.width) > 26. {
                    let name = if i.txt.is_empty() { t("Frame", "Khung") } else { &i.txt };
                    self.one(name, 13., FontWeight::SEMIBOLD, i.c.map_or(c.ink2, |k| strong(Some(k))), SANS, point(b.left() + px(2.), b.top() - px(22.)), f32::from(b.size.width) - 4., w, cx);
                }
            }
            What::Line => if let Some(l) = &x.curve {
                let wide = (width_of(i) * z).max(0.9);
                let ink = strong(i.c);
                let (a, e) = (pt(self.at(l.a)), pt(self.at(l.b)));
                let draw = |l: &Curve, along: f32, w: &mut Window| stroke(pt(self.at(l.a)), pt(self.at(l.c)), pt(self.at(l.b)), wide, ink, dash_of(i, wide), along, &seen, w);
                let said = !i.txt.is_empty() && !editing && size_of(i) * z > 2.5;
                if said {
                    // The line leaves room for its words.
                    let (words, d, long) = (x.words(w), l.way(0.5), (l.b - l.a).len().max((l.c - l.a).len() + (l.b - l.c).len()).max(1.));
                    let half = ((words.wide / 2. + 7.) / d.x.abs().max(0.001)).min((words.tall / 2. + 3.) / d.y.abs().max(0.001)) / long;
                    if half < 0.5 { let along = draw(&l.part(0., 0.5 - half), 0., w); draw(&l.part(0.5 + half, 1.), along, w); }
                } else { draw(l, 0., w); }
                let head = (width_of(i) * 2.2 + 8.) * z;
                if head > 2.5 { if i.e & 2 != 0 { tip(e, l.way(1.), head, wide, ink, &seen, w); } if i.e & 1 != 0 { tip(a, l.way(0.) * -1., head, wide, ink, &seen, w); } }
                if said {
                    let words = x.words(w);
                    let m = l.at(0.5);
                    let r = Rect { x: m.x - words.wide / 2. - 6., y: m.y - words.tall / 2. - 2., w: words.wide + 12., h: words.tall + 4. };
                    self.text(words, Rect { x: r.x + 6., y: r.y + 2., w: words.wide + 0.5, h: words.tall }, 0.5, 0., weight_of(i), ink, w, cx);
                }
            },
            What::Pen => if let Some(l) = &x.ink {
                let l: Vec<P> = l[if z > 0.45 { 0 } else if z > 0.15 { 1 } else if z > 0.05 { 2 } else { 3 }].iter().map(|q| pt(self.at(*q))).collect();
                let wide = (width_of(i) * z).max(0.7);
                if &*i.k == "mark" { let ink = mark_ink(i.c); if wide > 3. && !self.crowd { marker(&l, wide, ink, w); } else { w.paint_layer(|w| scribble(&l, wide, ink, &seen, w)); } } else { w.paint_layer(|w| scribble(&l, wide, strong(i.c), &seen, w)); }
            },
            What::Pic => {
                let r = (6. * z).min(8.);
                let pic = i.f.filter(|_| self.pictures).and_then(|f| media::sized(f, f32::from(b.size.width).max(b.size.height.into()) * self.s, s.files.get(&f).map(|f| &**f)));
                match pic { Some(pic) => { let _ = w.paint_image(b, b, Corners::all(px(r)), pic, 0, false); } None => quad(b, r, c.bg3, 0., c.line, BorderStyle::Solid, w) }
            }
            What::Card => self.card(i, b, s, w, cx),
            What::Text => {}
        }
        if !matches!(i.t, What::Note | What::Shape | What::Text) || i.txt.is_empty() || editing { return; }
        if i.t == What::Note && let Some(u) = only_link(&i.txt) { return self.link(i, u, b, ink, w, cx); }
        let (mut r, down) = word_box(i);
        if x.words.get().is_none() {
            // Not laid out yet, and too small to read or too many at once: bars until there is time.
            let real = if i.fs > 0. { i.fs } else { 18. } * z;
            if real < 3.4 || self.left.get() <= 0 {
                if real >= 3.4 { self.left.set(-1); }
                if real > 1.2 { let (lead, n) = (22. * z, (i.txt.chars().count() as f32 * 9. / r.w).ceil().clamp(1., (r.h / 22.).max(1.)) as i32); let o = self.at(p(r.x, r.y + (r.h - n as f32 * 22.).max(0.) * down)); for k in 0..n { w.paint_quad(fill(Bounds::new(point(o.x, o.y + px(k as f32 * lead + lead * 0.25)), size(px(r.w * z * if k + 1 == n { 0.6 } else { 0.95 }), px((lead * 0.42).max(0.6)))), ink.opacity(0.3))); } }
                return;
            }
            self.left.set(self.left.get() - 1);
        }
        let words = x.words(w);
        if i.t == What::Text { r.w = r.w.max(words.wide); return self.text(words, r, side_of(i), down, weight_of(i), strong(i.c), w, cx); }
        // Words that do not fit are cut off at the edge.
        if words.tall > r.h + 2. { w.with_content_mask(Some(ContentMask { bounds: b }), |w| self.text(words, r, side_of(i), down, weight_of(i), ink, w, cx)); } else { self.text(words, r, side_of(i), down, weight_of(i), ink, w, cx); }
    }
    /// A note that holds one address: the sign of the site, what the page is called, and where it is.
    fn link(&self, i: &Item, url: &str, b: Bounds<Pixels>, ink: Hsla, w: &mut Window, cx: &mut App) {
        let z = self.cam.z;
        if z < 0.12 { return; }
        let at = |x: f32, y: f32| point(b.left() + px(x * z), b.top() + px(y * z));
        let wide = i.w - 32.;
        let (mark, family) = match link::brand(url).filter(|b| b.mark != '\0') { Some(b) => (b.mark, crate::links::BRANDS), None => (Icon::GLOBE.0, ICONS) };
        self.one(&mark.to_string(), 26. * z, FontWeight::NORMAL, ink, family, at(16., 16.), 40. * z, w, cx);
        let name = crate::links::name_of(url);
        let where_ = link::short(url);
        let known = name.is_some();
        let thing: Str = name.unwrap_or_else(|| where_.clone().into());
        if z < 0.24 { w.paint_quad(fill(Bounds::new(at(16., 58.), size(px(wide * z * 0.8), px(7. * z))), ink.opacity(0.4))); return; }
        let foot = if known && i.h > 120. { 26. } else { 0. };
        CARDS.with(|m| {
            let mut m = m.borrow_mut();
            if m.len() > 1500 { m.clear(); }
            let new = |w: &Window| (thing.clone(), break_up(&thing, 16., Some(wide), FontWeight::SEMIBOLD, w));
            let words = m.entry((i.i, (i.w * 10.) as i32)).or_insert_with(|| new(w));
            if words.0 != thing { *words = new(w); }
            let r = Rect { x: i.x + 16., y: i.y + 54., w: wide, h: (i.h - 66. - foot).max(0.) };
            w.with_content_mask(Some(ContentMask { bounds: self.bounds(r) }), |w| self.text(&words.1, r, 0., 0., FontWeight::SEMIBOLD, ink, w, cx));
        });
        if foot > 0. { self.one(&where_, 11.5 * z, FontWeight::MEDIUM, ink.opacity(0.6), SANS, at(16., i.h - 28.), wide * z, w, cx); }
    }
    /// An issue or a page, as a card that is always up to date.
    fn card(&self, i: &Item, b: Bounds<Pixels>, s: &Store, w: &mut Window, cx: &mut App) {
        let (c, z) = (th(), self.cam.z);
        if !self.crowd && z > 0.3 { w.paint_drop_shadows(b, Corners::all(px(10. * z)), &[BoxShadow { color: black().opacity(if c.dark { 0.3 } else { 0.08 }), offset: point(px(0.), px(2. * z)), blur_radius: px(7. * z), spread_radius: px(0.), inset: false }]); }
        quad(b, (10. * z).min(14.), c.card, 1., c.line2, BorderStyle::Solid, w);
        let at = |x: f32, y: f32| point(b.left() + px(x * z), b.top() + px(y * z));
        let wide = f32::from(b.size.width);
        // From far away there is nothing to read on it.
        if z < 0.12 { return; }
        if z < 0.24 { for (y, k) in [(17., 0.4), (42., 0.8)] { w.paint_quad(fill(Bounds::new(at(14., y), size(px((wide - 28. * z) * k), px(7. * z))), c.ink3.opacity(0.4))); } return; }
        let issue = i.r.and_then(|r| s.issues.get(&r));
        let page = i.r.and_then(|r| s.pages.get(&r));
        let (title, key) = match (issue, page) { (Some(x), _) => (x.title.to_string(), s.issue_key(x)), (_, Some(p)) => (act::page_name(&p.title), if p.kind == PageKind::Board { "Canvas" } else { t("Document", "Tài liệu") }.into()), _ => (t("No longer here", "Không còn nữa").into(), String::new()) };
        if let Some(x) = issue && let Some(st) = s.statuses.get(&x.status_id) { let g = 15. * z; draw_sign(st.kind, hex(&st.color), crate::ui::step_part(s, st), g, 9., Bounds::new(at(13., 12.), size(px(g), px(g))), w); }
        else { self.one("◆", 11. * z, FontWeight::NORMAL, c.water, SANS, at(14., 12.), 20. * z, w, cx); }
        self.one(&key, 11.5 * z, FontWeight::MEDIUM, c.ink3, SANS, at(35., 11.5), wide - 80. * z, w, cx);
        if let Some(u) = issue.and_then(|x| x.assignee_id).and_then(|u| s.users.get(&u)) {
            let d = 20. * z;
            let f = Bounds::new(point(b.right() - px(d + 11. * z), b.top() + px(9.5 * z)), size(px(d), px(d)));
            match u.avatar_id.and_then(media::picture) { Some(pic) => { let _ = w.paint_image(f, f, Corners::all(px(d / 2.)), pic, 0, false); }
                None => { let k = hex(&u.color); w.paint_quad(fill(f, k).corner_radii(px(d / 2.))); let l = text::initials(&u.name); if d > 9. { let sz = letters(8.6 * z, self.moving); let line = w.text_system().shape_line(l.clone().into(), px(sz), &[run(l.len(), FontWeight::BOLD, on(k), SANS)], None); let _ = line.paint(point(f.center().x - line.width() / 2., f.origin.y), px(d), TextAlign::Left, None, w, cx); } } }
        }
        let done = issue.is_some_and(|x| s.kind_of(x) == StatusType::Canceled);
        let thing: Str = title.into();
        CARDS.with(|m| {
            let mut m = m.borrow_mut();
            if m.len() > 1500 { m.clear(); }
            let words = m.entry((i.i, (i.w * 10.) as i32)).or_insert_with(|| (thing.clone(), break_up(&thing, 14., Some(i.w - 27.), FontWeight::MEDIUM, w)));
            if words.0 != thing { *words = (thing.clone(), break_up(&thing, 14., Some(i.w - 27.), FontWeight::MEDIUM, w)); }
            let r = Rect { x: i.x + 13.5, y: i.y + 35., w: i.w - 27., h: i.h - 40. };
            w.with_content_mask(Some(ContentMask { bounds: self.bounds(r) }), |w| self.text(&words.1, r, 0., 0., FontWeight::MEDIUM, if done { c.ink3 } else { c.ink }, w, cx));
        });
    }
}
/// The address, when a text is nothing else.
pub fn only_link(s: &str) -> Option<&str> { let s = s.trim(); (s.len() < 2000 && (s.starts_with("https://") || s.starts_with("http://")) && !s.contains(char::is_whitespace)).then_some(s) }
type Laid = std::collections::HashMap<(raftmates_core::board::Key, i32), (Str, Words)>;
thread_local! { static CARDS: std::cell::RefCell<Laid> = std::cell::RefCell::default(); }
/// The colour of a marker: bright, and light enough to read what lies under it.
pub fn mark_ink(c: Option<u8>) -> Hsla {
    const INKS: [u32; 12] = [0xffd21f, 0xff9a2e, 0xff6b5e, 0xff6fb8, 0xa37bff, 0x4da3ff, 0x2fd0c5, 0x4fce6a, 0xb6e02a, 0xc08a55, 0x9aa8a5, 0x5b6a67];
    Hsla::from(rgb(INKS[c.unwrap_or(YELLOW) as usize % 12])).opacity(if dark() { 0.36 } else { 0.5 })
}
/// How large the card of an issue is.
pub const CARD: (f32, f32) = (260., 84.);
