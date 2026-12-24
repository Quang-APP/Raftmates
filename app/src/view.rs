//! Shows Markdown.

use std::{ops::Range, rc::Rc};

use raftmates_core::{md::{self, Block, Marker, Piece, Target}, *};
use gpui::{prelude::*, *};

use crate::{app::*, icons::Icon, theme::*, ui::*};

pub type Tick = Rc<dyn Fn(&mut Be, usize, &mut Window, &mut Context<Be>)>;
pub struct Prose<'a> { pub name: String, pub size: f32, pub tick: Option<Tick>, pub find: Option<&'a str> }

impl Be {
    pub fn follow_target(&mut self, to: Target, window: &mut Window, cx: &mut Context<Self>) {
        match to {
            Target::Url(u) => match raftmates_core::io::read_link(&u) { Some((url, w @ raftmates_core::io::Way::Issue(_))) if url == self.e.url() => self.follow(w, window, cx), _ => if md::safe_url(&u).is_some() { cx.open_url(&u); } },
            Target::Issue(i) => if self.s().issues.contains_key(&i) { self.go(Route::Issue(i), window, cx); } else { self.bad(t("That issue is no longer here.", "Issue đó không còn nữa."), cx); },
            Target::Number(n) => if let Some(i) = self.e.store.by_number(n).map(|i| i.id) { self.go(Route::Issue(i), window, cx); },
            Target::File(f) => self.open_file(f, vec![], window, cx),
            Target::User(_) | Target::Emoji(_) => {}
        }
    }
    /// One run of text with its styles and links.
    fn pieces(&self, ps: &[Piece], name: String, size: f32, bold: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (c, s) = (th(), self.s());
        let (mut text, mut looks, mut links): (String, Vec<(Range<usize>, HighlightStyle)>, Vec<(Range<usize>, Target)>) = (String::new(), vec![], vec![]);
        let mut own: Vec<(usize, Id)> = vec![];
        // A line of nothing but emoji is shown large.
        let only = ps.iter().all(|p| matches!(p.to, Some(Target::Emoji(_))) || p.to.is_none() && p.text.chars().all(|c| c.is_whitespace() || c as u32 >= 0x2190 && !c.is_alphabetic()));
        let n: usize = ps.iter().map(|p| if p.to.is_some() { 1 } else { p.text.chars().filter(|c| *c as u32 >= 0x2190 && !matches!(*c, '\u{200d}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')).count() }).sum();
        let size = if only && (1..=6).contains(&n) { size * 2. } else { size };
        for p in ps {
            let a = text.len();
            let mut h = HighlightStyle::default();
            if p.look.bold || bold { h.font_weight = Some(FontWeight::BOLD); }
            if p.look.italic { h.font_style = Some(FontStyle::Italic); }
            if p.look.strike { h.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None }); }
            if p.look.code { h.background_color = Some(c.bg3); h.color = Some(if c.dark { c.hot_text } else { rgb(0x8a3a17).into() }); }
            match &p.to {
                Some(Target::User(u)) => { let me = Some(*u) == self.me(); text.push_str(&format!("@{}", s.users.get(u).map_or_else(|| p.text.trim_start_matches('@').to_string(), |u| u.name.to_string()))); h.color = Some(if me { c.hot_text } else { c.water }); h.background_color = Some(if me { c.hot_soft } else { c.water_soft }); h.font_weight = Some(FontWeight::SEMIBOLD); }
                Some(Target::Issue(i)) => { match s.issues.get(i) { Some(i) => { text.push_str(&format!("{} {}", self.e.store.issue_key(i), text::truncate(&i.title, 60))); if !s.kind_of(i).open() { h.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: None }); } } None => text.push_str(&p.text) } h.color = Some(c.water); h.background_color = Some(c.water_soft); h.font_weight = Some(FontWeight::MEDIUM); }
                Some(Target::Emoji(e)) => match crate::emoji::file_of(*e) { Some(f) => { own.push((a, f)); text.push(crate::emoji::GAP); h = HighlightStyle { color: Some(transparent_black()), ..HighlightStyle::default() }; } None => { text.push_str(&p.text); h.color = Some(c.ink3); } }
                Some(Target::Number(n)) => { text.push_str(&p.text); if s.by_number(*n).is_some() { h.color = Some(c.water); h.font_weight = Some(FontWeight::MEDIUM); } }
                Some(Target::Url(_)) => { text.push_str(&p.text); h.color = Some(c.water); h.underline = Some(UnderlineStyle { thickness: px(1.), color: Some(c.water.opacity(0.45)), wavy: false }); }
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
        div().relative().w_full().min_w_0().text_size(px(size)).when(only && size > 20., |d| d.line_height(px(size * 1.35))).child(InteractiveText::new(SharedString::from(name), st).on_click(ranges, move |n, w, cx| { if let Some((_, to)) = links.get(n) { let to = to.clone(); let _ = weak.update(cx, |be, cx| be.follow_target(to, w, cx)); } }))
            .when(!own.is_empty(), |d| d.child(canvas(|_, _, _| (), move |_, _, w, cx| {
                let lh = lay.line_height();
                for (i, f) in &own {
                    let Some(p) = lay.position_for_index(*i) else { continue };
                    let x = lay.position_for_index(i + crate::emoji::GAP.len_utf8()).filter(|q| q.y == p.y).map_or(p.x + px(size * 0.5), |q| (p.x + q.x) / 2.);
                    crate::emoji::paint(*f, Bounds::centered_at(point(x, p.y + lh / 2.), gpui::size(px(size * 1.35), px(size * 1.35))), w, cx);
                }
            }).absolute().inset_0()))
    }
    pub fn prose(&self, src: &str, p: Prose, cx: &mut Context<Self>) -> Div {
        let key = self.e.store.key().to_string();
        let blocks = md::parse(src, Some(&key));
        let gallery = md::files(src);
        self.blocks(&blocks, &p, &gallery, &p.name, cx)
    }
    fn blocks(&self, bs: &[Block], p: &Prose, gallery: &[Id], name: &str, cx: &mut Context<Self>) -> Div {
        let c = th();
        let lead = p.size * 1.62;
        let mut d = col().w_full().min_w_0().gap(px(p.size * 0.62)).text_size(px(p.size)).line_height(px(lead));
        let mut i = 0;
        while i < bs.len() {
            let key = format!("{name}-{i}");
            match &bs[i] {
                Block::Para(ps) => d = d.child(self.pieces(ps, key, p.size, false, cx)),
                Block::Heading(n, ps) => { let s = p.size + match n { 1 => 6., 2 => 3.5, _ => 1.5 }; d = d.child(div().pt(px(if i == 0 { 0. } else { 6. })).line_height(px(s * 1.4)).child(self.pieces(ps, key, s, true, cx))); }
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
                        l = l.child(row().items_start().w_full().pl(px(*depth as f32 * 22.)).gap(px(5.)).child(div().flex_none().child(mark)).child(div().flex_1().min_w_0().when(done, |d| d.text_color(c.ink3).line_through()).child(self.pieces(body, key, p.size, false, cx))));
                        i += 1;
                    }
                    d = d.child(l);
                    continue;
                }
                Block::Quote(b) => d = d.child(row().items_stretch().w_full().child(div().flex_none().w(px(3.)).rounded_full().bg(c.line2)).child(div().flex_1().min_w_0().pl(px(12.)).text_color(c.ink2).child(self.blocks(b, p, gallery, &key, cx)))),
                Block::Code { lang, text } => {
                    let copy = text.clone();
                    d = d.child(div().w_full().relative().group("code").rounded(px(9.)).border_1().border_color(c.line).bg(c.bg2)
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
                    d = d.child(b);
                }
                Block::File(id, n) => {
                    // Pictures that follow each other stand side by side.
                    let mut l = row().items_start().flex_wrap().gap(px(8.)).w_full();
                    let many = matches!(bs.get(i + 1), Some(Block::File(..)));
                    let _ = (id, n);
                    while let Some(Block::File(id, n)) = bs.get(i) { let pic = self.s().files.get(id).is_some_and(|f| matches!(f.kind, FileKind::Image | FileKind::Video)); l = l.child(self.file_view(*id, n, gallery, many && pic, cx)); i += 1; }
                    d = d.child(l);
                    continue;
                }
                Block::Rule => d = d.child(div().h(px(1.)).w_full().my(px(4.)).bg(c.line)),
            }
            i += 1;
        }
        let _ = p.find;
        d
    }
}
