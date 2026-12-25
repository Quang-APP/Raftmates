//! Links: the sign of the site they lead to, and cards that say what is there.

use std::cell::RefCell;

use raftmates_core::{act, chat, date, io::{self, Way}, link::{self, Brand, Card, Kind}, md, text, *};
use gpui::{prelude::*, *};

use crate::{app::*, icons::Icon, media, menu::{self, Item, Spot, icon_item}, theme::*, ui::*};

pub const BRANDS: &str = "Be Brands";
/// How many addresses are asked about at a time.
const ASKED: usize = 6;
thread_local! {
    /// What the last drawing would have liked to know, and what is being asked.
    static WANT: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
    static GOING: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}
thread_local! { static NAMES: RefCell<std::collections::HashMap<String, Str>> = RefCell::default(); }
/// What the page behind a link is called, for the canvas, which draws without the rest of the app at hand.
pub fn name_of(url: &str) -> Option<Str> { want(url); NAMES.with(|n| n.borrow().get(url).cloned()) }
fn want(url: &str) { WANT.with(|w| { let mut w = w.borrow_mut(); if w.len() < 60 && !w.iter().any(|x| x == url) { w.push(url.into()); } }); }
fn call(k: &Card) -> Str { if k.title.is_empty() { Str::default() } else if !k.description.is_empty() && k.on.is_some() { format!("{}: {}", k.title, k.description).into() } else { k.title.clone().into() } }
/// How much of a link is shown: all, a small card, or only its sign.
#[derive(Clone, Copy, PartialEq)]
pub enum Much { Full, Small, None }

pub fn ink(b: &Brand) -> Hsla { rgb(if th().dark { b.night } else { b.ink }).into() }
/// Asks the server about the links that were drawn, and keeps what it says.
pub fn pump(be: &mut Be, cx: &mut Context<Be>) {
    let want = WANT.with(|w| std::mem::take(&mut *w.borrow_mut()));
    let mut told = false;
    if !want.is_empty() { NAMES.with(|n| { let mut n = n.borrow_mut(); for u in &want { let new = be.cards.get(u).map(call).filter(|x| !x.is_empty()); if n.get(u) != new.as_ref() { match new { Some(x) => { n.insert(u.clone(), x); } None => { n.remove(u); } } told = true; } } if n.len() > 2000 { n.clear(); } }); }
    if told { cx.notify(); }
    if want.is_empty() || be.e.alone || be.e.http().is_none() { return; }
    for u in want {
        if GOING.with(|g| g.borrow().len() >= ASKED || g.borrow().contains(&u)) || !be.cards.wants(&u) { continue; }
        fetch(be, u, false, cx);
    }
}
fn fetch(be: &mut Be, u: String, fresh: bool, cx: &mut Context<Be>) {
    GOING.with(|g| g.borrow_mut().push(u.clone()));
    let path = format!("preview?u={}{}", io::encode(&u), if fresh { "&fresh=1" } else { "" });
    let u2 = u.clone();
    let rx = be.e.call(move |h| {
        let v = h.get(&path)?;
        // The site turned the server away. It rarely does that to a computer at home, so this one asks, and everybody gets the card.
        if let Some(a) = v["ask"].as_str().filter(|_| v["title"] == "") && let Ok(j) = h.outside(a) && let Ok(w) = h.post("preview", &serde_json::json!({"u": u2, "j": j})) && w["title"].as_str().is_some_and(|t| !t.is_empty()) { return Ok(w); }
        Ok(v)
    });
    let group = be.e.url().to_string();
    cx.spawn(async move |be, cx| {
        let r = rx.recv().await;
        GOING.with(|g| g.borrow_mut().retain(|x| *x != u));
        let _ = be.update(cx, |be, cx| {
            if be.e.url() != group { return; }
            if let Ok(Ok(v)) = r {
                if fresh { media::drop_web(&u); }
                be.cards.put(&u, Card::read(&v));
                if let Some((f, d)) = be.cards.to_save() { let _ = io::run(move || disk::write(&f, &d)); }
            }
            cx.notify();
        });
    }).detach();
}
/// The sign of a site as a letter to be painted into a line of text, or its own small picture.
enum Sign { Letter(char, Hsla), Icon, Own(std::sync::Arc<RenderImage>), Raft }
fn shaped<E: Styled>(mut e: E, r: f32) -> E { e.style().aspect_ratio = Some(r); e }
/// Who a page is by. The server counts members in English.
fn by(k: &Card) -> String { match k.by.strip_suffix(" members") { Some(n) => format!("{n} {}", t("members", "thành viên")), None => k.by.clone() } }
impl Be {
    pub fn much(&self) -> Much { match self.prefs.links { 1 => Much::Small, 2 => Much::None, _ => Much::Full } }
    /// What is known about a link. What is not known yet is asked for after this drawing.
    pub fn card_of(&self, url: &str) -> Option<&Card> {
        want(url);
        self.cards.get(url)
    }
    /// A link to something in this group.
    fn ours(&self, url: &str) -> Option<Way> { io::read_link(url).filter(|x| x.0 == self.e.url()).map(|x| x.1) }
    fn sign_of(&self, url: &str) -> Sign {
        if self.ours(url).is_some() { return Sign::Raft; }
        let b = link::brand(url);
        if b.is_none_or(|b| b.many) && self.much() != Much::None && self.card_of(url).is_some_and(|k| k.icon) && let Some(i) = media::site_icon(url) { return Sign::Own(i); }
        match b.filter(|b| b.mark != '\0') { Some(b) => Sign::Letter(b.mark, ink(b)), None => Sign::Icon }
    }
    pub fn site_sign(&self, url: &str, size: f32) -> AnyElement {
        match self.sign_of(url) {
            Sign::Letter(m, k) => div().flex_none().font_family(BRANDS).font_weight(FontWeight::NORMAL).text_size(px(size)).line_height(px(size)).size(px(size)).text_color(k).child(m.to_string()).into_any_element(),
            Sign::Own(i) => img(i).flex_none().size(px(size)).rounded(px(size / 6.)).object_fit(ObjectFit::Contain).into_any_element(),
            Sign::Raft => crate::sea::logo(size).into_any_element(),
            Sign::Icon => ic(Icon::GLOBE, size).into_any_element(),
        }
    }
    /// The same, painted into the gap that a line of text left for it.
    pub fn sign_painter(&self, url: &str) -> Box<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)> {
        let ink3 = th().ink3;
        let letter = |family: &'static str, m: char, k: Hsla| -> Box<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)> { Box::new(move |b, w, cx| {
            let l = w.text_system().shape_line(m.to_string().into(), b.size.height, &[TextRun { len: m.len_utf8(), font: font(family), color: k, background_color: None, underline: None, strikethrough: None }], None);
            let _ = l.paint(b.origin, b.size.height, TextAlign::Left, None, w, cx);
        }) };
        match self.sign_of(url) {
            Sign::Letter(m, k) => letter(BRANDS, m, k),
            Sign::Own(i) => Box::new(move |b, w, _| { let _ = w.paint_image(b, b, Corners::all(px(2.)), i.clone(), 0, false); }),
            Sign::Raft => letter(ICONS, Icon::BOAT.0, th().water),
            Sign::Icon => letter(ICONS, Icon::GLOBE.0, ink3),
        }
    }
    /// The words that stand for a bare address inside a sentence. `name`: use the name of the page once it is known.
    pub fn link_words(&self, url: &str, name: bool) -> String {
        match self.ours(url) {
            Some(Way::Issue(k)) => if let Some(i) = k.rsplit_once('-').and_then(|x| x.1.parse().ok()).and_then(|n| self.e.store.by_number(n)) { return format!("{} {}", self.e.store.issue_key(i), text::truncate(&i.title, 60)); },
            Some(Way::Page(k)) => if let Some(p) = Id::parse(&k).and_then(|i| self.s().pages.get(&i)) { return text::truncate(&act::page_name(&p.title), 60); },
            Some(Way::Room(k, _)) => if let Some(r) = Id::parse(&k).and_then(|i| self.s().rooms.get(&i)) { return text::truncate(&chat::title(self.s(), r), 60); },
            _ => {}
        }
        if name && self.much() != Much::None && let Some(k) = self.card_of(url).filter(|k| !k.title.is_empty()) { return text::truncate(&k.title, 70); }
        link::short(url)
    }

    // ---- cards
    /// Links as cards. `of` is the name of the text they stand in, see `Prose`.
    pub fn cards(&self, links: &[String], of: &str, cx: &mut Context<Self>) -> Option<Div> {
        if links.is_empty() { return None; }
        let much = self.much();
        if much == Much::None { return None; }
        let (own, far): (Vec<&String>, Vec<&String>) = links.iter().take(24).partition(|u| self.ours(u).is_some());
        let full = much == Much::Full && far.len() == 1;
        let more = far.len().saturating_sub(4);
        let mut d = col().w_full().min_w_0().py(px(3.)).gap(px(7.)).line_height(px(19.));
        for u in own { d = d.children(self.own_card(u, of, cx)); }
        if full { d = d.child(self.card_full(far[0], of, cx)); }
        else if !far.is_empty() { d = d.child(row().flex_wrap().gap(px(8.)).children(far.iter().take(if more == 1 { 5 } else { 4 }).map(|u| self.card_small(u, None, false, of, cx)))); }
        if more > 1 { d = d.child(row().flex_wrap().gap_x(px(14.)).gap_y(px(4.)).text_size(px(12.5)).text_color(th().ink2).children(far.iter().skip(4).map(|u| { let v = u.to_string(); row().id(SharedString::from(format!("lm-{of}-{u}"))).max_w(px(330.)).gap(px(6.)).cursor_pointer().hover(|s| s.text_color(th().ink)).child(self.site_sign(u, 13.)).child(line(self.link_words(u, true))).tooltip(tip(text::truncate(u, 160), "")).on_click(move |_, _, cx| { cx.stop_propagation(); cx.open_url(&v); }) }))); }
        Some(d)
    }
    fn own_card(&self, url: &str, of: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = th();
        let s = self.s();
        let way = self.ours(url)?;
        let d = |k: AnyElement, words: String| row().id(SharedString::from(format!("lo-{of}-{url}"))).w(px(400.)).max_w_full().h(px(38.)).gap(px(9.)).px(px(11.)).rounded(px(10.)).border_1().border_color(c.line).bg(c.card).cursor_pointer().hover(move |s| s.border_color(c.line2)).child(k).child(line(words).flex_1());
        let d = match &way {
            Way::Issue(k) => return k.rsplit_once('-').and_then(|x| x.1.parse().ok()).and_then(|n| self.e.store.by_number(n)).cloned().map(|i| self.issue_row(&i, format!("lo-{of}-{url}"), cx)),
            Way::Page(k) => { let p = s.pages.get(&Id::parse(k)?)?; d(if p.icon.is_empty() { ic(if p.kind == PageKind::Board { Icon::CARDS } else { Icon::FILE_TEXT }, 16.).into_any_element() } else { crate::emoji::glyph(&p.icon, 17.) }, act::page_name(&p.title)) }
            Way::Room(k, _) => { let r = s.rooms.get(&Id::parse(k)?)?; d(ic(Icon::CHATS, 16.).into_any_element(), chat::title(s, r).to_string()) }
            _ => return None,
        };
        Some(d.on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.follow(way.clone(), w, cx); })).into_any_element())
    }
    pub fn issue_row(&self, i: &std::sync::Arc<Issue>, name: String, cx: &mut Context<Self>) -> AnyElement {
        let (c, s, id) = (th(), self.s(), i.id);
        row().id(ElementId::Name(name.into())).w(px(400.)).max_w_full().h(px(38.)).gap(px(9.)).px(px(11.)).rounded(px(10.)).border_1().border_color(c.line).bg(c.card).cursor_pointer().hover(move |s| s.border_color(c.line2)).child(status_at(s, i, 15.)).child(div().flex_none().font_family(MONO).text_size(px(11.)).text_color(c.ink3).child(self.e.store.issue_key(i))).child(line(i.title.to_string()).flex_1()).children(i.assignee_id.and_then(|u| s.users.get(&u)).map(|u| avatar(Some(u), 20.)))
            .on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.go(Route::Issue(id), w, cx); })).into_any_element()
    }
    /// What the card says: its title, the line about the site, and whether it is closed to us.
    fn words(&self, url: &str, k: Option<&Card>) -> (String, String, bool) {
        let b = link::brand(url);
        let shut = k.is_some_and(|k| k.closed && k.title.is_empty() && k.why.is_empty());
        let title = k.map(|k| k.title.clone()).filter(|t| !t.is_empty()).or_else(|| link::guess(url)).unwrap_or_else(|| match b { Some(b) if b.kind != Kind::Page => b.kind.word().to_string(), _ => link::short(url) });
        let site = b.map(|b| b.name.to_string()).or_else(|| k.map(|k| k.site.clone()).filter(|s| !s.is_empty())).unwrap_or_else(|| link::site(url));
        (title, site, shut)
    }
    fn frame_of(&self, url: &str, name: String, of: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = th();
        let (u, u2, of) = (url.to_string(), url.to_string(), of.to_string());
        row().id(SharedString::from(name)).group("lk").relative().items_start().max_w_full().rounded(px(12.)).border_1().border_color(c.line).bg(c.card).overflow_hidden().cursor_pointer().hover(move |s| s.border_color(c.line2)).tooltip(tip(match self.cards.get(url).filter(|k| !k.why.is_empty()) { Some(k) => format!("{} ({})", text::truncate(url, 150), k.why), None => text::truncate(url, 160) }, ""))
            .on_click(cx.listener(move |_, _, _, cx| { cx.stop_propagation(); cx.open_url(&u); }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |be, e: &MouseDownEvent, w, cx| { cx.stop_propagation(); card_menu(be, Spot::At(e.position), u2.clone(), of.clone(), w, cx); }))
    }
    fn hand(&self, url: &str, name: &str, of: &str, cx: &mut Context<Self>) -> Div {
        let c = th();
        let (u, u2, of, at) = (url.to_string(), url.to_string(), of.to_string(), SharedString::from(format!("{name}-m")));
        let a2 = at.clone();
        row().absolute().right(px(6.)).top(px(6.)).p(px(1.)).rounded(px(8.)).border_1().border_color(c.line).bg(c.card).shadow_sm().opacity(0.).group_hover("lk", |s| s.opacity(1.))
            .child(icon_btn("lk-copy", Icon::COPY, t("Copy link", "Chép link"), "").size(px(24.)).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); be.copy(u.clone(), t("Link copied", "Đã chép link"), cx); })))
            .child(icon_btn(at.clone(), Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").size(px(24.)).child(spot(at)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); card_menu(be, Spot::Named(a2.clone()), u2.clone(), of.clone(), w, cx); })))
    }
    /// The large card: what stands behind the link, without going there.
    fn card_full(&self, url: &str, of: &str, cx: &mut Context<Self>) -> AnyElement {
        const WIDE: f32 = 432.;
        let c = th();
        let k = self.card_of(url);
        let b = link::brand(url);
        let kind = b.map_or(Kind::Page, |b| b.kind);
        let waits = k.is_none() && self.cards.waits(url) && !self.e.alone && self.e.net != engine::Net::Offline;
        let (title, site, shut) = self.words(url, k);
        let empty = Card::default();
        let k = k.unwrap_or(&empty);
        let key = format!("p{url}");
        let has = k.image && !media::missing(&key);
        let pic = if has { media::web(url) } else { None };
        let name = format!("lf-{of}-{url}");
        let film = kind == Kind::Film;
        let tile = matches!(kind, Kind::File | Kind::Folder | Kind::Paper | Kind::Sheet | Kind::Deck | Kind::Form | Kind::Meet | Kind::Place | Kind::Task | Kind::Design | Kind::Song | Kind::Chat | Kind::App) && !(has && k.big && matches!(kind, Kind::Paper | Kind::Design) && !b.is_some_and(|b| b.name.starts_with("Google")));
        // Nothing to say beyond the address: a small card says it better. A film keeps its place until it is known.
        if !waits && k.title.is_empty() && !has && !shut && link::guess(url).is_none() && !tile { return self.card_small(url, None, false, of, cx); }
        // A box does not cut its picture at the corners, so both are given the same ones.
        let photo = |r: f32, film: bool, low: f32| {
            let top = px(if low == 0. { 11. } else { low });
            shaped(div(), r).relative().flex_none().w_full().rounded_t(top).rounded_b(px(low)).bg(c.bg3).when_some(pic.clone(), |d, p| d.child(shaped(img(p), r).absolute().inset_0().size_full().rounded_t(top).rounded_b(px(low)).object_fit(ObjectFit::Cover)))
                .when(film, |d| d.child(row().absolute().inset_0().justify_center().child(row().justify_center().size(px(52.)).rounded_full().bg(rgba(0x06100fcc)).text_color(white()).child(ic(Icon::PLAY_FILL, 21.)))))
        };
        let grey = |w: f32| div().h(px(9.)).w(px(w)).max_w_full().rounded_full().bg(c.bg3);
        let when = k.on.map(|on| date::ago(on, date::now()));
        let head = row().min_w_0().gap(px(7.)).text_size(px(12.)).text_color(c.ink3).child(self.site_sign(url, 14.)).child(line(site.clone()).font_weight(FontWeight::MEDIUM)).when_some(when, |d, w| d.child(div().flex_none().child(format!("· {w}"))));
        let lock = || row().gap(px(5.)).text_size(px(12.5)).text_color(c.ink3).child(ic(Icon::LOCK_SIMPLE, 13.)).child(t("Only for people it is shared with", "Chỉ người được chia sẻ mới xem được"));
        let two = |s: String, size: f32| div().min_w_0().font_weight(FontWeight::SEMIBOLD).text_size(px(size)).line_height(px(size * 1.38)).line_clamp(2).text_ellipsis().child(s);
        let shell = self.frame_of(url, name.clone(), of, cx).w(px(WIDE));
        let hand = self.hand(url, &name, of, cx);
        if tile {
            let song = kind == Kind::Song && pic.is_some();
            let side = pic.clone().filter(|_| !song && has);
            let sub = if kind == Kind::Chat || kind == Kind::App { if k.by.is_empty() { site } else { format!("{site} · {}", by(k)) } } else if !k.by.is_empty() { format!("{site} · {}", by(k)) } else if title == kind.word() { site } else { format!("{site} · {}", kind.word()) };
            let ground = b.map_or(c.bg2, |b| ink(b).opacity(if c.dark { 0.16 } else { 0.10 }));
            let mark = if song || matches!(kind, Kind::Chat | Kind::App) && pic.is_some() { div().flex_none().size(px(54.)).rounded(px(9.)).bg(c.bg3).children(pic.clone().map(|p| img(p).size_full().rounded(px(9.)).object_fit(ObjectFit::Cover))) } else { row().flex_none().justify_center().size(px(46.)).rounded(px(10.)).bg(ground).child(self.site_sign(url, 25.)) };
            let side = side.filter(|_| !matches!(kind, Kind::Chat | Kind::App));
            return shell.child(row().w_full().p(px(11.)).gap(px(12.)).child(mark)
                .child(col().flex_1().min_w_0().gap(px(2.)).child(two(title, 14.)).child(if song || matches!(kind, Kind::Chat | Kind::App) && pic.is_some() { row().min_w_0().gap(px(6.)).text_size(px(12.5)).text_color(c.ink3).child(self.site_sign(url, 13.)).child(line(sub)) } else { row().min_w_0().text_size(px(12.5)).text_color(c.ink3).child(line(sub)) })
                    .when(shut, |d| d.child(lock()))
                    .when(!k.description.is_empty() && matches!(kind, Kind::Paper | Kind::Design | Kind::Task | Kind::Chat | Kind::App | Kind::Place), |d| d.child(div().text_size(px(12.5)).text_color(c.ink2).line_clamp(2).text_ellipsis().child(k.description.replace('\n', " ")))))
                .children(side.map(|p| div().flex_none().w(px(104.)).h(px(64.)).rounded(px(8.)).bg(c.bg2).child(img(p).size_full().rounded(px(8.)).object_fit(ObjectFit::Cover))))).child(hand).into_any_element();
        }
        let post = kind == Kind::Post;
        let big = has && k.big || film && (waits || has) || kind == Kind::Picture && has;
        let say = col().flex_1().min_w_0().gap(px(4.)).child(head)
            .child(if waits { col().py(px(5.)).gap(px(8.)).child(grey(250.)).when(!film, |d| d.child(grey(330.))) } else { two(title, 14.5) })
            .when(shut, |d| d.child(lock()))
            .when(k.title.is_empty() && !k.why.is_empty(), |d| d.child(row().gap(px(5.)).text_size(px(12.5)).text_color(c.ink3).child(ic(Icon::EYE_SLASH, 13.)).child(t(format!("{site} does not show this one here. Open it to read."), format!("{site} chưa cho xem trước, mở ra để đọc.")))))
            .when(!k.by.is_empty(), |d| d.child(line(k.by.clone()).text_size(px(12.5)).text_color(c.ink3)))
            // A post is its words, so they are all there.
            .when(!k.description.is_empty() && !film, |d| d.child(div().text_size(px(if post { 13.5 } else { 13. })).text_color(if post { c.ink } else { c.ink2 }).line_clamp(if post { 14 } else { 3 }).text_ellipsis().children(if post { k.description.split('\n').map(|l| div().min_h(px(8.)).child(l.to_string())).collect::<Vec<_>>() } else { vec![div().child(k.description.replace('\n', " "))] })));
        let say = say.when(k.more && !big && !has, |d| d.child(row().pt(px(2.)).gap(px(5.)).text_size(px(12.5)).text_color(c.ink3).child(ic(Icon::IMAGE, 14.)).child(t("Has a picture or a video", "Có ảnh hoặc video"))));
        let body = row().items_start().w_full().px(px(14.)).py(px(11.)).gap(px(13.)).child(say).when(has && !big, |d| d.child(div().flex_none().size(px(74.)).rounded(px(9.)).bg(c.bg3).children(pic.clone().map(|p| img(p).size_full().rounded(px(9.)).object_fit(ObjectFit::Cover)))));
        shell.child(col().w_full().when(big && !post, |d| d.child(photo(if film { 16. / 9. } else { 1.91 }, film, 0.))).child(body).when(big && post, |d| d.child(div().px(px(11.)).pb(px(11.)).child(photo(16. / 9., false, 8.))))).child(hand).into_any_element()
    }
    /// The small card: a sign or a picture, the title, and where it is.
    pub fn card_small(&self, url: &str, l: Option<&Link>, edit: bool, of: &str, cx: &mut Context<Self>) -> AnyElement {
        let c = th();
        let k = self.card_of(url);
        let (mut title, mut site, shut) = self.words(url, k);
        let git = l.is_some_and(|l| &*l.source == "github");
        // What somebody wrote about the link, or GitHub said, is better than what the page says.
        if let Some(l) = l { if !l.title.is_empty() && (git || *l.title != link::site(url) && k.is_none_or(|k| k.title.is_empty()) || k.is_none() && link::guess(url).is_none()) { title = l.title.to_string(); } if git && !l.site.is_empty() { site = l.site.to_string(); } }
        let has = k.is_some_and(|k| k.image) && !media::missing(&format!("p{url}"));
        let pic = if has { media::web(url) } else { None };
        let state = l.and_then(|l| l.state.as_deref()).map(|s| match s { "merged" => (Icon::GIT_MERGE, rgb(0x8250df).into(), t("Merged", "Đã merge")), "closed" => (Icon::GIT_PULL_REQUEST, c.bad, t("Closed", "Đã đóng")), "draft" => (Icon::GIT_PULL_REQUEST, c.ink3, t("Draft", "Bản nháp")), _ => (Icon::GIT_PULL_REQUEST, c.good, t("Open", "Đang mở")) });
        let film = link::brand(url).is_some_and(|b| b.kind == Kind::Film);
        let by = k.map(by).unwrap_or_default();
        let id = l.map(|l| l.id);
        let name = format!("ls-{of}-{}-{url}", id.map_or(String::new(), |i| i.to_string()));
        let ground = link::brand(url).map_or(c.bg2, |b| ink(b).opacity(if c.dark { 0.16 } else { 0.09 }));
        let mut sub = if by.is_empty() { site } else { format!("{site} · {by}") };
        if link::brand(url).is_some_and(|b| b.kind == Kind::Post) && let Some(k) = k.filter(|k| !k.description.is_empty()) { sub = format!("{sub} · {title}"); title = k.description.split_whitespace().collect::<Vec<_>>().join(" "); }
        self.frame_of(url, name.clone(), of, cx).items_center().w(px(330.)).h(px(58.)).gap(px(11.)).pr(px(11.)).rounded(px(10.))
            .child(row().relative().flex_none().justify_center().w(px(if pic.is_some() { 84. } else { 50. })).h_full().rounded_l(px(9.)).bg(if pic.is_some() { c.bg3 } else { ground }).text_color(c.ink3).child(match (&pic, &state) { (Some(p), _) => img(p.clone()).size_full().rounded_l(px(9.)).object_fit(ObjectFit::Cover).into_any_element(), (None, Some(s)) => div().text_color(s.1).child(ic(s.0, 20.)).into_any_element(), _ => self.site_sign(url, 22.) })
                .when(film && pic.is_some(), |d| d.child(row().absolute().inset_0().justify_center().child(row().justify_center().size(px(26.)).rounded_full().bg(rgba(0x06100fcc)).text_color(white()).child(ic(Icon::PLAY_FILL, 11.))))))
            .child(col().flex_1().min_w_0().child(line(title).font_weight(FontWeight::MEDIUM)).child(row().min_w_0().gap(px(5.)).text_size(px(12.)).text_color(c.ink3).when(shut, |d| d.child(ic(Icon::LOCK_SIMPLE, 11.))).when(pic.is_some() && !shut, |d| d.child(self.site_sign(url, 12.))).child(line(sub)).when_some(state, |d, s| d.child(div().flex_none().text_color(s.1).child(s.2)))))
            .child(self.hand(url, &name, of, cx).when(edit && id.is_some(), |d| d.child(icon_btn("lk-x", Icon::X, t("Remove", "Bỏ"), "").size(px(24.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); if let Some(i) = id { let s = act::delete("link", i); be.act(s, w, cx); } })))))
            .into_any_element()
    }
}
/// The text with this name, when it is mine to change: a message or a comment.
fn mine(be: &Be, of: &str) -> Option<(char, Id, String)> {
    let (k, id) = (of.chars().next()?, Id::parse(of.get(1..)?)?);
    match k {
        'm' => be.s().messages.get(&id).filter(|m| m.user_id == be.me() && m.fwd.is_none() && be.s().rooms.get(&m.room_id).is_some_and(|r| r.archived_at.is_none())).map(|m| ('m', id, m.body.to_string())),
        'c' => be.s().comments.get(&id).filter(|x| x.user_id.is_some() && x.user_id == be.me()).map(|x| ('c', id, x.body.to_string())),
        _ => None,
    }
}
pub fn rewrite(be: &mut Be, k: char, id: Id, body: &str, w: &mut Window, cx: &mut Context<Be>) {
    let s = if k == 'm' { be.s().messages.get(&id).cloned().map(|m| chat::edit(be.s(), &m, body)) } else { be.s().comments.get(&id).map(|x| act::edit_comment(x, body)) };
    if let Some(s) = s { be.quiet(s, w, cx); }
}
/// The same text with every hidden card shown again.
pub fn shown(be: &Be, of: &str) -> Option<(char, Id, String)> {
    let (k, id, body) = mine(be, of).filter(|x| x.2.contains("<http"))?;
    let mut open = body.clone();
    for u in body.split("<http").skip(1).filter_map(|r| r.split_once('>')).map(|r| format!("http{}", r.0)) { open = md::hush(&open, &u, false); }
    (open != body).then_some((k, id, open))
}
/// For the menu of a message: brings hidden cards back.
pub fn unhide(be: &Be, of: &str) -> Option<Item> { shown(be, of).map(|(k, id, open)| icon_item(Icon::EYE, t("Show link previews", "Hiện xem trước link"), move |be, w, cx| rewrite(be, k, id, &open, w, cx))) }
pub fn card_menu(be: &mut Be, at: Spot, url: String, of: String, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, at, None, std::rc::Rc::new(move |be, _| {
        let (u1, u2, u3, u4) = (url.clone(), url.clone(), url.clone(), url.clone());
        let mut v = vec![
            icon_item(Icon::ARROW_SQUARE_OUT, t("Open", "Mở"), move |_, _, cx| cx.open_url(&u1)),
            icon_item(Icon::LINK_SIMPLE, t("Copy link", "Chép link"), move |be, _, cx| be.copy(u2.clone(), t("Link copied", "Đã chép link"), cx)),
            icon_item(Icon::ARROW_CLOCKWISE, t("Look again", "Lấy lại xem trước"), move |be, _, cx| { be.cards.forget(&u3); fetch(be, u3.clone(), true, cx); }),
        ];
        if let Some((k, id, body)) = mine(be, &of) { let new = md::hush(&body, &u4, true); if new != body { v.push(icon_item(Icon::EYE_SLASH, t("Hide this preview", "Ẩn xem trước này"), move |be, w, cx| rewrite(be, k, id, &new, w, cx))); } }
        v
    }), w, cx);
}
