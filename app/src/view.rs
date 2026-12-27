//! Shows Markdown.

use std::{cell::{Cell, RefCell}, collections::HashMap, ops::Range, rc::Rc};

use raftmates_core::{md::{self, Block, Marker, Piece, Target}, *};
use gpui::{prelude::*, *};

use crate::{app::*, icons::Icon, media::Fit, theme::*, ui::*};

pub type Tick = Rc<dyn Fn(&mut Be, usize, &mut Window, &mut Context<Be>)>;
pub struct Prose<'a> { pub name: String, pub size: f32, pub tick: Option<Tick>, pub find: Option<&'a str> }
thread_local! {
    /// The line of the text under the last press, for whoever opens the editor there.
    static LINE: Cell<Option<usize>> = const { Cell::new(None) };
    /// The long text on the page, see `sheet`.
    static LONG: RefCell<Long> = RefCell::default();
}
pub fn pressed_line() -> Option<usize> { LINE.with(Cell::take) }
/// How far down in the page the part with this line begins, wherever the page is scrolled to.
pub fn line_top(line: usize) -> Option<Pixels> { LONG.with(|l| { let l = l.borrow(); let n = l.parts.iter().rposition(|p| p.line <= line)?; Some(l.top + px(l.parts[..n].iter().map(|p| l.tall(p)).sum::<f32>())) }) }

/// A text of many screens is cut into parts, each a heading with what follows it, and only the parts near the window are drawn.
/// The others are as high as they were when they were last seen, or as high as they seem from their words.
#[derive(Default)]
struct Long { src: Str, key: String, blocks: Rc<Vec<Block>>, at: Rc<Vec<usize>>, gallery: Rc<Vec<Id>>, parts: Vec<Part>, tall: HashMap<(u64, u32), f32>, top: Pixels, wide: Pixels }
struct Part { from: usize, to: usize, line: usize, hash: u64, words: Vec<usize> }
impl Long {
    fn take(&mut self, src: &str, key: &str) {
        if self.src.as_ref() == src && self.key == key { return; }
        let (blocks, at) = md::parse_lines(src, Some(key));
        let lines: Vec<&str> = src.lines().collect();
        self.parts.clear();
        let mut from = 0;
        for i in 1..=blocks.len() {
            let cut = i == blocks.len() || matches!(blocks[i], Block::Heading(..)) || i - from >= 14 && !matches!(blocks[i], Block::Item { .. });
            if !cut { continue; }
            let own = &lines[at[from].min(lines.len())..at.get(i).copied().unwrap_or(lines.len()).min(lines.len())];
            let mut h = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(&(own, from == 0), &mut h);
            self.parts.push(Part { from, to: i, line: at[from], hash: std::hash::Hasher::finish(&h), words: own.iter().filter(|l| !l.trim().is_empty()).map(|l| if l.contains("](file:") { 900 } else { l.len() }).collect() });
            from = i;
        }
        (self.src, self.key, self.blocks, self.at, self.gallery) = (src.into(), key.into(), Rc::new(blocks), Rc::new(at), Rc::new(md::files(src)));
        if self.tall.len() > 6000 { self.tall.clear(); }
    }
    fn known(&self, p: &Part) -> Option<f32> { self.tall.get(&(p.hash, self.wide.as_f32() as u32)).copied() }
    fn tall(&self, p: &Part) -> f32 { self.known(p).unwrap_or_else(|| { let row = (self.wide.as_f32() / 7.).max(20.) as usize; p.words.iter().map(|n| (n / row + 1) as f32 * 25. + 9.).sum() }) }
}

impl Be {
    pub fn follow_target(&mut self, to: Target, window: &mut Window, cx: &mut Context<Self>) {
        match to {
            Target::Url(u) => match raftmates_core::io::read_link(&u) { Some((url, w @ (raftmates_core::io::Way::Issue(_) | raftmates_core::io::Way::Page(_) | raftmates_core::io::Way::Room(..)))) if url == self.e.url() => self.follow(w, window, cx), Some((url, w)) if matches!(w, raftmates_core::io::Way::Join(_)) && crate::spaces::ours(&url, cx) || crate::spaces::mine(&url, cx) && !matches!(w, raftmates_core::io::Way::Reset(_) | raftmates_core::io::Way::Recover(_) | raftmates_core::io::Way::Setup(_)) => self.outside(&u, window, cx), _ => if md::safe_url(&u).is_some() { cx.open_url(&u); } },
            Target::Issue(i) => if self.s().issues.contains_key(&i) { self.go(Route::Issue(i), window, cx); } else { self.bad(t("That issue is no longer here.", "Issue đó không còn nữa."), cx); },
            Target::Page(i) => if self.s().pages.contains_key(&i) { self.go(Route::Page(i), window, cx); } else { self.bad(t("That document is no longer here.", "Trang đó không còn nữa."), cx); },
            Target::Number(n) => if let Some(i) = self.e.store.by_number(n).map(|i| i.id) { self.go(Route::Issue(i), window, cx); },
            Target::File(f) => self.open_file(f, vec![], window, cx),
            Target::User(u) => if self.s().users.contains_key(&u) { crate::chat::direct(self, u, window, cx); },
            Target::Emoji(_) => {}
        }
    }
    /// One run of text with its styles and links.
    fn pieces(&self, ps: &[Piece], name: String, size: f32, bold: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (c, s) = (th(), self.s());
        let (mut text, mut looks, mut links): (String, Vec<(Range<usize>, HighlightStyle)>, Vec<(Range<usize>, Target)>) = (String::new(), vec![], vec![]);
        let mut own: Vec<(usize, Id)> = vec![];
        type Paint = Box<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;
        let mut signs: Vec<(usize, Paint)> = vec![];
        // A line of nothing but emoji is shown large.
        let only = ps.iter().all(|p| matches!(p.to, Some(Target::Emoji(_))) || p.to.is_none() && p.text.chars().all(|c| c.is_whitespace() || c as u32 >= 0x2190 && !c.is_alphabetic()));
        let n: usize = ps.iter().map(|p| if p.to.is_some() { 1 } else { p.text.chars().filter(|c| *c as u32 >= 0x2190 && !matches!(*c, '\u{200d}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')).count() }).sum();
        let size = if only && (1..=6).contains(&n) { size * 2. } else { size };
        for p in ps {
            let mut a = text.len();
            let mut h = HighlightStyle::default();
            if p.look.bold || bold { h.font_weight = Some(FontWeight::BOLD); }
            if p.look.italic { h.font_style = Some(FontStyle::Italic); }
            if p.look.strike { h.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None }); }
            if p.look.code { h.background_color = Some(c.bg3); h.color = Some(if c.dark { c.hot_text } else { rgb(0x8a3a17).into() }); }
            match &p.to {
                Some(Target::User(u)) => { let me = Some(*u) == self.me(); text.push_str(&format!("@{}", s.users.get(u).map_or_else(|| p.text.trim_start_matches('@').to_string(), |u| u.name.to_string()))); h.color = Some(if me { c.hot_text } else { c.water }); h.background_color = Some(if me { c.hot_soft } else { c.water_soft }); h.font_weight = Some(FontWeight::SEMIBOLD); }
                Some(Target::Issue(i)) => { match s.issues.get(i) { Some(i) => { text.push_str(&format!("{} {}", self.e.store.issue_key(i), text::truncate(&i.title, 60))); if !s.kind_of(i).open() { h.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None }); } } None => text.push_str(&p.text) } h.color = Some(c.water); h.background_color = Some(c.water_soft); h.font_weight = Some(FontWeight::MEDIUM); }
                Some(Target::Page(i)) => { match s.pages.get(i) { Some(x) => { if !x.icon.is_empty() && crate::emoji::read_key(&x.icon).is_none() { text.push_str(&x.icon); text.push(' '); } text.push_str(&text::truncate(&act::page_name(&x.title), 60)); } None => text.push_str(&p.text) } h.color = Some(c.water); h.background_color = Some(c.water_soft); h.font_weight = Some(FontWeight::MEDIUM); }
                Some(Target::Emoji(e)) => match crate::emoji::file_of(*e) { Some(f) => { own.push((a, f)); text.push(crate::emoji::GAP); h = HighlightStyle { color: Some(transparent_black()), ..HighlightStyle::default() }; } None => { text.push_str(&p.text); h.color = Some(c.ink3); } }
                Some(Target::Number(n)) => { text.push_str(&p.text); if s.by_number(*n).is_some() { h.color = Some(c.water); h.font_weight = Some(FontWeight::MEDIUM); } }
                Some(Target::Url(u)) => {
                    // The sign of the site stands before the first piece of a link, and a bare address is shown the way people read it.
                    let first = links.last().is_none_or(|l| l.1 != Target::Url(u.clone()) || l.0.end != a);
                    if first && u.starts_with("http") { signs.push((a, self.sign_painter(u))); text.push(crate::emoji::GAP); looks.push((a..text.len(), HighlightStyle { color: Some(transparent_black()), ..HighlightStyle::default() })); links.push((a..text.len(), Target::Url(u.clone()))); a = text.len(); }
                    text.push_str(&if p.text == *u && u.starts_with("http") { self.link_words(u, name.starts_with('p')) } else { p.text.clone() }); h.color = Some(c.water); h.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(c.water.opacity(0.45)), wavy: false }); }
                _ => text.push_str(&p.text),
            }
            let r = a..text.len();
            if r.is_empty() { continue; }
            if let Some(t) = &p.to && !matches!(t, Target::Emoji(_)) { links.push((r.clone(), t.clone())); }
            if h != HighlightStyle::default() { looks.push((r, h)); }
        }
        let ranges: Vec<_> = links.iter().map(|l| l.0.clone()).collect();
        let weak = cx.weak_entity();
        let st = StyledText::new(text).with_highlights(looks);
        let lay = st.layout().clone();
        div().relative().w_full().min_w_0().text_size(px(size)).when(only && size > 20., |d| d.line_height(px(size * 1.35))).child(InteractiveText::new(SharedString::from(name), st).on_click(ranges, move |n, w, cx| { if let Some((_, to)) = links.get(n) { cx.stop_propagation(); let to = to.clone(); let _ = weak.update(cx, |be, cx| be.follow_target(to, w, cx)); } }))
            .when(!own.is_empty() || !signs.is_empty(), |d| d.child(canvas(|_, _, _| (), move |_, _, w, cx| {
                let lh = lay.line_height();
                for (i, f) in &signs {
                    let Some(p) = lay.position_for_index(*i) else { continue };
                    f(Bounds::new(point(p.x + px(size * 0.1), p.y + (lh - px(size * 1.06)) / 2.), gpui::size(px(size * 1.06), px(size * 1.06))), w, cx);
                }
                for (i, f) in &own {
                    let Some(p) = lay.position_for_index(*i) else { continue };
                    let x = lay.position_for_index(i + crate::emoji::GAP.len_utf8()).filter(|q| q.y == p.y).map_or(p.x + px(size * 0.5), |q| (p.x + q.x) / 2.);
                    crate::emoji::paint(*f, Bounds::centered_at(point(x, p.y + lh / 2.), gpui::size(px(size * 1.35), px(size * 1.35))), w, cx);
                }
            }).absolute().inset_0()))
    }
    pub fn prose(&self, src: &str, p: Prose, cx: &mut Context<Self>) -> Div {
        let key = self.e.store.key().to_string();
        let (blocks, at) = md::parse_lines(src, Some(&key));
        let gallery = md::files(src);
        self.blocks(&blocks, &at, &p, &gallery, &p.name, cx)
    }
    /// The text of a document, however long: what is near the window is drawn, and every picture a little of the rest is measured, from the top down, until all of it is known.
    pub fn sheet(&self, src: &str, p: Prose, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let key = self.e.store.key().to_string();
        // What to draw: a run of parts, or the room that the ones between take.
        let (mut plan, mut later) = (Vec::<Result<usize, f32>>::new(), false);
        let (blocks, at, gallery) = LONG.with(|l| {
            let mut l = l.borrow_mut();
            l.take(src, &key);
            let (o, view) = (self.scroll.offset().y, window.viewport_size().height);
            let mut y = (l.top + o).as_f32();
            // How much may be measured beside what is seen.
            let mut spare = 3200f32;
            for (n, x) in l.parts.iter().enumerate() {
                let (h, new) = (l.tall(x), l.known(x).is_none());
                let near = y + h > -700. && y < view.as_f32() + 700.;
                if near || new && spare > 0. { plan.push(Ok(n)); if !near { spare -= h; } }
                else { later |= new; match plan.last_mut() { Some(Err(r)) => *r += h, _ => plan.push(Err(h)) } }
                y += h;
            }
            (l.blocks.clone(), l.at.clone(), l.gallery.clone())
        });
        if later { window.request_animation_frame(); }
        let mut d = col().w_full().min_w_0().relative().child(canvas({ let s = self.scroll.clone(); move |b, w, _| LONG.with(|l| { let mut l = l.borrow_mut(); l.top = b.top() - s.offset().y; if l.wide != b.size.width { l.wide = b.size.width; w.refresh(); } }) }, |_, _, _, _| ()).absolute().inset_0());
        for x in plan {
            let n = match x { Ok(n) => n, Err(h) => { d = d.child(div().flex_none().h(px(h))); continue; } };
            let (from, to, hash) = LONG.with(|l| { let l = l.borrow(); (l.parts[n].from, l.parts[n].to, l.parts[n].hash) });
            let bs = &blocks[from..to];
            let gap = if n == 0 { 0. } else { p.size * 0.62 + match bs[0] { Block::Heading(1 | 2, _) => 16., Block::Heading(..) => 6., _ => 0. } };
            d = d.child(div().flex_none().w_full().relative().pt(px(gap)).child(canvas(move |b, _, _| LONG.with(|l| { let mut l = l.borrow_mut(); let w = l.wide.as_f32() as u32; l.tall.insert((hash, w), b.size.height.as_f32()); }), |_, _, _, _| ()).absolute().inset_0())
                .child(self.blocks(bs, &at[from..to], &p, &gallery, &format!("{}-{n}", p.name), cx)));
        }
        d
    }
    fn blocks(&self, bs: &[Block], at: &[usize], p: &Prose, gallery: &[Id], name: &str, cx: &mut Context<Self>) -> Div {
        let c = th();
        let lead = p.size * 1.62;
        let mut d = col().w_full().min_w_0().gap(px(p.size * 0.62)).text_size(px(p.size)).line_height(px(lead));
        let mut i = 0;
        let here = |n: Option<usize>| div().w_full().min_w_0().on_mouse_down(MouseButton::Left, move |_, _, _| if n.is_some() { LINE.with(|l| if l.get().is_none() { l.set(n); }) });
        while i < bs.len() {
            let on = at.get(i).copied();
            let key = format!("{name}-{i}");
            match &bs[i] {
                Block::Para(ps) => d = d.child(here(on).child(self.pieces(ps, key, p.size, false, cx))),
                Block::Heading(n, ps) => { let big = p.name.starts_with('p'); let s = p.size + match (n, big) { (1, true) => 9., (2, true) => 5., (3, true) => 2., (1, _) => 6., (2, _) => 3.5, _ => 1.5 };
                    d = d.child(here(on).pt(px(if i == 0 { 0. } else if big && *n < 3 { 16. } else { 6. })).line_height(px(s * 1.4)).child(self.pieces(ps, key, s, true, cx))); }
                Block::Item { .. } => {
                    let mut l = col().w_full().gap(px(3.));
                    while let Some(Block::Item { depth, marker, line, body }) = bs.get(i) {
                        let key = format!("{name}-{i}");
                        let mark = match marker {
                            Marker::Bullet => row().justify_center().w(px(18.)).h(px(lead)).child(dot(c.ink3, if *depth % 2 == 0 { 5. } else { 4. })).into_any_element(),
                            Marker::Number(n) => div().min_w(px(18.)).pr(px(3.)).text_color(c.ink3).child(format!("{n}.")).into_any_element(),
                            Marker::Task(on) => { let (tick, at) = (p.tick.clone(), *line); row().w(px(21.)).h(px(lead)).child(check(SharedString::from(format!("t-{key}")), *on).when_some(tick, |d, f| d.on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); f(be, at, w, cx); })))).into_any_element() }
                        };
                        let done = matches!(marker, Marker::Task(true));
                        let at = (!at.is_empty()).then_some(*line);
                        l = l.child(here(at).flex().flex_row().items_start().pl(px(*depth as f32 * 22.)).gap(px(5.)).child(div().flex_none().child(mark)).child(div().flex_1().min_w_0().when(done, |d| d.text_color(c.ink3).line_through()).child(self.pieces(body, key, p.size, false, cx))));
                        i += 1;
                    }
                    d = d.child(l);
                    continue;
                }
                Block::Quote(b) => d = d.child(row().items_stretch().w_full().child(div().flex_none().w(px(3.)).rounded_full().bg(c.line2)).child(div().flex_1().min_w_0().pl(px(12.)).text_color(c.ink2).child(self.blocks(b, &[], p, gallery, &key, cx))).on_mouse_down(MouseButton::Left, move |_, _, _| if on.is_some() { LINE.with(|l| l.set(on)) })),
                Block::Code { lang, text } => {
                    let copy = text.clone();
                    d = d.child(here(on).w_full().relative().group("code").rounded(px(9.)).border_1().border_color(c.line).bg(c.bg2)
                        .child(div().id(SharedString::from(format!("code-{key}"))).overflow_x_scroll().p(px(12.)).font_family(MONO).text_size(px(12.5)).line_height(px(19.)).child(col().children(text.lines().map(|l| div().whitespace_nowrap().child(if l.is_empty() { " ".into() } else { l.replace('\t', "    ") })))))
                        .child(row().absolute().top(px(6.)).right(px(6.)).gap(px(6.)).when(!lang.is_empty(), |d| d.child(div().text_size(px(11.)).text_color(c.ink3).child(lang.clone()))).child(div().opacity(0.).group_hover("code", |s| s.opacity(1.)).child(icon_btn(SharedString::from(format!("cp-{key}")), Icon::COPY, t("Copy", "Chép"), "").bg(c.card).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); be.copy(copy.clone(), t("Copied", "Đã chép"), cx); }))))));
                }
                Block::Table(rows) => {
                    let n = rows.iter().map(Vec::len).max().unwrap_or(1);
                    let mut b = col().w_full().rounded(px(9.)).border_1().border_color(c.line).overflow_hidden();
                    for (y, r) in rows.iter().enumerate() {
                        let mut l = row().items_stretch().w_full().when(y > 0, |d| d.border_t_1().border_color(c.line)).when(y == 0, |d| d.bg(c.bg2));
                        for x in 0..n { l = l.child(div().flex_1().min_w_0().px(px(10.)).py(px(6.)).when(x > 0, |d| d.border_l_1().border_color(c.line)).children(r.get(x).map(|ps| self.pieces(ps, format!("{key}-{y}-{x}"), p.size - 0.5, y == 0, cx)))); }
                        b = b.child(l);
                    }
                    d = d.child(here(on).child(b));
                }
                Block::File(id, n) => {
                    // Pictures that follow each other stand side by side.
                    let mut l = row().items_start().flex_wrap().gap(px(8.)).w_full();
                    let many = matches!(bs.get(i + 1), Some(Block::File(..)));
                    let _ = (id, n);
                    while let Some(Block::File(id, n)) = bs.get(i) { let pic = self.s().files.get(id).is_some_and(|f| matches!(f.kind, FileKind::Image | FileKind::Video)); l = l.child(self.file_view(*id, n, gallery, if many && pic { Fit::Tile } else if p.name.starts_with('m') { Fit::Talk } else { Fit::Page }, cx)); i += 1; }
                    d = d.child(l);
                    continue;
                }
                Block::Links(l) => d = d.child(match self.cards(l, &p.name, cx) {
                    Some(x) => here(on).child(x),
                    None => { let ps: Vec<Piece> = l.iter().enumerate().flat_map(|(n, u)| (n > 0).then(|| Piece { text: "\n".into(), at: 0..0, look: md::Look::default(), to: None }).into_iter().chain([Piece { text: u.clone(), at: 0..0, look: md::Look::default(), to: Some(Target::Url(u.clone())) }])).collect(); here(on).child(self.pieces(&ps, key, p.size, false, cx)) }
                }),
                Block::Rule => d = d.child(div().h(px(1.)).w_full().my(px(4.)).bg(c.line)),
            }
            i += 1;
        }
        let _ = p.find;
        d
    }
}
