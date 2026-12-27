//! Every place to type: one line, many lines, passwords, and Markdown that shows its style while it is written.
//! `@Name`, `#BE-12` and files are single signs here, although the text holds their ids.

use std::{cell::Cell, ops::Range, rc::Rc, time::{Duration, Instant}};

use raftmates_core::{Id, md::{self, Marker, Target}, t};
use gpui::{prelude::*, *};
use unicode_segmentation::UnicodeSegmentation;

use crate::{theme::*, ui::*};

/// Somebody is calling, so two keys mean something else for a moment.
pub static RINGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
thread_local! {
    /// A field saw the key that is being handled, so single letters are text and not shortcuts.
    static TYPING: Cell<bool> = const { Cell::new(false) };
}
pub fn typing() -> bool { TYPING.with(|t| t.replace(false)) }

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Kind { #[default] Line, /** Grows with its text. */ Text, Markdown, Secret }
#[derive(Clone)]
pub enum FieldEvent { Change, Submit, Escape, Blur, Focus, /** Files or a picture from the clipboard. */ Paste(ClipboardItem), Up, Down, Open(Target) }
#[derive(Clone)]
pub struct Hint { pub icon: Rc<dyn Fn() -> AnyElement>, pub label: String, pub side: String, pub insert: String }
/// What to offer after `@`, `#`, `/` or `:`.
pub type Provider = Rc<dyn Fn(char, &str, &App) -> Vec<Hint>>;
struct Offer { start: usize, sign: char, at: usize, list: Vec<Hint> }
struct Edit { at: usize, old: String, new: String, before: Range<usize>, after: Range<usize>, time: Instant }

struct Row { src: Range<usize>, shaped: Option<WrappedLine>, atoms: Vec<(Range<usize>, Range<usize>)>, own: Vec<(usize, Id)>, y: Pixels, lh: Pixels, rows: usize, /** How far each line stands in, when the text is not at the left. */ lean: Vec<Pixels> }
impl Row {
    fn height(&self) -> Pixels { self.lh * self.rows as f32 }
    fn show(&self, off: usize) -> usize {
        let mut o = off - self.src.start;
        let mut shift = 0isize;
        for (s, d) in &self.atoms { if o >= s.end { shift += d.len() as isize - s.len() as isize; } else if o > s.start { o = s.start; break; } else { break; } }
        (o as isize + shift) as usize
    }
    fn source(&self, dis: usize) -> usize {
        let mut shift = 0isize;
        for (s, d) in &self.atoms {
            if dis >= d.end { shift += s.len() as isize - d.len() as isize; }
            else if dis > d.start { return self.src.start + if dis - d.start > d.len() / 2 { s.end } else { s.start }; } else { break; }
        }
        self.src.start + (dis as isize + shift) as usize
    }
    /// Where the token that starts at `off` ends.
    fn after(&self, off: usize) -> usize { self.atoms.iter().find(|a| a.0.start + self.src.start == off).map_or(off, |a| a.0.end + self.src.start) }
    fn pos(&self, off: usize) -> Point<Pixels> { let p = self.shaped.as_ref().and_then(|s| s.position_for_index(self.show(off), self.lh)).unwrap_or_default(); point(p.x + self.lean_at(p.y), p.y + self.y) }
    fn lean_at(&self, y: Pixels) -> Pixels { self.lean.get((y / self.lh + 0.01).max(0.) as usize).copied().unwrap_or_default() }
}

pub struct Field {
    /// The last enter came with ctrl.
    pub strong: bool,
    pub focus: FocusHandle,
    pub kind: Kind,
    pub hint: SharedString,
    pub size: f32,
    pub lead: f32,
    pub weight: FontWeight,
    pub family: &'static str,
    pub max: usize,
    /// Where lines stand: 0 at the left, 0.5 in the middle, 1 at the right. And the colour of the words, when it is not the usual one.
    pub side: f32,
    pub ink: Option<Hsla>,
    /// Enter makes a new line, and Ctrl+Enter sends. Otherwise Enter sends.
    pub lines: bool,
    pub off: bool,
    pub show_secret: bool,
    pub provider: Option<Provider>,
    pub reveal: Option<ScrollHandle>,
    /// What lies over the foot of the page: the cursor stays above it.
    pub foot: Pixels,
    text: String,
    sel: Range<usize>,
    flip: bool,
    mark: Option<Range<usize>>,
    rows: Vec<Row>,
    laid: Option<(u64, Pixels, bool)>,
    ver: u64,
    want: Option<Pixels>,
    slide: Pixels,
    bounds: Bounds<Pixels>,
    drag: Option<Range<usize>>,
    follow: bool,
    /// How high the cursor stood before others wrote above it: the page scrolls along, so it stays before my eyes.
    stay: Option<Pixels>,
    guessed: Pixels,
    past: Vec<Edit>,
    next: Vec<Edit>,
    offer: Option<Offer>,
    lit: bool,
    touched: Instant,
    blink: Option<Task<()>>,
    _subs: Vec<Subscription>,
}
impl EventEmitter<FieldEvent> for Field {}
impl Focusable for Field { fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() } }

/// Whole tokens inside a line.
fn atoms(l: &str) -> Vec<(Range<usize>, Target, String)> {
    let (mut out, mut i, b) = (vec![], 0, l.as_bytes());
    while i < b.len() {
        if matches!(b[i], b'@' | b'#' | b'!' | b':') && b.get(i + 1) == Some(&b'[') && let Some((to, name, len)) = md::token(&l[i..]) { out.push((i..i + len, to, name)); i += len; } else { i += 1; }
    }
    out
}
fn word(c: char) -> bool { c.is_alphanumeric() || c == '_' }

impl Field {
    pub fn new(kind: Kind, hint: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Field {
        let focus = cx.focus_handle().tab_stop(true).tab_index(0);
        let subs = vec![cx.on_focus(&focus, window, |f: &mut Field, w, cx| { f.touch(w, cx); cx.emit(FieldEvent::Focus); }), cx.on_blur(&focus, window, |f: &mut Field, _, cx| { f.offer = None; f.blink = None; f.drag = None; f.mark = None; cx.emit(FieldEvent::Blur); cx.notify(); })];
        Field {
            focus, kind, strong: false, hint: hint.into(), size: 13.5, lead: 21., weight: FontWeight::NORMAL, family: SANS, side: 0., ink: None, max: match kind { Kind::Line | Kind::Secret => 300, _ => 60_000 }, lines: matches!(kind, Kind::Text | Kind::Markdown), off: false, show_secret: false,
            provider: None, reveal: None, text: String::new(), sel: 0..0, flip: false, mark: None, rows: vec![], laid: None, ver: 0, want: None, slide: px(0.), bounds: Bounds::default(), drag: None, foot: px(0.), follow: false, stay: None, guessed: px(0.), past: vec![], next: vec![],
            offer: None, lit: true, touched: Instant::now(), blink: None, _subs: subs,
        }
    }
    pub fn text(&self) -> &str { &self.text }
    pub fn trimmed(&self) -> &str { self.text.trim() }
    pub fn is_empty(&self) -> bool { self.text.trim().is_empty() }
    pub fn set(&mut self, s: impl Into<String>, cx: &mut Context<Self>) {
        let s = s.into();
        if s == self.text { return; }
        self.text = if self.multi() { s.replace('\r', "") } else { s.replace(['\n', '\r'], " ") };
        self.sel = self.text.len()..self.text.len();
        (self.flip, self.mark, self.offer, self.slide) = (false, None, None, px(0.));
        self.past.clear(); self.next.clear();
        self.ver += 1;
        cx.notify();
    }
    /// Its looks changed: lay it out again.
    pub fn again(&mut self) { self.laid = None; }
    /// Puts the cursor there, and shows it.
    pub fn caret(&mut self, at: usize, cx: &mut Context<Self>) { let mut n = at.min(self.text.len()); while !self.text.is_char_boundary(n) { n -= 1; } self.sel = n..n; self.flip = false; self.follow = true; cx.notify(); }
    /// The end of a line, counted from 0.
    pub fn end_of(&self, line: usize) -> usize { self.text.split_inclusive('\n').take(line + 1).map(str::len).sum::<usize>().min(self.text.len()) - usize::from(self.text.split_inclusive('\n').nth(line).is_some_and(|l| l.ends_with('\n'))) }
    /// How far down in the window that line stands.
    pub fn top_of(&self, line: usize) -> Pixels { self.bounds.top() + self.rows.get(line).map_or(px(0.), |r| r.y) }
    /// Someone else changed this text while I was in it. My cursor, my choice and my undo stay with the words they were at.
    pub fn swap(&mut self, new: &str, cx: &mut Context<Self>) {
        let (was, focus) = (self.place(self.cursor()).y, self.cursor());
        for e in raftmates_core::merge::diff(&self.text, new).into_iter().rev() {
            let (s, t, n) = (e.at.start, e.at.end, e.new.len());
            let shift = |i: usize| if i <= s { i } else if i >= t { i - (t - s) + n } else { s + n };
            self.text.replace_range(e.at.clone(), &e.new);
            self.sel = shift(self.sel.start)..shift(self.sel.end);
            if let Some(m) = &mut self.mark { *m = shift(m.start)..shift(m.end); }
            if let Some(o) = &mut self.offer { o.start = shift(o.start); }
            // Walk back through what I did: a step that lies before or after moves along, one that was touched is forgotten, with all before it.
            let (mut s, mut t) = (s, t);
            let mut keep = 0;
            for (k, p) in self.past.iter_mut().enumerate().rev() {
                if t <= p.at { let d = |i: usize| if i >= t { i - (t - s) + n } else { i.min(s) }; p.at = d(p.at); p.before = d(p.before.start)..d(p.before.end); p.after = d(p.after.start)..d(p.after.end); }
                else if s >= p.at + p.new.len() { s = s - p.new.len() + p.old.len(); t = t - p.new.len() + p.old.len(); }
                else { keep = k + 1; break; }
            }
            self.past.drain(..keep);
        }
        self.next.clear();
        self.ver += 1;
        if focus > 0 { self.stay = Some(was); }
        cx.notify();
    }
    pub fn select_all(&mut self, cx: &mut Context<Self>) { self.sel = 0..self.text.len(); self.flip = false; cx.notify(); }
    pub fn to_end(&mut self, cx: &mut Context<Self>) { self.sel = self.text.len()..self.text.len(); self.follow = true; cx.notify(); }
    fn multi(&self) -> bool { matches!(self.kind, Kind::Text | Kind::Markdown) }
    pub fn cursor(&self) -> usize { if self.flip { self.sel.start } else { self.sel.end } }
    fn touch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lit = true;
        self.touched = Instant::now();
        window.notify_text_selection_changed(&self.focus);
        // The cursor stops blinking after a while, so a window left open does no work.
        if self.blink.is_none() {
            self.blink = Some(cx.spawn(async move |f, cx| loop {
                cx.background_executor().timer(Duration::from_millis(540)).await;
                let go = f.update(cx, |f, cx| { let idle = f.touched.elapsed(); if idle > Duration::from_secs(12) { f.lit = true; f.blink = None; cx.notify(); return false; } if idle > Duration::from_millis(500) { f.lit = !f.lit; cx.notify(); } true });
                if !go.unwrap_or(false) { break; }
            }));
        }
        cx.notify();
    }

    // ---- moving
    fn line_at(&self, off: usize) -> Range<usize> { let a = self.text[..off].rfind('\n').map_or(0, |x| x + 1); a..self.text[off..].find('\n').map_or(self.text.len(), |x| off + x) }
    fn step(&self, off: usize, fwd: bool) -> usize {
        if self.kind == Kind::Markdown {
            let l = self.line_at(off);
            for (r, ..) in atoms(&self.text[l.clone()]) { let (a, b) = (l.start + r.start, l.start + r.end); if fwd && off >= a && off < b { return b; } if !fwd && off > a && off <= b { return a; } }
        }
        if fwd { self.text[off..].graphemes(true).next().map_or(off, |g| off + g.len()) } else { self.text[..off].graphemes(true).next_back().map_or(0, |g| off - g.len()) }
    }
    fn word_step(&self, mut off: usize, fwd: bool) -> usize {
        let mut in_word = false;
        loop {
            let n = self.step(off, fwd);
            if n == off { return off; }
            let part = if fwd { &self.text[off..n] } else { &self.text[n..off] };
            let w = part.len() > 8 || part.chars().any(word);
            if in_word && !w { return off; }
            in_word |= w;
            off = n;
        }
    }
    fn snap(&self, off: usize) -> usize {
        let mut off = off.min(self.text.len());
        while !self.text.is_char_boundary(off) { off -= 1; }
        if self.kind == Kind::Markdown { let l = self.line_at(off); for (r, ..) in atoms(&self.text[l.clone()]) { let (a, b) = (l.start + r.start, l.start + r.end); if off > a && off < b { return if off - a > (b - a) / 2 { b } else { a }; } } }
        off
    }
    fn go(&mut self, to: usize, hold: bool, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.snap(to);
        if hold {
            let from = if self.flip { self.sel.end } else { self.sel.start };
            self.flip = to < from;
            self.sel = from.min(to)..from.max(to);
        } else { self.sel = to..to; self.flip = false; }
        self.follow = true;
        self.touch(window, cx);
    }
    fn place(&self, off: usize) -> Point<Pixels> { self.rows.iter().find(|r| off <= r.src.end).or(self.rows.last()).map_or_else(Point::default, |r| r.pos(off.clamp(r.src.start, r.src.end))) }
    fn lh_at(&self, off: usize) -> Pixels { self.rows.iter().find(|r| off <= r.src.end).map_or(px(self.lead), |r| r.lh) }
    fn index_at(&self, p: Point<Pixels>) -> usize {
        let Some(r) = self.rows.iter().find(|r| p.y < r.y + r.height()).or(self.rows.last()) else { return 0 };
        let Some(s) = &r.shaped else { return r.src.start };
        let y = (p.y - r.y).clamp(px(0.), (r.height() - px(1.)).max(px(0.)));
        let d = s.closest_index_for_position(point((p.x - r.lean_at(y)).max(px(0.)), y), r.lh).unwrap_or_else(|e| e);
        r.source(d.min(s.len()))
    }
    fn local(&self, p: Point<Pixels>) -> Point<Pixels> { point(p.x - self.bounds.left() + self.slide, p.y - self.bounds.top()) }
    /// `false` when there is no line that way.
    fn vertical(&mut self, by: f32, hold: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let cur = self.cursor();
        let (p, lh) = (self.place(cur), self.lh_at(cur));
        let x = self.want.unwrap_or(p.x);
        let total = self.rows.last().map_or(px(0.), |r| r.y + r.height());
        let y = if by > 0. { p.y + lh * by + lh * 0.3 } else { p.y + lh * by + lh * 0.7 };
        if y < px(0.) || y >= total {
            if !self.multi() || cur == if by > 0. { self.text.len() } else { 0 } && !hold { return false; }
            self.go(if by > 0. { self.text.len() } else { 0 }, hold, window, cx);
        } else { let to = self.index_at(point(x, y)); self.go(to, hold, window, cx); }
        self.want = Some(x);
        true
    }

    // ---- changing
    fn put(&mut self, at: Range<usize>, new: &str, join: bool, cx: &mut Context<Self>) {
        if self.off { return; }
        let mut new = if self.multi() { new.replace('\r', "") } else { new.replace(['\n', '\r'], " ") };
        let room = (self.max + at.len()).saturating_sub(self.text.len());
        if new.len() > room { let mut n = room; while !new.is_char_boundary(n) { n -= 1; } new.truncate(n); }
        let old = self.text[at.clone()].to_string();
        if old.is_empty() && new.is_empty() { return; }
        let before = self.sel.clone();
        self.text.replace_range(at.clone(), &new);
        let end = at.start + new.len();
        self.sel = end..end;
        self.flip = false;
        let now = Instant::now();
        // Letters typed in one go are undone in one go.
        let joined = join && self.past.last_mut().is_some_and(|e| {
            let near = now.duration_since(e.time) < Duration::from_millis(900);
            if near && old.is_empty() && e.at + e.new.len() == at.start && !e.new.is_empty() && !new.contains([' ', '\n']) { e.new.push_str(&new); }
            else if near && new.is_empty() && e.new.is_empty() && at.end == e.at { e.old.insert_str(0, &old); e.at = at.start; }
            else { return false; }
            e.after = end..end; e.time = now; true
        });
        if !joined { self.past.push(Edit { at: at.start, old, new, before, after: end..end, time: now }); if self.past.len() > 200 { self.past.remove(0); } }
        self.next.clear();
        self.changed(cx);
    }
    fn changed(&mut self, cx: &mut Context<Self>) { self.ver += 1; self.want = None; self.follow = true; self.touched = Instant::now(); self.lit = true; cx.emit(FieldEvent::Change); cx.notify(); }
    fn undo(&mut self, cx: &mut Context<Self>) { if let Some(e) = self.past.pop() { self.text.replace_range(e.at..e.at + e.new.len(), &e.old); self.sel = e.before.clone(); self.flip = false; self.next.push(e); self.changed(cx); } }
    fn redo(&mut self, cx: &mut Context<Self>) { if let Some(e) = self.next.pop() { self.text.replace_range(e.at..e.at + e.old.len(), &e.new); self.sel = e.after.clone(); self.flip = false; self.past.push(e); self.changed(cx); } }
    pub fn insert(&mut self, s: &str, window: &mut Window, cx: &mut Context<Self>) { self.put(self.sel.clone(), s, false, cx); window.notify_text_input_changed(&self.focus); }
    /// Files stand on lines of their own.
    pub fn insert_block(&mut self, s: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (l, at) = (self.line_at(self.sel.start), self.sel.start);
        let lead = if self.text[l.start..at].trim().is_empty() { "" } else { "\n" };
        self.insert(&format!("{lead}{s}\n"), window, cx);
    }
    /// Puts a sign around the selection, or takes it away.
    pub fn wrap(&mut self, sign: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (s, n) = (self.sel.clone(), sign.len());
        let inner = self.text[s.clone()].to_string();
        if inner.len() >= 2 * n && inner.starts_with(sign) && inner.ends_with(sign) { let x = inner[n..inner.len() - n].to_string(); self.put(s.clone(), &x, false, cx); self.sel = s.start..s.start + x.len(); }
        else if self.text[..s.start].ends_with(sign) && self.text[s.end..].starts_with(sign) { self.put(s.start - n..s.end + n, &inner, false, cx); self.sel = s.start - n..s.end - n; }
        else { self.put(s.clone(), &format!("{sign}{inner}{sign}"), false, cx); self.sel = s.start + n..s.end + n; }
        self.touch(window, cx);
    }
    pub fn link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.sel.clone();
        let inner = self.text[s.clone()].to_string();
        self.put(s.clone(), &format!("[{inner}](https://)"), false, cx);
        let e = self.sel.end - 1;
        self.sel = if inner.is_empty() { s.start + 1..s.start + 1 } else { e - 8..e };
        self.touch(window, cx);
    }
    /// Starts the chosen lines with a sign, or takes it away.
    pub fn prefix(&mut self, sign: &str, window: &mut Window, cx: &mut Context<Self>) {
        let r = self.line_at(self.sel.start).start..self.line_at(self.sel.end).end;
        let ls: Vec<&str> = self.text[r.clone()].split('\n').collect();
        let all = ls.iter().all(|l| l.starts_with(sign));
        let new = ls.iter().enumerate().map(|(i, l)| if all { l[sign.len()..].to_string() } else {
            let bare = md::list_item(l).filter(|x| x.0 == 0).map_or_else(|| l.trim_start_matches('#').trim_start_matches("> ").trim_start(), |x| &l[x.2..]);
            if sign == "1. " { format!("{}. {bare}", i + 1) } else { format!("{sign}{bare}") }
        }).collect::<Vec<_>>().join("\n");
        self.put(r.clone(), &new, false, cx);
        self.sel = if ls_one(&new) { r.start + new.len()..r.start + new.len() } else { r.start..r.start + new.len() };
        self.touch(window, cx);
    }
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.sel.start;
        let l = self.line_at(at);
        if self.kind == Kind::Markdown && let Some((ind, m, body)) = md::list_item(&self.text[l.clone()]) && at >= l.start + body {
            if self.text[l.start + body..l.end].trim().is_empty() { self.put(l, "", false, cx); }
            else {
                let sign = match m { Marker::Bullet => self.text[l.start + ind..l.start + ind + 1].to_string() + " ", Marker::Number(n) => format!("{}. ", n + 1), Marker::Task(_) => "- [ ] ".into() };
                self.put(self.sel.clone(), &format!("\n{}{sign}", " ".repeat(ind)), false, cx);
            }
        } else { self.put(self.sel.clone(), "\n", false, cx); }
        window.notify_text_input_changed(&self.focus);
    }
    fn indent(&mut self, more: bool, cx: &mut Context<Self>) -> bool {
        let l = self.line_at(self.cursor());
        if md::list_item(&self.text[l.clone()]).is_none() { return false; }
        let at = self.cursor();
        if more { self.put(l.start..l.start, "  ", false, cx); self.sel = at + 2..at + 2; }
        else { let n = self.text[l.clone()].bytes().take(2).take_while(|b| *b == b' ').count(); if n > 0 { self.put(l.start..l.start + n, "", false, cx); self.sel = (at - n).max(l.start)..(at - n).max(l.start); } }
        true
    }

    // ---- suggestions
    fn look(&mut self, cx: &mut Context<Self>) {
        self.offer = None;
        let Some(p) = self.provider.clone() else { return };
        if !self.sel.is_empty() { return; }
        let (at, l) = (self.sel.start, self.line_at(self.sel.start));
        let head = &self.text[l.start..at];
        let Some((i, sign)) = head.char_indices().rev().take(40).find(|(_, c)| "@#/:".contains(*c)) else { return };
        let q = &head[i + 1..];
        let before = head[..i].chars().next_back();
        if before.is_some_and(|c| !c.is_whitespace() && c != '(') || q.starts_with(' ') || q.contains(['[', ']', '(']) || sign == '/' && !head[..i].trim().is_empty() || sign == ':' && (q.len() < 2 || q.contains(' ')) || q.matches(' ').count() > 2 { return; }
        let (start, q) = (l.start + i, q.to_string());
        let list = p(sign, &q, cx);
        if !list.is_empty() { self.offer = Some(Offer { start, sign, at: 0, list }); }
    }
    fn accept(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(o) = self.offer.take() else { return };
        let Some(h) = o.list.get(i) else { return };
        let end = self.sel.end;
        let ins = h.insert.clone();
        // U+0001 marks where the cursor goes.
        let spot = if o.sign == '/' { ins.find('\u{1}') } else { None };
        self.put(o.start..end, &if spot.is_some() { ins.replacen('\u{1}', "", 1) } else { ins }, false, cx);
        if let Some(s) = spot { self.sel = o.start + s..o.start + s; }
        self.touch(window, cx);
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        TYPING.with(|t| t.set(true));
        let k = &e.keystroke;
        let m = k.modifiers;
        let (word, shift) = (m.control, m.shift);
        if m.alt || m.platform { return; }
        // Answering a call goes before what is being written.
        if word && shift && RINGS.load(std::sync::atomic::Ordering::Relaxed) && ["enter", "backspace"].contains(&k.key.as_str()) { return; }
        if let Some(o) = &mut self.offer && !word {
            let n = o.list.len();
            match k.key.as_str() {
                "down" => { o.at = (o.at + 1) % n; cx.notify(); return cx.stop_propagation(); }
                "up" => { o.at = (o.at + n - 1) % n; cx.notify(); return cx.stop_propagation(); }
                "enter" | "tab" => { let i = o.at; self.accept(i, window, cx); return cx.stop_propagation(); }
                "escape" => { self.offer = None; cx.notify(); return cx.stop_propagation(); }
                _ => {}
            }
        }
        let cur = self.cursor();
        match k.key.as_str() {
            "left" | "right" => { let f = k.key == "right"; let to = if !shift && !word && !self.sel.is_empty() { if f { self.sel.end } else { self.sel.start } } else if word { self.word_step(cur, f) } else { self.step(cur, f) }; self.want = None; self.go(to, shift, window, cx); }
            "up" | "down" => { let d = k.key == "down"; if word || !self.vertical(if d { 1. } else { -1. }, shift, window, cx) { if word { return; } cx.emit(if d { FieldEvent::Down } else { FieldEvent::Up }); } }
            "pageup" | "pagedown" if self.multi() && (self.lines || self.text.contains('\n')) => { self.vertical(if k.key == "pagedown" { 14. } else { -14. }, shift, window, cx); }
            "home" | "end" => {
                let end = k.key == "end";
                let to = if word || !self.multi() { if end { self.text.len() } else { 0 } } else { let p = self.place(cur); self.index_at(point(if end { px(1e6) } else { px(0.) }, p.y + px(2.))) };
                self.want = None; self.go(to, shift, window, cx);
            }
            "backspace" | "delete" => { let f = k.key == "delete"; let r = if self.sel.is_empty() { let to = if word { self.word_step(cur, f) } else { self.step(cur, f) }; cur.min(to)..cur.max(to) } else { self.sel.clone() }; self.mark = None; self.put(r, "", true, cx); self.look(cx); window.notify_text_input_changed(&self.focus); }
            "enter" => {
                if self.lines && !word { self.enter(window, cx); self.offer = None; } else if self.multi() && shift && !word { self.enter(window, cx); } else { self.strong = word; cx.emit(FieldEvent::Submit); }
            }
            "escape" => cx.emit(FieldEvent::Escape),
            "tab" if !word => { if !(self.kind == Kind::Markdown && self.indent(!shift, cx)) { if shift { window.focus_prev(cx); } else { window.focus_next(cx); } } }
            "a" if word => { self.sel = 0..self.text.len(); self.flip = false; self.touch(window, cx); }
            "c" | "x" if word => { if !self.sel.is_empty() && self.kind != Kind::Secret { cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.sel.clone()].into())); if k.key == "x" { self.put(self.sel.clone(), "", false, cx); } } }
            "v" if word => {
                let Some(item) = cx.read_from_clipboard() else { return cx.stop_propagation() };
                let file = item.entries().iter().any(|e| !matches!(e, ClipboardEntry::String(_)));
                match item.text() { Some(s) if !s.is_empty() && !file => self.paste_text(&s, cx), _ if file => cx.emit(FieldEvent::Paste(item)), _ => {} }
                window.notify_text_input_changed(&self.focus);
            }
            "z" if word => if shift { self.redo(cx) } else { self.undo(cx) },
            "y" if word => self.redo(cx),
            "b" | "i" | "e" if word && !shift && self.kind == Kind::Markdown => self.wrap(match k.key.as_str() { "b" => "**", "i" => "_", _ => "`" }, window, cx),
            "x" if word && shift && self.kind == Kind::Markdown => self.wrap("~~", window, cx),
            "u" if word && self.kind == Kind::Markdown => self.link(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
    fn paste_text(&mut self, s: &str, cx: &mut Context<Self>) {
        let one = s.trim();
        // An address over chosen words makes them a link.
        if self.kind == Kind::Markdown && !self.sel.is_empty() && md::safe_url(one).is_some() && !self.text[self.sel.clone()].contains('\n') { let x = format!("[{}]({one})", &self.text[self.sel.clone()]); self.put(self.sel.clone(), &x, false, cx); }
        else { self.put(self.sel.clone(), if self.multi() { s } else { one }, false, cx); }
    }

    // ---- laying out
    fn lay(&mut self, width: Pixels, window: &mut Window) {
        let c = th();
        let key = (self.ver, width, c.dark);
        if self.laid == Some(key) { return; }
        self.laid = Some(key);
        self.rows.clear();
        let base = Font { family: self.family.into(), features: Default::default(), fallbacks: None, weight: self.weight, style: FontStyle::Normal };
        let run = |len: usize, font: Font, color: Hsla| TextRun { len, font, color, background_color: None, underline: None, strikethrough: None };
        let (mut y, mut at, mut code) = (px(0.), 0, false);
        let ink = if self.off { c.ink3 } else { self.ink.unwrap_or(c.ink) };
        for l in self.text.split('\n') {
            let src = at..at + l.len();
            at = src.end + 1;
            let (mut show, mut runs, mut map, mut own) = (String::new(), vec![], vec![], vec![]);
            let (mut size, mut lh) = (self.size, self.lead);
            if self.kind == Kind::Secret && !self.show_secret {
                show = "•".repeat(l.graphemes(true).count());
                for (i, (o, g)) in l.grapheme_indices(true).enumerate() { map.push((o..o + g.len(), i * 3..i * 3 + 3)); }
                runs.push(run(show.len(), base.clone(), ink));
            } else if self.kind != Kind::Markdown || l.is_empty() { show = l.into(); if !l.is_empty() { runs.push(run(l.len(), base.clone(), ink)); } }
            else {
                let fence = l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~");
                if fence || code {
                    if fence { code = !code; }
                    show = l.into();
                    runs.push(run(l.len(), Font { family: MONO.into(), ..base.clone() }, if fence { c.ink3 } else { c.ink2 }));
                    size -= 1.;
                } else {
                    // A look for every byte, then one run for each stretch that looks the same.
                    #[derive(Clone, Copy, PartialEq, Default)]
                    struct S { b: bool, i: bool, s: bool, m: bool, dim: bool, link: bool, atom: bool, sign: bool }
                    let mut st = vec![S::default(); l.len()];
                    let hashes = l.bytes().take_while(|b| *b == b'#').count();
                    let head = (1..=6).contains(&hashes) && l[hashes..].starts_with(' ');
                    let (pieces, marks) = md::inline(l, None);
                    for p in &pieces { for x in &mut st[p.at.clone()] { x.b |= p.look.bold; x.i |= p.look.italic; x.s |= p.look.strike; x.m |= p.look.code; x.link |= matches!(p.to, Some(Target::Url(_))); } }
                    for m in marks { for x in &mut st[m] { x.dim = true; } }
                    if head { (size, lh) = match hashes { 1 => (size + 6., lh + 9.), 2 => (size + 3.5, lh + 6.), _ => (size + 1.5, lh + 3.) }; for (i, x) in st.iter_mut().enumerate() { x.b = true; x.dim |= i < hashes; } }
                    else if let Some((ind, _, body)) = md::list_item(l) { for x in &mut st[ind..body] { x.sign = true; } }
                    else if l.starts_with('>') { st[0].sign = true; }
                    let at = atoms(l);
                    for (r, ..) in &at { for x in &mut st[r.clone()] { *x = S { atom: true, ..S::default() }; } }
                    let mut i = 0;
                    let mut k = at.iter().peekable();
                    while i < l.len() {
                        let s = st[i];
                        let (piece, next) = if s.atom && let Some((r, to, name)) = k.next() {
                            if let Target::Emoji(e) = to && let Some(f) = crate::emoji::file_of(*e) {
                                // A wide letter nobody sees keeps the place for the picture.
                                map.push((r.clone(), show.len()..show.len() + crate::emoji::GAP.len_utf8()));
                                own.push((src.start + r.start, f));
                                show.push(crate::emoji::GAP);
                                runs.push(run(crate::emoji::GAP.len_utf8(), base.clone(), transparent_black()));
                                i = r.end;
                                continue;
                            }
                            let d = match to { Target::Emoji(_) => format!(":{name}:"), Target::User(_) => format!("@{name}"), Target::File(_) => format!("▣ {name}"), _ => name.clone() };
                            map.push((r.clone(), show.len()..show.len() + d.len()));
                            (d, r.end)
                        } else { let mut j = i + 1; while j < l.len() && st[j] == s { j += 1; } (l[i..j].to_string(), j) };
                        let mut font = base.clone();
                        if s.b || s.atom { font.weight = if s.atom { FontWeight::SEMIBOLD } else { FontWeight::BOLD }; }
                        if s.i { font.style = FontStyle::Italic; }
                        if s.m { font.family = MONO.into(); }
                        let color = if s.dim { c.ink3.opacity(0.7) } else if s.atom || s.link { c.water } else if s.sign { c.hot } else { ink };
                        let mut r = run(piece.len(), font, color);
                        if s.m && !s.dim { r.background_color = Some(c.bg3); }
                        if s.atom { r.background_color = Some(c.water_soft); }
                        if s.link && !s.dim { r.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(color.opacity(0.5)), wavy: false }); }
                        if s.s { r.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: Some(color) }); }
                        show.push_str(&piece);
                        runs.push(r);
                        i = next;
                    }
                }
            }
            let wrap = self.multi().then_some(width.max(px(20.)));
            let shaped = if show.is_empty() { None } else { window.text_system().shape_text(show.into(), px(size), &runs, wrap, None).ok().and_then(|v| v.into_iter().next()) };
            let rows = shaped.as_ref().map_or(1, |s| s.wrap_boundaries().len() + 1);
            let lean = if self.side == 0. { vec![] } else {
                let l = shaped.as_ref();
                let mut at: Vec<Pixels> = l.map_or(vec![], |s| s.wrap_boundaries().iter().map(|b| s.runs()[b.run_ix].glyphs[b.glyph_ix].position.x).collect());
                at.push(l.map_or(px(0.), |s| s.width())); at.insert(0, px(0.));
                at.windows(2).map(|x| (width - (x[1] - x[0])).max(px(0.)) * self.side).collect()
            };
            let r = Row { src, shaped, atoms: map, own, y, lh: px(lh), rows, lean };
            y += r.height();
            self.rows.push(r);
        }
    }
    fn tall(&self) -> Pixels { self.rows.last().map_or(px(self.lead), |r| r.y + r.height()) }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        self.offer = None;
        self.want = None;
        let at = self.index_at(self.local(e.position));
        if e.modifiers.control && self.kind == Kind::Markdown && let Some(to) = self.target(at) { cx.emit(FieldEvent::Open(to)); return; }
        let unit = match e.click_count { 1 => at..at, 2 => self.word_at(at), _ => self.line_at(at) };
        if e.modifiers.shift { self.go(at, true, window, cx); self.drag = Some(if self.flip { self.sel.end..self.sel.end } else { self.sel.start..self.sel.start }); }
        else { self.sel = unit.clone(); self.flip = false; self.drag = Some(unit); self.touch(window, cx); }
    }
    fn word_at(&self, at: usize) -> Range<usize> {
        let l = self.line_at(at);
        for (r, ..) in atoms(&self.text[l.clone()]) { if at >= l.start + r.start && at <= l.start + r.end { return l.start + r.start..l.start + r.end; } }
        let a = self.text[l.start..at].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(at, |(i, _)| l.start + i);
        let b = self.text[at..l.end].char_indices().find(|(_, c)| !word(*c)).map_or(l.end, |(i, _)| at + i);
        a..b
    }
    fn target(&self, at: usize) -> Option<Target> { let l = self.line_at(at); let i = at - l.start; let s = &self.text[l]; atoms(s).into_iter().find(|a| a.0.contains(&i)).map(|a| a.1).or_else(|| md::inline(s, None).0.into_iter().find(|p| p.at.contains(&i)).and_then(|p| p.to)) }
    fn moved(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.drag.clone() else { return };
        if e.pressed_button != Some(MouseButton::Left) { self.drag = None; return; }
        let at = self.snap(self.index_at(self.local(e.position)));
        self.flip = at < d.start;
        let new = d.start.min(at)..d.end.max(at);
        if new != self.sel { self.sel = new; self.follow = true; self.touch(window, cx); }
    }

    fn u16_of(&self, off: usize) -> usize { self.text[..off].encode_utf16().count() }
    fn of_u16(&self, n: usize) -> usize { let mut c = 0; for (i, ch) in self.text.char_indices() { if c >= n { return i; } c += ch.len_utf16(); } self.text.len() }
    fn from16(&self, r: &Range<usize>) -> Range<usize> { let a = self.of_u16(r.start); a..self.of_u16(r.end).max(a) }
}
fn ls_one(s: &str) -> bool { !s.contains('\n') }

impl EntityInputHandler for Field {
    /// An input method stays out of passwords.
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool { self.kind != Kind::Secret }
    fn text_for_range(&mut self, r: Range<usize>, real: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> { if self.kind == Kind::Secret { return None; } let r = self.from16(&r); *real = Some(self.u16_of(r.start)..self.u16_of(r.end)); Some(self.text[r].into()) }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> { Some(UTF16Selection { range: self.u16_of(self.sel.start)..self.u16_of(self.sel.end), reversed: self.flip }) }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> { self.mark.as_ref().map(|r| self.u16_of(r.start)..self.u16_of(r.end)) }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) { self.mark = None; self.look(cx); cx.notify(); }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, s: &str, window: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| self.from16(&r)).or(self.mark.take()).unwrap_or(self.sel.clone());
        self.mark = None;
        // Control characters are keys, not text.
        let s: String = s.chars().filter(|c| !c.is_control() || *c == '\n' && self.multi()).collect();
        if s.is_empty() && r.is_empty() { return; }
        self.put(r, &s, true, cx);
        self.look(cx);
        self.touch(window, cx);
    }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, s: &str, sel: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        let r = r.map(|r| self.from16(&r)).or(self.mark.take()).unwrap_or(self.sel.clone());
        let at = r.start;
        self.put(r, s, true, cx);
        let end = self.sel.end;
        self.mark = (end > at).then_some(at..end);
        if let Some(x) = sel { let u = self.u16_of(at); self.sel = self.from16(&(u + x.start..u + x.end)); self.sel.end = self.sel.end.min(end); self.sel.start = self.sel.start.min(self.sel.end); }
        // A name after @ or : is looked up while it is still being composed.
        self.look(cx);
        self.touch(window, cx);
    }
    fn bounds_for_range(&mut self, r: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> { let r = self.from16(&r); let (a, h) = (self.place(r.start), self.lh_at(r.start)); Some(Bounds::new(point(self.bounds.left() + a.x - self.slide, self.bounds.top() + a.y), size(px(2.), h))) }
    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { Some(self.u16_of(self.index_at(self.local(p)))) }
}

struct Paper(Entity<Field>);
impl Element for Paper {
    type RequestLayoutState = ();
    type PrepaintState = Option<Hitbox>;
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let f = self.0.clone();
        if !f.read(cx).multi() { style.size.height = px(f.read(cx).lead).into(); return (window.request_layout(style, [], cx), ()); }
        (window.request_measured_layout(style, move |known, avail, window, cx| {
            f.update(cx, |f, _| {
                // Asked how narrow it could be, and then how high it would be that narrow: nothing real comes of it, so nothing is laid out, which would happen in every picture.
                let w = match (known.width, avail.width) { (Some(w), _) | (None, AvailableSpace::Definite(w)) => w, (None, AvailableSpace::MinContent) => px(40.), _ => f.laid.map_or(px(400.), |l| l.1) };
                if w < px(60.) { return size(w, px(f.lead)); }
                // The same for a width far from the one it has: a guess. Should it get that width after all, it is laid out right away and drawn once more.
                let real = f.bounds.size.width;
                if f.laid.is_some() && w < real * 0.6 { f.guessed = w; return size(w, f.tall() * (real / w)); }
                f.lay(w, window);
                size(w, f.tall())
            })
        }), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Option<Hitbox> {
        self.0.update(cx, |f, cx| {
            f.lay(b.size.width, window);
            if std::mem::take(&mut f.guessed) == b.size.width { cx.notify(); }
            f.bounds = b;
            let cur = f.cursor();
            let (p, lh) = (f.place(cur), f.lh_at(cur));
            if !f.multi() {
                let wide = f.rows.first().and_then(|r| r.shaped.as_ref()).map_or(px(0.), |s| s.width());
                if p.x - f.slide > b.size.width - px(2.) { f.slide = p.x - b.size.width + px(2.); }
                if p.x < f.slide { f.slide = p.x; }
                f.slide = f.slide.min((wide + px(2.) - b.size.width).max(px(0.))).max(px(0.));
            }
            if let Some(was) = f.stay.take() && !f.follow && f.focus.is_focused(window) && let Some(h) = &f.reveal {
                let (o, v, top) = (h.offset(), h.bounds(), b.top() + p.y);
                // Only when it was in sight, and only when there is somewhere to scroll.
                let old = b.top() + was;
                if old > v.top() && old < v.bottom() && top != old { h.set_offset(point(o.x, (o.y + old - top).min(px(0.)))); cx.notify(); }
            }
            if std::mem::take(&mut f.follow) && let Some(h) = &f.reveal {
                let (v, top) = (h.bounds(), b.top() + p.y);
                let o = h.offset();
                let by = if top < v.top() + px(8.) { v.top() + px(8.) - top } else if top + lh > v.bottom() - px(12.) - f.foot { v.bottom() - px(12.) - f.foot - top - lh } else { px(0.) };
                if by != px(0.) && v.size.height > px(0.) { h.set_offset(point(o.x, (o.y + by).min(px(0.)))); cx.notify(); }
            }
        });
        Some(window.insert_hitbox(b, HitboxBehavior::Normal))
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), hit: &mut Option<Hitbox>, window: &mut Window, cx: &mut App) {
        let c = th();
        let focus = self.0.read(cx).focus.clone();
        if !self.0.read(cx).off { window.handle_input(&focus, ElementInputHandler::new(b, self.0.clone()), cx); }
        if let Some(h) = hit { window.set_cursor_style(CursorStyle::IBeam, h); }
        let on = focus.is_focused(window) && window.is_window_active();
        let mask = ContentMask { bounds: Bounds::new(point(b.left() - px(1.), b.top()), size(b.size.width + px(3.), b.size.height)) };
        self.0.update(cx, |f, cx| window.with_content_mask(Some(mask), |window| {
            let o = point(b.left() - f.slide, b.top());
            let view = window.content_mask().bounds;
            let clip = |y: Pixels, h: Pixels| o.y + y + h >= view.top() && o.y + y <= view.bottom();
            if focus.is_focused(window) && !f.sel.is_empty() {
                let tint = c.water.opacity(if c.dark { 0.35 } else { 0.22 });
                for r in &f.rows {
                    if r.src.end < f.sel.start || r.src.start > f.sel.end || !clip(r.y, r.height()) { continue; }
                    let (p, q) = (r.pos(f.sel.start.max(r.src.start)), r.pos(f.sel.end.min(r.src.end)));
                    let more = f.sel.end > r.src.end;
                    let mut y = p.y;
                    while y <= q.y {
                        let left = if y == p.y { p.x } else { px(0.) };
                        let right = if y == q.y { q.x + if more { px(6.) } else { px(0.) } } else { b.size.width };
                        if right > left { window.paint_quad(fill(Bounds::new(point(o.x + left, o.y + y), size(right - left, r.lh)), tint).corner_radii(px(3.))); }
                        y += r.lh;
                    }
                }
            }
            for r in &f.rows { if clip(r.y, r.height()) && let Some(s) = &r.shaped { let at = point(o.x, o.y + r.y); let side = if f.side == 0. { TextAlign::Left } else if f.side < 1. { TextAlign::Center } else { TextAlign::Right }; let _ = s.paint_background(at, r.lh, side, Some(b), window, cx); let _ = s.paint(at, r.lh, side, Some(b), window, cx); } }
            for r in &f.rows { if clip(r.y, r.height()) { for (i, file) in &r.own { let (p, q) = (r.pos(*i), r.pos(r.after(*i))); let z = px(f.size * 1.4); let x = if q.y == p.y { (p.x + q.x) / 2. } else { p.x + px(f.size * 0.5) }; crate::emoji::paint(*file, Bounds::centered_at(point(o.x + x, o.y + p.y + r.lh / 2.), size(z, z)), window, cx); } } }
            if let Some(m) = &f.mark { let (p, q, lh) = (f.place(m.start), f.place(m.end), f.lh_at(m.start)); if p.y == q.y { window.paint_quad(fill(Bounds::new(point(o.x + p.x, o.y + p.y + lh - px(2.)), size(q.x - p.x, px(1.5))), c.hot)); } }
            if on && f.lit && !f.off { let cur = f.cursor(); let (p, lh) = (f.place(cur), f.lh_at(cur)); let h = (lh * 0.82).min(px(f.size * 1.35).max(lh * 0.7)); window.paint_quad(fill(Bounds::new(point(o.x + p.x - px(0.75), o.y + p.y + (lh - h) / 2.), size(px(1.75), h)), c.hot).corner_radii(px(1.))); }
        }));
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = th();
        div().id("field").relative().w_full().track_focus(&self.focus).key_context("Field").text_color(c.ink)
            .on_key_down(cx.listener(Self::key)).on_mouse_down(MouseButton::Left, cx.listener(Self::down)).on_mouse_move(cx.listener(Self::moved)).on_mouse_up(MouseButton::Left, cx.listener(|f, _, _, _| f.drag = None)).on_mouse_up_out(MouseButton::Left, cx.listener(|f, _, _, _| f.drag = None))
            .when(self.text.is_empty() && self.mark.is_none(), |d| d.child(div().absolute().top_0().left_0().right_0().truncate().font_family(self.family).font_weight(self.weight).text_size(px(self.size)).line_height(px(self.lead)).text_color(c.ink3.opacity(0.8)).child(self.hint.clone())))
            .child(Paper(cx.entity()))
            .when_some(self.offer.as_ref(), |d, o| {
                let p = self.place(o.start);
                let at = point(self.bounds.left() + p.x - self.slide, self.bounds.top() + p.y + self.lh_at(o.start) + px(4.));
                let mut list = sheet().id("offer").w(px(300.)).p(px(5.)).max_h(px(290.)).overflow_y_scroll();
                for (i, h) in o.list.iter().enumerate() {
                    list = list.child(row().id(i).gap(px(9.)).h(px(32.)).flex_none().px(px(8.)).rounded(px(7.)).cursor_pointer().when(i == o.at, |d| d.bg(c.bg3)).hover(move |s| s.bg(c.bg2)).child((h.icon)()).child(line(h.label.clone()).flex_1()).child(div().flex_none().text_size(px(11.5)).text_color(c.ink3).child(h.side.clone()))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |f, _, w, cx| { cx.stop_propagation(); f.accept(i, w, cx); })));
                }
                d.child(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(list)).with_priority(9))
            })
    }
}
/// The frame around a one-line field.
pub fn boxed(f: &Entity<Field>, window: &Window, cx: &App) -> Stateful<Div> {
    let c = th();
    let h = f.read(cx).focus.clone();
    let on = h.is_focused(window);
    let f2 = h.clone();
    div().id(("box", f.entity_id())).w_full().px(px(11.)).py(px(6.5)).rounded(px(8.)).border_1().border_color(if on { c.water } else { c.line2 }).bg(c.card).cursor_text().when(on, |d| d.shadow(vec![BoxShadow { color: c.water.opacity(0.18), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(3.), inset: false }]))
        .on_mouse_down(MouseButton::Left, move |_, w, cx| { w.focus(&f2, cx); cx.stop_propagation(); }).child(f.clone())
}
/// The commands behind `/`.
pub fn blocks() -> Vec<(crate::icons::Icon, &'static str, &'static str, &'static str)> {
    use crate::icons::Icon;
    vec![
        (Icon::TEXT_H, t("Heading", "Tiêu đề"), "#", "## \u{1}"), (Icon::LIST_BULLETS, t("List", "Danh sách"), "-", "- \u{1}"), (Icon::LIST_NUMBERS, t("Numbered list", "Danh sách số"), "1.", "1. \u{1}"), (Icon::CHECK_SQUARE, t("Checklist", "Việc cần tích"), "[]", "- [ ] \u{1}"),
        (Icon::QUOTES, t("Quote", "Trích dẫn"), ">", "> \u{1}"), (Icon::CODE_BLOCK, t("Code", "Đoạn mã"), "```", "```\n\u{1}\n```"), (Icon::MINUS, t("Line", "Đường kẻ"), "---", "---\n\u{1}"), (Icon::ROWS, t("Table", "Bảng"), "| |", "| \u{1}A | B |\n| --- | --- |\n|  |  |"),
    ]
}
