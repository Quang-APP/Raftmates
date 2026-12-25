//! A canvas: what I do on it with mouse and keys. What lies on it is in core/src/board.rs, how it is drawn in draw.rs.

use std::{collections::{HashMap, HashSet}, sync::Arc, time::{Duration, Instant}};

use raftmates_core::{act::{self, Step}, board::{Board, Curve, Hold, Item, Key, Keyed, P, Rect, What, corners, curve, far, meant, p, pack, snap, thin}, io, *};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{app::*, dialogs::Dialog, doc::{known, others}, draw::*, field::*, icons::Icon, media, menu::{self, Spot, head, icon_item}, theme::*, ui::*};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tool { #[default] Select, Hand, Note, Text, Shape, Line, Pen, Erase, Frame }
/// How the next thing of each kind will look. Kept between runs.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Style { pub note: u8, pub kind: String, pub shape: Option<u8>, pub body: u8, pub plain: bool, pub line: Option<u8>, pub wide: u8, pub dash: u8, pub mark: bool, pub pen: Option<u8>, pub nib: u8, pub ink: Option<u8>, pub tip: u8 }
impl Default for Style { fn default() -> Self { Style { note: YELLOW, kind: "rect".into(), shape: Some(BLUE), body: 0, plain: false, line: None, wide: 0, dash: 0, mark: false, pen: None, nib: 0, ink: Some(YELLOW), tip: 1 } } }

enum Aim { Zoom { at: P, z: f32 }, Fly { from: Cam, to: Cam, start: Instant } }
#[derive(Default)]
enum Deed {
    #[default] Rest,
    Pan { at: Point<Pixels>, cam: Cam },
    /// Chooses what lies in a box.
    Rub { from: P, was: HashSet<Key> },
    Move { from: P, was: Vec<Arc<Item>>, others: Vec<Rect>, all: Rect, went: bool, copy: bool, click: Option<Key> },
    Size { grip: (i8, i8), from: P, was: Vec<Arc<Item>>, all: Rect },
    /// An end of a line is in my hand: the second one or the first.
    Wire { line: Item, second: bool, fresh: bool, from: P, dot: Option<(Key, (i8, i8))> },
    Bend { line: Item },
    Make { item: Item, from: P },
    Pen { pts: Vec<P>, turn: u64, /** What it was meant to be, when I hold still at the end. */ shape: Option<Item> },
    Wipe { last: P },
}
struct Edit { key: Key, field: Entity<Field>, fresh: bool, _sub: Subscription }
#[derive(Clone, Copy, PartialEq)]
enum Pop { Color, Body, Kind, Line, Size }

/// A canvas on the screen.
pub struct Easel {
    page: Id,
    pub cam: Cam,
    aim: Option<Aim>,
    /// Where it is in the window.
    view: Bounds<Pixels>,
    pub tool: Tool,
    /// The tool stays after it was used.
    keep: bool,
    pub things: Vec<Thing>,
    at: Keyed<usize>,
    rev: u64,
    dirty: bool,
    pub sel: HashSet<Key>,
    /// What I am changing right now, laid over what the store has.
    live: Keyed<Arc<Item>>,
    /// What the eraser went over.
    gone: HashSet<Key>,
    deed: Deed,
    over: Option<Key>,
    /// What an end of a line would hold on to.
    grab: Option<Key>,
    edit: Option<Edit>,
    /// Things others moved, on their way to where they are now.
    glides: Keyed<(P, Instant)>,
    /// Where the others point.
    points: HashMap<Id, (P, P, Instant)>,
    told: Instant,
    space: bool,
    pop: Option<Pop>,
    guides: Vec<(P, P)>,
    mouse: Point<Pixels>,
    placed: bool,
    still: Instant,
    turn: u64,
    /// Moved with the arrow keys and not written down yet.
    nudged: bool,
    drawn: Instant,
    /// The time of this picture or press.
    now: Instant,
    /// To be chosen as soon as it is there.
    adopt: Option<Key>,
}
thread_local! {
    /// Where I looked last on each canvas, and what I copied: the words that went to the clipboard, and the things.
    static LAST: std::cell::RefCell<HashMap<Id, Cam>> = std::cell::RefCell::default();
    static COPIED: std::cell::RefCell<(String, Vec<Item>)> = std::cell::RefCell::default();
}
const NEAREST: f32 = 0.04;
const LARGEST: f32 = 8.;

impl Easel {
    pub fn new(page: Id, now: Instant) -> Easel {
        let cam = LAST.with(|l| l.borrow().get(&page).copied());
        Easel { page, placed: cam.is_some(), cam: cam.unwrap_or(Cam { x: 0., y: 0., z: 1. }), aim: None, view: Bounds::default(), tool: Tool::Select, keep: false, things: vec![], at: Keyed::default(), rev: u64::MAX, dirty: true, sel: HashSet::new(), live: Keyed::default(), gone: HashSet::new(), deed: Deed::Rest, over: None, grab: None, edit: None,
            glides: Keyed::default(), points: HashMap::new(), told: now, space: false, pop: None, guides: vec![], mouse: Point::default(), still: now - Duration::from_secs(9), turn: 0, nudged: false, drawn: now, now, adopt: None }
    }
    /// Where a place on the canvas is in the window.
    #[cfg(test)]
    pub fn window_place(&self, x: f32, y: f32) -> Point<Pixels> { pt(&self.view, self.cam.to(p(x, y))) }
    fn local(&self, q: Point<Pixels>) -> P { p((q.x - self.view.origin.x).into(), (q.y - self.view.origin.y).into()) }
    fn here(&self, q: Point<Pixels>) -> P { self.cam.of(self.local(q)) }
    fn wide(&self) -> f32 { self.view.size.width.into() }
    fn high(&self) -> f32 { self.view.size.height.into() }
    pub fn get(&self, k: &Key) -> Option<&Thing> { self.at.get(k).map(|n| &self.things[*n]) }
    fn chosen(&self) -> Vec<&Thing> { let mut v: Vec<_> = self.sel.iter().filter_map(|k| self.at.get(k)).copied().collect(); v.sort_unstable(); v.into_iter().map(|n| &self.things[n]).collect() }
    fn shut(i: &Item) -> bool { i.o > 0 }

    /// Puts what the store has and what I am changing into the order it is drawn in.
    fn sync(&mut self, b: Option<&Board>) {
        let rev = b.map_or(0, |b| b.rev);
        if rev == self.rev && !self.dirty && self.glides.is_empty() { return; }
        let first = self.rev == u64::MAX || self.things.is_empty();
        let news = self.rev != rev;
        (self.rev, self.dirty) = (rev, false);
        let now = self.now;
        let mut l: Vec<Arc<Item>> = Vec::with_capacity(b.map_or(0, |b| b.items.len()) + self.live.len());
        l.extend(b.into_iter().flat_map(|b| b.items.values()).filter(|i| self.live.is_empty() || !self.live.contains_key(&i.i)).cloned());
        if news && !first && !calm() {
            let busy = !matches!(self.deed, Deed::Rest | Deed::Pan { .. });
            for i in &l { if let Some(w) = self.at.get(&i.i).map(|n| &self.things[*n]) && !Arc::ptr_eq(&w.item, i) { let d = p(w.item.x - i.x, w.item.y - i.y); if d.len() > 1. && (!busy || !self.live.contains_key(&i.i)) { self.glides.insert(i.i, (d, now)); } } }
            if self.glides.len() > 600 { self.glides.clear(); }
        }
        if !self.glides.is_empty() {
            self.glides.retain(|_, g| now.duration_since(g.1) < GLIDE);
            for i in &mut l { if let Some((d, at)) = self.glides.get(&i.i) { let k = 1. - out(now.duration_since(*at).as_secs_f32() / GLIDE.as_secs_f32()); let i = Arc::make_mut(i); i.x += d.x * k; i.y += d.y * k; } }
        }
        l.extend(self.live.values().cloned());
        l.sort_unstable_by(|a, b| (a.t != What::Frame).cmp(&(b.t != What::Frame)).then(a.z.total_cmp(&b.z)).then_with(|| a.i.cmp(&b.i)));
        let at: Keyed<usize> = l.iter().enumerate().map(|(n, i)| (i.i, n)).collect();
        let curves: Vec<Option<Curve>> = l.iter().map(|i| (i.t == What::Line).then(|| curve(i, |k| at.get(k).map(|n| l[*n].clone())))).collect();
        let (was, was_at) = (std::mem::take(&mut self.things), std::mem::take(&mut self.at));
        self.things = l.into_iter().zip(curves).map(|(i, c)| { let w = was_at.get(&i.i).map(|n| &was[*n]); Thing::new(i, w, c) }).collect();
        self.at = at;
        if let Some(k) = self.adopt.take() { self.sel = [k].into(); }
        let here = &self.at;
        self.sel.retain(|k| here.contains_key(k));
        if self.over.is_some_and(|k| !here.contains_key(&k)) { self.over = None; }
    }

    // ---- what is where
    fn touches(&self, x: &Thing, q: P) -> bool {
        let near = 6. / self.cam.z;
        match x.item.t {
            What::Line => x.r.has(q) && x.curve.is_some_and(|c| c.far(q) < near.max(width_of(&x.item))),
            What::Pen => x.r.grow(near).has(q) && x.ink.as_ref().is_some_and(|l| { let l = &l[0]; let r = near.max(width_of(&x.item) / 2. + 2. / self.cam.z); l.len() == 1 && (l[0] - q).len() < r || l.windows(2).any(|w| far(q, w[0], w[1]) < r) }),
            What::Frame => { let r = x.r; Rect { x: r.x, y: r.y - 25. / self.cam.z, w: r.w, h: 25. / self.cam.z }.has(q) || r.grow(near / 2.).has(q) && !r.grow(-near).has(q) }
            _ => x.r.grow(1. / self.cam.z).has(q),
        }
    }
    fn hit(&self, q: P) -> Option<Key> { self.things.iter().rev().find(|x| self.touches(x, q)).map(|x| x.item.i) }
    /// What a line can hold on to here, and where on it: the middle of a side when I am close to it, otherwise the whole.
    fn holdable(&self, q: P, not: Key) -> Option<Hold> {
        let near = 10. / self.cam.z;
        let x = self.things.iter().rev().find(|x| x.item.i != not && matches!(x.item.t, What::Note | What::Shape | What::Text | What::Pic | What::Card) && x.r.grow(near).has(q))?;
        let side = [(0.5, 0.), (1., 0.5), (0.5, 1.), (0., 0.5)].into_iter().find(|s| (x.r.at(s.0, s.1) - q).len() < 13. / self.cam.z);
        Some(Hold(x.item.i, side.map_or(0.5, |s| s.0), side.map_or(0.5, |s| s.1)))
    }
    fn box_of(&self) -> Option<Rect> { Rect::all(self.sel.iter().filter_map(|k| self.get(k)).map(solid)) }
    /// Whether the chosen things can be made larger with grips.
    fn sizable(&self) -> bool { !(self.sel.len() == 1 && self.chosen().first().is_some_and(|x| x.item.t == What::Line)) && self.chosen().iter().all(|x| !Self::shut(&x.item)) }
    fn grips(r: Rect) -> [((i8, i8), P); 8] { [(-1, -1), (1, -1), (1, 1), (-1, 1), (0, -1), (1, 0), (0, 1), (-1, 0)].map(|g| (g, r.at((g.0 as f32 + 1.) / 2., (g.1 as f32 + 1.) / 2.))) }
    /// The dots beside one chosen thing that pull a line out of it.
    fn dots(&self) -> Option<(Key, [((i8, i8), P); 4])> {
        if self.sel.len() != 1 || self.tool != Tool::Select || self.edit.is_some() || self.cam.z < 0.25 { return None; }
        let x = self.chosen()[0];
        if !matches!(x.item.t, What::Note | What::Shape | What::Text | What::Pic | What::Card) || Self::shut(&x.item) { return None; }
        let r = self.cam.rect(x.r).grow(22.);
        Some((x.item.i, [((0, -1), r.at(0.5, 0.)), ((1, 0), r.at(1., 0.5)), ((0, 1), r.at(0.5, 1.)), ((-1, 0), r.at(0., 0.5))]))
    }

    // ---- where I look
    fn go_to(&mut self, to: Cam) { if calm() { self.cam = to; self.aim = None; } else { self.aim = Some(Aim::Fly { from: self.cam, to, start: self.now }); } }
    fn show(&mut self, r: Rect, most: f32) {
        let (w, h) = (self.wide().max(100.), self.high().max(100.));
        let z = ((w - 110.) / r.w.max(1.)).min((h - 190.) / r.h.max(1.)).clamp(NEAREST, most);
        let m = r.mid();
        self.go_to(Cam { x: m.x - w / 2. / z, y: m.y - (h / 2. - 12.) / z, z });
    }
    fn fit(&mut self) { match Rect::all(self.things.iter().map(solid)) { Some(r) => self.show(r, 1.), None => { let z = 1.; self.go_to(Cam { x: -self.wide() / 2., y: -self.high() / 2., z }); } } }
    fn zoom_by(&mut self, k: f32, at: P) {
        let from = match &self.aim { Some(Aim::Zoom { z, .. }) => *z, _ => self.cam.z };
        let z = (from * k).clamp(NEAREST, LARGEST);
        if calm() { self.cam = self.cam.zoom(at, z); } else { self.aim = Some(Aim::Zoom { at, z }); }
        self.still = self.now;
    }
    /// Moves on by one picture. Answers whether there is more to come.
    fn tick(&mut self) -> bool {
        let now = self.now;
        let past = now.duration_since(self.drawn).as_secs_f32().min(0.05);
        self.drawn = now;
        let mut more = false;
        match &self.aim {
            Some(Aim::Zoom { at, z }) => {
                let left = (z / self.cam.z).ln();
                if left.abs() < 0.004 { self.cam = self.cam.zoom(*at, *z); self.aim = None; } else { let k = 1. - (-past * 19.).exp(); self.cam = self.cam.zoom(*at, self.cam.z * (left * k).exp()); }
                self.still = now; more = true;
            }
            Some(Aim::Fly { from, to, start }) => {
                let x = (now.duration_since(*start).as_secs_f32() / 0.42).min(1.);
                let k = out(x);
                let (w, h) = (self.wide(), self.high());
                let mid = |c: &Cam| p(c.x + w / 2. / c.z, c.y + h / 2. / c.z);
                let z = from.z * (to.z / from.z).powf(k);
                // The middle moves as the size does, so that it goes straight there.
                let s = if (from.z - to.z).abs() < 1e-4 { k } else { (1. / z - 1. / from.z) / (1. / to.z - 1. / from.z) };
                let m = mid(from) + (mid(to) - mid(from)) * s;
                self.cam = if x >= 1. { *to } else { Cam { x: m.x - w / 2. / z, y: m.y - h / 2. / z, z } };
                if x >= 1. { self.aim = None; }
                self.still = now; more = true;
            }
            None => {}
        }
        more || !self.glides.is_empty() || now.duration_since(self.still) < Duration::from_millis(130)
    }
    fn moving(&self) -> bool { self.now.duration_since(self.still) < Duration::from_millis(110) }
}
const GLIDE: Duration = Duration::from_millis(240);
/// The box of a thing without the room around a line.
fn solid(x: &Thing) -> Rect { x.curve.map_or_else(|| x.item.rect(), |c| c.rect()) }
/// Text is as large as its words, and a note grows with them.
fn fit_words(i: &mut Item, w: &Window) {
    if i.t == What::Text { let l = lay_words(i, w); if &*i.k != "box" { i.w = l.wide.max(8.).ceil() + 1.; } i.h = l.tall.max(size_of(i) * LEAD); }
    if matches!(i.t, What::Note | What::Shape) && !i.txt.is_empty() { let l = lay_words(i, w); let (b, _) = word_box(i); if l.tall > b.h + 1. { i.h += (l.tall - b.h).ceil() * if i.t == What::Shape && corners(&i.k).is_some() { 2. } else { 1. }; } }
}

// ---- writing things down
fn easel(be: &mut Be) -> Option<&mut Easel> { be.paper.as_mut()?.easel.as_deref_mut() }
fn seen(be: &Be) -> Option<&Easel> { be.paper.as_ref()?.easel.as_deref() }
fn may(be: &Be) -> bool { be.can() && seen(be).and_then(|e| be.s().pages.get(&e.page)).is_some_and(|p| p.trashed_at.is_none()) }
fn put(be: &mut Be, l: Vec<Item>, del: &[Key], w: &mut Window, cx: &mut Context<Be>) {
    let Some(id) = seen(be).map(|e| e.page) else { return };
    if let Some(s) = act::draw(&be.e.store, id, &l, del) { be.quiet(s, w, cx); }
    if let Some(e) = easel(be) { e.dirty = true; }
    cx.notify();
}
/// Writes down what I was changing.
fn settle(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = easel(be) else { return };
    e.nudged = false;
    let l = std::mem::take(&mut e.live);
    put(be, l.into_values().map(|i| (*i).clone()).collect(), &[], w, cx);
}
fn next_z(be: &Be) -> f64 { let e = seen(be); let top = e.and_then(|e| be.s().board(e.page)).map_or(1., Board::top); e.into_iter().flat_map(|e| e.live.values()).map(|i| i.z + 1.).fold(top, f64::max) }
/// Writes down what the arrow keys moved, before something else is undone.
pub fn hold(be: &mut Be, cx: &mut Context<Be>) {
    let Some(e) = easel(be).filter(|e| e.nudged) else { return };
    e.nudged = false; e.dirty = true;
    let (id, l) = (e.page, std::mem::take(&mut e.live).into_values().map(|i| (*i).clone()).collect::<Vec<_>>());
    if let Some(s) = act::draw(&be.e.store, id, &l, &[]) { be.e.step(s); }
    cx.notify();
}
/// A new thing of mine, above all others.
fn mine(be: &Be, t: What, r: Rect) -> Item { let mut i = Item::new(t, r); i.z = next_z(be); i.u = be.me(); i }
/// Lines that held on to things that go stay where they are.
fn loosen(e: &Easel, gone: &HashSet<Key>) -> Vec<Item> {
    e.things.iter().filter(|x| x.item.t == What::Line && !gone.contains(&x.item.i)).filter_map(|x| {
        let has = |h: &Option<Hold>| h.is_some_and(|h| gone.contains(&h.0));
        if !has(&x.item.a) && !has(&x.item.b) { return None; }
        let (c, mut i) = (x.curve?, (*x.item).clone());
        (i.x, i.y, i.w, i.h) = (c.a.x, c.a.y, c.b.x - c.a.x, c.b.y - c.a.y);
        if has(&i.a) { i.a = None; }
        if has(&i.b) { i.b = None; }
        Some(i)
    }).collect()
}
fn remove(be: &mut Be, keys: HashSet<Key>, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = easel(be) else { return };
    let gone: HashSet<Key> = keys.into_iter().filter(|k| e.get(k).is_some_and(|x| !Easel::shut(&x.item))).collect();
    if gone.is_empty() { return; }
    let l = loosen(e, &gone);
    e.sel.clear();
    put(be, l, &gone.into_iter().collect::<Vec<_>>(), w, cx);
}
/// Changes the chosen things.
fn change(be: &mut Be, w: &mut Window, cx: &mut Context<Be>, f: impl Fn(&mut Item)) {
    let Some(e) = seen(be) else { return };
    let l = e.chosen().iter().filter(|x| !Easel::shut(&x.item)).map(|x| { let mut i = (*x.item).clone(); f(&mut i); fit_words(&mut i, w); i }).collect();
    put(be, l, &[], w, cx);
}
/// Copies with new names that hold on to each other as the first ones did.
fn copies(l: &[Item], by: P, z: f64, me: Option<Id>) -> Vec<Item> {
    let mut l = l.to_vec();
    l.sort_by(|a, b| a.z.total_cmp(&b.z));
    let new: HashMap<Key, Key> = l.iter().map(|i| (i.i, Key::new())).collect();
    let mut groups: HashMap<Key, Key> = HashMap::new();
    l.into_iter().enumerate().map(|(n, mut i)| {
        i.i = new[&i.i];
        (i.x, i.y, i.z, i.u, i.o) = (i.x + by.x, i.y + by.y, z + n as f64, me, 0);
        for h in [&mut i.a, &mut i.b] { *h = h.and_then(|h| Some(Hold(*new.get(&h.0)?, h.1, h.2))); }
        i.g = i.g.map(|g| *groups.entry(g).or_default());
        i
    }).collect()
}

// ---- words
fn write(be: &mut Be, i: Item, fresh: bool, w: &mut Window, cx: &mut Context<Be>) {
    finish(be, w, cx);
    if !may(be) { return; }
    let one = matches!(i.t, What::Frame | What::Line);
    let f = be.field(Kind::Text, match i.t { What::Frame => t("Name", "Tên khung"), What::Note => t("Write…", "Viết gì đó…"), What::Shape | What::Line => "", _ => t("Text", "Chữ") }, w, cx);
    f.update(cx, |f, cx| { (f.max, f.lines, f.weight) = (4000, !one, if i.t == What::Frame { FontWeight::SEMIBOLD } else { weight_of(&i) }); f.set(i.txt.to_string(), cx); f.select_all(cx); if i.t != What::Frame && !i.txt.is_empty() { f.to_end(cx); } });
    let sub = cx.subscribe_in(&f, w, move |be, f, ev, w, cx| match ev {
        FieldEvent::Change => { let s: Str = f.read(cx).text().into(); if let Some(e) = easel(be) && let Some(k) = e.edit.as_ref().map(|x| x.key) && let Some(i) = e.live.get_mut(&k) { let i = Arc::make_mut(i); i.txt = s; fit_words(i, w); e.dirty = true; } cx.notify(); }
        FieldEvent::Submit | FieldEvent::Escape => { finish(be, w, cx); let f = be.focus.clone(); w.focus(&f, cx); }
        FieldEvent::Blur => finish(be, w, cx),
        _ => {}
    });
    let h = f.read(cx).focus.clone();
    let Some(e) = easel(be) else { return };
    let (k, size, r) = (i.i, size_of(&i), i.rect());
    e.live.insert(k, Arc::new(i));
    e.dirty = true;
    e.sel = [k].into();
    e.pop = None;
    // Come closer when it could not be read.
    if size * e.cam.z < 9. { let z = 1.; e.go_to(Cam { x: r.mid().x - e.wide() / 2. / z, y: r.mid().y - e.high() / 2. / z, z }); }
    e.edit = Some(Edit { key: k, field: f, fresh, _sub: sub });
    w.focus(&h, cx);
    cx.notify();
}
/// Ends the writing and keeps what was written.
pub fn finish(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = easel(be) else { return };
    let Some(x) = e.edit.take() else { if e.nudged { settle(be, w, cx); } return };
    e.dirty = true;
    let Some(i) = e.live.remove(&x.key) else { return };
    let mut i = (*i).clone();
    let s = i.txt.trim_end().to_string();
    i.txt = s.into();
    if i.t == What::Text && i.txt.trim().is_empty() { e.sel.remove(&i.i); if !x.fresh { put(be, vec![], &[i.i], w, cx); } else { cx.notify(); } return; }
    put(be, vec![i], &[], w, cx);
}
/// The canvas goes off the screen.
pub fn leave(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    finish(be, w, cx);
    if let Some(e) = seen(be) && e.placed { let (id, c) = (e.page, e.cam); LAST.with(|l| l.borrow_mut().insert(id, c)); }
}
fn open(be: &mut Be, k: Key, w: &mut Window, cx: &mut Context<Be>) {
    let Some(i) = seen(be).and_then(|e| e.get(&k)).map(|x| x.item.clone()) else { return };
    match i.t {
        What::Card => if let Some(r) = i.r { if be.s().issues.contains_key(&r) || be.s().pages.contains_key(&r) { let to = be.place_of(r); be.go(to, w, cx); } },
        What::Pic => if let Some(f) = i.f { be.show(Dialog::Picture { list: vec![f], at: 0, zoom: false }, cx); },
        What::Pen => {}
        _ if Easel::shut(&i) => {}
        _ => write(be, (*i).clone(), false, w, cx),
    }
}

// ---- the mouse
fn down(be: &mut Be, ev: &MouseDownEvent, w: &mut Window, cx: &mut Context<Be>) {
    // The window would take the keys away again from what is opened to write in.
    w.prevent_default();
    cx.stop_propagation();
    let h = be.focus.clone();
    w.focus(&h, cx);
    finish(be, w, cx);
    be.menus.clear();
    refresh(be, cx);
    let (can, style) = (may(be), be.prefs.draw.clone());
    let Some(e) = easel(be) else { return };
    e.pop = None;
    e.mouse = ev.position;
    let (q, at) = (e.here(ev.position), e.local(ev.position));
    let (shift, m) = (ev.modifiers.shift, ev.modifiers);
    cx.notify();
    if ev.button == MouseButton::Middle || e.space || e.tool == Tool::Hand { e.aim = None; e.deed = Deed::Pan { at: ev.position, cam: e.cam }; return; }
    if ev.button == MouseButton::Right {
        e.grab = None;
        if let Some(k) = e.hit(q) { if !e.sel.contains(&k) { e.sel = [k].into(); regroup(be); } } else if let Some(e) = easel(be) { e.sel.clear(); }
        return more_menu(be, Spot::At(ev.position), w, cx);
    }
    let tool = if can { e.tool } else { Tool::Select };
    match tool {
        Tool::Hand => {}
        Tool::Select => {
            // Handles come first, then what lies there.
            if can && e.sizable() && let Some(r) = e.box_of() {
                let s = e.cam.rect(r).grow(4.);
                if let Some((g, _)) = Easel::grips(s).into_iter().find(|(g, c)| if g.0 != 0 && g.1 != 0 { (c.x - at.x).abs() < 7.5 && (c.y - at.y).abs() < 7.5 } else if g.0 == 0 { (at.y - c.y).abs() < 5. && at.x > s.x + 8. && at.x < s.right() - 8. && s.h > 26. } else { (at.x - c.x).abs() < 5. && at.y > s.y + 8. && at.y < s.foot() - 8. }) {
                    let was = e.chosen().iter().map(|x| x.item.clone()).collect();
                    e.deed = Deed::Size { grip: g, from: q, was, all: r };
                    return;
                }
            }
            if can && e.sel.len() == 1 && let Some(x) = e.chosen().first() && let Some(c) = x.curve && !Easel::shut(&x.item) {
                let near = |a: P| (e.cam.to(a) - at).len() < 9.;
                let line = (*x.item).clone();
                if near(c.b) || near(c.a) { let second = near(c.b); let from = if second { c.b } else { c.a }; e.deed = Deed::Wire { line, second, fresh: false, from, dot: None }; return; }
                if near(c.at(0.5)) && ev.click_count < 2 { e.deed = Deed::Bend { line }; return; }
            }
            if can && let Some((k, l)) = e.dots() && let Some((side, _)) = l.into_iter().find(|d| (d.1 - at).len() < 9.) {
                let x = e.get(&k).unwrap();
                let from = x.r.at((side.0 as f32 + 1.) / 2., (side.1 as f32 + 1.) / 2.);
                let mut line = mine(be, What::Line, Rect { x: from.x, y: from.y, w: 0., h: 0. });
                (line.a, line.e, line.c, line.s, line.d) = (Some(Hold(k, 0.5, 0.5)), 2, style.line, style.wide, style.dash);
                easel(be).unwrap().deed = Deed::Wire { line, second: true, fresh: true, from: q, dot: Some((k, side)) };
                return;
            }
            let hit = e.hit(q).or_else(|| e.sel.iter().find(|k| e.get(k).is_some_and(|x| x.item.t == What::Frame && x.r.has(q))).copied());
            let Some(k) = hit else {
                if ev.click_count == 2 && can { let i = Item { fs: 20., ..mine(be, What::Text, Rect { x: q.x, y: q.y - 13., w: 10., h: 26. }) }; return write(be, i, true, w, cx); }
                let was = if shift { e.sel.clone() } else { HashSet::new() };
                e.sel = was.clone();
                e.deed = Deed::Rub { from: q, was };
                return;
            };
            if ev.click_count == 2 { return open(be, k, w, cx); }
            if shift {
                let b = be.s().board(seen(be).unwrap().page).map(|b| b.whole_groups(&[k].into())).unwrap_or_default();
                let e = easel(be).unwrap();
                if e.sel.contains(&k) { e.sel.retain(|x| !b.contains(x)); } else { e.sel.insert(k); e.sel.extend(b); }
                return;
            }
            let click = if e.sel.contains(&k) { Some(k) } else { e.sel = [k].into(); None };
            regroup(be);
            if can && !easel(be).unwrap().get(&k).is_some_and(|x| Easel::shut(&x.item)) { let copy = m.alt; easel(be).unwrap().deed = Deed::Move { from: q, was: vec![], others: vec![], all: Rect::default(), went: false, copy, click }; }
        }
        Tool::Text => { let i = Item { fs: 20., ..mine(be, What::Text, Rect { x: q.x, y: q.y - 13., w: 10., h: 26. }) }; used(be); write(be, i, true, w, cx); }
        Tool::Note | Tool::Shape | Tool::Frame => {
            let mut i = mine(be, match tool { Tool::Note => What::Note, Tool::Shape => What::Shape, _ => What::Frame }, Rect { x: q.x, y: q.y, w: 0., h: 0. });
            match tool { Tool::Note => i.c = Some(style.note), Tool::Shape => { i.k = if style.kind == "rect" { "".into() } else { style.kind.as_str().into() }; (i.c, i.l, i.s, i.d, i.al) = (style.shape, style.body, style.wide, style.dash, 1); } _ => {} }
            let e = easel(be).unwrap();
            e.sel.clear();
            e.deed = Deed::Make { item: i, from: q };
        }
        Tool::Line => {
            let mut i = mine(be, What::Line, Rect { x: q.x, y: q.y, w: 0., h: 0. });
            (i.e, i.c, i.s, i.d) = (if style.plain { 0 } else { 2 }, style.line, style.wide, style.dash);
            let e = easel(be).unwrap();
            i.a = e.holdable(q, i.i);
            e.sel.clear();
            e.deed = Deed::Wire { line: i, second: true, fresh: true, from: q, dot: None };
        }
        Tool::Pen => { e.sel.clear(); e.deed = Deed::Pen { pts: vec![q], turn: 0, shape: None }; }
        Tool::Erase => { e.sel.clear(); e.deed = Deed::Wipe { last: q }; wipe(e, q, q); }
    }
}
/// The tool was used once, and I go back to choosing, unless it is to stay.
fn used(be: &mut Be) { if let Some(e) = easel(be) && !e.keep { e.tool = Tool::Select; } }
/// Who is chosen is chosen with the whole group.
fn regroup(be: &mut Be) { let Some(e) = seen(be) else { return }; if let Some(l) = be.s().board(e.page).map(|b| b.whole_groups(&e.sel)) { easel(be).unwrap().sel = l; } }
fn wipe(e: &mut Easel, a: P, b: P) {
    let n = ((b - a).len() * e.cam.z / 5.).ceil().clamp(1., 60.) as i32;
    for k in 0..=n {
        let q = a + (b - a) * (k as f32 / n as f32);
        if let Some(x) = e.things.iter().rev().find(|x| !e.gone.contains(&x.item.i) && !Easel::shut(&x.item) && e.touches(x, q)).map(|x| x.item.i) { e.gone.insert(x); }
    }
}
/// What is pressed is what is there now, also when nothing was drawn since the last change.
fn refresh(be: &mut Be, cx: &mut Context<Be>) {
    let Some(mut e) = be.paper.as_mut().and_then(|p| p.easel.take()) else { return };
    e.now = cx.background_executor().now();
    e.sync(be.s().board(e.page));
    if let Some(p) = &mut be.paper { p.easel = Some(e); }
}

fn moved(be: &mut Be, ev: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Be>) {
    let now = cx.background_executor().now();
    let Some(e) = easel(be) else { return };
    e.now = now;
    if ev.position == e.mouse && matches!(e.deed, Deed::Rest) { return; }
    e.mouse = ev.position;
    let inside = e.view.contains(&ev.position);
    // The others see where I point, but not more often than they need.
    if inside && e.now.duration_since(e.told) > Duration::from_millis(140) { let (q, id) = (e.here(ev.position), e.page); e.told = e.now; if !others(be, id).is_empty() { be.e.point(q.x, q.y); } }
    drag(be, ev.modifiers, w, cx);
}
/// The mouse is somewhere else, or what lies under it is.
fn drag(be: &mut Be, m: Modifiers, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = easel(be) else { return };
    let q = e.here(e.mouse);
    let z = e.cam.z;
    let mut deed = std::mem::take(&mut e.deed);
    match &mut deed {
        Deed::Rest => {
            let over = if e.view.contains(&e.mouse) && matches!(e.tool, Tool::Select) { e.hit(q) } else { None };
            let grab = if e.tool == Tool::Line && e.view.contains(&e.mouse) { e.holdable(q, Key::parse("none").unwrap()).map(|h| h.0) } else { None };
            if over != e.over || grab != e.grab { (e.over, e.grab) = (over, grab); cx.notify(); }
            // Handles have their own pointers.
            if !e.sel.is_empty() || e.tool == Tool::Erase { cx.notify(); }
            return;
        }
        Deed::Pan { at, cam } => { e.cam.x = cam.x - f32::from(e.mouse.x - at.x) / z; e.cam.y = cam.y - f32::from(e.mouse.y - at.y) / z; }
        Deed::Rub { from, was } => {
            let r = Rect::of(*from, q);
            e.sel = was.clone();
            let l: Vec<Key> = e.things.iter().filter(|x| !Easel::shut(&x.item) && if x.item.t == What::Frame { r.holds(&x.r) } else if x.item.t == What::Line { r.meets(&solid(x)) && x.curve.is_some_and(|c| (0..=20).any(|n| r.has(c.at(n as f32 / 20.)))) } else { r.meets(&x.item.rect()) && x.ink.as_ref().is_none_or(|l| l[0].iter().any(|q| r.has(*q))) }).map(|x| x.item.i).collect();
            e.sel.extend(l);
            e.deed = deed;
            regroup(be);
            cx.notify();
            return;
        }
        Deed::Move { from, was, others, all, went, copy, .. } => {
            if !*went {
                if (q - *from).len() * z < 4. { e.deed = deed; return; }
                *went = true;
                let mut set: HashSet<Key> = e.sel.iter().copied().filter(|k| e.get(k).is_some_and(|x| !Easel::shut(&x.item))).collect();
                // A frame takes along what lies in it.
                let frames: Vec<Rect> = set.iter().filter_map(|k| e.get(k)).filter(|x| x.item.t == What::Frame).map(|x| x.r).collect();
                for x in &e.things { if !Easel::shut(&x.item) && frames.iter().any(|f| f.has(solid(x).mid()) && (x.item.t != What::Frame || f.holds(&x.r))) { set.insert(x.item.i); } }
                let mut l: Vec<Item> = e.things.iter().filter(|x| set.contains(&x.item.i)).map(|x| {
                    let mut i = (*x.item).clone();
                    if let Some(c) = x.curve { (i.x, i.y, i.w, i.h) = (c.a.x, c.a.y, c.b.x - c.a.x, c.b.y - c.a.y); for h in [&mut i.a, &mut i.b] { if h.is_some_and(|h| !set.contains(&h.0)) { *h = None; } } }
                    i
                }).collect();
                *all = Rect::all(l.iter().filter(|i| i.t != What::Line).map(Item::rect)).or_else(|| e.box_of()).unwrap_or_default();
                let sight = e.cam.sight(e.wide(), e.high());
                *others = e.things.iter().filter(|x| !set.contains(&x.item.i) && !matches!(x.item.t, What::Line | What::Pen) && x.r.meets(&sight)).map(|x| x.r).take(400).collect();
                if *copy {
                    e.deed = Deed::Rest;
                    let (z, me) = (next_z(be), be.me());
                    l = copies(&l, p(0., 0.), z, me);
                }
                let e = easel(be).unwrap();
                if *copy { e.sel = l.iter().map(|i| i.i).collect(); }
                *was = l.into_iter().map(Arc::new).collect();
            }
            let e = easel(be).unwrap();
            let mut by = q - *from;
            if m.shift { if by.x.abs() > by.y.abs() { by.y = 0.; } else { by.x = 0.; } }
            e.guides.clear();
            if !m.control && !was.is_empty() {
                let r = Rect { x: all.x + by.x, y: all.y + by.y, ..*all };
                let (d, l) = snap(r, others, 6. / z);
                if !(m.shift && (d.x != 0. && by.x == 0. || d.y != 0. && by.y == 0.)) { by = by + d; e.guides = l; }
            }
            for i in was.iter() { let mut n = (**i).clone(); n.x += by.x; n.y += by.y; e.live.insert(i.i, Arc::new(n)); }
            e.dirty = true;
        }
        Deed::Size { grip, from, was, all } => {
            let d = q - *from;
            let (mut a, mut b) = (p(all.x, all.y), p(all.right(), all.foot()));
            if grip.0 < 0 { a.x += d.x; } else if grip.0 > 0 { b.x += d.x; }
            if grip.1 < 0 { a.y += d.y; } else if grip.1 > 0 { b.y += d.y; }
            let least = 14.;
            let corner = grip.0 != 0 && grip.1 != 0;
            // Pictures, drawings and words keep their form, and so does everything while shift is down.
            let keeps = was.len() > 1 || was.iter().any(|i| matches!(i.t, What::Pic | What::Pen | What::Text));
            if corner && keeps != m.shift && all.w > 1. && all.h > 1. {
                let k = ((b.x - a.x) / all.w).max((b.y - a.y) / all.h).max(least / all.w.min(all.h));
                let (nw, nh) = (all.w * k, all.h * k);
                if grip.0 < 0 { a.x = b.x - nw; } else { b.x = a.x + nw; }
                if grip.1 < 0 { a.y = b.y - nh; } else { b.y = a.y + nh; }
            }
            if b.x - a.x < least { if grip.0 < 0 { a.x = b.x - least; } else { b.x = a.x + least; } }
            if b.y - a.y < least { if grip.1 < 0 { a.y = b.y - least; } else { b.y = a.y + least; } }
            if m.alt { let (g, h) = (all.mid(), p((b.x - a.x) - all.w / 2., (b.y - a.y) - all.h / 2.)); if grip.0 != 0 { a.x = g.x - h.x.abs(); b.x = g.x + h.x.abs(); } if grip.1 != 0 { a.y = g.y - h.y.abs(); b.y = g.y + h.y.abs(); } }
            let (kx, ky) = (if all.w > 0.5 { (b.x - a.x) / all.w } else { 1. }, if all.h > 0.5 { (b.y - a.y) / all.h } else { 1. });
            for i in was.iter() {
                let mut n = (**i).clone();
                (n.x, n.y, n.w, n.h) = (a.x + (i.x - all.x) * kx, a.y + (i.y - all.y) * ky, i.w * kx, i.h * ky);
                if i.t == What::Text {
                    if corner { n.fs = (size_of(i) * ky).clamp(6., 400.); } else if grip.0 != 0 { n.k = "box".into(); }
                    let (x, y, wide) = (n.x, n.y, n.w);
                    fit_words(&mut n, w);
                    if corner && &*i.k != "box" { n.x = if grip.0 < 0 { b.x - n.w } else { x }; n.y = if grip.1 < 0 { b.y - n.h } else { y }; if was.len() > 1 { (n.x, n.y) = (x, y); } } else { n.w = wide; }
                } else if i.fs > 0. && corner && was.len() > 1 { n.fs = (i.fs * ky).clamp(6., 400.); }
                if i.t == What::Line { n.v = i.v * (kx + ky) / 2.; }
                e.live.insert(i.i, Arc::new(n));
            }
            e.dirty = true;
        }
        Deed::Wire { line, second, from, .. } => {
            let mut to = q;
            let h = if m.control { None } else { e.holdable(q, line.i) };
            let held = if *second { line.a } else { line.b };
            // Not on to what the other end already holds.
            let h = h.filter(|h| held.is_none_or(|x| x.0 != h.0));
            let still = e.get(&line.i).and_then(|x| x.curve).map(|c| if *second { c.a } else { c.b }).unwrap_or(if *second { p(line.x, line.y) } else { p(line.x + line.w, line.y + line.h) });
            let still = if held.is_some() { still } else if *second { p(line.x, line.y) } else { p(line.x + line.w, line.y + line.h) };
            if m.shift && h.is_none() { let d = q - still; let a = (d.y.atan2(d.x) / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4; to = still + p(a.cos(), a.sin()) * d.len(); }
            let _ = from;
            if *second { line.b = h; let a = if held.is_some() { still } else { p(line.x, line.y) }; (line.x, line.y, line.w, line.h) = (a.x, a.y, to.x - a.x, to.y - a.y); }
            else { line.a = h; (line.x, line.y, line.w, line.h) = (to.x, to.y, still.x - to.x, still.y - to.y); }
            e.grab = h.map(|h| h.0);
            e.live.insert(line.i, Arc::new(line.clone()));
            e.dirty = true;
        }
        Deed::Bend { line } => if let Some(c) = e.get(&line.i).and_then(|x| x.curve) {
            let side = (c.b - c.a).unit().side();
            let d = q - (c.a + c.b) * 0.5;
            let v = d.x * side.x + d.y * side.y;
            line.v = if v.abs() < 7. / z { 0. } else { v };
            e.live.insert(line.i, Arc::new(line.clone()));
            e.dirty = true;
        },
        Deed::Make { item, from } => {
            let mut to = q;
            if m.shift { let d = q - *from; let k = d.x.abs().max(d.y.abs()); to = *from + p(k * d.x.signum(), k * d.y.signum()); }
            let r = Rect::of(*from, to);
            (item.x, item.y, item.w, item.h) = (r.x, r.y, r.w, r.h);
            if (q - *from).len() * z > 4. { e.live.insert(item.i, Arc::new(item.clone())); e.dirty = true; }
        }
        Deed::Pen { pts, turn, shape } => {
            if shape.is_some() { e.deed = deed; return; }
            let last = pts[pts.len() - 1];
            if m.shift { pts.truncate(1); pts.push(q); }
            else if (q - last).len() * z > 1.2 {
                // A steady hand: each point is drawn a little toward the one before.
                pts.push(last + (q - last) * 0.72);
                *turn += 1;
                let n = *turn;
                if !be.prefs.draw.mark { cx.spawn(async move |be, cx| { cx.background_executor().timer(Duration::from_millis(520)).await; let _ = be.update(cx, |be, cx| rested(be, n, cx)); }).detach(); }
            }
        }
        Deed::Wipe { last } => { let a = *last; *last = q; wipe(e, a, q); e.dirty = true; }
    }
    if let Some(e) = easel(be) { e.deed = deed; }
    cx.notify();
}
/// Held still at the end of a drawing: a round or square one becomes a real shape.
fn rested(be: &mut Be, turn: u64, cx: &mut Context<Be>) {
    let Some(e) = seen(be) else { return };
    let Deed::Pen { pts, turn: now, shape: None } = &e.deed else { return };
    if *now != turn { return; }
    let Some((k, r)) = meant(&thin(pts, 1. / e.cam.z)) else { return };
    let mut i = mine(be, What::Shape, r);
    let s = &be.prefs.draw;
    (i.k, i.l, i.c, i.s, i.al) = (if k == "rect" { "".into() } else { k.into() }, 1, Some(s.pen.unwrap_or(11)), s.nib.min(2), 1);
    if let Some(Easel { deed: Deed::Pen { shape, .. }, .. }) = easel(be) { *shape = Some(i); }
    cx.notify();
}
fn up(be: &mut Be, _: &MouseUpEvent, w: &mut Window, cx: &mut Context<Be>) {
    if seen(be).is_none_or(|e| matches!(e.deed, Deed::Rest)) { return; }
    refresh(be, cx);
    let Some(e) = easel(be) else { return };
    let deed = std::mem::take(&mut e.deed);
    e.guides.clear();
    e.grab = None;
    let (q, z) = (e.here(e.mouse), e.cam.z);
    match deed {
        Deed::Rest => return,
        Deed::Pan { .. } | Deed::Rub { .. } => {}
        Deed::Move { went, click, .. } => if went { settle(be, w, cx); } else if let Some(k) = click { e.sel = [k].into(); regroup(be); },
        Deed::Size { .. } | Deed::Bend { .. } => settle(be, w, cx),
        Deed::Wipe { .. } => { let l = std::mem::take(&mut e.gone); remove(be, l, w, cx); }
        Deed::Wire { line, fresh, from, dot, .. } => {
            if fresh && (q - from).len() * z < 7. {
                e.live.remove(&line.i); e.dirty = true;
                // Pressed, not pulled: the next one beside it, tied to it.
                if let Some((k, side)) = dot { return sprout(be, k, side, w, cx); }
            } else if fresh && line.b.is_none() && line.a.and_then(|h| e.get(&h.0)).is_some_and(|x| x.r.has(q)) { e.live.remove(&line.i); e.dirty = true; }
            else { e.sel = [line.i].into(); settle(be, w, cx); }
            used(be);
        }
        Deed::Make { mut item, from } => {
            e.live.remove(&item.i); e.dirty = true;
            if (q - from).len() * z < 6. { (item.w, item.h) = usual(item.t, &item.k); (item.x, item.y) = (from.x - item.w / 2., from.y - item.h / 2.); }
            let least = if item.t == What::Frame { 60. } else { 28. };
            (item.w, item.h) = (item.w.max(least), item.h.max(least));
            used(be);
            if item.t == What::Frame { let k = item.i; put(be, vec![item.clone()], &[], w, cx); if let Some(e) = easel(be) { e.sel = [k].into(); } write(be, item, false, w, cx); } else { write(be, item, true, w, cx); }
        }
        Deed::Pen { mut pts, shape, .. } => {
            let s = be.prefs.draw.clone();
            if pts.last().is_some_and(|l| (*l - q).len() * z > 0.6) { pts.push(q); }
            let i = shape.unwrap_or_else(|| {
                let mut l = thin(&pts, 0.45 / z);
                let mut off = 1. / z;
                // The server takes so much and no more.
                while l.len() > 5000 { l = thin(&l, off); off *= 2.; }
                let r = Rect::all(l.iter().map(|q| Rect { x: q.x, y: q.y, w: 0., h: 0. })).unwrap_or_default();
                let mut i = mine(be, What::Pen, r);
                i.p = pack(&l.iter().map(|q| *q - p(r.x, r.y)).collect::<Vec<_>>()).into();
                if s.mark { (i.k, i.c, i.s) = ("mark".into(), s.ink, s.tip); } else { (i.c, i.s) = (s.pen, s.nib); }
                i
            });
            put(be, vec![i], &[], w, cx);
        }
    }
    cx.notify();
}
fn usual(t: What, k: &str) -> (f32, f32) { match (t, k) { (What::Note, _) => (200., 200.), (What::Frame, _) => (760., 520.), (_, "oval" | "diamond" | "hex") => (190., 130.), (_, "tri") => (170., 150.), (_, "pill") => (180., 64.), _ => (180., 100.) } }
/// Makes another one beside a thing, with a line between them, ready to be written on.
fn sprout(be: &mut Be, k: Key, side: (i8, i8), w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = seen(be) else { return };
    let Some(x) = e.get(&k) else { return };
    let gap = 90.;
    let mut i = (*x.item).clone();
    if !matches!(i.t, What::Note | What::Shape) { i = Item { c: Some(be.prefs.draw.note), w: 200., h: 200., ..Item::new(What::Note, i.rect()) }; }
    (i.i, i.txt, i.g, i.z, i.u) = (Key::new(), "".into(), None, next_z(be) + 1., be.me());
    i.x += side.0 as f32 * (x.r.w + gap); i.y += side.1 as f32 * (x.r.h + gap);
    if side.0 < 0 { i.x = x.r.x - gap - i.w; } if side.1 < 0 { i.y = x.r.y - gap - i.h; }
    // Beside the ones that are there already.
    let step = if side.0 != 0 { p(0., i.h + 30.) } else { p(i.w + 30., 0.) };
    for _ in 0..60 { if !e.things.iter().any(|y| !matches!(y.item.t, What::Line | What::Frame | What::Pen) && y.r.meets(&i.rect())) { break; } i.x += step.x; i.y += step.y; }
    let s = &be.prefs.draw;
    let mut l = mine(be, What::Line, Rect { x: x.r.mid().x, y: x.r.mid().y, w: i.rect().mid().x - x.r.mid().x, h: i.rect().mid().y - x.r.mid().y });
    (l.a, l.b, l.e, l.c, l.s, l.d) = (Some(Hold(k, 0.5, 0.5)), Some(Hold(i.i, 0.5, 0.5)), 2, s.line, s.wide, s.dash);
    let r = i.rect();
    put(be, vec![l, i.clone()], &[], w, cx);
    if let Some(e) = easel(be) { let sight = e.cam.sight(e.wide(), e.high()).grow(-60. / e.cam.z); if !sight.holds(&r) { let m = r.mid(); let z = e.cam.z; e.go_to(Cam { x: m.x - e.wide() / 2. / z, y: m.y - e.high() / 2. / z, z }); } }
    write(be, i, false, w, cx);
}
fn wheel(be: &mut Be, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Be>) {
    let now = cx.background_executor().now();
    let Some(e) = easel(be) else { return };
    e.now = now;
    let at = e.local(ev.position);
    cx.stop_propagation();
    match ev.delta {
        // One notch of a mouse wheel comes as whole lines straight up or down: it goes nearer. Two fingers push the canvas around.
        ScrollDelta::Lines(d) if ev.modifiers.control || ev.modifiers.platform || d.x == 0. && d.y != 0. && d.y.fract() == 0. && !ev.modifiers.shift => e.zoom_by((d.y.clamp(-6., 6.) * 0.085).exp(), at),
        ScrollDelta::Pixels(d) if ev.modifiers.control || ev.modifiers.platform => e.zoom_by((f32::from(d.y) * 0.0045).exp(), at),
        d => { let d = d.pixel_delta(px(36.)); e.aim = None; e.cam.x -= f32::from(d.x) / e.cam.z; e.cam.y -= f32::from(d.y) / e.cam.z; }
    }
    cx.notify();
}
pub fn hear(be: &mut Be, page: Id, user: Id, x: f32, y: f32, cx: &mut Context<Be>) {
    let clock = cx.background_executor().now();
    let Some(e) = easel(be).filter(|e| e.page == page) else { return };
    e.now = clock;
    let now = e.now;
    let to = p(x, y);
    let from = e.points.get(&user).map_or(to, |(a, b, at)| *a + (*b - *a) * (now.duration_since(*at).as_secs_f32() / 0.17).min(1.));
    e.points.insert(user, (from, to, now));
}

// ---- bringing things in
/// Where new things go: under the mouse, or into the middle.
fn drop_at(e: &Easel) -> P { if e.view.contains(&e.mouse) { e.here(e.mouse) } else { e.cam.of(p(e.wide() / 2., e.high() / 2.)) } }
/// A picture that was sent is there: it goes on the canvas.
pub fn picture(be: &mut Be, page: Id, file: Id, at: P, w: &mut Window, cx: &mut Context<Be>) {
    let Some(f) = be.s().files.get(&file).cloned() else { return };
    let (fw, fh) = (f.width.unwrap_or(480.) as f32, f.height.unwrap_or(320.) as f32);
    let k = (520. / fw.max(fh)).min(1.);
    let mut i = Item::new(What::Pic, Rect { x: at.x - fw * k / 2., y: at.y - fh * k / 2., w: (fw * k).max(20.), h: (fh * k).max(20.) });
    if !matches!(f.kind, FileKind::Image | FileKind::Video) { be.say(t("Only pictures can lie on a canvas.", "Canvas chỉ nhận ảnh."), cx); return; }
    (i.f, i.u) = (Some(file), be.me());
    i.z = be.s().board(page).map_or(1., Board::top);
    let k = i.i;
    if let Some(s) = act::draw(&be.e.store, page, &[i], &[]) { be.quiet(s, w, cx); }
    if let Some(e) = easel(be).filter(|e| e.page == page && matches!(e.deed, Deed::Rest) && e.edit.is_none()) { e.dirty = true; e.tool = Tool::Select; e.adopt = Some(k); }
}
fn take_files(be: &mut Be, l: Vec<media::From>, at: P, w: &mut Window, cx: &mut Context<Be>) {
    let Some(id) = seen(be).map(|e| e.page) else { return };
    if !may(be) { return; }
    for (n, f) in l.into_iter().take(20).enumerate() { let q = at + p((n % 4) as f32 * 60., (n / 4) as f32 * 60. + n as f32 * 12.); be.send_to_canvas(f, id, q, w, cx); }
}
fn card(be: &Be, r: Id, at: P) -> Item { let mut i = mine(be, What::Card, Rect { x: at.x - CARD.0 / 2., y: at.y - CARD.1 / 2., w: CARD.0, h: CARD.1 }); i.r = Some(r); i }
fn paste(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(c) = cx.read_from_clipboard() else { return };
    let Some(at) = seen(be).map(drop_at) else { return };
    let files = media::from_clipboard(&c);
    if !files.is_empty() { return take_files(be, files, at, w, cx); }
    let Some(s) = c.text().filter(|s| !s.trim().is_empty()) else { return };
    let mine_ = COPIED.with(|c| { let c = c.borrow(); (c.0 == s && !c.1.is_empty()).then(|| c.1.clone()) });
    let (z, me) = (next_z(be), be.me());
    if let Some(l) = mine_ {
        let r = Rect::all(l.iter().map(Item::rect)).unwrap_or_default();
        let new = copies(&l, at - r.mid(), z, me);
        let keys = new.iter().map(|i| i.i).collect();
        put(be, new, &[], w, cx);
        if let Some(e) = easel(be) { e.sel = keys; }
        return;
    }
    let s = s.trim().to_string();
    let to = io::read_link(&s).and_then(|(_, way)| match way { io::Way::Issue(k) => be.s().by_number(k.rsplit('-').next()?.parse().ok()?).map(|i| i.id), io::Way::Page(k) => Id::parse(&k).filter(|i| be.s().pages.contains_key(i)), _ => None });
    let i = if let Some(r) = to { card(be, r, at) } else {
        let long = s.chars().count() > 260 || s.lines().count() > 9;
        let mut i = if long { Item { k: "box".into(), fs: 16., ..mine(be, What::Text, Rect { x: at.x - 240., y: at.y, w: 480., h: 30. }) } } else { Item { c: Some(be.prefs.draw.note), ..mine(be, What::Note, Rect { x: at.x - 100., y: at.y - 100., w: 200., h: 200. }) } };
        i.txt = s.chars().filter(|c| !c.is_control() || *c == '\n').take(4000).collect::<String>().into();
        // One address becomes a note that shows where it leads.
        if only_link(&i.txt).is_some() { i.h = 168.; } else { fit_words(&mut i, w); }
        i
    };
    let k = i.i;
    put(be, vec![i], &[], w, cx);
    if let Some(e) = easel(be) { e.sel = [k].into(); }
}
fn copy(be: &mut Be, cx: &mut Context<Be>) -> bool {
    let Some(e) = seen(be) else { return false };
    let l: Vec<Item> = e.chosen().iter().map(|x| { let mut i = (*x.item).clone(); if let Some(c) = x.curve { (i.x, i.y, i.w, i.h) = (c.a.x, c.a.y, c.b.x - c.a.x, c.b.y - c.a.y); } i }).collect();
    if l.is_empty() { return false; }
    let words = l.iter().filter(|i| !i.txt.is_empty()).map(|i| i.txt.to_string()).collect::<Vec<_>>().join("\n");
    let s = if words.is_empty() { format!("canvas: {}", l.len()) } else { words };
    cx.write_to_clipboard(ClipboardItem::new_string(s.clone()));
    COPIED.with(|c| *c.borrow_mut() = (s, l));
    true
}
fn double(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = seen(be) else { return };
    let l: Vec<Item> = e.chosen().iter().map(|x| (*x.item).clone()).collect();
    let by = if l.len() == 1 && l[0].t != What::Line { p(l[0].w + 24., 0.) } else { p(28., 28.) };
    let new = copies(&l, by, next_z(be), be.me());
    let keys = new.iter().map(|i| i.i).collect();
    put(be, new, &[], w, cx);
    if let Some(e) = easel(be) { e.sel = keys; }
}
/// The chosen notes become issues, and their cards take the places of the notes.
pub fn to_issues(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = seen(be) else { return };
    let (page, l): (Id, Vec<Arc<Item>>) = (e.page, e.chosen().iter().filter(|x| wordy(&x.item) && !x.item.txt.trim().is_empty()).map(|x| x.item.clone()).collect());
    if l.is_empty() { return; }
    let project = be.s().pages.get(&page).and_then(|p| p.project_id);
    let mut all = Step::default();
    let (mut cards, mut gone) = (vec![], HashSet::new());
    let mut back = (vec![], vec![]);
    for i in &l {
        let (title, rest) = i.txt.trim().split_once('\n').map_or((i.txt.trim().to_string(), String::new()), |(a, b)| (a.to_string(), b.trim().to_string()));
        let (id, s) = act::create(&be.e.store, &text::truncate(&title, 180), json!({"projectId": project}), &rest, &[]);
        all.ops.extend(s.ops); all.patches.extend(s.patches);
        if let Some(b) = s.back { back.0.extend(b.0); back.1.extend(b.1); }
        let mut c = card(be, id, i.rect().mid());
        // Lines that hold the note hold its card.
        (c.i, c.z, c.g) = (Key::new(), i.z, i.g);
        gone.insert(i.i);
        cards.push((i.i, c));
    }
    let n = cards.len();
    let mut items: Vec<Item> = seen(be).unwrap().things.iter().filter(|x| x.item.t == What::Line).filter_map(|x| { let mut i = (*x.item).clone(); let mut hit = false; for h in [&mut i.a, &mut i.b] { if let Some(o) = h && let Some((_, c)) = cards.iter().find(|c| c.0 == o.0) { o.0 = c.i; hit = true; } } hit.then_some(i) }).collect();
    let keys = cards.iter().map(|c| c.1.i).collect();
    items.extend(cards.into_iter().map(|c| c.1));
    if let Some(s) = act::draw(&be.e.store, page, &items, &gone.into_iter().collect::<Vec<_>>()) { all.ops.extend(s.ops); if let Some(b) = s.back { back.0.extend(b.0); } }
    all.back = Some(back);
    all.label = plural(n, "issue made", "issues made", "issue đã tạo");
    be.act(all, w, cx);
    if let Some(e) = easel(be) { e.sel = keys; e.dirty = true; }
}
fn wordy(i: &Item) -> bool { matches!(i.t, What::Note | What::Shape | What::Text) }

// ---- order, groups, lining up
fn order(be: &mut Be, top: bool, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = seen(be) else { return };
    let l = e.chosen();
    let low = e.things.iter().map(|x| x.item.z).fold(f64::MAX, f64::min);
    let from = if top { next_z(be) } else { low - l.len() as f64 };
    let l = l.iter().enumerate().map(|(n, x)| Item { z: from + n as f64, ..(*x.item).clone() }).collect();
    put(be, l, &[], w, cx);
}
fn group(be: &mut Be, on: bool, w: &mut Window, cx: &mut Context<Be>) { let g = on.then(Key::new); change(be, w, cx, move |i| i.g = g); if on { regroup(be); } }
fn lock(be: &mut Be, on: bool, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = seen(be) else { return };
    let l = e.chosen().iter().map(|x| Item { o: on as u8, ..(*x.item).clone() }).collect();
    put(be, l, &[], w, cx);
}
#[derive(Clone, Copy, PartialEq)]
enum Lay { Left, Mid, Right, Top, Center, Foot, Across, Down, Tidy }
fn lay(be: &mut Be, how: Lay, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = seen(be) else { return };
    let mut l: Vec<Item> = e.chosen().iter().filter(|x| x.item.t != What::Line && !Easel::shut(&x.item)).map(|x| (*x.item).clone()).collect();
    if l.len() < 2 { return; }
    let r = Rect::all(l.iter().map(Item::rect)).unwrap();
    match how {
        Lay::Left => for i in &mut l { i.x = r.x; }, Lay::Mid => for i in &mut l { i.x = r.mid().x - i.w / 2.; }, Lay::Right => for i in &mut l { i.x = r.right() - i.w; },
        Lay::Top => for i in &mut l { i.y = r.y; }, Lay::Center => for i in &mut l { i.y = r.mid().y - i.h / 2.; }, Lay::Foot => for i in &mut l { i.y = r.foot() - i.h; },
        Lay::Across => { l.sort_by(|a, b| a.rect().mid().x.total_cmp(&b.rect().mid().x)); let gap = (r.w - l.iter().map(|i| i.w).sum::<f32>()) / (l.len() - 1) as f32; let mut x = r.x; for i in &mut l { i.x = x; x += i.w + gap; } }
        Lay::Down => { l.sort_by(|a, b| a.rect().mid().y.total_cmp(&b.rect().mid().y)); let gap = (r.h - l.iter().map(|i| i.h).sum::<f32>()) / (l.len() - 1) as f32; let mut y = r.y; for i in &mut l { i.y = y; y += i.h + gap; } }
        Lay::Tidy => {
            // Rows as they were meant: what overlaps in height belongs together. Then even gaps.
            l.sort_by(|a, b| a.rect().mid().y.total_cmp(&b.rect().mid().y));
            let mut rows: Vec<Vec<Item>> = vec![];
            for i in l.drain(..) { match rows.last_mut() { Some(r) if i.rect().mid().y < r[0].y + r[0].h => r.push(i), _ => rows.push(vec![i]) } }
            let n = (rows.iter().map(Vec::len).sum::<usize>() as f32).sqrt().ceil() as usize;
            let most = rows.iter().map(Vec::len).max().unwrap_or(1).max(if rows.len() == 1 { 1 } else { n });
            let all: Vec<Item> = rows.into_iter().flat_map(|mut r| { r.sort_by(|a, b| a.x.total_cmp(&b.x)); r }).collect();
            let (mut y, gap) = (r.y, 24.);
            for c in all.chunks(most) { let mut x = r.x; let mut tall = 0f32; for i in c { let mut i = i.clone(); (i.x, i.y) = (x, y); x += i.w + gap; tall = tall.max(i.h); l.push(i); } y += tall + gap; }
        }
    }
    put(be, l, &[], w, cx);
}

// ---- keys
pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    refresh(be, cx);
    let can = may(be);
    let Some(e) = easel(be) else { return false };
    let any = !e.sel.is_empty();
    let mid = p(e.wide() / 2., e.high() / 2.);
    let tool = |be: &mut Be, x: Tool| { if can || x == Tool::Hand || x == Tool::Select { set_tool(be, x, false); } };
    match name {
        "v" => tool(be, Tool::Select), "h" => tool(be, Tool::Hand), "s" | "n" => tool(be, Tool::Note), "t" => tool(be, Tool::Text), "f" => tool(be, Tool::Frame), "e" => tool(be, Tool::Erase),
        "r" | "o" | "d" => { be.prefs.draw.kind = match name { "r" => "rect", "o" => "oval", _ => "diamond" }.into(); tool(be, Tool::Shape); }
        "a" | "l" => { be.prefs.draw.plain = name == "l"; tool(be, Tool::Line); }
        "p" | "m" => { be.prefs.draw.mark = name == "m"; tool(be, Tool::Pen); }
        "i" => { if can { pick_card(be, Spot::Named("tool-card".into()), w, cx); } }
        "space" => e.space = true,
        "escape" => {
            if !matches!(e.deed, Deed::Rest) { e.deed = Deed::Rest; e.live.clear(); e.gone.clear(); e.guides.clear(); e.grab = None; e.dirty = true; }
            else if e.pop.is_some() { e.pop = None; } else if e.tool != Tool::Select { (e.tool, e.keep) = (Tool::Select, false); } else { e.sel.clear(); }
        }
        "ctrl-=" | "ctrl-+" | "=" | "+" => e.zoom_by(1.25, mid), "ctrl--" | "-" => e.zoom_by(0.8, mid),
        "0" | "ctrl-0" => e.zoom_by(1. / e.cam.z, mid), "1" | "!" => e.fit(), "2" | "@" => if let Some(r) = e.box_of() { e.show(r, 2.); },
        "ctrl-a" => e.sel = e.things.iter().filter(|x| !Easel::shut(&x.item)).map(|x| x.item.i).collect(),
        "ctrl-c" => { return copy(be, cx); }
        "ctrl-v" => if can { paste(be, w, cx); },
        _ if !any => return false,
        "ctrl-x" => { if copy(be, cx) && can { let l = easel(be).unwrap().sel.clone(); remove(be, l, w, cx); } }
        _ if !can => return false,
        "delete" | "backspace" => { let l = e.sel.clone(); remove(be, l, w, cx); }
        "ctrl-d" => double(be, w, cx),
        "ctrl-g" => group(be, true, w, cx), "ctrl-shift-g" => group(be, false, w, cx),
        "ctrl-l" => { let on = !e.chosen().iter().all(|x| Easel::shut(&x.item)); lock(be, on, w, cx); }
        "ctrl-]" => order(be, true, w, cx), "ctrl-[" => order(be, false, w, cx),
        "enter" => if e.sel.len() == 1 { let k = *e.sel.iter().next().unwrap(); open(be, k, w, cx); },
        "tab" => if e.sel.len() == 1 { let k = *e.sel.iter().next().unwrap(); if e.get(&k).is_some_and(|x| !matches!(x.item.t, What::Line | What::Pen | What::Frame)) { sprout(be, k, (1, 0), w, cx); } },
        "left" | "right" | "up" | "down" | "shift-left" | "shift-right" | "shift-up" | "shift-down" => {
            let k = if name.starts_with("shift-") { 10. } else { 1. };
            let d = match name.trim_start_matches("shift-") { "left" => p(-k, 0.), "right" => p(k, 0.), "up" => p(0., -k), _ => p(0., k) };
            for i in e.chosen().iter().filter(|x| !Easel::shut(&x.item)).map(|x| { let mut i = (*x.item).clone(); i.x += d.x; i.y += d.y; i }).collect::<Vec<_>>() { e.live.insert(i.i, Arc::new(i)); }
            (e.nudged, e.dirty, e.turn) = (true, true, e.turn + 1);
            // One change for a row of presses.
            let n = e.turn;
            cx.spawn_in(w, async move |be, cx| { cx.background_executor().timer(Duration::from_millis(420)).await; let _ = be.update_in(cx, |be, w, cx| if seen(be).is_some_and(|e| e.nudged && e.turn == n) { settle(be, w, cx); }); }).detach();
        }
        _ => return false,
    }
    cx.notify();
    true
}
pub fn lifted(be: &mut Be, ev: &KeyUpEvent, cx: &mut Context<Be>) { if ev.keystroke.key == "space" && let Some(e) = easel(be) && e.space { e.space = false; cx.notify(); } }
fn set_tool(be: &mut Be, x: Tool, keep: bool) { let Some(e) = easel(be) else { return }; e.tool = x; e.keep = keep || matches!(x, Tool::Pen | Tool::Erase | Tool::Hand); e.pop = None; e.over = None; if !matches!(x, Tool::Select | Tool::Hand) { e.sel.clear(); } }
fn pick_card(be: &mut Be, at: Spot, w: &mut Window, cx: &mut Context<Be>) {
    menu::issue(be, at, t("Which issue?", "Issue nào?"), vec![], None, |be, id, w, cx| if let (Some(id), Some(e)) = (id, seen(be)) {
        // Into the middle, and a little lower when there is one already.
        let mut q = e.cam.of(p(e.wide() / 2., e.high() / 2.));
        while e.things.iter().any(|x| x.item.t == What::Card && (x.r.mid() - q).len() < 8.) { q = q + p(22., 22.); }
        let i = card(be, id, q);
        let k = i.i;
        put(be, vec![i], &[], w, cx);
        if let Some(e) = easel(be) { e.sel = [k].into(); }
    }, w, cx);
}
fn more_menu(be: &mut Be, at: Spot, w: &mut Window, cx: &mut Context<Be>) {
    let here = at.clone();
    menu::open(be, at, None, std::rc::Rc::new(move |be, _| {
        let Some(e) = seen(be) else { return vec![] };
        let (can, l) = (may(be), e.chosen());
        let mut v = vec![];
        if l.is_empty() {
            if can { v.push(icon_item(Icon::PLUS, t("Paste", "Dán"), paste).side("Ctrl V")); let at = here.clone(); v.push(icon_item(Icon::CARDS, t("Card of an issue…", "Thẻ issue…"), move |be, w, cx| pick_card(be, at.clone(), w, cx)).side("I")); }
            v.push(icon_item(Icon::SELECTION_ALL, t("Choose everything", "Chọn tất cả"), |be, w, cx| { key(be, "ctrl-a", w, cx); }).side("Ctrl A"));
            v.push(icon_item(Icon::ARROWS_OUT, t("Show everything", "Xem toàn bộ"), |be, w, cx| { key(be, "1", w, cx); }).side("1"));
            return v;
        }
        let (many, shut) = (l.len() > 1, l.iter().all(|x| Easel::shut(&x.item)));
        if !many && let Some(u) = l[0].item.txt.split_whitespace().find_map(only_link).and_then(md::safe_url).map(str::to_string) { v.push(icon_item(Icon::ARROW_SQUARE_OUT, t("Open the link", "Mở link"), move |be, w, cx| match io::read_link(&u) { Some((g, way)) if g == be.e.url() => be.follow(way, w, cx), _ => cx.open_url(&u) })); }
        if can && !shut {
            let n = l.iter().filter(|x| wordy(&x.item) && !x.item.txt.trim().is_empty()).count();
            if n > 0 { v.push(icon_item(Icon::CARDS, if n == 1 { t("Turn into an issue", "Biến thành issue").to_string() } else { t(format!("Turn into {n} issues"), format!("Biến thành {n} issue")) }, to_issues)); }
            v.push(icon_item(Icon::COPY, t("Duplicate", "Nhân đôi"), double).side("Ctrl D"));
        }
        v.push(icon_item(Icon::COPY_SIMPLE, t("Copy", "Chép"), |be, _, cx| { copy(be, cx); }).side("Ctrl C"));
        if can && !shut {
            if many {
                v.push(head(t("Line up", "Sắp thẳng")));
                for (i, en, vi, how) in [(Icon::SQUARES_FOUR, "Tidy up", "Xếp gọn", Lay::Tidy), (Icon::ALIGN_LEFT, "Left", "Trái", Lay::Left), (Icon::ALIGN_CENTER_HORIZONTAL, "Middle", "Giữa theo chiều ngang", Lay::Mid), (Icon::ALIGN_RIGHT, "Right", "Phải", Lay::Right), (Icon::ALIGN_TOP, "Top", "Trên", Lay::Top), (Icon::ALIGN_CENTER_VERTICAL, "Centre", "Giữa theo chiều dọc", Lay::Center), (Icon::ALIGN_BOTTOM, "Bottom", "Dưới", Lay::Foot)] { v.push(icon_item(i, t(en, vi), move |be, w, cx| lay(be, how, w, cx))); }
                if l.len() > 2 { v.push(icon_item(Icon::COLUMNS, t("Even gaps across", "Cách đều ngang"), |be, w, cx| lay(be, Lay::Across, w, cx))); v.push(icon_item(Icon::ROWS, t("Even gaps down", "Cách đều dọc"), |be, w, cx| lay(be, Lay::Down, w, cx))); }
                v.push(head(t("Together", "Gom lại")));
                let one = l[0].item.g.is_some() && l.iter().all(|x| x.item.g == l[0].item.g);
                v.push(if one { icon_item(Icon::SELECTION, t("Ungroup", "Tách nhóm"), |be, w, cx| group(be, false, w, cx)).side("Ctrl ⇧ G") } else { icon_item(Icon::SELECTION_ALL, t("Group", "Nhóm lại"), |be, w, cx| group(be, true, w, cx)).side("Ctrl G") });
            }
            v.push(icon_item(Icon::STACK, t("Bring to the front", "Đưa lên trên cùng"), |be, w, cx| order(be, true, w, cx)).side("Ctrl ]"));
            v.push(icon_item(Icon::STACK_SIMPLE, t("Send to the back", "Đưa xuống dưới cùng"), |be, w, cx| order(be, false, w, cx)).side("Ctrl ["));
        }
        if can { v.push(icon_item(if shut { Icon::LOCK_OPEN } else { Icon::LOCK_SIMPLE }, if shut { t("Unlock", "Mở khóa") } else { t("Lock in place", "Khóa tại chỗ") }, move |be, w, cx| lock(be, !shut, w, cx)).side("Ctrl L")); }
        if can && !shut { v.push(icon_item(Icon::TRASH, t("Delete", "Xóa"), |be, w, cx| { let l = easel(be).map(|e| e.sel.clone()).unwrap_or_default(); remove(be, l, w, cx); }).side("Del").bad()); }
        v
    }), w, cx);
}

// ---- on the screen
/// Drawn before everything else of the canvas: where it is, and what moves.
fn ready(be: &mut Be, b: Bounds<Pixels>, w: &mut Window, cx: &mut Context<Be>) {
    let page = match seen(be) { Some(e) => e.page, None => return };
    let here = known(be, page);
    let Some(mut e) = be.paper.as_mut().and_then(|p| p.easel.take()) else { return };
    if e.view.size != b.size && e.placed && e.view.size.width > px(1.) { e.cam.x -= f32::from(b.size.width - e.view.size.width) / 2. / e.cam.z; e.cam.y -= f32::from(b.size.height - e.view.size.height) / 2. / e.cam.z; }
    e.view = b;
    e.now = cx.background_executor().now();
    e.sync(be.s().board(page));
    if !e.placed && here { e.placed = true; e.fit(); if let Some(Aim::Fly { to, .. }) = e.aim.take() { e.cam = to; } }
    // Near the edge with something in my hand, the canvas comes along.
    let mut push = false;
    if matches!(e.deed, Deed::Move { went: true, .. } | Deed::Rub { .. } | Deed::Make { .. } | Deed::Wire { .. } | Deed::Size { .. }) {
        let (q, edge) = (e.local(e.mouse), 26.);
        let by = |v: f32, most: f32| if v < edge { v - edge } else if v > most - edge { v - most + edge } else { 0. };
        let d = p(by(q.x, e.wide()).clamp(-60., 60.), by(q.y, e.high()).clamp(-60., 60.));
        if d.len() > 0.5 { e.cam.x += d.x * 0.28 / e.cam.z; e.cam.y += d.y * 0.28 / e.cam.z; push = true; }
    }
    let more = e.tick() | push | e.points.values().any(|p| e.now.duration_since(p.2) < Duration::from_millis(190));
    if let Some(p) = &mut be.paper { p.easel = Some(e); }
    if push { let m = w.modifiers(); drag(be, m, w, cx); }
    if more { again(w, cx); }
}
fn again(w: &mut Window, cx: &mut Context<Be>) { let be = cx.weak_entity(); w.on_next_frame(move |_, cx| { let _ = be.update(cx, |_, cx| cx.notify()); }); }
fn pt(b: &Bounds<Pixels>, q: P) -> Point<Pixels> { point(b.origin.x + px(q.x), b.origin.y + px(q.y)) }
fn at_window(b: &Bounds<Pixels>, r: Rect) -> Bounds<Pixels> { Bounds::new(pt(b, p(r.x, r.y)), size(px(r.w), px(r.h))) }
fn knob(b: &Bounds<Pixels>, q: P, r: f32, body: Hsla, edge: Hsla, round: bool, w: &mut Window) { w.paint_quad(PaintQuad { bounds: Bounds::centered_at(pt(b, q), size(px(r * 2.), px(r * 2.))), corner_radii: Corners::all(px(if round { r } else { 2.5 })), background: body.into(), border_widths: Edges::all(px(1.5)), border_color: edge.into(), ..fill(*b, body) }); }

fn paint(be: &mut Be, b: Bounds<Pixels>, hit: &Hitbox, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = be.paper.as_mut().and_then(|p| p.easel.take()) else { return };
    let c = th();
    let cam = e.cam;
    let sight = cam.sight(e.wide(), e.high());
    let window = Rect { x: b.origin.x.into(), y: b.origin.y.into(), w: b.size.width.into(), h: b.size.height.into() };
    w.with_content_mask(Some(ContentMask { bounds: b }), |w| {
        ground(b, &cam, w);
        let title = 26. / cam.z;
        let list: Vec<&Thing> = e.things.iter().filter(|x| x.r.w.max(x.r.h) * cam.z > 0.5 && if x.item.t == What::Frame { Rect { y: x.r.y - title, h: x.r.h + title, ..x.r }.meets(&sight) } else { x.r.meets(&sight) }).collect();
        let crowd = list.len() > 500;
        let brush = Brush { o: b.origin, cam, s: w.scale_factor(), moving: e.moving(), left: std::cell::Cell::new(if e.moving() { 60 } else { 260 }), crowd, pictures: list.len() < 3000 };
        let editing = e.edit.as_ref().map(|x| x.key);
        for x in &list {
            let on = editing == Some(x.item.i);
            if e.gone.contains(&x.item.i) { w.with_element_opacity(Some(0.25), |w| brush.thing(x, on, &be.e.store, w, cx)); } else { brush.thing(x, on, &be.e.store, w, cx); }
        }
        if brush.left.get() < 0 { again(w, cx); }

        // What my pen is drawing.
        if let Deed::Pen { pts, shape, .. } = &e.deed {
            let s = &be.prefs.draw;
            match shape {
                Some(i) => brush.thing(&Thing::new(Arc::new(i.clone()), None, None), false, &be.e.store, w, cx),
                None => {
                    let i = Item { k: if s.mark { "mark".into() } else { "".into() }, s: if s.mark { s.tip } else { s.nib }, ..Item::new(What::Pen, Rect::default()) };
                    let l: Vec<P> = pts.iter().map(|q| { let q = brush.at(*q); p(q.x.into(), q.y.into()) }).collect();
                    let wide = (width_of(&i) * cam.z).max(0.7);
                    if s.mark { let ink = mark_ink(s.ink); marker(&l, wide, ink, w); } else { scribble(&l, wide, strong(s.pen), &window, w); }
                }
            }
        }
        // What is chosen, and what is under the mouse.
        let edge = |r: Rect, wide: f32, ink: Hsla, w: &mut Window| w.paint_quad(outline(at_window(&b, r), ink, BorderStyle::Solid).border_widths(px(wide)).corner_radii(px(3.)));
        let lined = |x: &Thing, ink: Hsla, w: &mut Window| if let Some(l) = &x.curve { let at = |q: P| { let q = brush.at(q); p(q.x.into(), q.y.into()) }; stroke(at(l.a), at(l.c), at(l.b), (width_of(&x.item) * cam.z).max(1.) + 4., ink, 0., 0., &window, w); };
        if let Some(k) = e.over.filter(|k| !e.sel.contains(k) && matches!(e.deed, Deed::Rest)) && let Some(x) = e.get(&k) { if x.curve.is_some() { lined(x, c.water.opacity(0.28), w); } else { edge(cam.rect(x.r), 1.2, c.water.opacity(0.7), w); } }
        if let Some(x) = e.grab.and_then(|k| e.get(&k)) {
            edge(cam.rect(x.r).grow(3.), 2., c.hot, w);
            for s in [(0.5, 0.), (1., 0.5), (0.5, 1.), (0., 0.5)] { knob(&b, cam.to(x.r.at(s.0, s.1)), 4., c.card, c.hot, true, w); }
        }
        let calm_ = matches!(e.deed, Deed::Rest | Deed::Size { .. } | Deed::Bend { .. });
        if !e.sel.is_empty() && e.edit.is_none() {
            let l = e.chosen();
            if l.len() < 400 { for x in l.iter().filter(|x| x.r.meets(&sight) && (x.curve.is_none() || e.sel.len() > 1)) { if x.curve.is_some() { lined(x, c.water.opacity(0.22), w); } else { edge(cam.rect(x.r), 1.3, if Easel::shut(&x.item) { c.ink3 } else { c.water }, w); } } }
            if let [x] = l[..] && let Some(k) = x.curve && !matches!(e.deed, Deed::Wire { .. }) {
                for q in [k.a, k.b] { knob(&b, cam.to(q), 5., c.card, c.water, true, w); }
                knob(&b, cam.to(k.at(0.5)), 4., c.water, c.card, true, w);
            } else if calm_ && e.sizable() && let Some(r) = e.box_of() {
                let r = cam.rect(r).grow(4.);
                if l.len() > 1 { edge(r, 1., c.water.opacity(0.6), w); }
                for (g, q) in Easel::grips(r) { if g.0 != 0 && g.1 != 0 { knob(&b, q, 4.5, c.card, c.water, false, w); } }
            }
            if matches!(e.deed, Deed::Rest) && let Some((_, l)) = e.dots() { let m = e.local(e.mouse); for (_, q) in l { let near = (q - m).len() < 11.; knob(&b, q, if near { 6.5 } else { 3.5 }, if near { c.hot } else { c.water.opacity(0.55) }, if near { c.card } else { transparent_black() }, true, w); } }
        }
        for (a, z) in &e.guides { let (a, z) = (cam.to(*a), cam.to(*z)); let r = Rect::of(a, z); w.paint_quad(fill(at_window(&b, Rect { w: r.w.max(1.), h: r.h.max(1.), ..r }), c.hot)); }
        if let Deed::Rub { from, .. } = &e.deed { let r = Rect::of(cam.to(*from), e.local(e.mouse)); w.paint_quad(fill(at_window(&b, r), c.water.opacity(0.1))); edge(r, 1., c.water.opacity(0.7), w); }
        if matches!(e.tool, Tool::Erase) && e.view.contains(&e.mouse) { knob(&b, e.local(e.mouse), 7., c.card.opacity(0.6), c.ink3, true, w); }

        // The others.
        for (u, (from, to, at)) in &e.points {
            let past = e.now.duration_since(*at).as_secs_f32();
            let Some(u) = be.s().users.get(u).filter(|_| past < 12.) else { continue };
            if !others(be, e.page).iter().any(|x| x.0.id == u.id) { continue; }
            let q = cam.to(*from + (*to - *from) * (past / 0.17).min(1.));
            let ink = hex(&u.color);
            let o = pt(&b, q);
            let mut a = PathBuilder::fill();
            for (n, d) in [(0., 0.), (4.6, 14.6), (7.4, 8.6), (13.6, 6.)].into_iter().enumerate() { let z = point(o.x + px(d.0), o.y + px(d.1)); if n == 0 { a.move_to(z); } else { a.line_to(z); } }
            a.close();
            if let Ok(a) = a.build() { w.paint_path(a, ink); }
            let name = text::truncate(&u.name, 22);
            let l = w.text_system().shape_line(name.clone().into(), px(11.5), &[TextRun { len: name.len(), font: Font { weight: FontWeight::SEMIBOLD, ..font(SANS) }, color: on(ink), background_color: None, underline: None, strikethrough: None }], None);
            let r = Bounds::new(o + point(px(12.), px(14.)), size(l.width() + px(12.), px(19.)));
            w.paint_quad(fill(r, ink).corner_radii(px(7.)));
            let _ = l.paint(r.origin + point(px(6.), px(0.)), px(19.), TextAlign::Left, None, w, cx);
        }
    });
    w.set_cursor_style(pointer(&e, may_now(be, &e)), hit);
    if let Some(p) = &mut be.paper { p.easel = Some(e); }
    let (a, z) = (cx.weak_entity(), cx.weak_entity());
    w.on_mouse_event(move |ev: &MouseMoveEvent, phase, w, cx| if phase == DispatchPhase::Bubble { let _ = a.update(cx, |be, cx| moved(be, ev, w, cx)); });
    w.on_mouse_event(move |ev: &MouseUpEvent, phase, w, cx| if phase == DispatchPhase::Bubble { let _ = z.update(cx, |be, cx| up(be, ev, w, cx)); });
}
fn may_now(be: &Be, e: &Easel) -> bool { be.can() && be.s().pages.get(&e.page).is_some_and(|p| p.trashed_at.is_none()) }
fn pointer(e: &Easel, can: bool) -> CursorStyle {
    match &e.deed { Deed::Pan { .. } => return CursorStyle::ClosedHand, Deed::Move { went: true, copy, .. } => return if *copy { CursorStyle::DragCopy } else { CursorStyle::ClosedHand }, Deed::Rest => {} _ => return CursorStyle::Crosshair }
    if e.space || e.tool == Tool::Hand { return CursorStyle::OpenHand; }
    match e.tool { Tool::Text => return CursorStyle::IBeam, Tool::Select => {} _ => return CursorStyle::Crosshair }
    let at = e.local(e.mouse);
    if can && !e.sel.is_empty() {
        if e.dots().is_some_and(|d| d.1.iter().any(|d| (d.1 - at).len() < 9.)) { return CursorStyle::PointingHand; }
        if e.sizable() && let Some(r) = e.box_of() {
            let s = e.cam.rect(r).grow(4.);
            for (g, c) in Easel::grips(s) { if g.0 != 0 && g.1 != 0 { if (c.x - at.x).abs() < 7.5 && (c.y - at.y).abs() < 7.5 { return if g.0 == g.1 { CursorStyle::ResizeUpLeftDownRight } else { CursorStyle::ResizeUpRightDownLeft }; } } else if g.0 == 0 { if (at.y - c.y).abs() < 5. && at.x > s.x + 8. && at.x < s.right() - 8. && s.h > 26. { return CursorStyle::ResizeUpDown; } } else if (at.x - c.x).abs() < 5. && at.y > s.y + 8. && at.y < s.foot() - 8. { return CursorStyle::ResizeLeftRight; } }
        }
    }
    if e.over.is_some() { CursorStyle::PointingHand } else { CursorStyle::Arrow }
}

/// The names of the colours, as round buttons.
fn swatches(name: &'static str, now: Option<u8>, plain: bool, look: u8, cx: &mut Context<Be>, pick: impl Fn(&mut Be, Option<u8>, &mut Window, &mut Context<Be>) + Clone + 'static) -> Div {
    let c = th();
    let mut r = row().gap(px(3.));
    let one = |k: Option<u8>| match look { 1 => k.map_or(c.card, soft), 2 => mark_ink(k).alpha(1.), _ => strong(k) };
    for k in (if plain { vec![None] } else { vec![] }).into_iter().chain((0..TONES.len() as u8).map(Some)) {
        if plain && k == Some(11) { continue; }
        let (pick, words) = (pick.clone(), k.map_or(t("Usual", "Mặc định"), |k| t(TONES[k as usize].1, TONES[k as usize].2)));
        r = r.child(row().id((name, k.map_or(99, |k| k as usize))).flex_none().justify_center().size(px(23.)).rounded_full().border_2().border_color(if now == k { c.hot } else { transparent_black() }).cursor_pointer().hover(move |s| s.border_color(c.line2)).tooltip(tip(words, ""))
            .child(div().size(px(15.)).rounded_full().bg(one(k)).border_1().border_color(c.ink.opacity(0.16))).on_click(cx.listener(move |be, _, w, cx| pick(be, k, w, cx))));
    }
    r
}
fn sep() -> Div { div().flex_none().w(px(1.)).h(px(20.)).mx(px(3.)).bg(th().line) }
fn tool_btn(id: &'static str, i: Icon, words: &'static str, k: &'static str, on: bool) -> Stateful<Div> { let c = th(); icon_btn(id, i, words, k).size(px(34.)).rounded(px(9.)).when(on, |d| d.bg(c.hot).text_color(c.on_hot).hover(move |s| s.bg(c.hot2).text_color(c.on_hot))) }
fn pill() -> Div { let c = th(); row().gap(px(2.)).px(px(6.)).rounded(px(13.)).border_1().border_color(c.line).bg(c.card).shadow_lg().occlude() }
/// A line of a certain width and pattern, to choose from.
fn sample(wide: f32, dash: u8, ink: Hsla) -> impl IntoElement { canvas(|_, _, _| (), move |b, _, w, _| { let (a, z) = (p(f32::from(b.left()) + 3., b.center().y.into()), p(f32::from(b.right()) - 3., b.center().y.into())); let d = match dash { 1 => 9., 2 => -5.5, _ => 0. }; stroke(a, (a + z) * 0.5, z, wide, ink, d, 0., &Rect { x: 0., y: 0., w: 1e5, h: 1e5 }, w); }).w(px(24.)).h(px(18.)) }
fn choice(id: impl Into<ElementId>, on: bool, words: &'static str) -> Stateful<Div> { let c = th(); row().id(id).flex_none().justify_center().h(px(28.)).min_w(px(28.)).px(px(4.)).rounded(px(7.)).cursor_pointer().when(on, |d| d.bg(c.bg3)).hover(move |s| s.bg(c.bg3)).tooltip(tip(words, "")) }
const KINDS: [(&str, Icon, &str, &str); 6] = [("rect", Icon::RECTANGLE, "Box", "Hộp"), ("pill", Icon::PILL, "Pill", "Viên thuốc"), ("oval", Icon::CIRCLE, "Oval", "Bầu dục"), ("diamond", Icon::DIAMOND, "Diamond", "Hình thoi"), ("tri", Icon::TRIANGLE, "Triangle", "Tam giác"), ("hex", Icon::HEXAGON, "Hexagon", "Lục giác")];
const BODIES: [(&str, &str); 3] = [("Soft", "Nhạt"), ("Edge only", "Chỉ viền"), ("Full", "Đậm")];
const SIZES: [(f32, &str); 6] = [(0., "Auto"), (14., "S"), (20., "M"), (30., "L"), (46., "XL"), (72., "XXL")];
fn body_sign(l: u8, k: Option<u8>) -> Div { let d = Item { l, c: k, ..Item::new(What::Shape, Rect::default()) }; let (b, e, _) = dress(&d); div().size(px(15.)).rounded(px(4.)).bg(b).border_2().border_color(e) }

impl Be {
    fn restyle(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Style)) { f(&mut self.prefs.draw); self.save_prefs(); cx.notify(); }
    /// What can be set for the tool in my hand, over the row of tools.
    fn tool_options(&self, tool: Tool, cx: &mut Context<Self>) -> Option<Div> {
        let (c, s) = (th(), self.prefs.draw.clone());
        let widths = |now: u8, name: &'static str, l: [f32; 3], cx: &mut Context<Self>, f: fn(&mut Style, u8)| row().gap(px(1.)).children(l.into_iter().enumerate().map(|(n, x)| choice((name, n), now == n as u8, [t("Thin", "Mảnh"), t("Middle", "Vừa"), t("Thick", "Dày")][n]).child(sample(x, 0, c.ink2)).on_click(cx.listener(move |be, _, _, cx| be.restyle(cx, |s| f(s, n as u8))))).collect::<Vec<_>>()).into_any_element();
        let d = pill().h(px(40.));
        Some(match tool {
            Tool::Note => d.child(swatches("o-note", Some(s.note), false, 1, cx, |be, k, _, cx| be.restyle(cx, |s| s.note = k.unwrap_or(0)))),
            Tool::Shape => d.children(KINDS.map(|(k, i, en, vi)| choice(k, s.kind == k, t(en, vi)).text_color(c.ink2).child(ic(i, 17.)).on_click(cx.listener(move |be, _, _, cx| be.restyle(cx, |s| s.kind = k.into()))))).child(sep())
                .children((0..3u8).map(|n| choice(("o-body", n as usize), s.body == n, t(BODIES[n as usize].0, BODIES[n as usize].1)).child(body_sign(n, s.shape)).on_click(cx.listener(move |be, _, _, cx| be.restyle(cx, |s| s.body = n)))).collect::<Vec<_>>()).child(sep())
                .child(swatches("o-shape", s.shape, false, (s.body == 0) as u8, cx, |be, k, _, cx| be.restyle(cx, |s| s.shape = k))),
            Tool::Line => d.child(choice("o-arrow", !s.plain, t("Arrow", "Mũi tên")).text_color(c.ink2).child(ic(Icon::ARROW_UP_RIGHT, 16.)).on_click(cx.listener(|be, _, _, cx| be.restyle(cx, |s| s.plain = false)))).child(choice("o-line", s.plain, t("Line", "Đường thẳng")).text_color(c.ink2).child(ic(Icon::LINE_SEGMENT, 16.)).on_click(cx.listener(|be, _, _, cx| be.restyle(cx, |s| s.plain = true)))).child(sep())
                .child(widths(s.wide, "o-lw", [2., 3.5, 5.5], cx, |s, n| s.wide = n)).child(sep())
                .children((0..3u8).map(|n| choice(("o-dash", n as usize), s.dash == n, [t("Whole", "Liền"), t("Dashes", "Gạch"), t("Dots", "Chấm")][n as usize]).child(sample(2., n, c.ink2)).on_click(cx.listener(move |be, _, _, cx| be.restyle(cx, |s| s.dash = n)))).collect::<Vec<_>>()).child(sep())
                .child(swatches("o-line-c", s.line, true, 0, cx, |be, k, _, cx| be.restyle(cx, |s| s.line = k))),
            Tool::Pen => d.child(choice("o-pen", !s.mark, t("Pen", "Bút")).text_color(c.ink2).child(ic(Icon::PEN_NIB, 16.)).on_click(cx.listener(|be, _, _, cx| be.restyle(cx, |s| s.mark = false)))).child(choice("o-mark", s.mark, t("Highlighter", "Bút dạ quang")).text_color(c.ink2).child(ic(Icon::HIGHLIGHTER, 16.)).on_click(cx.listener(|be, _, _, cx| be.restyle(cx, |s| s.mark = true)))).child(sep())
                .child(if s.mark { widths(s.tip, "o-tip", [7., 10., 14.], cx, |s, n| s.tip = n) } else { widths(s.nib, "o-nib", [2.4, 5., 8.], cx, |s, n| s.nib = n) }).child(sep())
                .child(if s.mark { swatches("o-ink", s.ink, false, 2, cx, |be, k, _, cx| be.restyle(cx, |s| s.ink = k)) } else { swatches("o-pen-c", s.pen, true, 0, cx, |be, k, _, cx| be.restyle(cx, |s| s.pen = k)) }),
            _ => return None,
        })
    }
    fn tools_bar(&self, e: &Easel, cx: &mut Context<Self>) -> Div {
        let s = &self.prefs.draw;
        let shape = KINDS.iter().find(|k| k.0 == s.kind).map_or(Icon::RECTANGLE, |k| k.1);
        let mut l = pill().h(px(48.));
        // Pressed twice, a tool stays until another is taken.
        let one = |id: &'static str, i: Icon, words: &'static str, k: &'static str, x: Tool, cx: &mut Context<Self>| tool_btn(id, i, words, k, e.tool == x).on_click(cx.listener(move |be, ev: &ClickEvent, _, cx| { set_tool(be, x, ev.click_count() > 1); cx.notify(); }))
            .when(e.tool == x && e.keep && !matches!(x, Tool::Pen | Tool::Erase | Tool::Hand), |d| d.child(div().absolute().bottom(px(3.)).left(px(15.)).size(px(4.)).rounded_full().bg(th().on_hot)));
        l = l.child(one("tl-v", Icon::CURSOR, t("Choose and move", "Chọn và kéo"), "V", Tool::Select, cx)).child(one("tl-h", Icon::HAND, t("Push the canvas", "Kéo cả canvas"), t("H or space", "H hoặc phím cách"), Tool::Hand, cx)).child(sep())
            .child(one("tl-n", Icon::NOTE_BLANK, t("Sticky note", "Giấy ghi chú"), "N", Tool::Note, cx)).child(one("tl-t", Icon::TEXT_T, t("Text", "Chữ"), "T", Tool::Text, cx)).child(one("tl-r", shape, t("Shape", "Hình khối"), "R  O  D", Tool::Shape, cx))
            .child(one("tl-a", if s.plain { Icon::LINE_SEGMENT } else { Icon::ARROW_UP_RIGHT }, t("Arrow or line", "Mũi tên, đường nối"), "A  L", Tool::Line, cx)).child(one("tl-p", if s.mark { Icon::HIGHLIGHTER } else { Icon::PEN_NIB }, t("Pen and highlighter", "Bút vẽ, bút dạ quang"), "P  M", Tool::Pen, cx)).child(one("tl-e", Icon::ERASER, t("Eraser", "Cục tẩy"), "E", Tool::Erase, cx)).child(sep())
            .child(one("tl-f", Icon::FRAME_CORNERS, t("Frame", "Khung gom nhóm"), "F", Tool::Frame, cx))
            .child(tool_btn("tl-i", Icon::IMAGE, t("Picture", "Ảnh"), t("or drop one", "hoặc kéo thả"), false).on_click(cx.listener(|_, _, w, cx| {
                let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
                cx.spawn_in(w, async move |be, cx| if let Ok(Ok(Some(l))) = rx.await { let _ = be.update_in(cx, |be, w, cx| if let Some(q) = seen(be).map(|e| e.cam.of(p(e.wide() / 2., e.high() / 2.))) { take_files(be, l.into_iter().map(media::From::Path).collect(), q, w, cx); }); }).detach();
            })))
            .child(tool_btn("tl-c", Icon::CARDS, t("Card of an issue", "Thẻ issue"), "I", false).child(spot("tool-card")).on_click(cx.listener(|be, _, w, cx| pick_card(be, Spot::Named("tool-card".into()), w, cx)))).child(sep())
            .child(tool_btn("tl-z", Icon::ARROW_COUNTER_CLOCKWISE, t("Undo", "Hoàn tác"), "Ctrl Z", false).on_click(cx.listener(|be, _, w, cx| { finish(be, w, cx); be.undo(cx); })));
        l
    }
    /// What can be changed about the chosen things, over them.
    fn chosen_bar(&self, e: &Easel, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        if e.sel.is_empty() || e.edit.is_some() || !matches!(e.deed, Deed::Rest) || e.tool != Tool::Select || !may_now(self, e) || matches!(e.aim, Some(Aim::Fly { .. })) { return None; }
        let l = e.chosen();
        let first = l.first()?.item.clone();
        let r = e.cam.rect(e.box_of()?);
        let shut = l.iter().all(|x| Easel::shut(&x.item));
        let all = |f: fn(&Item) -> bool| l.iter().all(|x| f(&x.item));
        let any = |f: fn(&Item) -> bool| l.iter().any(|x| f(&x.item));
        let mut d = pill().h(px(40.));
        if shut { d = d.child(btn("bar-unlock", Look::Quiet).h(px(28.)).child(ic(Icon::LOCK_OPEN, 15.)).child(t("Unlock", "Mở khóa")).on_click(cx.listener(|be, _, w, cx| lock(be, false, w, cx)))); }
        else {
            let tinted = |i: &Item| !matches!(i.t, What::Pic | What::Card);
            if any(tinted) { let i = l.iter().map(|x| &x.item).find(|i| tinted(i)).unwrap(); let k = own_tone(i); let col = match i.t { What::Note => soft(k.unwrap_or(0)), What::Shape if i.l == 0 => soft(k.unwrap_or(BLUE)), What::Pen if &*i.k == "mark" => mark_ink(i.c).alpha(1.), _ => strong(k) }; d = d.child(choice("bar-color", e.pop == Some(Pop::Color), t("Colour", "Màu")).child(div().size(px(17.)).rounded_full().bg(col).border_1().border_color(c.ink.opacity(0.2))).on_click(cx.listener(flip(Pop::Color)))); }
            if all(|i| i.t == What::Shape) {
                let i = KINDS.iter().find(|k| k.0 == &*first.k).map_or(Icon::RECTANGLE, |k| k.1);
                d = d.child(choice("bar-kind", e.pop == Some(Pop::Kind), t("Shape", "Hình")).text_color(c.ink2).child(ic(i, 17.)).on_click(cx.listener(flip(Pop::Kind)))).child(choice("bar-body", e.pop == Some(Pop::Body), t("Fill", "Kiểu tô")).child(body_sign(first.l, first.c)).on_click(cx.listener(flip(Pop::Body))));
            }
            if all(|i| matches!(i.t, What::Shape | What::Line | What::Pen)) { d = d.child(choice("bar-line", e.pop == Some(Pop::Line), t("Line", "Nét")).child(sample([2., 3.5, 5.5][first.s.min(2) as usize], first.d, c.ink2)).on_click(cx.listener(flip(Pop::Line)))); }
            if all(|i| i.t == What::Line) {
                for (n, bit, i, words) in [(0usize, 1u8, Icon::ARROW_LEFT, t("Tip at the start", "Mũi tên ở đầu")), (1, 2, Icon::ARROW_RIGHT, t("Tip at the end", "Mũi tên ở cuối"))] { d = d.child(choice(("bar-tip", n), first.e & bit != 0, words).text_color(c.ink2).child(ic(i, 15.)).on_click(cx.listener(move |be, _, w, cx| { let on = first_of(be).is_some_and(|i| i.e & bit != 0); change(be, w, cx, move |i| i.e = if on { i.e & !bit } else { i.e | bit }); }))); }
            }
            if all(wordy) {
                let now = SIZES.iter().find(|s| s.0 == first.fs).map_or("Aa", |s| s.1);
                d = d.child(choice("bar-size", e.pop == Some(Pop::Size), t("Size of the words", "Cỡ chữ")).px(px(8.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(c.ink2).child(if now == "Auto" { "Aa" } else { now }).on_click(cx.listener(flip(Pop::Size))))
                    .child(choice("bar-side", false, t("Left, middle, right", "Căn trái, giữa, phải")).text_color(c.ink2).child(ic([Icon::TEXT_ALIGN_LEFT, Icon::TEXT_ALIGN_CENTER, Icon::TEXT_ALIGN_RIGHT][first.al.min(2) as usize], 16.)).on_click(cx.listener(|be, _, w, cx| { let n = first_of(be).map_or(0, |i| (i.al + 1) % 3); change(be, w, cx, move |i| i.al = n); })));
            }
            if any(|i| i.t == What::Card) && l.len() == 1 { let k = first.i; d = d.child(choice("bar-open", false, t("Open", "Mở")).text_color(c.ink2).child(ic(Icon::ARROW_SQUARE_OUT, 16.)).on_click(cx.listener(move |be, _, w, cx| open(be, k, w, cx)))); }
            if any(|i| wordy(i) && !i.txt.is_empty()) { d = d.child(choice("bar-issue", false, t("Turn into an issue", "Biến thành issue")).text_color(c.ink2).child(ic(Icon::CARDS, 16.)).on_click(cx.listener(|be, _, w, cx| to_issues(be, w, cx)))); }
            if l.len() > 1 { d = d.child(choice("bar-tidy", false, t("Tidy up", "Xếp gọn")).text_color(c.ink2).child(ic(Icon::SQUARES_FOUR, 16.)).on_click(cx.listener(|be, _, w, cx| lay(be, Lay::Tidy, w, cx)))); }
        }
        d = d.child(sep()).child(choice("bar-more", false, t("More", "Thêm")).text_color(c.ink2).child(spot("bar-more")).child(ic(Icon::DOTS_THREE_BOLD, 16.)).on_click(cx.listener(|be, _, w, cx| more_menu(be, Spot::Named("bar-more".into()), w, cx))));
        let under = e.pop.filter(|_| !shut).map(|x| match x {
            Pop::Color => swatches("bar-c", first.c, matches!(first.t, What::Text | What::Line | What::Pen | What::Frame), if first.t == What::Pen && &*first.k == "mark" { 2 } else { (matches!(first.t, What::Note | What::Shape) && first.l == 0) as u8 }, cx, |be, k, w, cx| change(be, w, cx, move |i| if !matches!(i.t, What::Pic | What::Card) { i.c = k })),
            Pop::Kind => row().gap(px(2.)).children(KINDS.map(|(k, i, en, vi)| choice(k, &*first.k == k || first.k.is_empty() && k == "rect", t(en, vi)).text_color(c.ink2).child(ic(i, 17.)).on_click(cx.listener(move |be, _, w, cx| change(be, w, cx, move |i| i.k = if k == "rect" { "".into() } else { k.into() }))))),
            Pop::Body => row().gap(px(2.)).children((0..3u8).map(|n| choice(("bar-b", n as usize), first.l == n, t(BODIES[n as usize].0, BODIES[n as usize].1)).child(body_sign(n, first.c)).on_click(cx.listener(move |be, _, w, cx| change(be, w, cx, move |i| i.l = n)))).collect::<Vec<_>>()),
            Pop::Line => row().gap(px(2.)).children((0..3u8).map(|n| choice(("bar-w", n as usize), first.s == n, [t("Thin", "Mảnh"), t("Middle", "Vừa"), t("Thick", "Dày")][n as usize]).child(sample([2., 3.5, 5.5][n as usize], 0, c.ink2)).on_click(cx.listener(move |be, _, w, cx| change(be, w, cx, move |i| i.s = n)))).collect::<Vec<_>>())
                .when(first.t != What::Pen, |d| d.child(sep()).children((0..3u8).map(|n| choice(("bar-d", n as usize), first.d == n, [t("Whole", "Liền"), t("Dashes", "Gạch"), t("Dots", "Chấm")][n as usize]).child(sample(2., n, c.ink2)).on_click(cx.listener(move |be, _, w, cx| change(be, w, cx, move |i| i.d = n)))).collect::<Vec<_>>())),
            Pop::Size => row().gap(px(2.)).children(SIZES.into_iter().filter(|s| s.0 > 0. || first.t != What::Text).enumerate().map(|(n, (z, name))| choice(("bar-z", n), first.fs == z, "").px(px(8.)).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(c.ink2).child(if z == 0. { t("Auto", "Tự vừa") } else { name }).on_click(cx.listener(move |be, _, w, cx| change(be, w, cx, move |i| if wordy(i) && !(z == 0. && i.t == What::Text) { i.fs = z })))).collect::<Vec<_>>()),
        });
        // Over what is chosen, or under it when there is no room above.
        let tall = if under.is_some() { 84. } else { 42. };
        let above = r.y - tall - 32.;
        let y = if above > 6. { above } else if r.foot() + 34. + tall < e.high() - 70. { r.foot() + 34. } else { 8. };
        let x = r.mid().x.clamp(190., (e.wide() - 190.).max(190.)) - 300.;
        Some(div().absolute().left(px(x)).top(px(y)).w(px(600.)).flex().flex_col().items_center().gap(px(4.)).children(under.map(|u| pill().h(px(38.)).child(u))).child(d))
    }
    fn writing(&self, e: &Easel, w: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let x = e.edit.as_ref()?;
        let i = e.live.get(&x.key)?.clone();
        let z = e.cam.z;
        let (_, _, ink) = dress(&i);
        let f = x.field.clone();
        let c = th();
        let set = |f: &Entity<Field>, sz: f32, lead: f32, side: f32, ink: Hsla, cx: &mut Context<Self>| f.update(cx, |f, cx| if (f.size - sz).abs() > 0.01 || f.side != side || f.ink != Some(ink) { (f.size, f.lead, f.side, f.ink) = (sz, lead, side, Some(ink)); f.again(); cx.notify(); });
        Some(match i.t {
            What::Frame => { set(&f, 13., 20., 0., ink, cx); let r = e.cam.rect(i.rect()); div().absolute().left(px(r.x - 4.)).top(px(r.y - 27.)).w(px(260.)).px(px(6.)).py(px(1.)).rounded(px(6.)).border_1().border_color(c.water).bg(c.card).child(f).into_any_element() }
            What::Line => { set(&f, 14., 20., 0.5, strong(i.c), cx); let q = e.get(&i.i).and_then(|x| x.curve).map(|c| e.cam.to(c.at(0.5)))?; div().absolute().left(px(q.x - 110.)).top(px(q.y - 13.)).w(px(220.)).px(px(6.)).py(px(2.)).rounded(px(6.)).border_1().border_color(c.water).bg(c.card).child(f).into_any_element() }
            _ => {
                let (b, down) = word_box(&i);
                let l = { let l = lay_words(&i, w); (l.size, l.tall) };
                let size = if i.txt.is_empty() && i.fs == 0. { if i.t == What::Note { 24. } else { 18. } } else { l.0 };
                set(&f, size * z, size * z * LEAD, side_of(&i), if i.t == What::Text { strong(i.c) } else { ink }, cx);
                let tall = l.1.max(size * LEAD);
                let r = e.cam.rect(Rect { y: b.y + ((b.h - tall) * down).max(0.), ..b });
                let wide = if i.t == What::Text && &*i.k != "box" { (r.w + size * z * 2.).max(40.) } else { r.w + 0.5 };
                div().absolute().left(px(r.x)).top(px(r.y)).w(px(wide)).when(i.t == What::Text, |d| d.border_b_1().border_color(c.water.opacity(0.6))).child(f).into_any_element()
            }
        })
    }
    /// The page of a canvas.
    pub fn canvas_page(&mut self, page: Arc<Page>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (c, id) = (th(), page.id);
        let state = (self.e.net != raftmates_core::engine::Net::Online && !self.e.alone).then(|| row().flex_none().gap(px(5.)).pr(px(6.)).text_size(px(12.)).text_color(c.ink3).child(ic(Icon::CLOUD_SLASH, 14.)).child(t("Kept here until you are online", "Giữ trên máy, có mạng sẽ gửi")));
        let (title, right) = self.page_head(&page, state, cx);
        let top = self.top(title, right, window, cx);
        let can = self.can() && page.trashed_at.is_none();
        let (a, b2) = (cx.weak_entity(), cx.weak_entity());
        let jobs = self.jobs_view(Some(id), false, cx);
        let ready_ = known(self, id);
        let Some(e) = seen(self) else { return div() };
        let blank = ready_ && e.things.is_empty() && matches!(e.deed, Deed::Rest) && e.edit.is_none();
        let zoom = (e.cam.z * 100.).round() as i32;
        let step = |k: f32| move |be: &mut Be, _: &ClickEvent, _: &mut Window, cx: &mut Context<Be>| { if let Some(e) = easel(be) { let m = p(e.wide() / 2., e.high() / 2.); if k == 0. { e.fit(); } else if k < 0. { let z = 1. / e.cam.z; e.zoom_by(z, m); } else { e.zoom_by(k, m); } } cx.notify(); };
        let field = self.writing(e, window, cx);
        let bar = self.chosen_bar(e, cx);
        let options = if can { self.tool_options(e.tool, cx) } else { None };
        let tools = can.then(|| self.tools_bar(e, cx));
        col().size_full().relative().child(top)
            .when(page.trashed_at.is_some(), |d| d.child(self.in_trash(id, cx)))
            .child(div().id("easel").flex_1().min_h_0().relative().overflow_hidden().bg(c.bg2)
                .child(canvas(move |b, w, cx| { let _ = a.update(cx, |be, cx| ready(be, b, w, cx)); w.insert_hitbox(b, HitboxBehavior::Normal) }, move |b, hit, w, cx| { let _ = b2.update(cx, |be, cx| paint(be, b, &hit, w, cx)); }).absolute().inset_0())
                .on_mouse_down(MouseButton::Left, cx.listener(down)).on_mouse_down(MouseButton::Middle, cx.listener(down)).on_mouse_down(MouseButton::Right, cx.listener(down))
                .on_scroll(cx.listener(wheel)).on_pinch(cx.listener(|be, ev: &PinchEvent, _, cx| { if let Some(e) = easel(be) { let at = e.local(ev.position); let z = (e.cam.z * (1. + ev.delta)).clamp(NEAREST, LARGEST); e.aim = None; e.cam = e.cam.zoom(at, z); e.still = e.now; } cx.notify(); }))
                .when(can, |d| d.on_drop(cx.listener(|be, l: &ExternalPaths, w, cx| { if let Some(e) = easel(be) { e.mouse = w.mouse_position(); let q = drop_at(e); take_files(be, l.paths().iter().cloned().map(media::From::Path).collect(), q, w, cx); } })))
                .when(!ready_, |d| d.child(row().absolute().inset_0().justify_center().text_color(c.ink3).child(t("One moment…", "Chờ một chút…"))))
                .when(blank && can, |d| d.child(col().absolute().inset_0().items_center().justify_center().gap(px(7.)).pb(px(60.)).text_color(c.ink3)
                    .child(div().font_family(SHOW).text_size(px(17.)).text_color(c.ink2).child(t("An empty canvas", "Canvas còn trống")))
                    .children([("N", t("a sticky note", "dán một ghi chú")), ("R", t("a shape", "vẽ một hình")), ("A", t("an arrow", "vẽ mũi tên")), ("P", t("a pen", "cầm bút vẽ"))].map(|(k, s)| row().gap(px(8.)).child(keycap(k)).child(s)))
                    .child(div().pt(px(4.)).text_size(px(12.5)).child(t("Paste pictures, words or links of issues. The wheel zooms, space and drag pushes.", "Dán ảnh, chữ hoặc link issue vào đây. Lăn chuột để phóng to, giữ phím cách rồi kéo để di chuyển.")))))
                .children(field).children(bar)
                .children(jobs.map(|j| div().absolute().top(px(12.)).right(px(14.)).w(px(300.)).occlude().child(j)))
                .children(tools.map(|l| col().absolute().bottom(px(16.)).left_0().right_0().items_center().gap(px(7.)).children(options).child(l)))
                .child(pill().absolute().bottom(px(20.)).right(px(16.)).h(px(38.)).child(icon_btn("zm-out", Icon::MINUS, t("Smaller", "Thu nhỏ"), "-").on_click(cx.listener(step(0.8)))).child(choice("zm", false, t("Real size", "Cỡ thật")).w(px(46.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(c.ink2).child(format!("{zoom}%")).on_click(cx.listener(step(-1.)))).child(icon_btn("zm-in", Icon::PLUS, t("Larger", "Phóng to"), "+").on_click(cx.listener(step(1.25)))).child(icon_btn("zm-fit", Icon::ARROWS_OUT, t("Show everything", "Xem toàn bộ"), "1").on_click(cx.listener(step(0.))))))
    }
}
fn flip(x: Pop) -> impl Fn(&mut Be, &ClickEvent, &mut Window, &mut Context<Be>) + 'static { move |be, _, _, cx| { if let Some(e) = easel(be) { e.pop = if e.pop == Some(x) { None } else { Some(x) }; } cx.notify(); } }
fn first_of(be: &Be) -> Option<Arc<Item>> { seen(be)?.chosen().first().map(|x| x.item.clone()) }

// ---- what a new canvas can begin with
type Begin = (&'static str, &'static str, fn() -> Vec<Item>);
pub fn starts() -> Vec<Begin> {
    vec![("🧭", t("Retro: went well, to improve, to do", "Nhìn lại: ổn, cần sửa, sẽ làm"), retro), ("🔀", t("Flow", "Sơ đồ luồng"), flow), ("🧠", t("Map of an idea", "Sơ đồ ý tưởng"), mind)]
}
fn number(l: &mut [Item]) { for (n, i) in l.iter_mut().enumerate() { i.z = n as f64 + 1.; } }
fn retro() -> Vec<Item> {
    let mut l = vec![];
    for (n, (name, c, hint)) in [(t("Went well", "Ổn"), 7, t("What helped?", "Điều gì giúp ích?")), (t("To improve", "Cần sửa"), 1, t("What slowed us down?", "Điều gì làm chậm?")), (t("To do", "Sẽ làm"), 5, t("The next small step", "Bước nhỏ tiếp theo"))].into_iter().enumerate() {
        let x = n as f32 * 500.;
        l.push(Item { txt: name.into(), c: Some(c), ..Item::new(What::Frame, Rect { x, y: 0., w: 470., h: 620. }) });
        l.push(Item { txt: hint.into(), c: Some(c), ..Item::new(What::Note, Rect { x: x + 25., y: 30., w: 200., h: 200. }) });
    }
    number(&mut l); l
}
fn link(a: &Item, b: &Item) -> Item { let (p1, p2) = (a.rect().mid(), b.rect().mid()); Item { a: Some(Hold(a.i, 0.5, 0.5)), b: Some(Hold(b.i, 0.5, 0.5)), e: 2, ..Item::new(What::Line, Rect { x: p1.x, y: p1.y, w: p2.x - p1.x, h: p2.y - p1.y }) } }
fn flow() -> Vec<Item> {
    let s = |k: &str, txt: &str, c: u8, x: f32, y: f32| { let (w, h) = usual(What::Shape, k); Item { k: k.into(), txt: txt.into(), c: Some(c), al: 1, ..Item::new(What::Shape, Rect { x: x - w / 2., y: y - h / 2., w, h }) } };
    let (a, b, d, e, f) = (s("pill", t("Start", "Bắt đầu"), 7, 0., 0.), s("", t("A step", "Một bước"), 5, 0., 160.), s("diamond", t("Good?", "Ổn chưa?"), 0, 0., 330.), s("", t("Fix it", "Sửa lại"), 1, 300., 330.), s("pill", t("Done", "Xong"), 6, 0., 500.));
    let mut l = vec![link(&a, &b), link(&b, &d), link(&d, &f), link(&d, &e), link(&e, &b)];
    l[2].txt = t("Yes", "Rồi").into(); l[3].txt = t("No", "Chưa").into();
    l.extend([a, b, d, e, f]);
    number(&mut l); l
}
fn mind() -> Vec<Item> {
    let mid = Item { k: "oval".into(), txt: t("The idea", "Ý tưởng").into(), c: Some(1), l: 2, al: 1, ..Item::new(What::Shape, Rect { x: -120., y: -70., w: 240., h: 140. }) };
    let mut l = vec![];
    for (n, (s, c)) in [(t("Why", "Vì sao"), 5), (t("Who for", "Cho ai"), 4), (t("How", "Làm thế nào"), 7), (t("Risks", "Rủi ro"), 2)].into_iter().enumerate() {
        let (x, y) = (if n % 2 == 0 { -430. } else { 250. }, if n < 2 { -190. } else { 120. });
        let i = Item { k: "pill".into(), txt: s.into(), c: Some(c), al: 1, ..Item::new(What::Shape, Rect { x, y, w: 180., h: 64. }) };
        l.push(Item { e: 0, c: Some(c), s: 1, v: if (n % 2 == 0) == (n < 2) { -26. } else { 26. }, ..link(&mid, &i) });
        l.push(i);
    }
    l.push(mid);
    number(&mut l); l
}
pub fn create(be: &mut Be, project: Option<Id>, parent: Option<Id>, icon: &str, name: &str, l: Vec<Item>, w: &mut Window, cx: &mut Context<Be>) {
    let (id, mut s) = act::new_board(&be.e.store, name, project, parent);
    if !icon.is_empty() { s.ops[0].args["icon"] = json!(icon); if let Some(v) = s.patches[0].put.as_mut() { v["icon"] = json!(icon); } }
    s.label = String::new();
    be.act(s, w, cx);
    if !be.s().pages.contains_key(&id) { return; }
    let me = be.me();
    let l: Vec<Item> = l.into_iter().map(|i| Item { u: me, ..i }).collect();
    if let Some(s) = act::draw(&be.e.store, id, &l, &[]) { be.e.step(Step { back: None, ..s }); }
    if let Some(p) = parent { be.prefs.shut.remove(&format!("pg-{p}")); }
    be.go(Route::Page(id), w, cx);
}
