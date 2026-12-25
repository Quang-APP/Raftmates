//! The small parts every screen is made of.

use std::{cell::RefCell, collections::HashMap, f32::consts::PI, time::Duration};

use raftmates_core::*;
use gpui::{prelude::*, *};

use crate::{icons::Icon, motion, theme::*};

pub const FAST: Duration = Duration::from_millis(150);
pub const SLOW: Duration = Duration::from_millis(280);

pub fn anim(d: Duration) -> Animation { Animation::new(if calm() { Duration::from_millis(1) } else { d }) }

pub fn row() -> Div { div().flex().flex_row().items_center() }
pub fn col() -> Div { div().flex().flex_col() }
pub fn ic(i: Icon, size: f32) -> Div { div().flex_none().font_family(ICONS).font_weight(FontWeight::NORMAL).text_size(px(size)).line_height(px(size)).size(px(size)).child(crate::motion::icon(i, size)) }
/// One line that ends in … when there is no room.
pub fn line(s: impl Into<SharedString>) -> Div { div().min_w_0().truncate().child(s.into()) }

// ---- where things are on screen, so menus open beside what was pressed
thread_local! { static SPOTS: RefCell<HashMap<SharedString, Bounds<Pixels>>> = RefCell::default(); }
pub fn spot(name: impl Into<SharedString>) -> impl IntoElement {
    let name = name.into();
    canvas(move |b, _, _| { SPOTS.with(|s| s.borrow_mut().insert(name, b)); }, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}
pub fn spot_of(name: &str) -> Option<Bounds<Pixels>> { SPOTS.with(|s| s.borrow().get(name).copied()) }
pub fn clear_spots() { SPOTS.with(|s| s.borrow_mut().clear()); }

// ---- tooltips
pub struct Tip { text: SharedString, key: SharedString }
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = th();
        div().pt(px(4.)).child(
            row().gap(px(8.)).px(px(9.)).py(px(5.)).rounded(px(7.)).bg(if c.dark { c.bg3 } else { c.ink }).text_color(if c.dark { c.ink } else { white() }).font_family(SANS).text_size(px(12.)).line_height(px(16.)).max_w(px(320.)).shadow_md()
                .child(div().min_w_0().child(self.text.clone())).when(!self.key.is_empty(), |d| d.child(div().flex_none().font_family(MONO).text_size(px(10.5)).opacity(0.7).child(self.key.clone()))),
        ).with_animation("tip", anim(FAST), |d, x| d.opacity(out(x)))
    }
}
pub fn tip(text: impl Into<SharedString>, key: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (text, key) = (text.into(), key.into());
    move |_, cx| cx.new(|_| Tip { text: text.clone(), key: key.clone() }).into()
}

// ---- buttons
#[derive(Clone, Copy, PartialEq)]
pub enum Look { /** The one thing to press. */ Main, Plain, Quiet, Bad }
pub fn btn(name: impl Into<ElementId>, look: Look) -> Stateful<Div> {
    let c = th();
    let (bg, over, ink, edge) = match look {
        Look::Main => (c.hot, c.hot2, c.on_hot, c.hot),
        Look::Plain => (c.card, c.bg2, c.ink, c.line2),
        Look::Quiet => (transparent_black(), c.bg3, c.ink2, transparent_black()),
        Look::Bad => (c.bad_soft, c.bad.opacity(0.22), c.bad, transparent_black()),
    };
    row().id(name).flex_none().justify_center().gap(px(6.)).h(px(32.)).px(px(13.)).rounded(px(8.)).border_1().border_color(edge).bg(bg).text_color(ink).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).whitespace_nowrap().cursor_pointer()
        .hover(move |s| s.bg(over)).active(|s| s.opacity(0.82)).focus_visible(move |s| s.border_color(c.water)).tab_index(0)
}
pub fn icon_btn(name: impl Into<ElementId>, i: Icon, text: impl Into<SharedString>, key: &'static str) -> Stateful<Div> {
    let (c, id) = (th(), name.into());
    row().id(id).relative().flex_none().justify_center().size(px(28.)).rounded(px(7.)).text_color(c.ink2).cursor_pointer().hover(move |s| s.bg(c.bg3).text_color(c.ink)).active(|s| s.opacity(0.7)).focus_visible(move |s| s.border_1().border_color(c.water))
        .tab_index(0).tooltip(tip(text, key)).child(ic(i, 16.))
}
/// A small button that shows a value and opens a picker.
pub fn chip(name: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let c = th();
    row().id(name).relative().flex_none().max_w(px(230.)).gap(px(6.)).h(px(26.)).px(px(8.)).rounded(px(7.)).border_1().border_color(c.line).bg(c.card).text_size(px(12.5)).text_color(if on { c.ink } else { c.ink3 }).cursor_pointer()
        .hover(move |s| s.border_color(c.line2).bg(c.bg2)).focus_visible(move |s| s.border_color(c.water)).tab_index(0)
}
pub fn keycap(s: impl Into<SharedString>) -> Div { let c = th(); row().flex_none().justify_center().min_w(px(19.)).h(px(18.)).px(px(5.)).rounded(px(5.)).border_1().border_b_2().border_color(c.line2).bg(c.bg2).font_family(MONO).text_size(px(10.5)).text_color(c.ink2).child(s.into()) }
pub fn keys(s: &str) -> Div { let mut d = row().gap(px(3.)); for k in s.split(' ') { d = d.child(keycap(k.to_string())); } d }
pub fn toggle(name: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let c = th();
    let name = name.into();
    div().id(name.clone()).flex_none().w(px(36.)).h(px(21.)).rounded_full().p(px(2.5)).bg(if on { c.water } else { c.line2 }).cursor_pointer().tab_index(0).focus_visible(move |s| s.border_1().border_color(c.hot))
        .child(div().size(px(16.)).rounded_full().bg(white()).shadow_sm().with_spring(ElementId::from((name, "knob")), SpringAnimation::new(SpringConfig::new(520., 30., 1.)).to(if on { 15f32 } else { 0. }), |d, x| d.ml(px(x))))
}
pub fn check(name: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let c = th();
    row().id(name).flex_none().justify_center().size(px(16.)).rounded(px(5.)).border_1().border_color(if on { c.water } else { c.line2 }).bg(if on { c.water } else { transparent_black() }).text_color(if c.dark { c.bg } else { white() }).cursor_pointer().hover(move |s| s.border_color(c.water)).when(on, |d| d.child(ic(Icon::CHECK_BOLD, 10.)))
}
/// Two to five choices side by side.
pub fn segment(name: &'static str) -> Stateful<Div> { let c = th(); row().id(name).flex_none().p(px(2.)).gap(px(2.)).rounded(px(9.)).bg(c.bg3) }
pub fn segment_item(name: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let c = th();
    row().id(name).justify_center().gap(px(6.)).h(px(26.)).px(px(11.)).rounded(px(7.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(if on { c.ink } else { c.ink2 }).cursor_pointer().tab_index(0).when(on, |d| d.bg(if c.dark { c.line2 } else { c.card }).shadow_sm()).when(!on, |d| d.hover(move |s| s.text_color(c.ink)))
}
pub fn small_title(s: impl Into<SharedString>) -> Div { let c = th(); div().text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(c.ink3).child(s.into()) }
pub fn count(n: usize) -> Div { div().flex_none().text_size(px(12.)).text_color(th().ink3).child(n.to_string()) }
pub fn dot(c: Hsla, size: f32) -> Div { div().flex_none().size(px(size)).rounded_full().bg(c) }

// ---- people
pub fn avatar(u: Option<&User>, size: f32) -> Div { face_of(u, size, 0.6) }
/// `speed` is how lively the colours in a face without a picture flow.
pub fn face_of(u: Option<&User>, size: f32, speed: f32) -> Div {
    let c = th();
    let d = row().flex_none().justify_center().size(px(size)).rounded_full().overflow_hidden();
    let Some(u) = u else { return d.text_color(c.ink3).child(ic(Icon::USER_CIRCLE_DASHED, size)) };
    let bg = hex(&u.color);
    let d = d.text_color(on(bg)).text_size(px((size * 0.42).max(7.5))).line_height(px(size)).font_weight(FontWeight::BOLD).when(!u.active, |d| d.opacity(0.5));
    match u.avatar_id.and_then(crate::media::picture) {
        Some(i) => d.bg(bg).child(img(i).size(px(size)).rounded_full().object_fit(ObjectFit::Cover)),
        None => d.bg(crate::sea::ball(bg, seed_of(&u.id.to_string()), if u.active { speed } else { 0. })).child(SharedString::from(text::initials(&u.name))),
    }
}
fn seed_of(s: &str) -> u32 { s.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619)) >> 8 }
pub fn faces(users: &[std::sync::Arc<User>], size: f32, max: usize) -> Div {
    let c = th();
    let mut d = row();
    for (i, u) in users.iter().take(max).enumerate() { d = d.child(div().rounded_full().border_2().border_color(c.bg).when(i > 0, |d| d.ml(px(-size * 0.35))).child(avatar(Some(u), size))); }
    d.when(users.len() > max, |d| d.child(div().pl(px(4.)).text_size(px(11.)).text_color(c.ink3).child(format!("+{}", users.len() - max))))
}

// ---- drawn glyphs
pub fn paint_arc(b: Bounds<Pixels>, radius: f32, from: f32, to: f32, width: f32, color: Hsla, window: &mut Window) {
    if (to - from).abs() < 0.01 || width <= 0. { return; }
    let (mid, r) = (b.center(), px(radius));
    let at = |a: f32| point(mid.x + r * a.sin(), mid.y - r * a.cos());
    let mut p = PathBuilder::stroke(px(width));
    p.move_to(at(from));
    let steps = ((to - from).abs() / (PI / 2.) + 1.) as usize;
    for i in 1..=steps { p.arc_to(point(r, r), px(0.), false, true, at(from + (to - from) * i as f32 / steps as f32)); }
    if let Ok(p) = p.build() { window.paint_path(p, color); }
}
/// How far along a step is among the started ones, 0 to 1.
pub fn step_part(s: &raftmates_core::store::Store, st: &Status) -> f32 {
    let v: Vec<_> = query::statuses(s).into_iter().filter(|x| x.kind == StatusType::Started).collect();
    (v.iter().position(|x| x.id == st.id).unwrap_or(0) + 1) as f32 / (v.len() + 1) as f32
}
/// The sign of a step. When its button is touched it moves: a circle draws itself, what is under way fills up, a check is written.
pub fn status_glyph(kind: StatusType, color: Hsla, part: f32, size: f32) -> AnyElement { sign(kind, color, part, size, None) }
fn sign(kind: StatusType, color: Hsla, part: f32, size: f32, since: Option<std::time::Instant>) -> AnyElement {
    motion::live("sign", size, SIGN, since, move |t, b, w| draw_sign(kind, color, part, size, t, b, w)).into_any_element()
}
/// How long a sign moves.
const SIGN: f32 = 0.62;
/// The sign `t` seconds after it was touched.
pub fn draw_sign(kind: StatusType, color: Hsla, part: f32, size: f32, t: f32, b: Bounds<Pixels>, w: &mut Window) {
    const T: f32 = SIGN;
    let (r, u, mid) = (size / 2. - size * 0.095, size / 16., b.center());
    let part_of = |from: f32, long: f32| { let x = ((t - from) / long).clamp(0., 1.); 1. - (1. - x).powi(3) };
    let disc = |r: f32, w: &mut Window| w.paint_quad(fill(Bounds::centered_at(mid, gpui::size(px(r * 2.), px(r * 2.))), color).corner_radii(px(r)));
    let line = |pts: &[(f32, f32)], much: f32, ink: Hsla, w: &mut Window| motion::line(&pts.iter().map(|p| point(mid.x + px(p.0 * u), mid.y + px(p.1 * u))).collect::<Vec<_>>(), much, 1.7 * u, ink, w);
    let ink = if th().dark { on(color) } else { white() };
    match kind {
        StatusType::Backlog => { let turned = part_of(0., T) * PI / 2.; for i in 0..8 { let a = i as f32 * PI / 4. + turned; paint_arc(b, r, a, a + PI / 6.5, 1.55 * u, color, w); } }
        StatusType::Todo => { if t < T { paint_arc(b, r, 0., 2. * PI, 1.6 * u, color.opacity(0.25), w); } paint_arc(b, r, 0., 2. * PI * part_of(0., T), 1.6 * u, color, w); }
        StatusType::Started => { paint_arc(b, r, 0., 2. * PI, 1.6 * u, color, w); paint_pie(b, r - 2.1 * u, part * part_of(0., T), color, w); }
        StatusType::Triage => {
            disc(r + 0.8 * u, w);
            let far = (t / T * PI).sin() * 1.5;
            line(&[(-1. - far, -2.4), (-3.4 - far, 0.), (-1. - far, 2.4)], 1., ink, w); line(&[(1. + far, -2.4), (3.4 + far, 0.), (1. + far, 2.4)], 1., ink, w);
        }
        StatusType::Done => {
            let x = part_of(0., 0.3);
            disc((r + 0.8 * u) * (0.72 + 0.28 * x + 0.10 * (x * PI).sin()), w);
            if t < T { let x = part_of(0.12, T - 0.12); paint_arc(b, r + (0.8 + 2.4 * x) * u, 0., 2. * PI, 1.2 * u * (1. - x), color.opacity(0.6 * (1. - x)), w); }
            line(&[(-3.3, 0.2), (-1.1, 2.5), (3.4, -2.3)], part_of(0.14, 0.34), ink, w);
        }
        StatusType::Canceled => {
            disc(r + 0.8 * u, w);
            line(&[(-2.4, -2.4), (2.4, 2.4)], part_of(0.04, 0.26), ink, w); line(&[(2.4, -2.4), (-2.4, 2.4)], part_of(0.2, 0.26), ink, w);
        }
    }
}
fn paint_pie(b: Bounds<Pixels>, radius: f32, part: f32, color: Hsla, window: &mut Window) {
    if part <= 0.01 || radius <= 0. { return; }
    let (mid, r) = (b.center(), px(radius));
    if part > 0.995 { return window.paint_quad(fill(Bounds::centered_at(mid, gpui::size(r * 2., r * 2.)), color).corner_radii(r)); }
    let at = |a: f32| point(mid.x + r * a.sin(), mid.y - r * a.cos());
    let mut p = PathBuilder::fill();
    p.move_to(mid); p.line_to(at(0.));
    let n = (part * 4.).ceil() as usize;
    for i in 1..=n { p.arc_to(point(r, r), px(0.), false, true, at(2. * PI * part * i as f32 / n as f32)); }
    p.close();
    if let Ok(p) = p.build() { window.paint_path(p, color); }
}
pub fn status_of(s: &raftmates_core::store::Store, id: Id, size: f32) -> AnyElement {
    match s.statuses.get(&id) { Some(st) => status_glyph(st.kind, hex(&st.color), step_part(s, st), size), None => status_glyph(StatusType::Backlog, th().ink3, 0., size) }
}
thread_local! { static STEPS: RefCell<HashMap<Id, (Id, Option<std::time::Instant>)>> = RefCell::default(); }
/// The sign of an issue's step, which moves by itself when the step has just changed.
pub fn status_at(s: &raftmates_core::store::Store, i: &Issue, size: f32) -> AnyElement {
    let Some(st) = s.statuses.get(&i.status_id) else { return status_of(s, i.status_id, size) };
    let since = STEPS.with(|m| {
        let mut m = m.borrow_mut();
        let e = m.entry(i.id).or_insert((st.id, None));
        if e.0 != st.id { *e = (st.id, Some(std::time::Instant::now())); }
        e.1
    });
    sign(st.kind, hex(&st.color), step_part(s, st), size, since)
}
pub fn priority_glyph(p: u8, size: f32) -> AnyElement {
    let c = th();
    if p == 1 { return row().flex_none().justify_center().size(px(size)).rounded(px(size * 0.25)).bg(c.hot).text_color(c.on_hot).font_weight(FontWeight::BOLD).text_size(px(size * 0.72)).line_height(px(size)).child("!").into_any_element(); }
    canvas(|_, _, _| (), move |b, _, w, _| {
        let u = size / 14.;
        for i in 0..3 {
            let (h, on) = (if p == 0 { 1.8 } else { 4. + i as f32 * 3.6 }, p != 0 && i < 5 - p as i32);
            let y = if p == 0 { b.center().y - px(0.9 * u) } else { b.bottom() - px((h + 1.2) * u) };
            w.paint_quad(fill(Bounds::new(point(b.left() + px((1. + i as f32 * 4.4) * u), y), gpui::size(px(3. * u), px(h * u))), if on { c.ink2 } else { c.line2 }).corner_radii(px(u)));
        }
    }).flex_none().size(px(size)).into_any_element()
}
pub fn ring(part: f32, size: f32, color: Hsla) -> impl IntoElement {
    let c = th();
    canvas(|_, _, _| (), move |b, _, w, _| { paint_arc(b, size / 2. - 1.5, 0., 2. * PI, 2., c.line2, w); if part > 0.0 { paint_arc(b, size / 2. - 1.5, 0., 2. * PI * part.min(0.9999), 2., color, w); } }).flex_none().size(px(size))
}
pub fn label_pill(l: &Label, size: f32) -> Div {
    let k = hex(&l.color);
    row().flex_none().gap(px(5.)).h(px(size)).px(px(7.)).rounded_full().bg(k.opacity(0.14)).text_color(readable(k)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).child(dot(k, 7.)).child(line(l.name.to_string()).max_w(px(130.)))
}
/// `icon` of a project or a view: an emoji.
pub fn emoji(s: &str, size: f32) -> Div { row().flex_none().justify_center().size(px(size)).text_size(px(size * 0.82)).line_height(px(size)).child(SharedString::from(s.to_string())) }

// ---- a loose sheet over the page
pub fn sheet() -> Div { let c = th(); col().rounded(px(12.)).border_1().border_color(c.line).bg(c.card).text_color(c.ink).font_family(SANS).text_size(px(13.5)).line_height(px(20.)).shadow_xl().occlude() }

/// Slides something from where it was to where it is now.
pub struct Glide { key: Id, off: Point<Pixels>, child: AnyElement }
struct Was { at: Point<Pixels>, from: Point<Pixels>, start: std::time::Instant, frame: u64 }
thread_local! { static WAS: RefCell<HashMap<Id, Was>> = RefCell::default(); static FRAME: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
/// Counts drawings, so something that was away for a while appears in place instead of flying in.
pub fn next_frame() { FRAME.with(|f| f.set(f.get() + 1)); }
pub fn forget_places() { WAS.with(|w| w.borrow_mut().clear()); }
/// `off` is how far the list around it is scrolled, so scrolling does not count as moving.
pub fn glide(key: Id, off: Point<Pixels>, child: impl IntoElement) -> Glide { Glide { key, off, child: child.into_any_element() } }
impl Element for Glide {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, w: &mut Window, cx: &mut App) -> (LayoutId, ()) { (self.child.request_layout(w, cx), ()) }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), w: &mut Window, cx: &mut App) {
        const T: f32 = 0.26;
        let (at, now, frame) = (b.origin - self.off, cx.background_executor().now(), FRAME.with(|f| f.get()));
        let shift = WAS.with(|m| {
            let mut m = m.borrow_mut();
            let e = m.entry(self.key).or_insert(Was { at, from: at, start: now, frame });
            let seen = frame.saturating_sub(e.frame) <= 2;
            let x = (now.duration_since(e.start).as_secs_f32() / T).min(1.0);
            let cur = |e: &Was, x: f32| point(e.from.x + (e.at.x - e.from.x) * out(x), e.from.y + (e.at.y - e.from.y) * out(x));
            if (e.at.x - at.x).abs() > px(0.5) || (e.at.y - at.y).abs() > px(0.5) {
                let from = cur(e, x);
                let far = (from.y - at.y).abs() > px(1400.);
                (e.from, e.at, e.start) = (if seen && !far && !calm() { from } else { at }, at, now);
            }
            e.frame = frame;
            let x = (now.duration_since(e.start).as_secs_f32() / T).min(1.0);
            cur(e, x) - at
        });
        if shift.x.abs() > px(0.4) || shift.y.abs() > px(0.4) { w.request_animation_frame(); }
        w.with_element_offset(shift, |w| { self.child.prepaint(w, cx); });
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), w: &mut Window, cx: &mut App) { self.child.paint(w, cx); }
}
