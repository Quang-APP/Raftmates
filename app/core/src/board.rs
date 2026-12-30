//! What lies on a canvas: the things themselves, my unsent changes laid over them, and the arithmetic of lines and shapes.
//! The server keeps things in parcels (`Tile`); see `server/src/worker/board.ts`.

use std::{collections::{HashMap, HashSet}, fmt, hash::{BuildHasherDefault, Hash, Hasher}, sync::Arc};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::{Map, Value, json};

use crate::{model::*, store::{IdHasher, Op, Pending, op}};

/// The name of a thing: up to 22 letters, kept in place, because there may be thousands and they are looked up all the time.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key { n: u8, b: [u8; 22] }
impl Key {
    pub fn parse(s: &str) -> Option<Key> { if !(4..=22).contains(&s.len()) || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') { return None; } let mut b = [0; 22]; b[..s.len()].copy_from_slice(s.as_bytes()); Some(Key { n: s.len() as u8, b }) }
    pub fn new() -> Key { let i = Id::new().to_string(); Key::parse(&i[i.len() - 11..]).unwrap() }
    pub fn as_str(&self) -> &str { std::str::from_utf8(&self.b[..self.n as usize]).unwrap_or("") }
}
impl Default for Key { fn default() -> Self { Key::new() } }
impl Hash for Key { fn hash<H: Hasher>(&self, h: &mut H) { h.write(&self.b[..self.n as usize]) } }
impl fmt::Display for Key { fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str(self.as_str()) } }
impl fmt::Debug for Key { fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str(self.as_str()) } }
impl Serialize for Key { fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(self.as_str()) } }
impl<'de> Deserialize<'de> for Key { fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> { let s = std::borrow::Cow::<str>::deserialize(d)?; Key::parse(&s).ok_or_else(|| de::Error::custom("not a name")) } }
pub type Keyed<T> = HashMap<Key, T, BuildHasherDefault<IdHasher>>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum What { #[default] Note, Text, Shape, Frame, Line, Pen, Pic, Card }
/// What an end of a line holds on to, and where on it. The middle means: wherever it is nearest.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Hold(pub Key, pub f32, pub f32);

fn zero<T: Default + PartialEq>(x: &T) -> bool { *x == T::default() }
/// One thing. The short names are the ones on the wire, see `Item` in `server/src/shared/model.ts`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
pub struct Item {
    pub i: Key,
    pub t: What,
    #[serde(default, skip_serializing_if = "zero_str")] pub k: Str,
    pub x: f32, pub y: f32, pub w: f32, pub h: f32,
    #[serde(default)] pub z: f64,
    /// Colour; 0 is the usual one of its kind.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub c: Option<u8>,
    #[serde(default, skip_serializing_if = "zero")] pub l: u8,
    #[serde(default, skip_serializing_if = "zero")] pub s: u8,
    #[serde(default, skip_serializing_if = "zero")] pub d: u8,
    #[serde(default, skip_serializing_if = "zero_str")] pub txt: Str,
    #[serde(default, skip_serializing_if = "zero")] pub fs: f32,
    #[serde(default, skip_serializing_if = "zero")] pub al: u8,
    #[serde(default, skip_serializing_if = "zero_str")] pub p: Str,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub a: Option<Hold>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub b: Option<Hold>,
    #[serde(default, skip_serializing_if = "zero")] pub e: u8,
    #[serde(default, skip_serializing_if = "zero")] pub v: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub f: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub r: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub g: Option<Key>,
    #[serde(default, skip_serializing_if = "zero")] pub o: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub u: Option<Id>,
}
fn zero_str(s: &Str) -> bool { s.is_empty() }
fn round(v: f32) -> f64 { (f64::from(v) * 10.).round() / 10. }

impl Item {
    pub fn new(t: What, r: Rect) -> Item { Item { t, x: r.x, y: r.y, w: r.w, h: r.h, ..Item::default() } }
    pub fn rect(&self) -> Rect { Rect { x: self.x, y: self.y, w: self.w, h: self.h } }
    /// Lays a change over it. Null takes a field away. What makes no sense is left out.
    pub fn lay(&mut self, set: &Map<String, Value>) {
        for (k, v) in set {
            let n = || v.as_f64().map(|x| x as f32);
            let small = || v.as_u64().and_then(|x| u8::try_from(x).ok()).unwrap_or(0);
            let id = || v.as_str().and_then(Id::parse);
            match k.as_str() {
                "x" => if let Some(v) = n() { self.x = v; }, "y" => if let Some(v) = n() { self.y = v; }, "w" => if let Some(v) = n() { self.w = v; }, "h" => if let Some(v) = n() { self.h = v; },
                "z" => if let Some(v) = v.as_f64() { self.z = v; },
                "k" => self.k = v.as_str().unwrap_or("").into(), "txt" => self.txt = v.as_str().unwrap_or("").into(), "p" => self.p = v.as_str().unwrap_or("").into(),
                "c" => self.c = v.as_u64().and_then(|x| u8::try_from(x).ok()), "l" => self.l = small(), "s" => self.s = small(), "d" => self.d = small(), "al" => self.al = small(), "e" => self.e = small(), "o" => self.o = small(),
                "fs" => self.fs = n().unwrap_or(0.), "v" => self.v = n().unwrap_or(0.),
                "a" => self.a = Hold::deserialize(v).ok(), "b" => self.b = Hold::deserialize(v).ok(),
                "f" => self.f = id(), "r" => self.r = id(), "u" => self.u = id(), "g" => self.g = v.as_str().and_then(Key::parse),
                _ => {}
            }
        }
    }
    /// All of it, as it goes to the server.
    pub fn whole(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        for (k, n) in [("x", self.x), ("y", self.y), ("w", self.w), ("h", self.h)] { v[k] = json!(round(n)); }
        if self.fs != 0. { v["fs"] = json!(round(self.fs)); }
        if self.v != 0. { v["v"] = json!(round(self.v)); }
        for (k, h) in [("a", self.a), ("b", self.b)] { if let Some(h) = h { v[k] = hold(h); } }
        v
    }
    /// What has to be written to make `self` out of `was`.
    fn from(&self, was: &Item) -> Map<String, Value> {
        let (new, old) = (self.whole(), was.whole());
        let (Value::Object(new), Value::Object(old)) = (new, old) else { return Map::new() };
        let mut m: Map<String, Value> = new.iter().filter(|(k, v)| old.get(*k) != Some(v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        for k in old.keys() { if !new.contains_key(k) { m.insert(k.clone(), Value::Null); } }
        if !m.is_empty() { m.insert("i".into(), json!(self.i)); m.remove("t"); }
        m
    }
}
fn hold(h: Hold) -> Value { let f = |v: f32| (f64::from(v.clamp(0., 1.)) * 1000.).round() / 1000.; json!([h.0, f(h.1), f(h.2)]) }

#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Tile { pub id: Id, pub page_id: Id, #[serde(default)] pub n: i64, #[serde(deserialize_with = "each")] pub items: Vec<Arc<Item>> }
/// A thing this version can't read is left out, and the rest stays.
fn each<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Arc<Item>>, D::Error> { Ok(Vec::<Value>::deserialize(d)?.into_iter().filter_map(|v| Item::deserialize(v).ok().map(Arc::new)).collect()) }

/// One canvas: what the server has, and that with my unsent changes over it. Screens read `items`.
#[derive(Default, Clone)]
pub struct Board { base: Keyed<Arc<Item>>, pub items: Keyed<Arc<Item>>, /** Goes up with every change. */ pub rev: u64 }
fn sets(o: &Op) -> impl Iterator<Item = (Key, &Map<String, Value>)> { o.args["set"].as_array().into_iter().flatten().filter_map(|v| Some((Key::parse(v["i"].as_str()?)?, v.as_object()?))) }
fn dels(o: &Op) -> impl Iterator<Item = Key> { o.args["del"].as_array().into_iter().flatten().filter_map(|v| Key::parse(v.as_str()?)) }
pub fn page_of(o: &Op) -> Option<Id> { (o.op == "board.edit").then(|| o.args["id"].as_str().and_then(Id::parse))? }

impl Board {
    /// The names in a change of mine, whose thing has to be worked out again.
    pub fn named(o: &Op) -> Vec<Key> { sets(o).map(|x| x.0).chain(dels(o)).collect() }
    pub fn news(&mut self, old: Option<&Tile>, new: Option<&Tile>) -> Vec<Key> {
        let (a, b): (&[_], &[_]) = (old.map_or(&[], |t| &t.items), new.map_or(&[], |t| &t.items));
        let mut out = vec![];
        let stay: HashSet<Key> = b.iter().map(|x| x.i).collect();
        for x in a { if !stay.contains(&x.i) { self.base.remove(&x.i); out.push(x.i); } }
        for x in b { if self.base.get(&x.i).is_none_or(|y| y != x) { self.base.insert(x.i, x.clone()); out.push(x.i); } }
        out
    }
    pub fn known(&self) -> Vec<Key> { self.base.keys().copied().collect() }
    /// Works out how these things look now.
    pub fn redo(&mut self, page: Id, keys: &[Key], pending: &[Pending]) {
        if keys.is_empty() { return; }
        let mut now: Keyed<Option<Arc<Item>>> = keys.iter().map(|k| (*k, self.base.get(k).cloned())).collect();
        for o in pending.iter().flat_map(|p| &p.ops).filter(|o| page_of(o) == Some(page)) {
            for k in dels(o) { if let Some(x) = now.get_mut(&k) { *x = None; } }
            for (k, m) in sets(o) {
                let Some(x) = now.get_mut(&k) else { continue };
                match x { Some(i) => Arc::make_mut(i).lay(m), None => if m.contains_key("t") { *x = Item::deserialize(&Value::Object(m.clone())).ok().map(Arc::new); } }
            }
        }
        for (k, v) in now { match v { Some(v) => { self.items.insert(k, v); } None => { self.items.remove(&k); } } }
        self.rev += 1;
    }
    /// The change that puts these things there as they are given, and takes those away, with the change that undoes it.
    pub fn edit(&self, page: Id, put: &[Item], del: &[Key]) -> Option<(Op, Op)> {
        let (mut set, mut back, mut gone) = (vec![], vec![], vec![]);
        for x in put {
            match self.items.get(&x.i) {
                None => { set.push(x.whole()); gone.push(json!(x.i)); }
                Some(was) => { let m = x.from(was); if !m.is_empty() { set.push(Value::Object(m)); back.push(Value::Object(was.from(x))); } }
            }
        }
        let del: Vec<_> = del.iter().filter_map(|k| self.items.get(k)).collect();
        for x in &del { back.push(x.whole()); }
        if set.is_empty() && del.is_empty() { return None; }
        Some((op("board.edit", json!({"id": page, "set": set, "del": del.iter().map(|x| json!(x.i)).collect::<Vec<_>>()})), op("board.edit", json!({"id": page, "set": back, "del": gone}))))
    }
    /// Above everything else.
    pub fn top(&self) -> f64 { self.items.values().map(|x| x.z).fold(0., f64::max) + 1. }
    /// All that belongs to the same groups.
    pub fn whole_groups(&self, l: &HashSet<Key>) -> HashSet<Key> {
        let g: HashSet<Key> = l.iter().filter_map(|k| self.items.get(k)?.g).collect();
        if g.is_empty() { return l.clone(); }
        l.iter().copied().chain(self.items.values().filter(|x| x.g.is_some_and(|x| g.contains(&x))).map(|x| x.i)).collect()
    }
}

// ---- where things are
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct P { pub x: f32, pub y: f32 }
pub fn p(x: f32, y: f32) -> P { P { x, y } }
impl std::ops::Add for P { type Output = P; fn add(self, o: P) -> P { p(self.x + o.x, self.y + o.y) } }
impl std::ops::Sub for P { type Output = P; fn sub(self, o: P) -> P { p(self.x - o.x, self.y - o.y) } }
impl std::ops::Mul<f32> for P { type Output = P; fn mul(self, k: f32) -> P { p(self.x * k, self.y * k) } }
impl P { pub fn len(self) -> f32 { self.x.hypot(self.y) } pub fn unit(self) -> P { let l = self.len(); if l < 1e-6 { p(0., 0.) } else { self * (1. / l) } } pub fn side(self) -> P { p(-self.y, self.x) } fn dot(self, o: P) -> f32 { self.x * o.x + self.y * o.y } }

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl Rect {
    pub fn of(a: P, b: P) -> Rect { Rect { x: a.x.min(b.x), y: a.y.min(b.y), w: (a.x - b.x).abs(), h: (a.y - b.y).abs() } }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn foot(&self) -> f32 { self.y + self.h }
    pub fn mid(&self) -> P { p(self.x + self.w / 2., self.y + self.h / 2.) }
    pub fn at(&self, x: f32, y: f32) -> P { p(self.x + self.w * x, self.y + self.h * y) }
    pub fn has(&self, q: P) -> bool { q.x >= self.x && q.x <= self.right() && q.y >= self.y && q.y <= self.foot() }
    pub fn holds(&self, o: &Rect) -> bool { o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.foot() <= self.foot() }
    pub fn meets(&self, o: &Rect) -> bool { o.x <= self.right() && o.right() >= self.x && o.y <= self.foot() && o.foot() >= self.y }
    pub fn grow(&self, k: f32) -> Rect { Rect { x: self.x - k, y: self.y - k, w: self.w + 2. * k, h: self.h + 2. * k } }
    pub fn with(&self, o: &Rect) -> Rect { let (x, y) = (self.x.min(o.x), self.y.min(o.y)); Rect { x, y, w: self.right().max(o.right()) - x, h: self.foot().max(o.foot()) - y } }
    pub fn all(l: impl IntoIterator<Item = Rect>) -> Option<Rect> { l.into_iter().reduce(|a, b| a.with(&b)) }
}

/// The corners of a shape that has them, between 0 and 1.
pub fn corners(k: &str) -> Option<&'static [(f32, f32)]> {
    match k { "diamond" => Some(&[(0.5, 0.), (1., 0.5), (0.5, 1.), (0., 0.5)]), "tri" => Some(&[(0.5, 0.), (1., 1.), (0., 1.)]), "hex" => Some(&[(0.22, 0.), (0.78, 0.), (1., 0.5), (0.78, 1.), (0.22, 1.), (0., 0.5)]), _ => None }
}
/// Where a line from the middle toward `to` leaves the thing.
pub fn edge(i: &Item, to: P) -> P {
    let (r, m) = (i.rect(), i.rect().mid());
    let d = to - m;
    if d.len() < 1e-3 || r.w < 1. || r.h < 1. { return m; }
    if i.t == What::Shape && &*i.k == "oval" { let (a, b) = (r.w / 2., r.h / 2.); let k = 1. / ((d.x / a).powi(2) + (d.y / b).powi(2)).sqrt(); return m + d * k; }
    if i.t == What::Shape && let Some(c) = corners(&i.k) {
        let mut best = f32::MAX;
        for n in 0..c.len() {
            let (a, b) = (r.at(c[n].0, c[n].1), r.at(c[(n + 1) % c.len()].0, c[(n + 1) % c.len()].1));
            // m + d*k = a + (b-a)*s
            let (e, f) = (b - a, a - m);
            let det = e.x * d.y - d.x * e.y;
            if det.abs() < 1e-6 { continue; }
            let k = (e.x * f.y - f.x * e.y) / det;
            let s = (d.x * f.y - f.x * d.y) / det;
            if k > 0. && (-1e-3..=1.001).contains(&s) { best = best.min(k); }
        }
        if best < f32::MAX { return m + d * best; }
    }
    let k = (r.w / 2. / d.x.abs().max(1e-6)).min(r.h / 2. / d.y.abs().max(1e-6));
    m + d * k
}
/// A line as it is drawn: its ends, and the point that pulls it to one side.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Curve { pub a: P, pub b: P, pub c: P }
/// How far from a thing the end of a line stops.
const GAP: f32 = 5.;
pub fn curve(l: &Item, get: impl Fn(&Key) -> Option<Rc2>) -> Curve {
    let (a0, b0) = (p(l.x, l.y), p(l.x + l.w, l.y + l.h));
    let (ha, hb) = (l.a.and_then(|h| Some((get(&h.0)?, h))), l.b.and_then(|h| Some((get(&h.0)?, h))));
    let near = |h: &Hold| (h.1 - 0.5).abs() < 1e-3 && (h.2 - 0.5).abs() < 1e-3;
    let point = |x: &Option<(Rc2, Hold)>, free: P| x.as_ref().map_or(free, |(i, h)| i.rect().at(h.1, h.2));
    let (ma, mb) = (point(&ha, a0), point(&hb, b0));
    // With a bend, a line leaves toward where it bends.
    let c = (ma + mb) * 0.5 + (mb - ma).unit().side() * (l.v * 2.);
    let end = |x: &Option<(Rc2, Hold)>, at: P, to: P| match x { Some((i, h)) if near(h) => { let e = edge(i, to); if i.rect().has(to) { e } else { e + (to - e).unit() * GAP } } _ => at };
    let (a, b) = (end(&ha, ma, if l.v == 0. { mb } else { c }), end(&hb, mb, if l.v == 0. { ma } else { c }));
    let c = (a + b) * 0.5 + (b - a).unit().side() * (l.v * 2.);
    Curve { a, b, c }
}
pub type Rc2 = Arc<Item>;
impl Curve {
    pub fn at(&self, t: f32) -> P { let u = 1. - t; self.a * (u * u) + self.c * (2. * u * t) + self.b * (t * t) }
    /// The part of it between two places.
    pub fn part(&self, t0: f32, t1: f32) -> Curve { let d = ((self.c - self.a) * (1. - t0) + (self.b - self.c) * t0) * 2.; let a = self.at(t0); Curve { a, b: self.at(t1), c: a + d * ((t1 - t0) / 2.) } }
    /// The way it goes there.
    pub fn way(&self, t: f32) -> P { let d = (self.c - self.a) * (1. - t) + (self.b - self.c) * t; if d.len() < 1e-4 { (self.b - self.a).unit() } else { d.unit() } }
    pub fn straight(&self) -> bool { let m = (self.a + self.b) * 0.5; (self.c - m).len() < 0.5 }
    pub fn rect(&self) -> Rect {
        let mut r = Rect::of(self.a, self.b);
        for (a, b, c, up) in [(self.a.x, self.b.x, self.c.x, false), (self.a.y, self.b.y, self.c.y, true)] { let d = a - 2. * c + b; if d.abs() > 1e-4 { let t = ((a - c) / d).clamp(0., 1.); let q = self.at(t); r = r.with(&Rect { x: q.x, y: q.y, w: 0., h: 0. }); let _ = up; } }
        r
    }
    pub fn far(&self, q: P) -> f32 { if self.straight() { return far(q, self.a, self.b); } let mut best = f32::MAX; let mut last = self.a; for n in 1..=16 { let x = self.at(n as f32 / 16.); best = best.min(far(q, last, x)); last = x; } best }
}
/// How far a point is from a stretch.
pub fn far(q: P, a: P, b: P) -> f32 { let d = b - a; let l = d.dot(d); if l < 1e-9 { return (q - a).len(); } (q - (a + d * ((q - a).dot(d) / l).clamp(0., 1.))).len() }

// ---- what a pen drew
const LETTERS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_-";
/// Points as text: the steps from one to the next, in quarters of a unit, few letters for small steps.
pub fn pack(l: &[P]) -> String {
    let mut s = String::with_capacity(l.len() * 3);
    let (mut x, mut y) = (0i32, 0i32);
    let mut put = |v: i32| { let mut v = ((v << 1) ^ (v >> 31)) as u32; loop { let b = (v & 31) as usize; v >>= 5; s.push(LETTERS[b | if v > 0 { 32 } else { 0 }] as char); if v == 0 { break; } } };
    for q in l { let (a, b) = ((q.x * 4.).round() as i32, (q.y * 4.).round() as i32); put(a - x); put(b - y); (x, y) = (a, b); }
    s
}
pub fn unpack(s: &str) -> Vec<P> {
    let mut nums = vec![];
    let (mut v, mut k) = (0u32, 0);
    for c in s.bytes() {
        let Some(b) = LETTERS.iter().position(|x| *x == c) else { return vec![] };
        v |= ((b as u32) & 31).checked_shl(k).unwrap_or(0);
        if b & 32 != 0 { k += 5; if k > 30 { return vec![]; } } else { nums.push(((v >> 1) as i32) ^ -((v & 1) as i32)); (v, k) = (0, 0); }
    }
    let (mut x, mut y) = (0i32, 0i32);
    nums.chunks_exact(2).map(|d| { x = x.wrapping_add(d[0]); y = y.wrapping_add(d[1]); p(x as f32 / 4., y as f32 / 4.) }).collect()
}
/// Fewer points that look the same: none that is left out lies further than `off` from the line.
pub fn thin(l: &[P], off: f32) -> Vec<P> {
    if l.len() < 3 { return l.to_vec(); }
    let mut keep = vec![false; l.len()];
    keep[0] = true; keep[l.len() - 1] = true;
    let mut todo = vec![(0, l.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let (mut best, mut at) = (off, 0);
        for n in a + 1..b { let d = far(l[n], l[a], l[b]); if d > best { best = d; at = n; } }
        if at > 0 { keep[at] = true; todo.push((a, at)); todo.push((at, b)); }
    }
    l.iter().zip(keep).filter(|x| x.1).map(|x| *x.0).collect()
}
/// A drawn line that goes round and closes, or a few straight strokes, is made what it was meant to be. None when it is just a drawing.
pub fn meant(l: &[P]) -> Option<(&'static str, Rect)> {
    let r = Rect::all(l.iter().map(|q| Rect { x: q.x, y: q.y, w: 0., h: 0. }))?;
    let big = r.w.max(r.h);
    if l.len() < 8 || r.w < 24. || r.h < 24. || (l[0] - l[l.len() - 1]).len() > big * 0.22 { return None; }
    let n = l.len() as f32;
    let score = |i: &Item| l.iter().map(|q| (edge(i, *q) - *q).len()).sum::<f32>() / n / big;
    ["oval", "rect", "diamond", "tri"].into_iter().map(|k| { let mut i = Item::new(What::Shape, r); i.k = k.into(); (k, score(&i)) }).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|x| x.1 < 0.035).map(|x| (x.0, r))
}

// ---- lining up
/// While something is dragged: how far to pull it so an edge or the middle lines up with a neighbour, and the lines to show.
pub fn snap(r: Rect, others: &[Rect], near: f32) -> (P, Vec<(P, P)>) {
    let mut out = p(0., 0.);
    let mut best = (near, near);
    let (xs, ys) = ([r.x, r.x + r.w / 2., r.right()], [r.y, r.y + r.h / 2., r.foot()]);
    for o in others {
        for a in [o.x, o.x + o.w / 2., o.right()] { for x in xs { if (a - x).abs() < best.0 { best.0 = (a - x).abs(); out.x = a - x; } } }
        for a in [o.y, o.y + o.h / 2., o.foot()] { for y in ys { if (a - y).abs() < best.1 { best.1 = (a - y).abs(); out.y = a - y; } } }
    }
    let m = Rect { x: r.x + out.x, y: r.y + out.y, ..r };
    let mut l: Vec<(P, P)> = vec![];
    for (up, got) in [(true, best.0 < near), (false, best.1 < near)] {
        if !got { continue; }
        for v in if up { [m.x, m.x + m.w / 2., m.right()] } else { [m.y, m.y + m.h / 2., m.foot()] } {
            let on = others.iter().filter(|o| if up { [o.x, o.x + o.w / 2., o.right()] } else { [o.y, o.y + o.h / 2., o.foot()] }.iter().any(|a| (a - v).abs() < 0.05));
            let Some(s) = Rect::all(on.copied().chain([m])).filter(|_| others.iter().any(|o| if up { [o.x, o.x + o.w / 2., o.right()] } else { [o.y, o.y + o.h / 2., o.foot()] }.iter().any(|a| (a - v).abs() < 0.05))) else { continue };
            l.push(if up { (p(v, s.y), p(v, s.foot())) } else { (p(s.x, v), p(s.right(), v)) });
        }
    }
    (out, l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    fn note(k: &str, x: f32) -> Item { Item { i: Key::parse(k).unwrap(), ..Item::new(What::Note, Rect { x, y: 0., w: 200., h: 200. }) } }
    fn pend(o: Op) -> Pending { Pending { id: Id::new(), ops: vec![o], patches: vec![], at: 0, tries: 0, paused: false } }

    #[test]
    fn mine_lies_over_what_the_server_has() {
        let (page, tile, mut s) = (Id::new(), Id::new(), Store::default());
        let row = |l: Value| Change { m: "tile".into(), id: tile, v: Some(json!({"id": tile, "pageId": page, "n": 3, "items": l})) };
        // Nobody looks at this canvas yet, so it is not kept.
        s.apply(1, &[row(json!([note("n001", 0.).whole()]))]);
        assert!(s.board(page).is_none_or(|b| b.items.is_empty()));
        s.load_details(page, 2, &[row(json!([note("n001", 0.).whole(), {"i": "new1", "t": "hologram", "x": 1, "y": 1, "w": 1, "h": 1}]))]);
        let k = Key::parse("n001").unwrap();
        assert_eq!(s.board(page).unwrap().items.len(), 1, "a thing from the future is left out");
        let mut moved = (*s.board(page).unwrap().items[&k]).clone(); moved.x = 50.; moved.txt = "chào".into();
        let (o, back) = s.board(page).unwrap().edit(page, &[moved, note("n002", 9.)], &[]).unwrap();
        assert_eq!(o.args["set"][0], json!({"i": "n001", "x": 50.0, "txt": "chào"}));
        assert_eq!(back.args, json!({"id": page, "set": [{"i": "n001", "x": 0.0, "txt": null}], "del": ["n002"]}));
        let p1 = pend(o); s.push(p1.clone());
        assert_eq!((s.board(page).unwrap().items[&k].x, s.board(page).unwrap().items.len()), (50., 2));
        // Somebody else recolours it meanwhile: both show, before and after the answer.
        let mut theirs = note("n001", 0.); theirs.c = Some(4);
        s.apply(3, &[row(json!([theirs.whole()]))]);
        let i = s.board(page).unwrap().items[&k].clone(); assert_eq!((i.x, i.c, &*i.txt), (50., Some(4), "chào"));
        let p2 = pend(back); s.push(p2.clone()); assert_eq!((s.board(page).unwrap().items[&k].x, s.board(page).unwrap().items.len()), (0., 1));
        s.drop_pending(p2.id); s.drop_pending(p1.id);
        let i = s.board(page).unwrap().items[&k].clone(); assert_eq!((i.x, i.c, &*i.txt), (0., Some(4), ""));
        s.apply(4, &[row(json!([]))]); assert!(s.board(page).unwrap().items.is_empty());
    }
    #[test]
    fn every_field_survives_the_way_there_and_back() {
        let mut a = note("n001", 1.5); a.c = Some(3); a.l = 2; a.s = 1; a.d = 1; a.txt = "x".into(); a.fs = 20.; a.al = 1; a.k = "oval".into(); a.p = pack(&[p(0., 0.), p(3.25, -900.)]).into();
        a.a = Some(Hold(Key::new(), 0.5, 1.)); a.e = 3; a.v = -12.; a.f = Some(Id::new()); a.r = Some(Id::new()); a.g = Some(Key::new()); a.o = 1; a.u = Some(Id::new()); a.z = 4.;
        assert_eq!(Item::deserialize(a.whole()).unwrap(), a);
        let b = note("n001", 0.); let mut c = b.clone(); c.lay(&a.from(&b)); c.t = a.t; assert_eq!(c, a);
        let mut d = a.clone(); d.lay(&b.from(&a)); assert_eq!(d, b);
    }
    #[test]
    fn points_as_text() {
        let l: Vec<P> = (0..500).map(|n| p((n as f32 * 0.7).sin() * 300., n as f32 * 1.25 - 90.)).collect();
        let s = pack(&l); assert!(s.len() < 500 * 5 && s.bytes().all(|c| LETTERS.contains(&c)));
        for (a, b) in l.iter().zip(unpack(&s)) { assert!((*a - b).len() < 0.2); }
        assert!(unpack("----------").is_empty() && unpack("ă").is_empty() && unpack("").is_empty());
        let t = thin(&l, 0.5); assert!(t.len() < l.len() && t[0] == l[0] && t[t.len() - 1] == l[499]);
        assert_eq!(thin(&(0..90).map(|n| p(n as f32, 0.)).collect::<Vec<_>>(), 0.1).len(), 2);
    }
    #[test]
    fn lines_stop_at_what_they_hold() {
        let (mut a, mut b) = (note("aaaa", 0.), note("bbbb", 400.));
        let mut l = Item::new(What::Line, Rect::default()); l.a = Some(Hold(a.i, 0.5, 0.5)); l.b = Some(Hold(b.i, 0.5, 0.5));
        let go = |a: &Item, b: &Item, l: &Item| curve(l, |k| [a, b].into_iter().find(|x| x.i == *k).map(|x| Arc::new(x.clone())));
        let c = go(&a, &b, &l); assert_eq!((c.a, c.b), (p(205., 100.), p(395., 100.)));
        for k in ["oval", "diamond", "hex"] { a.t = What::Shape; a.k = k.into(); let c = go(&a, &b, &l); assert!((c.a.x - 205.).abs() < 0.1 && (c.a.y - 100.).abs() < 0.1, "{k} {c:?}"); }
        b.y = 400.; let c = go(&a, &b, &l); assert!(c.b.y < 397. && c.b.x < 500.);
        // What it held on to is gone: the end stays where it was last.
        l.x = 7.; l.y = 8.; let c = curve(&l, |_| None); assert_eq!(c.a, p(7., 8.));
        let k = Curve { a: p(0., 0.), b: p(100., 40.), c: p(60., -80.) }; let s = k.part(0.2, 0.7); assert!((s.at(0.5) - k.at(0.45)).len() < 0.01 && (s.b - k.at(0.7)).len() < 0.01);
        l.v = 40.; l.w = 100.; let c = curve(&l, |_| None); assert!((c.at(0.5) - p(57., 48.)).len() < 0.1 && c.rect().foot() > 47. && c.far(p(57., 48.)) < 1.);
    }
    #[test]
    fn a_drawing_becomes_the_shape_it_was_meant_to_be() {
        let round: Vec<P> = (0..60).map(|n| { let t = n as f32 / 59. * 6.2; p(100. + t.cos() * (80. + (n % 3) as f32), 100. + t.sin() * 60.) }).collect();
        assert_eq!(meant(&round).unwrap().0, "oval");
        let mut sq = vec![]; for (a, b) in [(p(0., 0.), p(200., 3.)), (p(200., 3.), p(198., 120.)), (p(198., 120.), p(2., 118.)), (p(2., 118.), p(1., 5.))] { for n in 0..15 { sq.push(a + (b - a) * (n as f32 / 15.)); } }
        assert_eq!(meant(&sq).unwrap().0, "rect");
        assert!(meant(&(0..60).map(|n| p(n as f32 * 5., (n as f32 * 0.5).sin() * 60.)).collect::<Vec<_>>()).is_none());
    }
    #[test]
    fn things_line_up() {
        let (by, l) = snap(Rect { x: 103., y: 500., w: 50., h: 50. }, &[Rect { x: 100., y: 0., w: 80., h: 80. }], 6.);
        assert_eq!(by, p(-3., 0.)); assert_eq!(l, [(p(100., 0.), p(100., 550.))]);
        assert_eq!(snap(Rect { x: 1000., y: 500., w: 50., h: 50. }, &[Rect { x: 100., y: 0., w: 80., h: 80. }], 6.).1.len(), 0);
    }
}
