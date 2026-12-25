//! Two people write in the same text at once. Each sends what they had and what they made of it; this lays both changes over
//! each other, and never drops a word someone wrote. server/src/shared/merge.ts does the same, and server/tests/merge.json
//! holds both to it. `Draft` is my side of such a text: what the server has, what is on its way, and what I am typing.

use std::ops::Range;

use crate::model::Id;

#[derive(Clone, Debug, PartialEq)]
pub struct Edit { pub at: Range<usize>, pub new: String }

/// The shortest way from a to b as steps over whole pieces, or None when they have too little in common to be worth it.
fn walk(a: &[&str], b: &[&str], cap: usize) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m).min(cap as isize);
    let off = max + 1;
    let mut v = vec![0i32; (2 * max + 3) as usize];
    let mut trace: Vec<Vec<i32>> = vec![];
    let mut found = None;
    'far: for d in 0..=max {
        trace.push(v[(off - d - 1) as usize..(off + d + 2) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let (l, r) = (v[(off + k - 1) as usize], v[(off + k + 1) as usize]);
            let mut x = if k == -d || k != d && l < r { r } else { l + 1 } as isize;
            let mut y = x - k;
            while x < n && y < m && y >= 0 && a[x as usize] == b[y as usize] { x += 1; y += 1; }
            v[(off + k) as usize] = x as i32;
            if x >= n && y >= m { found = Some(d); break 'far; }
            k += 2;
        }
    }
    let mut same = vec![];
    let (mut x, mut y) = (n, m);
    for d in (0..=found?).rev() {
        let t = &trace[d as usize];
        let at = |k: isize| t[(k + d + 1) as usize] as isize;
        let k = x - y;
        let pk = if d == 0 { 0 } else if k == -d || k != d && at(k - 1) < at(k + 1) { k + 1 } else { k - 1 };
        let px = if d == 0 { 0 } else { at(pk) };
        let py = px - pk;
        while x > px && y > py && x > 0 && y > 0 && a[x as usize - 1] == b[y as usize - 1] { x -= 1; y -= 1; same.push((x as usize, y as usize)); }
        (x, y) = (px, py);
    }
    same.reverse();
    same.push((a.len(), b.len()));
    let (mut out, mut i, mut j) = (vec![], 0, 0);
    for (p, q) in same { if p > i || q > j { out.push((i..p, j..q)); } i = p + 1; j = q + 1; }
    Some(out)
}
/// What both begin and end with, in bytes, never through the middle of a character.
fn trim(a: &str, b: &str) -> (usize, usize) {
    let p: usize = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    let q = a[p..].chars().rev().zip(b[p..].chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
    (p, q)
}
fn wordy(c: char) -> bool { c == '_' || c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c) }
fn words(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut from = 0;
    let mut in_word = false;
    for (i, c) in s.char_indices() {
        let w = wordy(c);
        if i > from && !(w && in_word) { out.push(&s[from..i]); from = i; }
        in_word = w;
    }
    if from < s.len() { out.push(&s[from..]); }
    out
}
fn letters(s: &str) -> Vec<&str> { s.char_indices().map(|(i, c)| &s[i..i + c.len_utf8()]).collect() }
pub fn diff(a: &str, b: &str) -> Vec<Edit> {
    fn go(s: usize, x: &str, y: &str, level: u8, out: &mut Vec<Edit>) {
        let (p, q) = trim(x, y);
        let (s, x, y) = (s + p, &x[p..x.len() - q], &y[p..y.len() - q]);
        if x.is_empty() && y.is_empty() { return; }
        let whole = || Edit { at: s..s + x.len(), new: y.into() };
        if x.is_empty() || y.is_empty() || level == 3 { return out.push(whole()); }
        let (u, v): (Vec<&str>, Vec<&str>) = if level == 0 { (x.split_inclusive('\n').collect(), y.split_inclusive('\n').collect()) } else if level == 1 { (words(x), words(y)) } else { (letters(x), letters(y)) };
        let Some(w) = walk(&u, &v, [2000, 600, 300][level as usize]) else { return out.push(whole()) };
        let at = |l: &[&str]| { let mut r = vec![0]; for z in l { r.push(r[r.len() - 1] + z.len()); } r };
        let (pu, pv) = (at(&u), at(&v));
        for (i, j) in w { go(s + pu[i.start], &x[pu[i.start]..pu[i.end]], &y[pv[j.start]..pv[j.end]], level + 1, out); }
    }
    let mut out = vec![];
    go(0, a, b, 0, &mut out);
    out
}
/// Where changes meet: what either took out is gone, and what either put in is there, the first one's before the other's.
fn both(base: &str, one: &[Edit], two: &[Edit], s: usize, e: usize, out: &mut String) {
    let mut at: Vec<usize> = one.iter().chain(two).flat_map(|x| [x.at.start, x.at.end]).chain([s, e]).collect();
    at.sort_unstable(); at.dedup();
    for (n, p) in at.iter().enumerate() {
        let put = |l: &[Edit]| l.iter().find(|x| x.at.start == *p && !x.new.is_empty()).map(|x| (x.new.clone(), !x.at.is_empty()));
        match (put(one), put(two)) {
            (Some((x, _)), Some((y, _))) if x.starts_with(&y) => out.push_str(&x),
            (Some((x, _)), Some((y, _))) if y.starts_with(&x) => out.push_str(&y),
            (Some((x, i)), Some((y, j))) => { let gap = i && j && x.chars().next_back().is_some_and(char::is_alphanumeric) && y.chars().next().is_some_and(char::is_alphanumeric); out.push_str(&x); if gap { out.push(' '); } out.push_str(&y); }
            (Some((x, _)), None) | (None, Some((x, _))) => out.push_str(&x),
            (None, None) => {}
        }
        let Some(q) = at.get(n + 1) else { break };
        if !one.iter().chain(two).any(|x| x.at.start <= *p && x.at.end >= *q) { out.push_str(&base[*p..*q]); }
    }
}
/// `first` is what is there already, `then` is what comes on top.
pub fn merge(base: &str, first: &str, then: &str) -> String {
    if first == base || first == then { return then.into(); }
    if then == base { return first.into(); }
    let (a, b) = (diff(base, first), diff(base, then));
    let (mut out, mut pos, mut i, mut j) = (String::with_capacity(first.len().max(then.len()) + 64), 0, 0, 0);
    let hit = |x: &Edit, s: usize, e: usize| { let r = &x.at; r.start < e && s < r.end || r.start == s && r.end == e || r.is_empty() && r.start > s && r.start < e || s == e && s > r.start && s < r.end };
    while i < a.len() || j < b.len() {
        // The one that comes first in the text; at the same place a pure insertion goes before a change.
        let left = j >= b.len() || i < a.len() && (a[i].at.start < b[j].at.start || a[i].at.start == b[j].at.start && a[i].at.end <= b[j].at.end);
        let (k, l) = (i, j);
        let Range { start: s, end: mut e } = if left { i += 1; a[i - 1].at.clone() } else { j += 1; b[j - 1].at.clone() };
        loop {
            let mut more = false;
            if i < a.len() && hit(&a[i], s, e) { e = e.max(a[i].at.end); i += 1; more = true; }
            if j < b.len() && hit(&b[j], s, e) { e = e.max(b[j].at.end); j += 1; more = true; }
            if !more { break; }
        }
        out += &base[pos..s];
        let (one, two) = (&a[k..i], &b[l..j]);
        let made = |l: &[Edit]| { let (mut r, mut p) = (String::new(), s); for x in l { r += &base[p..x.at.start]; r += &x.new; p = x.at.end; } r += &base[p..e]; r };
        let gone = |l: &[Edit]| l.len() == 1 && l[0].new.is_empty() && l[0].at == (s..e) && (e - s > 24 || base[s..e].contains('\n'));
        // A line that one takes out while the other is writing in it stays.
        if one.is_empty() || gone(one) && !two.is_empty() { out += &made(two); } else if two.is_empty() || gone(two) { out += &made(one); }
        else { both(base, one, two, s, e, &mut out); }
        pos = e;
    }
    out += &base[pos..];
    out
}

/// A text I am writing in while others may be too. Every write goes up as what it started from and what I made of it, so the
/// server can lay only my part over what others did.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub version: i64,
    /// What the server had at that version.
    pub base: String,
    /// What I sent and got no answer to yet, each with what came in since worked into it.
    pub sent: Vec<Sent>,
}
#[derive(Clone, Debug)]
pub struct Sent { pub id: Id, pub text: String, /** The answer went missing, so it is in whatever comes next. */ pub lost: bool }
impl Draft {
    pub fn new(version: i64, base: &str) -> Draft { Draft { version, base: base.into(), sent: vec![] } }
    /// What the next write starts from. With `again` it takes the place of the last one, which has not left yet.
    pub fn from(&self, again: bool) -> (i64, &str) {
        match self.sent.len().checked_sub(1 + usize::from(again)) { Some(n) => (-1, &self.sent[n].text), None => (self.version, &self.base) }
    }
    pub fn wrote(&mut self, id: Id, text: &str) { match self.sent.iter_mut().find(|s| s.id == id) { Some(s) => s.text = text.into(), None => self.sent.push(Sent { id, text: text.into(), lost: false }) } }
    pub fn clean(&self, field: &str) -> bool { self.sent.last().map_or(&self.base, |s| &s.text) == field }
    pub fn lost(&mut self, id: Id) { if let Some(s) = self.sent.iter_mut().find(|s| s.id == id) { s.lost = true; } }
    pub fn refused(&mut self, id: Id) { self.sent.retain(|s| s.id != id); }
    /// A text from the server, with the id of my write when it is the answer to one: gives what my field should hold now.
    pub fn news(&mut self, version: i64, text: &str, mine: Option<Id>, field: &str) -> Option<String> {
        let own = self.sent.iter().position(|s| Some(s.id) == mine).or_else(|| if version > self.version { self.sent.iter().position(|s| s.lost) } else { None });
        if own.is_none() && version <= self.version { return None; }
        let text = if version < self.version { self.base.clone() } else { text.to_string() };
        let mut old = match own { Some(n) => self.sent.drain(..=n).next_back().map_or(String::new(), |s| s.text), None => std::mem::take(&mut self.base) };
        let mut new = text.clone();
        for s in &mut self.sent { let n = merge(&old, &new, &s.text); old = std::mem::replace(&mut s.text, n.clone()); new = n; }
        let now = merge(&old, &new, field);
        (self.version, self.base) = (version.max(self.version), text);
        (now != field).then_some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn does_what_the_server_does() {
        let l: serde_json::Value = serde_json::from_str(include_str!("../../../server/tests/merge.json")).unwrap();
        for c in l.as_array().unwrap() { let s = |k: &str| c[k].as_str().unwrap(); assert_eq!(merge(s("base"), s("first"), s("then")), s("out"), "{}", s("name")); }
    }
    struct Dice(u64);
    impl Dice { fn roll(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n.max(1) as u64) as usize } }
    fn scribble(d: &mut Dice, s: &str, tag: &str) -> String {
        let mut c: Vec<char> = s.chars().collect();
        let at = d.roll(c.len() + 1);
        if d.roll(4) == 0 { let n = d.roll(5).min(c.len() - at); c.drain(at..at + n); } else { let new = [tag, "bè ", "🐟", "\n", "- cá\n"][d.roll(5)]; c.splice(at..at, new.chars()); }
        c.into_iter().collect()
    }
    #[test]
    fn a_difference_rebuilds_the_other_text() {
        let mut d = Dice(9);
        for _ in 0..3000 {
            let (mut a, mut b) = (String::new(), String::new());
            for _ in 0..d.roll(20) { a = scribble(&mut d, &a, "x"); }
            if d.roll(5) > 0 { b = a.clone(); }
            for _ in 0..d.roll(6) { b = scribble(&mut d, &b, "y"); }
            let (mut back, mut p) = (String::new(), 0);
            for e in diff(&a, &b) { assert!(e.at.start >= p); back += &a[p..e.at.start]; back += &e.new; p = e.at.end; }
            back += &a[p..];
            assert_eq!(back, b);
            assert_eq!((merge(&a, &a, &b), merge(&a, &b, &a), merge(&a, &b, &b)), (b.clone(), b.clone(), b.clone()));
        }
    }
    /// Four people type at random over a slow line, and sometimes an answer goes missing. When all is quiet, everybody has the
    /// same text, it is the server's, and every letter is there once.
    #[test]
    fn everyone_ends_with_the_same_text() {
        type News = (i64, String, Option<Id>);
        #[derive(Default)]
        struct One { draft: Draft, field: String, up: Vec<(Id, i64, String, String)>, flying: bool, down: Vec<News> }
        impl One {
            /// As the app does: a write that has not left yet is replaced by the newer one.
            fn write(&mut self) {
                if self.draft.clean(&self.field) { return; }
                let again = self.up.len() > usize::from(self.flying);
                let (v, was) = self.draft.from(again);
                let (v, was) = (v, was.to_string());
                let id = if again { self.up.pop().unwrap().0 } else { Id::new() };
                self.up.push((id, v, was, self.field.clone()));
                self.draft.wrote(id, &self.field.clone());
            }
            fn read(&mut self, n: News) { let f = self.field.clone(); if let Some(x) = self.draft.news(n.0, &n.1, n.2, &f) { self.field = x; } }
        }
        fn serve(l: &mut [One], n: usize, version: &mut i64, text: &mut String) {
            if l[n].up.is_empty() { return; }
            let (id, v, was, new) = l[n].up.remove(0);
            l[n].flying = false;
            let next = if v == *version { new } else { merge(&was, text, &new) };
            if next != *text { *text = next; *version += 1; }
            for (k, x) in l.iter_mut().enumerate() { x.down.push((*version, text.clone(), (k == n).then_some(id))); }
        }
        for seed in 1..500u64 {
            let mut d = Dice(seed * 7919);
            let (mut version, mut text) = (1i64, "Ý tưởng\n\n- câu cá\n- thả lưới\n".to_string());
            let mut l: Vec<One> = (0..4).map(|_| One { draft: Draft::new(1, &text), field: text.clone(), ..One::default() }).collect();
            let mut typed = vec![];
            for turn in 0..400 {
                let n = d.roll(4);
                match d.roll(5) {
                    0 | 1 if turn < 260 => { let c = char::from_u32(0x4e00 + turn as u32).unwrap(); let mut f: Vec<char> = l[n].field.chars().collect(); f.insert(d.roll(f.len() + 1), c); l[n].field = f.into_iter().collect(); typed.push(c); }
                    2 => l[n].write(),
                    3 => if l[n].flying { serve(&mut l, n, &mut version, &mut text) } else { l[n].flying = !l[n].up.is_empty(); },
                    _ => if !l[n].down.is_empty() { let x = l[n].down.remove(0); l[n].read(x); },
                }
            }
            for _ in 0..12 { for n in 0..4 { while !l[n].down.is_empty() { let x = l[n].down.remove(0); l[n].read(x); } l[n].write(); while !l[n].up.is_empty() { serve(&mut l, n, &mut version, &mut text); } } }
            for x in &l { assert_eq!(x.field, text, "seed {seed}"); assert!(x.draft.sent.is_empty()); }
            for c in typed { assert_eq!(text.matches(c).count(), 1, "seed {seed}: {c} was typed once"); }
        }
    }
    #[test]
    fn an_answer_that_got_lost_is_not_counted_twice() {
        let (mut d, id) = (Draft::new(1, "a"), Id::new());
        d.wrote(id, "ab");
        d.lost(id);
        // What comes next holds my words and someone else's.
        assert_eq!(d.news(3, "xab", None, "abc").as_deref(), Some("xabc"));
        assert!(d.sent.is_empty());
        // The late echo of my own write changes nothing any more.
        assert_eq!(d.news(2, "ab", Some(id), "xabc"), None);
        // Refused: my words stay in my field and go up again with the next write.
        let id = Id::new();
        d.wrote(id, "xabc"); d.refused(id);
        assert_eq!((d.clean("xabc"), d.from(false)), (false, (3, "xab")));
    }
    #[test]
    fn a_long_text_is_quick() {
        let base: String = (0..4000).map(|i| format!("dòng {i} của trang\n")).collect();
        let (a, b) = (base.replace("dòng 5 ", "DÒNG 5 "), base.lines().enumerate().filter(|(i, _)| i % 90 != 0).map(|x| format!("{}\n", x.1)).collect::<String>());
        let t = std::time::Instant::now();
        let m = merge(&base, &a, &b);
        assert!(m.contains("DÒNG 5 ") && !m.contains("dòng 90 "));
        assert!(t.elapsed().as_millis() < 900, "{:?}", t.elapsed());
    }
}
