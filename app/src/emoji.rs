//! Emoji: the whole set with Vietnamese and English names, the group's own pictures, the picker, and adding new ones.

use std::{cell::{Cell, RefCell}, collections::HashMap, path::PathBuf, rc::Rc, sync::{Arc, OnceLock}, time::{Duration, Instant}};

use raftmates_core::{act, io::{self, Progress}, md, shrink, *};
use gpui::{prelude::*, *};
use serde_json::json;

use crate::{app::*, dialogs::{Dialog, Form, confirm, save, wrong}, field::*, icons::Icon, media::{self, From}, menu::Spot, theme::*, ui::*};

/// One of the emoji every computer has. `key` holds both names and more words, without accents.
pub struct One { pub c: &'static str, /** Comes in several skin colours. */ pub skin: bool, pub en: &'static str, pub vi: &'static str, pub group: usize, key: String }
impl One { pub fn name(&self) -> &'static str { t(self.en, self.vi) } }
pub fn all() -> &'static [One] {
    static L: OnceLock<Vec<One>> = OnceLock::new();
    L.get_or_init(|| {
        let (mut out, mut group) = (Vec::with_capacity(1900), 0);
        for l in include_str!("emoji.txt").lines() {
            if l == "=" { group += 1; continue; }
            let mut p = l.split('\t');
            let (Some(c), Some(en), Some(vi)) = (p.next(), p.next(), p.next()) else { continue };
            let (c, skin) = c.strip_suffix('+').map_or((c, false), |c| (c, true));
            out.push(One { c, skin, en, vi, group: group - 1, key: text::fold(&format!("{vi} | {en} | {}", p.next().unwrap_or(""))) });
        }
        out
    })
}
pub fn groups() -> [(&'static str, &'static str); 8] { [("😀", t("Faces and people", "Mặt cười và mọi người")), ("🐻", t("Animals and nature", "Động vật và thiên nhiên")), ("🍜", t("Food and drink", "Đồ ăn và thức uống")), ("🚗", t("Travel and places", "Đi lại và địa điểm")), ("⚽", t("Fun and sports", "Vui chơi và thể thao")), ("💡", t("Things", "Đồ vật")), ("💯", t("Signs", "Ký hiệu")), ("🚩", t("Flags", "Cờ"))] }
/// The best matches for words that are already folded.
pub fn find(q: &str, n: usize) -> Vec<&'static One> {
    let mut v: Vec<(i32, usize, &One)> = all().iter().enumerate().filter_map(|(i, e)| {
        // A word of the name itself counts for more than one of the extra words.
        let name = text::fold(if lang::lang() == Lang::Vi { e.vi } else { e.en });
        let k = text::score(&name, q).map(|x| x + 200).or_else(|| text::score(&e.key, q))?;
        Some((-k, i, e))
    }).collect();
    v.sort_by_key(|x| (x.0, x.1));
    v.into_iter().take(n).map(|x| x.2).collect()
}
/// The same hand in another skin colour, 1 to 5.
pub fn tinted(c: &str, tone: u8) -> String {
    let Some(m) = tone.checked_sub(1).and_then(|n| char::from_u32(0x1f3fb + n as u32)).filter(|_| tone <= 5) else { return c.into() };
    let mut it = c.chars();
    let Some(first) = it.next() else { return c.into() };
    let rest = it.as_str();
    format!("{first}{m}{}", rest.strip_prefix('\u{fe0f}').unwrap_or(rest))
}

// ---- the group's own
thread_local! {
    /// Which file belongs to which emoji, for places that draw without the app's state at hand.
    static FILES: RefCell<(u64, HashMap<Id, Id>)> = RefCell::default();
    static TIMER: Cell<bool> = const { Cell::new(false) };
    static BORN: Instant = Instant::now();
}
/// A blank letter of the app's own fonts, as wide as an emoji: one of the group's is painted over it.
pub const GAP: char = '\u{e8ff}';
pub fn learn(s: &store::Store) { FILES.with(|f| { let f = &mut *f.borrow_mut(); if f.0 != s.rev { *f = (s.rev, s.emojis.values().map(|e| (e.id, e.file_id)).collect()); } }); }
pub fn file_of(id: Id) -> Option<Id> { FILES.with(|f| f.borrow().1.get(&id).copied()) }
/// The picture to show now, and a wake-up for the next one.
fn frame_of(i: &RenderImage, w: &Window, cx: &mut App) -> usize {
    let n = i.frame_count();
    if n < 2 || calm() { return 0; }
    let ms = |k: usize| (Duration::from(i.delay(k)).as_millis() as u64).max(20);
    let total: u64 = (0..n).map(ms).sum();
    let (mut at, mut k) = (BORN.with(|b| b.elapsed().as_millis() as u64) % total.max(1), 0);
    while k + 1 < n && at >= ms(k) { at -= ms(k); k += 1; }
    if w.is_window_active() && !TIMER.get() {
        TIMER.set(true);
        let wait = Duration::from_millis(ms(k).saturating_sub(at).max(33));
        cx.spawn(async move |cx| { cx.background_executor().timer(wait).await; TIMER.set(false); if let Some(b) = crate::be() { let _ = b.update(cx, |_, cx| cx.notify()); } }).detach();
    }
    k
}
/// Draws one of the group's emoji as large as it fits.
pub fn paint(file: Id, b: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
    let Some(i) = media::picture(file) else {
        if !media::missing(&format!("s{file}")) { w.paint_quad(fill(b, th().bg3).corner_radii(px(4.))); }
        return;
    };
    let k = frame_of(&i, w, cx);
    let s = i.size(k);
    let (iw, ih) = (s.width.0.max(1) as f32, s.height.0.max(1) as f32);
    let z = (f32::from(b.size.width) / iw).min(f32::from(b.size.height) / ih);
    let at = Bounds::centered_at(b.center(), size(px(iw * z), px(ih * z)));
    let _ = w.paint_image(at, at, Corners::default(), i, k, false);
}
pub fn own(file: Id, z: f32) -> AnyElement { canvas(|_, _, _| (), move |b, _, w, cx| paint(file, b, w, cx)).flex_none().size(px(z)).into_any_element() }
/// What a reaction is stored as: the emoji itself, or `:id:` for one of the group's own.
pub fn own_key(id: Id) -> String { format!(":{id}:") }
/// One line of plain words, with the group's own emoji as pictures where the words only name them.
pub fn said(s: &store::Store, words: &str, z: f32) -> Div {
    let l = in_words(words, |n| s.emojis.values().find(|e| &*e.name == n).map(|e| e.file_id));
    if !l.iter().any(|x| x.is_err()) { return line(words.to_string()); }
    row().min_w_0().overflow_hidden().whitespace_nowrap().children(l.into_iter().map(|x| match x { Ok(w) => div().flex_none().child(w).into_any_element(), Err(f) => div().flex_none().px(px(1.)).child(own(f, z)).into_any_element() }))
}
fn in_words(words: &str, find: impl Fn(&str) -> Option<Id>) -> Vec<Result<String, Id>> {
    let (mut l, mut rest, mut kept) = (vec![], words, String::new());
    while let Some(i) = rest.find(':') {
        let after = &rest[i + 1..];
        match after.find(':').filter(|j| (1..=40).contains(j)).and_then(|j| find(&after[..j]).map(|f| (f, j))) {
            Some((f, j)) => { kept += &rest[..i]; if !kept.is_empty() { l.push(Ok(std::mem::take(&mut kept))); } l.push(Err(f)); rest = &after[j + 1..]; }
            None => { kept += &rest[..=i]; rest = after; }
        }
    }
    kept += rest;
    if !kept.is_empty() { l.push(Ok(kept)); }
    l
}
pub fn read_key(k: &str) -> Option<Id> { k.strip_prefix(':')?.strip_suffix(':').and_then(Id::parse) }
pub fn glyph(k: &str, z: f32) -> AnyElement {
    match read_key(k) { Some(id) => file_of(id).map_or_else(|| div().text_color(th().ink3).child(ic(Icon::QUESTION, z)).into_any_element(), |f| own(f, z)), None => emoji(k, z).into_any_element() }
}
pub fn name_of(s: &store::Store, k: &str) -> String {
    if let Some(id) = read_key(k) { return s.emojis.get(&id).map_or(String::new(), |e| format!(":{}:", e.name)); }
    let bare: String = k.chars().filter(|c| !('\u{1f3fb}'..='\u{1f3ff}').contains(c) && *c != '\u{fe0f}').collect();
    all().iter().find(|e| e.c == k || e.c.chars().filter(|c| *c != '\u{fe0f}').eq(bare.chars())).map_or(String::new(), |e| e.name().into())
}
/// An emoji without its skin colour.
pub fn bare(k: &str) -> String { k.chars().filter(|c| !('\u{1f3fb}'..='\u{1f3ff}').contains(c) && *c != '\u{fe0f}').collect() }
/// The name people type for it, the same in both languages: `:raising_hands::skin-tone-4:`.
pub fn code_of(s: &store::Store, k: &str) -> String {
    if let Some(id) = read_key(k) { return s.emojis.get(&id).map_or(String::new(), |e| format!(":{}:", e.name)); }
    let b = bare(k);
    let name = all().iter().find(|e| bare(e.c) == b).map_or(String::new(), |e| e.en.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("_").to_lowercase());
    let tone = k.chars().find(|c| ('\u{1f3fb}'..='\u{1f3ff}').contains(c)).map_or(String::new(), |c| format!(":skin-tone-{}:", c as u32 - 0x1f3fb + 2));
    format!(":{name}:{tone}")
}
/// "An, Bình and you": everybody by name, I last.
pub fn names(s: &store::Store, us: &[Id], me: Option<Id>) -> String {
    let mut l: Vec<String> = us.iter().filter(|u| Some(**u) != me).map(|u| s.users.get(u).map_or(t("Someone who left", "Người đã rời nhóm").to_string(), |u| u.name.to_string())).collect();
    if us.len() > 40 { let more = l.len() - 39; l.truncate(39); l.push(t(format!("{more} more"), format!("{more} người nữa"))); }
    if me.is_some_and(|m| us.contains(&m)) { l.push(if l.is_empty() { t("You", "Bạn") } else { t("you", "bạn") }.into()); }
    let Some(last) = l.pop() else { return String::new() };
    if l.is_empty() { last } else { format!("{} {} {last}", l.join(", "), t("and", "và")) }
}
struct Did { key: String, code: String, who: String }
/// Who reacted: the emoji large, and the names under it.
struct Told { who: Rc<Vec<Did>> }
impl Render for Told {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = th();
        let (bg, ink) = if c.dark { (c.bg3, c.ink) } else { (c.ink, white()) };
        div().pt(px(5.)).child(col().items_center().gap(px(9.)).max_w(px(330.)).min_w(px(120.)).px(px(16.)).pt(px(13.)).pb(px(12.)).rounded(px(12.)).bg(bg).text_color(ink).font_family(SANS).text_size(px(12.5)).line_height(px(17.)).shadow_xl()
            .child(row().flex_wrap().justify_center().gap(px(6.)).children(self.who.iter().take(8).map(|d| row().flex_none().justify_center().size(px(46.)).rounded(px(9.)).bg(white()).child(glyph(&d.key, 34.)))))
            .children(self.who.iter().map(|d| div().w_full().text_center().child(StyledText::new(format!("{} {} {}", d.who, t("reacted with", "đã thả"), d.code)).with_highlights([(0..d.who.len(), HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() }), (d.who.len()..d.who.len() + 2 + t("reacted with", "đã thả").len() + d.code.len(), HighlightStyle { color: Some(ink.opacity(0.68)), ..Default::default() })])))))
    }
}
/// The group's own emoji by name; `q` is folded.
fn mine(s: &store::Store, q: &str) -> Vec<Arc<Emoji>> {
    let mut v: Vec<_> = s.emojis.values().filter_map(|e| Some((-text::score(&text::fold(&e.name).replace(['-', '_'], " "), &q.replace(['-', '_'], " "))?, e.clone()))).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| text::natural(&a.1.name, &b.1.name)));
    v.into_iter().map(|x| x.1).collect()
}
pub fn hints(s: &store::Store, q: &str, tone: u8) -> Vec<Hint> {
    let own_: Vec<Hint> = mine(s, q).into_iter().take(4).map(|e| { let f = e.file_id; Hint { label: format!(":{}:", e.name), side: t("ours", "của nhóm").into(), insert: md::emoji_token(&e.name, e.id) + " ", icon: Rc::new(move || own(f, 20.)) } }).collect();
    let n = 8 - own_.len();
    own_.into_iter().chain(find(q, n).into_iter().map(|e| { let c = if e.skin { tinted(e.c, tone) } else { e.c.to_string() }; Hint { label: e.name().into(), side: String::new(), insert: format!("{c} "), icon: Rc::new(move || emoji(&c, 20.).into_any_element()) } })).collect()
}

// ---- the picker
#[derive(Clone, PartialEq)]
pub enum Pick { Plain(String), Own(Arc<Emoji>) }
impl Pick {
    pub fn key(&self) -> String { match self { Pick::Plain(s) => s.clone(), Pick::Own(e) => own_key(e.id) } }
    pub fn token(&self) -> String { match self { Pick::Plain(s) => s.clone(), Pick::Own(e) => md::emoji_token(&e.name, e.id) } }
}
pub type Chosen = Rc<dyn Fn(&mut Be, Pick, &mut Window, &mut Context<Be>)>;
#[derive(Clone)]
struct Cell_ { pick: Pick, name: String }
#[derive(Clone)]
enum Line_ { Head(String), Cells(Vec<Cell_>) }
pub struct Picker { spot: Spot, field: Entity<Field>, lines: Rc<Vec<Line_>>, asked: Option<(String, u8, u64)>, at: (usize, usize), scroll: UniformListScrollHandle, pick: Chosen, own: bool, was: Option<FocusHandle>, tones: bool, _sub: Subscription }
const WIDE: usize = 9;
const CELL: f32 = 38.;
// The grid, its horizontal padding and the two borders determine the picker size.
// Hovering a long name must never resize the anchored popup or move its hit targets.
const PICKER_WIDTH: f32 = CELL * WIDE as f32 + 20.;

/// Opens the picker beside `spot`. `own` allows the group's pictures too.
pub fn open(be: &mut Be, spot: Spot, own: bool, w: &mut Window, cx: &mut Context<Be>, pick: impl Fn(&mut Be, Pick, &mut Window, &mut Context<Be>) + 'static) {
    let was = w.focused(cx);
    be.menus.clear();
    let f = be.field(Kind::Line, t("Search emoji", "Tìm emoji: cười, tim, lửa…"), w, cx);
    let sub = cx.subscribe_in(&f, w, |be, _, e, w, cx| match e {
        FieldEvent::Change => { if let Some(p) = &mut be.picker { p.at = (0, 0); p.scroll.scroll_to_item(0, ScrollStrategy::Top); } cx.notify(); }
        FieldEvent::Up => go(be, 0, -1, cx), FieldEvent::Down => go(be, 0, 1, cx),
        FieldEvent::Submit => { let at = be.picker.as_ref().map(|p| p.at); if let Some(at) = at { choose(be, at, false, w, cx); } }
        FieldEvent::Escape => shut(be, w, cx),
        _ => {}
    });
    let h = f.read(cx).focus.clone();
    be.picker = Some(Picker { spot, field: f, lines: Rc::default(), asked: None, at: (0, 0), scroll: UniformListScrollHandle::new(), pick: Rc::new(pick), own, was, tones: false, _sub: sub });
    w.focus(&h, cx);
    cx.notify();
}
/// The icon of a project or a view (`kind`): press it, and choose any emoji, the group's own too.
pub fn icon_of(kind: &'static str, id: Id, now: &str, size: f32, tile: f32, can: bool, cx: &mut Context<Be>) -> AnyElement {
    if !can { return glyph(now, size); }
    let (c, at) = (th(), SharedString::from(format!("icon-{tile}-{id}")));
    row().id(at.clone()).relative().flex_none().justify_center().size(px(tile)).rounded(px(tile * 0.27)).cursor_pointer().hover(move |s| s.bg(c.ink.opacity(0.08))).child(spot(at.clone())).child(glyph(now, size))
        .tooltip(tip(t("Choose the icon", "Chọn icon"), "")).on_click(cx.listener(move |be, _, w, cx| {
            cx.stop_propagation();
            open(be, Spot::Named(at.clone()), true, w, cx, move |be, p, w, cx| { let key = p.key(); used(be, key.clone()); let s = act::set(kind, id, json!({"icon": key})); be.quiet(s, w, cx); });
        })).into_any_element()
}
pub fn shut(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) { if let Some(p) = be.picker.take() { let f = be.rests(cx); w.focus(&p.was.unwrap_or(f), cx); cx.notify(); } }
fn lines(be: &Be, q: &str, own_: bool) -> Vec<Line_> {
    let (s, tone, q) = (be.s(), be.prefs.tone, text::fold(q));
    let plain = |e: &One| Cell_ { pick: Pick::Plain(if e.skin { tinted(e.c, tone) } else { e.c.into() }), name: e.name().into() };
    let ours = |e: &Arc<Emoji>| Cell_ { pick: Pick::Own(e.clone()), name: format!(":{}:", e.name) };
    let mut out = vec![];
    let mut put = |h: String, l: Vec<Cell_>| if !l.is_empty() { out.push(Line_::Head(h)); out.extend(l.chunks(WIDE).map(|c| Line_::Cells(c.to_vec()))); };
    if !q.is_empty() {
        let l: Vec<Cell_> = mine(s, &q).iter().filter(|_| own_).map(ours).chain(find(&q, 90).into_iter().map(plain)).collect();
        put(t("Found", "Tìm thấy").into(), l);
        return out;
    }
    let used: Vec<Cell_> = recent(be).into_iter().filter_map(|k| match read_key(&k) { Some(id) => if own_ { s.emojis.get(&id).map(ours) } else { None }, None => { let name = name_of(s, &k); Some(Cell_ { pick: Pick::Plain(k), name }) } }).take(WIDE * 2).collect();
    put(t("Used lately", "Hay dùng").into(), used);
    if own_ { let l: Vec<_> = mine(s, "").iter().map(ours).collect(); put(t("Our own", "Của nhóm mình").into(), l); }
    for (n, (_, name)) in groups().into_iter().enumerate() { put(name.into(), all().iter().filter(|e| e.group == n).map(plain).collect()); }
    out
}
/// The ones used last, filled up with the usual ones.
pub fn recent(be: &Be) -> Vec<String> { let mut v = be.prefs.emoji.clone(); for r in REACTIONS { if !v.iter().any(|x| x == r) { v.push(r.to_string()); } } v }
pub fn used(be: &mut Be, key: String) { be.prefs.emoji.retain(|x| *x != key); be.prefs.emoji.insert(0, key); be.prefs.emoji.truncate(18); be.save_prefs(); }
fn choose(be: &mut Be, at: (usize, usize), keep: bool, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = &be.picker else { return };
    let Some(Line_::Cells(l)) = p.lines.get(at.0) else { return };
    let Some(x) = l.get(at.1).cloned() else { return };
    let f = p.pick.clone();
    if keep { if let Some(p) = &mut be.picker { p.asked = None; } } else { shut(be, w, cx); }
    used(be, x.pick.key());
    f(be, x.pick, w, cx);
    cx.notify();
}
fn go(be: &mut Be, dx: i32, dy: i32, cx: &mut Context<Be>) {
    let Some(p) = &mut be.picker else { return };
    let len = |l: usize| match p.lines.get(l) { Some(Line_::Cells(c)) => c.len(), _ => 0 };
    let (mut l, mut c) = (p.at.0 as i32, p.at.1 as i32 + dx);
    let step = if dy != 0 { dy } else if c < 0 { c = WIDE as i32; -1 } else if c as usize >= len(l as usize) { c = 0; 1 } else { 0 };
    if step != 0 { let from = l; loop { l += step; if l < 0 || l as usize >= p.lines.len() { l = from; c = p.at.1 as i32; break; } if len(l as usize) > 0 { break; } } }
    p.at = (l as usize, (c.max(0) as usize).min(len(l as usize).saturating_sub(1)));
    p.scroll.scroll_to_item(if l <= 1 { 0 } else { l as usize }, ScrollStrategy::Nearest);
    cx.notify();
}
impl Be {
    pub fn picker_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = th();
        let p = self.picker.as_ref()?;
        let ask = (p.field.read(cx).trimmed().to_string(), self.prefs.tone, self.s().rev);
        if p.asked.as_ref() != Some(&ask) {
            let l = Rc::new(lines(self, &ask.0, p.own));
            let p = self.picker.as_mut()?;
            (p.lines, p.asked) = (l, Some(ask));
            if !matches!(p.lines.get(p.at.0), Some(Line_::Cells(_))) { p.at = (1, 0); }
        }
        let p = self.picker.as_ref()?;
        let (l, at, own_, tones) = (p.lines.clone(), p.at, p.own, p.tones);
        let grid = uniform_list("emoji-grid", l.len(), cx.processor(move |be: &mut Be, r: std::ops::Range<usize>, _, cx| {
            let Some(p) = &be.picker else { return vec![] };
            let (l, at) = (p.lines.clone(), p.at);
            r.map(|y| match &l[y] {
                Line_::Head(s) => row().h(px(CELL)).px(px(5.)).items_end().pb(px(6.)).child(small_title(s.clone())).into_any_element(),
                Line_::Cells(v) => row().h(px(CELL)).children(v.iter().enumerate().map(|(x, e)| {
                    let on = at == (y, x);
                    let cell = row().id((y << 5) + x).justify_center().flex_none().size(px(CELL)).rounded(px(9.)).cursor_pointer().when(on, |d| d.bg(c.bg3))
                        .child(match &e.pick { Pick::Plain(s) => div().text_size(px(23.)).line_height(px(30.)).child(SharedString::from(s.clone())).into_any_element(), Pick::Own(e) => own(e.file_id, 27.) })
                        .on_mouse_move(cx.listener(move |be, _, _, cx| if let Some(p) = &mut be.picker && p.at != (y, x) { p.at = (y, x); cx.notify(); }))
                        .on_click(cx.listener(move |be, e: &ClickEvent, w, cx| { cx.stop_propagation(); choose(be, (y, x), e.modifiers().shift, w, cx); }));
                    #[cfg(test)]
                    let cell = cell.relative().child(spot(format!("emoji-cell-{y}-{x}")));
                    cell
                })).into_any_element(),
            }).collect()
        })).track_scroll(&p.scroll).h(px(CELL * 7.4)).w(px(CELL * WIDE as f32));
        // The ways to jump: one picture for each part.
        let mut bar = row().px(px(9.)).pb(px(5.)).gap(px(1.));
        for (y, x) in l.iter().enumerate() {
            let Line_::Head(name) = x else { continue };
            let sign = groups().iter().find(|g| g.1 == name).map(|g| emoji(g.0, 19.).into_any_element()).unwrap_or_else(|| ic(if *name == t("Our own", "Của nhóm mình") { Icon::SPARKLE } else if *name == t("Found", "Tìm thấy") { Icon::MAGNIFYING_GLASS } else { Icon::CLOCK }, 17.).into_any_element());
            bar = bar.child(row().id(("part", y)).justify_center().size(px(33.)).rounded(px(8.)).text_color(c.ink2).cursor_pointer().hover(move |s| s.bg(c.bg3)).tooltip(tip(name.clone(), "")).child(sign).on_click(cx.listener(move |be, _, _, cx| { if let Some(p) = &mut be.picker { p.scroll.scroll_to_item_strict(y, ScrollStrategy::Top); p.at = (y + 1, 0); } cx.notify(); })));
        }
        let now = match l.get(at.0) { Some(Line_::Cells(v)) => v.get(at.1).cloned(), _ => None };
        let tone = self.prefs.tone;
        let mut foot = row().w_full().min_w_0().h(px(50.)).px(px(12.)).gap(px(9.)).border_t_1().border_color(c.line);
        if tones { foot = foot.child(div().flex_1().text_size(px(12.5)).text_color(c.ink2).child(t("Skin colour", "Màu da"))).children((0..6u8).map(|n| row().id(("tone", n as usize)).justify_center().size(px(32.)).rounded(px(8.)).cursor_pointer().when(n == tone, |d| d.bg(c.bg3)).hover(move |s| s.bg(c.bg3)).child(emoji(&tinted("✋", n), 22.)).on_click(cx.listener(move |be, _, _, cx| { be.prefs.tone = n; be.save_prefs(); if let Some(p) = &mut be.picker { p.tones = false; } cx.notify(); })))); }
        else {
            foot = foot.when(now.is_none(), |d| d.child(div().flex_1())).when_some(now, |d, e| d.child(match &e.pick { Pick::Plain(s) => emoji(s, 30.).into_any_element(), Pick::Own(e) => own(e.file_id, 30.) }).child(line(e.name).flex_1().min_w_0().text_color(c.ink2)))
                .child(row().id("tones").flex_none().justify_center().size(px(32.)).rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(emoji(&tinted("✋", tone), 20.)).tooltip(tip(t("Skin colour", "Màu da"), "")).on_click(cx.listener(|be, _, _, cx| { if let Some(p) = &mut be.picker { p.tones = true; } cx.notify(); })))
                .when(own_ && self.can(), |d| d.child(btn("emoji-add", Look::Plain).h(px(29.)).child(ic(Icon::PLUS_BOLD, 11.)).child(t("Add ours", "Thêm emoji")).on_click(cx.listener(|be, _, w, cx| { shut(be, w, cx); add(be, vec![], w, cx); }))));
        }
        let none = l.is_empty();
        let body = sheet().id("picker").w(px(PICKER_WIDTH)).min_w(px(PICKER_WIDTH)).max_w(px(PICKER_WIDTH)).flex_none().overflow_hidden().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(|be, e: &KeyDownEvent, _, cx| match e.keystroke.key.as_str() { "left" => { go(be, -1, 0, cx); cx.stop_propagation(); } "right" => { go(be, 1, 0, cx); cx.stop_propagation(); } _ => {} }))
            .child(div().p(px(9.)).child(boxed(&p.field, window, cx))).child(bar)
            .child(if none { div().h(px(CELL * 7.4)).w(px(CELL * WIDE as f32)).flex().items_center().justify_center().text_color(c.ink3).child(t("Nothing found", "Không tìm thấy")).into_any_element() } else { div().px(px(9.)).child(grid).into_any_element() }).child(foot);
        #[cfg(test)]
        let body = body.relative().child(spot("emoji-picker-layout"));
        let place = match &p.spot { Spot::Named(n) => spot_of(n).unwrap_or_else(|| Bounds::new(window.mouse_position(), size(px(0.), px(0.)))), Spot::At(p) => Bounds::new(*p, size(px(0.), px(0.))), Spot::Middle => Bounds::new(point(window.viewport_size().width / 2. - px(180.), px(120.)), size(px(0.), px(0.))) };
        // Below what was pressed, or above it where there is no room.
        let tall = px(455.);
        let up = place.bottom() + tall > window.viewport_size().height && place.top() > tall * 0.6;
        let at = if up { point(place.left(), place.top() - px(5.)) } else { point(place.left(), place.bottom() + px(5.)) };
        let shut_ = div().id("picker-shut").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|be, _, w, cx| { cx.stop_propagation(); shut(be, w, cx); }));
        Some(deferred(div().absolute().inset_0().child(shut_).child(anchored().position(at).anchor(if up { Anchor::BottomLeft } else { Anchor::TopLeft }).snap_to_window_with_margin(px(8.)).child(body.with_animation("picker-in", anim(FAST), |d, x| d.opacity(out(x)))))).with_priority(8).into_any_element())
    }
    /// The reactions under a text: one chip for each emoji, and a way to add one.
    pub fn reactions(&self, at: String, r: &std::collections::BTreeMap<String, Vec<Id>>, edit: bool, cx: &mut Context<Self>, flip: impl Fn(&mut Be, &str, &mut Window, &mut Context<Be>) + 'static) -> Div {
        let (c, s) = (th(), self.s());
        let flip: Rc<dyn Fn(&mut Be, &str, &mut Window, &mut Context<Be>)> = Rc::new(flip);
        // The same hand in several skin colours is one thing to count, as long as the group is small enough to see them all.
        let mut l: Vec<(String, Vec<(&String, &Vec<Id>)>)> = vec![];
        for (k, us) in r.iter().filter(|x| !x.1.is_empty() && read_key(x.0).is_none_or(|i| s.emojis.contains_key(&i))) { let b = bare(k); match l.iter_mut().find(|x| x.0 == b) { Some(x) => x.1.push((k, us)), None => l.push((b, vec![(k, us)])) } }
        let sum = |x: &Vec<(&String, &Vec<Id>)>| x.iter().map(|k| k.1.len()).sum::<usize>();
        // Counts can change on every live event. Keep chip and variant order stable instead of sorting by popularity.
        for x in &mut l { x.1.sort_by(|a, b| a.0.cmp(b.0)); }
        l.sort_by(|a, b| a.0.cmp(&b.0));
        let more: SharedString = format!("rx-{at}").into();
        let m2 = more.clone();
        let f3 = flip.clone();
        let any = !l.is_empty();
        let me = self.me();
        row().flex_wrap().gap(px(5.)).children(l.into_iter().map(|(e, kinds)| {
            let n = sum(&kinds);
            let own = kinds.iter().find(|k| me.is_some_and(|m| k.1.contains(&m))).map(|k| k.0.clone());
            let on = own.is_some();
            // A press adds mine in my own colour, or takes it back.
            let (press, f) = (own.unwrap_or_else(|| if all().iter().any(|x| x.skin && bare(x.c) == e) { all().iter().find(|x| x.skin && bare(x.c) == e).map_or(e.clone(), |x| tinted(x.c, self.prefs.tone)) } else { kinds[0].0.clone() }), flip.clone());
            let who: Rc<Vec<Did>> = Rc::new(kinds.iter().map(|(k, us)| Did { key: k.to_string(), code: code_of(s, k), who: names(s, us, me) }).collect());
            let shown = kinds.len().min(5);
            let chip_at = SharedString::from(format!("rx-{at}-{e}"));
            let chip = row().id(chip_at.clone()).flex_none().gap(px(6.)).h(px(26.)).px(px(8.)).rounded_full().border_1().border_color(if on { c.water } else { c.line }).bg(if on { c.water_soft } else { c.bg2 }).text_size(px(12.)).font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }).text_color(if on { c.water } else { c.ink2 }).cursor_pointer().hover(move |s| s.border_color(if on { c.water } else { c.line2 }))
                .tooltip(move |_, cx| { let who = who.clone(); cx.new(|_| Told { who }).into() }).child(row().gap(px(2.)).children(kinds.iter().take(shown).map(|k| glyph(k.0, 17.)))).child(div().min_w(px(15.)).text_center().child(n.to_string()))
                .on_click(cx.listener(move |be, _, w, cx| f(be, &press, w, cx)));
            // A changing margin reflows the message and scroll anchor. No geometry animation.
            #[cfg(test)]
            let chip = chip.relative().child(spot(chip_at));
            chip
        })).when(edit, |d| d.child(row().id(more.clone()).relative().flex_none().justify_center().h(px(26.)).gap(px(5.)).px(px(8.)).rounded_full().border_1().border_color(c.line).text_color(c.ink3).text_size(px(12.)).cursor_pointer().hover(move |s| s.bg(c.bg3).text_color(c.ink)).tooltip(tip(t("React", "Thả cảm xúc"), "")).child(spot(more)).child(ic(Icon::SMILEY, 16.)).when(!any, |d| d.child(t("React", "Thả cảm xúc")))
            .on_click(cx.listener(move |be, _, w, cx| { let f = f3.clone(); open(be, Spot::Named(m2.clone()), true, w, cx, move |be, p, w, cx| f(be, &p.key(), w, cx)); }))))
    }
}
/// The picker for a text: puts the emoji where the cursor is. Shift keeps it open for more.
pub fn into_text(be: &mut Be, at: SharedString, f: Entity<Field>, w: &mut Window, cx: &mut Context<Be>) {
    let h = f.read(cx).focus.clone();
    w.focus(&h, cx);
    let f = f.downgrade();
    open(be, Spot::Named(at), true, w, cx, move |_, p, w, cx| { let _ = f.update(cx, |f, cx| f.insert(&p.token(), w, cx)); });
}

// ---- adding our own
pub enum Way { Shrinking, Ready, Sending, Done, Bad(String) }
pub struct New { pub key: Id, pub name: Entity<Field>, pub from: String, pub before: u64, pub data: Arc<Vec<u8>>, pub img: Option<Arc<RenderImage>>, pub size: (u32, u32), pub way: Way, _sub: Subscription }
#[derive(Default)]
pub struct Adding { pub list: Vec<New>, pub busy: bool, pub over: bool }

/// Opens the sheet for new emoji; with files it starts on them at once.
pub fn add(be: &mut Be, l: Vec<From>, w: &mut Window, cx: &mut Context<Be>) {
    if !matches!(be.dialog, Some(Dialog::Emoji(_))) { be.show(Dialog::Emoji(Adding::default()), cx); let f = be.focus.clone(); w.focus(&f, cx); }
    take(be, l, w, cx);
}
fn pick(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) { let _ = &be; crate::system::choose(cx, w, true, |be, l: Vec<PathBuf>, w, cx| add(be, l.into_iter().map(From::Path).collect(), w, cx)); }
pub fn take(be: &mut Be, l: Vec<From>, w: &mut Window, cx: &mut Context<Be>) {
    for x in l {
        let from = match &x { From::Path(p) => p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string()), From::Data(n, _) => n.clone() };
        let Some(Dialog::Emoji(a)) = &be.dialog else { return };
        if a.list.len() >= 40 { break; }
        let have: Vec<String> = a.list.iter().map(|n| n.name.read(cx).trimmed().to_string()).collect();
        let name = act::emoji_name(&be.e.store, &from, &have);
        let f = be.field(Kind::Line, t("name", "tên"), w, cx);
        f.update(cx, |f, cx| { f.max = 32; f.set(&name, cx); });
        let sub = cx.subscribe_in(&f, w, |be, _, e, w, cx| match e { FieldEvent::Submit => send(be, w, cx), FieldEvent::Escape => be.close_dialog(w, cx), FieldEvent::Paste(c) => { let l = media::from_clipboard(c); take(be, l, w, cx); } FieldEvent::Change => cx.notify(), _ => {} });
        let key = Id::new();
        let Some(Dialog::Emoji(a)) = &mut be.dialog else { return };
        a.list.push(New { key, name: f, from, before: 0, data: Arc::default(), img: None, size: (0, 0), way: Way::Shrinking, _sub: sub });
        // Large pictures take a moment, so this happens beside the window.
        let rx = io::run(move || -> Result<(u64, Vec<u8>, (u32, u32), Vec<(image::RgbaImage, u32)>), String> {
            let cant = || t("This file can't be read", "Không đọc được file này").to_string();
            let d = match x { From::Path(p) => { if std::fs::metadata(&p).map_err(|_| cant())?.len() > MAX_FILE { return Err(t("This file is too large", "File này nặng quá").into()); } std::fs::read(p).map_err(|_| cant())? } From::Data(_, d) => d.to_vec() };
            let (out, a, b) = shrink::emoji(&d)?;
            let f = shrink::frames(&out, 96).ok_or_else(cant)?;
            Ok((d.len() as u64, out, (a, b), f))
        });
        cx.spawn(async move |be, cx| {
            let r = rx.recv().await.unwrap_or(Err(String::new()));
            let _ = be.update(cx, |be, cx| {
                if let Some(Dialog::Emoji(a)) = &mut be.dialog && let Some(n) = a.list.iter_mut().find(|n| n.key == key) {
                    match r { Ok((before, d, z, f)) => { (n.before, n.size, n.way) = (before, z, Way::Ready); n.data = Arc::new(d); n.img = Some(Arc::new(media::to_image(f))); } Err(e) => n.way = Way::Bad(e) }
                }
                cx.notify();
            });
        }).detach();
    }
    cx.notify();
}
/// What is wrong with a name, if anything.
pub fn bad_name(s: &store::Store, n: &str, except: Option<Id>, others: &[String]) -> Option<&'static str> {
    if n.len() < 2 { return Some(t("At least two letters", "Ít nhất hai chữ cái")); }
    if !n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') { return Some(t("Small letters without accents, digits, - and _ only", "Chỉ dùng chữ thường không dấu, số, - và _")); }
    if s.emojis.values().any(|e| Some(e.id) != except && &*e.name == n) || others.iter().filter(|x| *x == n).count() > 1 { return Some(t("This name is taken", "Tên này có rồi")); }
    None
}
pub fn send(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(Dialog::Emoji(a)) = &be.dialog else { return };
    if a.busy { return; }
    let names: Vec<String> = a.list.iter().filter(|n| !matches!(n.way, Way::Bad(_) | Way::Done)).map(|n| n.name.read(cx).trimmed().to_string()).collect();
    if names.is_empty() || a.list.iter().any(|n| matches!(n.way, Way::Shrinking)) || names.iter().any(|n| bad_name(be.s(), n, None, &names).is_some()) { return; }
    next(be, w, cx);
}
/// Sends them one after the other, so a lost connection leaves a clear picture of what is there.
fn next(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(Dialog::Emoji(a)) = &mut be.dialog else { return };
    a.busy = false;
    let Some(n) = a.list.iter_mut().find(|n| matches!(n.way, Way::Ready)) else {
        if a.list.iter().all(|n| matches!(n.way, Way::Done)) { let k = a.list.len(); be.close_dialog(w, cx); be.cheer(false, w, cx); be.say(if k == 1 { t("The new emoji is ready", "Emoji mới dùng được rồi").to_string() } else { t(format!("{k} new emoji are ready"), format!("{k} emoji mới dùng được rồi")) }, cx); }
        return cx.notify();
    };
    n.way = Way::Sending;
    a.busy = true;
    let (key, data, name, z) = (n.key, n.data.clone(), n.name.read(cx).trimmed().to_string(), n.size);
    let file = Id::new();
    let dir = be.e.dir().join("files");
    let n2 = name.clone();
    be.ask(w, cx, move |h| {
        let m = json!({"name": format!("{n2}.webp"), "kind": "emoji", "width": z.0, "height": z.1});
        let v = h.upload(file, &data, m.as_object().cloned().unwrap_or_default(), &Progress::default(), "")?;
        let _ = std::fs::create_dir_all(&dir); let _ = disk::write(&dir.join(file.to_string()), &data);
        Ok(v)
    }, move |be, r, w, cx| {
        let done = move |be: &mut Be, r: Result<(), io::ApiError>, w: &mut Window, cx: &mut Context<Be>| {
            if let Some(Dialog::Emoji(a)) = &mut be.dialog && let Some(n) = a.list.iter_mut().find(|n| n.key == key) { n.way = match r { Ok(()) => Way::Done, Err(e) => Way::Bad(e.text()) }; }
            next(be, w, cx);
        };
        match r { Ok(_) => { let (_, s) = act::new_emoji(&be.e.store, &name, file); be.send(s, w, cx, done); } Err(e) => done(be, Err(e), w, cx) }
    });
    cx.notify();
}
impl Be {
    pub fn adding(&self, a: &Adding, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let s = self.s();
        let names: Vec<String> = a.list.iter().map(|n| n.name.read(cx).trimmed().to_string()).collect();
        let mut l = col().gap(px(8.));
        let mut fine = !a.list.is_empty() && !a.busy;
        for (n, name) in a.list.iter().zip(&names) {
            let key = n.key;
            let bad = match &n.way { Way::Bad(e) => Some(e.clone()), Way::Done => None, _ => bad_name(s, name, None, &names).map(String::from) };
            if bad.is_some() && !matches!(n.way, Way::Bad(_)) || matches!(n.way, Way::Shrinking) { fine = false; }
            let words = match &n.way { Way::Shrinking => t("Shrinking…", "Đang thu nhỏ…").to_string(), Way::Sending => t("Sending…", "Đang gửi…").into(), Way::Done => t("Added", "Đã thêm").into(), _ => if n.before > n.data.len() as u64 { format!("{} → {}", lang::size(n.before as i64), lang::size(n.data.len() as i64)) } else { lang::size(n.data.len() as i64) } };
            let img = n.img.clone();
            l = l.child(row().gap(px(12.)).p(px(9.)).rounded(px(11.)).border_1().border_color(if bad.is_some() { c.bad.opacity(0.6) } else { c.line })
                // How it looks large, and at the size it has in a text.
                .child(row().flex_none().justify_center().size(px(54.)).rounded(px(9.)).bg(c.bg2).children(img.clone().map(|i| still(i, 42.)))).child(row().flex_none().justify_center().size(px(26.)).children(img.map(|i| still(i, 20.))))
                .child(col().flex_1().min_w_0().gap(px(4.)).child(boxed(&n.name, window, cx).py(px(4.))).child(div().text_size(px(12.)).text_color(if bad.is_some() { c.bad } else if matches!(n.way, Way::Done) { c.good } else { c.ink3 }).child(bad.unwrap_or(words))))
                .when(!matches!(n.way, Way::Sending | Way::Done), |d| d.child(icon_btn(crate::issues::id2("drop", key), Icon::X, t("Leave it out", "Bỏ ra"), "").on_click(cx.listener(move |be, _, _, cx| { if let Some(Dialog::Emoji(a)) = &mut be.dialog { a.list.retain(|n| n.key != key); } cx.notify(); })))));
        }
        let left = names.len() - a.list.iter().filter(|n| matches!(n.way, Way::Done | Way::Bad(_))).count();
        col().child(div().px(px(20.)).pb(px(12.)).text_color(c.ink2).child(t("Any picture will do, also a moving GIF. Empty edges are cut off and it is made small on this computer before it is sent, so it always loads at once.", "Ảnh nào cũng được, kể cả GIF động. App tự cắt viền trống, thu nhỏ và nén ngay trên máy trước khi gửi, nên lúc nào cũng hiện ra tức thì.")))
            .child(div().id("adding").px(px(20.)).max_h(px(360.)).overflow_y_scroll().child(l))
            .child(div().px(px(20.)).pt(px(if a.list.is_empty() { 0. } else { 10. })).child(col().id("emoji-pick").items_center().justify_center().gap(px(5.)).h(px(if a.list.is_empty() { 132. } else { 52. })).rounded(px(12.)).border_2().border_dashed().border_color(c.line2).text_color(c.ink2).cursor_pointer().hover(move |s| s.border_color(c.water).bg(c.bg2)).drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(c.hot).bg(c.hot_soft))
                .on_drop(cx.listener(|be, p: &ExternalPaths, w, cx| { let l = p.paths().iter().cloned().map(From::Path).collect(); take(be, l, w, cx); })).on_click(cx.listener(|be, _, w, cx| pick(be, w, cx)))
                .when(a.list.is_empty(), |d| d.child(ic(Icon::SMILEY_STICKER, 30.))).child(div().font_weight(FontWeight::MEDIUM).child(if a.list.is_empty() { t("Choose pictures, drop them here, or paste one", "Chọn ảnh, thả vào đây, hoặc dán ảnh") } else { t("Add more", "Thêm nữa") }))))
            .child(row().justify_end().gap(px(8.)).px(px(20.)).py(px(15.)).child(btn("emoji-no", Look::Quiet).child(t("Close", "Đóng")).on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx)))).child(btn("emoji-send", Look::Main).when(!fine || left == 0, |d| d.opacity(0.45)).child(if left > 1 { t(format!("Add {left} emoji"), format!("Thêm {left} emoji")) } else { t("Add", "Thêm").into() }).on_click(cx.listener(|be, _, w, cx| send(be, w, cx)))))
    }
    /// The page in the settings.
    pub fn emoji_page(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let l = mine(self.s(), "");
        let edit = self.can();
        let mut d = col().gap(px(14.)).child(row().gap(px(10.)).child(div().flex_1().text_color(c.ink2).child(t("Pictures of your own for reactions and texts. Type : and the name while writing.", "Hình riêng của nhóm để thả cảm xúc và chèn vào chữ. Khi viết, gõ : rồi tên là ra."))).when(edit, |d| d.child(btn("emoji-new", Look::Main).child(ic(Icon::PLUS_BOLD, 12.)).child(t("Add emoji", "Thêm emoji")).on_click(cx.listener(|be, _, w, cx| add(be, vec![], w, cx))))));
        if l.is_empty() { return d.child(col().items_center().gap(px(8.)).py(px(46.)).rounded(px(14.)).bg(c.bg2).text_color(c.ink2).child(row().gap(px(10.)).children(["🐙", "🫡", "🦀"].map(|e| emoji(e, 34.)))).child(t("No emoji of your own yet. The first one is usually someone's face.", "Chưa có emoji riêng nào. Cái đầu tiên thường là mặt của ai đó trong nhóm."))); }
        let mut g = row().flex_wrap().gap(px(10.));
        for e in l {
            let id = e.id;
            let own_it = edit && (e.created_by == self.me() || self.admin());
            let who = e.created_by.and_then(|u| self.s().users.get(&u)).map_or(String::new(), |u| u.name.to_string());
            let name = e.name.to_string();
            g = g.child(col().id(crate::issues::id2("own", id)).group("own").relative().w(px(128.)).h(px(112.)).items_center().justify_center().gap(px(9.)).rounded(px(12.)).border_1().border_color(c.line).hover(move |s| s.border_color(c.line2).bg(c.bg2)).child(own(e.file_id, 46.)).child(line(format!(":{name}:")).max_w(px(112.)).text_size(px(12.)).text_color(c.ink2)).tooltip(tip(if who.is_empty() { name.clone() } else { t(format!("Added by {who}"), format!("{who} thêm")) }, ""))
                .when(own_it, |d| d.child(row().absolute().top(px(5.)).right(px(5.)).opacity(0.).group_hover("own", |s| s.opacity(1.)).child(icon_btn(crate::issues::id2("oe", id), Icon::PENCIL_SIMPLE, t("Rename", "Đổi tên"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| rename(be, id, w, cx)))).child(icon_btn(crate::issues::id2("od", id), Icon::TRASH, t("Delete", "Xóa"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| { let n = name.clone(); confirm(be, t("Delete this emoji?", "Xóa emoji này?"), t(format!(":{n}: disappears from every reaction. Texts keep its name."), format!(":{n}: sẽ mất khỏi mọi reaction. Trong chữ chỉ còn lại tên.")), t("Delete", "Xóa"), w, cx, move |be, w, cx| { let s = act::delete("emoji", id); be.quiet(s, w, cx); }); }))))));
        }
        d = d.child(g);
        d
    }
}
fn still(i: Arc<RenderImage>, z: f32) -> AnyElement {
    canvas(|_, _, _| (), move |b, _, w, cx| { let k = frame_of(&i, w, cx); let s = i.size(k); let (iw, ih) = (s.width.0.max(1) as f32, s.height.0.max(1) as f32); let r = (z / iw).min(z / ih); let at = Bounds::centered_at(b.center(), size(px(iw * r), px(ih * r))); let _ = w.paint_image(at, at, Corners::default(), i.clone(), k, false); }).flex_none().size(px(z)).into_any_element()
}
fn rename(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let Some(e) = be.s().emojis.get(&id).cloned() else { return };
    Form::new(t("Rename this emoji", "Đổi tên emoji"), t("Save", "Lưu"), move |be, m, w, cx| { let n = m["name"].as_str().unwrap_or("").to_lowercase(); if let Some(x) = bad_name(be.s(), &n, Some(id), &[]) { return wrong(be, x, cx); } let s = act::set("emoji", id, json!({"name": n})); save(be, s, w, cx, |_, _, _| {}); })
        .text(be, "name", t("Name", "Tên"), &e.name, Kind::Line, t("Small letters without accents, digits, - and _.", "Chữ thường không dấu, số, - và _."), w, cx).open(be, w, cx);
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use super::*;
    #[test]
    fn the_list_is_whole() {
        let l = all();
        assert!(l.len() > 1800 && l.iter().all(|e| e.group < 8 && !e.vi.is_empty() && !e.c.is_empty()));
        assert!((0..8).all(|g| l.iter().any(|e| e.group == g)));
        assert!(REACTIONS.iter().all(|r| l.iter().any(|e| e.c == *r)), "the usual ones are in it");
    }
    #[test]
    fn found_by_vietnamese_and_english_words() {
        let first = |q: &str| find(&text::fold(q), 12).iter().map(|e| e.c).collect::<Vec<_>>();
        assert!(first("lửa").contains(&"🔥"), "{:?}", first("lửa"));
        assert!(first("lua").contains(&"🔥") && first("fire").contains(&"🔥"));
        assert!(first("việt nam").contains(&"🇻🇳") && first("bạch tuộc").contains(&"🐙") && first("like").contains(&"👍"));
        assert!(first("zzzz").is_empty() && first("").len() == 12);
    }
    #[test]
    fn skin_colours() {
        assert_eq!(tinted("👍", 3), "👍🏽");
        assert_eq!(tinted("✌️", 1), "✌🏻");
        assert_eq!(tinted("👩‍💻", 5), "👩🏿‍💻");
        assert_eq!((tinted("👍", 0).as_str(), tinted("👍", 9).as_str()), ("👍", "👍"));
        assert!(all().iter().filter(|e| e.skin).count() > 250);
        let s = store::Store::default();
        assert_eq!(name_of(&s, "👍🏽"), name_of(&s, "👍"));
        assert!(!name_of(&s, "❤️").is_empty());
    }
    #[test]
    fn keys_and_names() {
        let id = Id::new();
        assert_eq!(read_key(&own_key(id)), Some(id));
        assert_eq!([read_key("👍"), read_key("::"), read_key(":x:")], [None; 3]);
        let s = store::Store::default();
        assert!(["a", "Có", "a b", "MEO", ""].iter().all(|n| bad_name(&s, n, None, &[]).is_some()));
        assert!(bad_name(&s, "meo-nhay_2", None, &["meo-nhay_2".into()]).is_none() && bad_name(&s, "ab", None, &["ab".into(), "ab".into()]).is_some());
        assert_eq!(act::emoji_name(&s, "Mèo Béo (1).PNG", &[]), "meo-beo-1");
        assert_eq!(act::emoji_name(&s, "ảnh.gif", &["anh".into()]), "anh2");
        assert_eq!(act::emoji_name(&s, "字.png", &[]), "emoji");
    }
}

#[cfg(test)]
mod said_tests {
    use super::{Id, in_words};
    #[test]
    fn own_emoji_in_plain_words() {
        let f = Id::new();
        let find = |n: &str| (n == "ca_vui").then_some(f);
        assert_eq!(in_words("10:30 :ca_vui::ca_vui: nha: ok", find), vec![Ok("10:30 ".into()), Err(f), Err(f), Ok(" nha: ok".into())]);
        assert_eq!(in_words("::ca_vui:", find), vec![Ok(":".into()), Err(f)]);
        assert_eq!(in_words("chỉ chữ :lạ:", find), vec![Ok("chỉ chữ :lạ:".into())]);
        assert!(in_words("", find).is_empty());
    }
}
