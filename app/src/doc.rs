//! The group's documents: the tree of pages, and one page, which several people can write in at once.

use std::{collections::HashMap, rc::Rc, sync::Arc, time::{Duration, Instant}};

use raftmates_core::{act, engine::{Net, Notice}, md, pen::Pen, query, rank, *};
use gpui::{prelude::*, *};
use serde_json::json;

use crate::{app::*, dialogs::confirm, field::*, icons::Icon, issue::{history, tools}, issues::{facts, id2}, media, menu::{self, Item, Sign, Spot, head, icon_item, item}, raft::Scene, shell::*, theme::*, ui::*, view::{Prose, Tick, line_top, pressed_line}};

/// What I write with while a page's text is open: the field, and what became of the words that went out.
pub struct Desk { pub field: Entity<Field>, pen: Pen, turn: u64, since: Option<Instant>, _sub: Subscription }
/// The page on the screen.
pub struct Paper { pub id: Id, pub title: Entity<Field>, title_turn: bool, pub desk: Option<Desk>, /** For a page that is a canvas. */ pub easel: Option<Box<crate::board::Easel>>, _subs: Vec<Subscription> }

type Heads = std::rc::Rc<Vec<(u8, String, usize)>>;
/// The headings of the text on the page, worked out again only when the text is another.
fn headings(doc: &Str) -> Heads {
    thread_local! { static LAST: std::cell::RefCell<(Str, Heads)> = std::cell::RefCell::new(("".into(), Heads::default())); }
    LAST.with(|l| { let mut l = l.borrow_mut(); if l.0 != *doc { *l = (doc.clone(), Rc::new(md::headings(doc))); } l.1.clone() })
}

/// A page's sign: its emoji, or a sheet of paper.
pub fn sign(p: &Page, size: f32) -> AnyElement { let icon = &*p.icon; if icon.is_empty() { row().flex_none().justify_center().size(px(size)).text_color(th().ink3).child(ic(plain(p), size * 0.92)).into_any_element() } else { crate::emoji::glyph(icon, size) } }
/// The sign of a page that has no emoji.
pub fn plain(p: &Page) -> Icon { if p.kind == PageKind::Board { Icon::SHAPES } else { Icon::FILE_TEXT } }
pub fn menu_sign(p: &Page) -> Sign { if p.icon.is_empty() { Sign::Icon(plain(p), th().ink3) } else { Sign::Emoji(p.icon.clone()) } }

impl Paper {
    pub fn new(be: &mut Be, id: Id, window: &mut Window, cx: &mut Context<Be>) -> Paper {
        let name = be.s().pages.get(&id).map_or(String::new(), |p| p.title.to_string());
        let board = be.s().pages.get(&id).is_some_and(|p| p.kind == PageKind::Board);
        let (scroll, off) = (be.scroll.clone(), !be.can());
        let title = be.field(Kind::Text, t("Untitled", "Chưa đặt tên"), window, cx);
        title.update(cx, |f, cx| { (f.size, f.lead, f.weight, f.family, f.max, f.lines, f.off, f.reveal) = (28., 38., FontWeight::BOLD, SHOW, MAX_TITLE, false, off, Some(scroll)); if board { (f.size, f.lead, f.weight, f.family) = (14., 22., FontWeight::SEMIBOLD, SANS); } f.set(name, cx); });
        let subs = vec![cx.subscribe_in(&title, window, move |be, _, e, w, cx| match e {
            FieldEvent::Focus | FieldEvent::Change => if let Some(p) = &mut be.paper { p.title_turn = true; },
            FieldEvent::Submit | FieldEvent::Down => { save_title(be, w, cx); if board { let f = be.focus.clone(); w.focus(&f, cx); } else { start(be, w, cx); } }
            FieldEvent::Escape => { save_title(be, w, cx); let f = be.focus.clone(); w.focus(&f, cx); }
            FieldEvent::Blur => save_title(be, w, cx),
            _ => {}
        })];
        Paper { id, title, title_turn: false, desk: None, easel: board.then(|| Box::new(crate::board::Easel::new(id, cx.background_executor().now()))), _subs: subs }
    }
    /// Nothing typed is lost by walking away.
    pub fn leave(self, be: &mut Be, window: &mut Window, cx: &mut Context<Be>) { be.paper = Some(self); crate::board::leave(be, window, cx); save_title(be, window, cx); close_text(be, cx); be.paper = None; }
}
fn save_title(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = &mut be.paper else { return };
    if !std::mem::take(&mut p.title_turn) { return; }
    let (id, f) = (p.id, p.title.clone());
    let new = f.read(cx).text().split_whitespace().collect::<Vec<_>>().join(" ");
    f.update(cx, |f, cx| f.set(new.clone(), cx));
    if be.s().pages.get(&id).is_some_and(|p| *p.title != *new) { let s = act::set("page", id, json!({"title": new})); be.quiet(s, w, cx); }
}
/// The others on this page, and whether they write.
pub fn others(be: &Be, id: Id) -> Vec<(Arc<User>, bool)> { be.e.people.iter().filter(|p| Some(p.u) != be.me()).filter_map(|p| Some((be.s().users.get(&p.u)?.clone(), p.issues.iter().find(|x| x.id == id)?.edit))).collect() }
/// The text is here, or there can't be one yet.
pub fn known(be: &Be, id: Id) -> bool { let s = &be.e.store; s.fresh.contains(&id) || s.descriptions.contains_key(&id) || s.board(id).is_some_and(|b| !b.items.is_empty()) || !s.base.pages.contains_key(&id) }

/// From the title down into the text: to its first line, or the empty one under its first heading.
fn start(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(id) = be.paper.as_ref().map(|p| p.id) else { return };
    let doc = be.s().descriptions.get(&id).and_then(|d| d.doc.clone()).unwrap_or("".into());
    let mut l = doc.lines();
    let n = usize::from(l.next().is_some_and(|l| l.starts_with('#')) && l.next().is_some_and(|l| l.trim().is_empty()));
    open_text(be, Some(n), w, cx);
}
pub fn open_text(be: &mut Be, line: Option<usize>, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = be.paper.as_ref().filter(|p| p.easel.is_none()) else { return };
    let id = p.id;
    if let Some(d) = &p.desk { let h = d.field.read(cx).focus.clone(); w.focus(&h, cx); return; }
    if !be.can() || !known(be, id) || be.s().pages.get(&id).is_none_or(|p| p.trashed_at.is_some()) { return; }
    let (pen, text) = Pen::new(&be.e, id);
    let f = be.editor(t("Write here. Type / for blocks, @ for people, # for issues and documents.", "Viết ở đây. Gõ / để chèn khối, @ để nhắc người, # để nhắc issue hoặc trang khác."), w, cx);
    let scroll = be.scroll.clone();
    f.update(cx, |f, cx| { f.size = 15.; f.lead = 25.; f.max = 190_000; f.reveal = Some(scroll); f.foot = px(64.); f.set(text, cx); if let Some(n) = line { let at = if n == 0 && f.text().is_empty() { 0 } else { f.end_of(n) }; f.caret(at, cx); } });
    let sub = cx.subscribe_in(&f, w, move |be, f, e, w, cx| match e {
        FieldEvent::Change => changed(be, w, cx),
        FieldEvent::Escape | FieldEvent::Submit => { close_text(be, cx); let f = be.focus.clone(); w.focus(&f, cx); }
        FieldEvent::Up => if let Some(p) = &be.paper { let h = p.title.read(cx).focus.clone(); w.focus(&h, cx); },
        FieldEvent::Paste(c) => { let l = media::from_clipboard(c); be.send_files(l, Some(id), Some(f.clone()), false, w, cx); }
        FieldEvent::Open(to) => be.follow_target(to.clone(), w, cx),
        _ => {}
    });
    let h = f.read(cx).focus.clone();
    if let Some(p) = &mut be.paper { p.desk = Some(Desk { field: f, pen, turn: 0, since: None, _sub: sub }); }
    w.focus(&h, cx);
    be.e.at(Some(id), true);
    cx.notify();
}
/// Alone, a pause is a good moment to save. With someone else here, they see my words almost as I type them. Not faster than this: every save counts toward the free limit of the day, see usage.test.ts.
fn changed(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(id) = be.paper.as_ref().map(|p| p.id) else { return };
    let (rest, most) = if others(be, id).is_empty() { (900, 5000) } else { (400, 1500) };
    let Some(d) = be.paper.as_mut().and_then(|p| p.desk.as_mut()) else { return };
    d.turn += 1;
    let (turn, since) = (d.turn, *d.since.get_or_insert_with(Instant::now));
    if since.elapsed() > Duration::from_millis(most) { return save_text(be, cx); }
    cx.spawn_in(w, async move |be, cx| { cx.background_executor().timer(Duration::from_millis(rest)).await; let _ = be.update(cx, |be, cx| if be.paper.as_ref().and_then(|p| p.desk.as_ref()).is_some_and(|d| d.turn == turn) { save_text(be, cx); }); }).detach();
}
fn save_text(be: &mut Be, cx: &mut Context<Be>) {
    let Some(d) = be.paper.as_mut().and_then(|p| p.desk.as_mut()) else { return };
    d.since = None;
    let text = d.field.read(cx).text().to_string();
    d.pen.write(&mut be.e, &text);
    cx.notify();
}
pub fn close_text(be: &mut Be, cx: &mut Context<Be>) {
    save_text(be, cx);
    if let Some(p) = &mut be.paper && p.desk.take().is_some() { let id = p.id; be.e.at(Some(id), false); cx.notify(); }
}
/// News about a page's text: what others wrote goes into my field, around my own words.
pub fn hear(be: &mut Be, n: &Notice, cx: &mut Context<Be>) {
    let Some(d) = be.paper.as_mut().and_then(|p| p.desk.as_mut()) else { return };
    let now = d.field.read(cx).text().to_string();
    if let Some(x) = d.pen.hear(n, &now) { d.field.update(cx, |f, cx| f.swap(&x, cx)); }
}

// ---- making, moving, throwing away
/// What a new page can begin with.
fn starts() -> Vec<(&'static str, &'static str, String)> {
    vec![
        ("🎮", t("Game design", "Thiết kế game"), t(
            "## In one sentence\n\n\n## Who it is for\n\n\n## The loop\n\n1. \n2. \n3. \n\n## What makes it fun\n\n- \n\n## Rules\n\n| Thing | Does | Number |\n| --- | --- | --- |\n|  |  |  |\n\n## Look and sound\n\n\n## Open questions\n\n- [ ] \n",
            "## Một câu về game\n\n\n## Dành cho ai\n\n\n## Vòng chơi\n\n1. \n2. \n3. \n\n## Vui ở đâu\n\n- \n\n## Luật chơi\n\n| Thứ | Làm gì | Con số |\n| --- | --- | --- |\n|  |  |  |\n\n## Hình ảnh và âm thanh\n\n\n## Còn đang phân vân\n\n- [ ] \n").into()),
        ("📝", t("Meeting notes", "Ghi chú buổi họp"), format!("**{}**\n\n{}", date::show(&date::today()), t("## What we talked about\n\n- \n\n## Decided\n\n- \n\n## To do\n\n- [ ] \n", "## Đã bàn\n\n- \n\n## Đã chốt\n\n- \n\n## Việc cần làm\n\n- [ ] \n"))),
        ("💡", t("An idea", "Một ý tưởng"), t("## The idea\n\n\n## Why it is worth trying\n\n- \n\n## The smallest way to try it\n\n- [ ] \n", "## Ý tưởng\n\n\n## Vì sao đáng thử\n\n- \n\n## Cách thử nhỏ nhất\n\n- [ ] \n").into()),
    ]
}
pub fn create(be: &mut Be, project: Option<Id>, parent: Option<Id>, icon: &str, doc: &str, w: &mut Window, cx: &mut Context<Be>) {
    let (id, mut s) = act::new_page(&be.e.store, "", project, parent, doc);
    if !icon.is_empty() { s.ops[0].args["icon"] = json!(icon); if let Some(v) = s.patches[0].put.as_mut() { v["icon"] = json!(icon); } }
    s.label = String::new();
    be.act(s, w, cx);
    if !be.s().pages.contains_key(&id) { return; }
    if let Some(p) = parent { be.prefs.shut.remove(&format!("pg-{p}")); }
    be.go(Route::Page(id), w, cx);
    if let Some(p) = &be.paper { let h = p.title.read(cx).focus.clone(); w.focus(&h, cx); }
}
fn new_menu(be: &mut Be, at: SharedString, project: Option<Id>, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, Spot::Named(at), None, Rc::new(move |_, _| {
        let mut v = vec![icon_item(Icon::FILE_TEXT, t("Blank page", "Trang trống"), move |be, w, cx| create(be, project, None, "", "", w, cx)).key("N"), icon_item(Icon::SHAPES, t("Blank canvas", "Canvas trống"), move |be, w, cx| crate::board::create(be, project, None, "", "", vec![], w, cx)), head(t("Page to begin with", "Trang có sẵn dàn ý"))];
        for (e, name, doc) in starts() { v.push(item(Sign::Emoji(e.into()), name, move |be, w, cx| create(be, project, None, e, &doc, w, cx))); }
        v.push(head(t("Canvas to begin with", "Canvas có sẵn bố cục")));
        for (e, name, l) in crate::board::starts() { v.push(item(Sign::Emoji(e.into()), name, move |be, w, cx| crate::board::create(be, project, None, e, name.split(':').next().unwrap_or(name), l(), w, cx))); }
        v
    }), w, cx);
}
pub fn find_pages(be: &Be, q: &str, n: usize) -> Vec<Arc<Page>> {
    let f = text::fold(q.trim());
    let mut v: Vec<(i32, Ms, _)> = be.s().pages.values().filter(|p| p.trashed_at.is_none()).filter_map(|p| if f.is_empty() { Some((0, p.updated_at, p)) } else { text::score(&text::fold(&p.title), &f).map(|k| (k, p.updated_at, p)) }).collect();
    v.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    v.into_iter().take(n).map(|x| x.2.clone()).collect()
}
pub fn page_item(be: &Be, p: &Page) -> Item {
    let id = p.id;
    let side = query::above(be.s(), id).last().map(|x| act::page_name(&x.title)).or_else(|| p.project_id.and_then(|x| be.s().projects.get(&x)).map(|x| x.name.to_string())).unwrap_or_default();
    item(menu_sign(p), act::page_name(&p.title), move |be, w, cx| be.go(Route::Page(id), w, cx)).side(text::truncate(&side, 28))
}
fn move_menu(be: &mut Be, at: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, at, Some(t("Move to…", "Chuyển tới…")), Rc::new(move |be, q| {
        let to = move |parent: Option<Id>, project: Option<Id>| move |be: &mut Be, w: &mut Window, cx: &mut Context<Be>| if let Some(s) = act::move_page(&be.e.store, id, parent, project, None) { be.act(s, w, cx); };
        let fits = |x: &str| q.is_empty() || text::score(&text::fold(x), &text::fold(q)).is_some();
        let own = query::under(be.s(), id);
        let mut v = vec![];
        let all = t("The whole group", "Chung cả nhóm");
        if fits(all) { v.push(icon_item(Icon::USERS_THREE, all, to(None, None))); }
        for p in query::projects(be.s()).into_iter().filter(|p| p.archived_at.is_none() && fits(&p.name)) { v.push(item(Sign::Emoji(p.icon.clone()), p.name.to_string(), to(None, Some(p.id))).side("Project")); }
        let l: Vec<_> = find_pages(be, q, 40).into_iter().filter(|p| !own.contains(&p.id)).take(12).collect();
        if !l.is_empty() { v.push(head(t("Into a page", "Vào trong một trang"))); for p in l { let mut i = page_item(be, &p); i = item(i.sign.clone(), i.label.clone(), to(Some(p.id), None)).side(i.side.clone()); v.push(i); } }
        v
    }), w, cx);
}
fn shift(be: &mut Be, id: Id, by: i32, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = be.s().pages.get(&id).cloned() else { return };
    let mut l = query::pages(be.s(), p.parent_id, p.project_id);
    let Some(at) = l.iter().position(|x| x.id == id) else { return };
    l.remove(at);
    let to = (at as i32 + by).clamp(0, l.len() as i32) as usize;
    let sort = rank::between(to.checked_sub(1).map(|i| &*l[i].sort), l.get(to).map(|x| &*x.sort));
    if let Some(s) = act::move_page(&be.e.store, id, p.parent_id, p.project_id, Some(sort)) { be.act(s, w, cx); }
}
pub fn throw_away(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let up = be.s().pages.get(&id).map(|p| (p.parent_id, p.project_id));
    if be.paper.as_ref().is_some_and(|p| p.id == id) { close_text(be, cx); }
    if let Some(s) = act::trash_page(&be.e.store, id) { be.act(s, w, cx); }
    if let Route::Page(x) = be.route && be.s().pages.get(&x).is_none_or(|p| p.trashed_at.is_some()) { be.go(up.and_then(|u| u.0).map_or(Route::Docs, Route::Page), w, cx); }
}
fn page_menu(be: &mut Be, at: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let here = at.clone();
    menu::open(be, at, None, Rc::new(move |be, _| {
        let Some(p) = be.s().pages.get(&id).cloned() else { return vec![] };
        let (can, on) = (be.can(), be.route == Route::Page(id));
        let mut v = vec![];
        if !on { v.push(icon_item(Icon::ARROW_UP_RIGHT, t("Open", "Mở"), move |be, w, cx| be.go(Route::Page(id), w, cx))); }
        if can {
            v.push(icon_item(Icon::PLUS, t("New page inside", "Thêm trang con"), move |be, w, cx| create(be, None, Some(id), "", "", w, cx)));
            v.push(icon_item(Icon::SHAPES, t("New canvas inside", "Thêm canvas con"), move |be, w, cx| crate::board::create(be, None, Some(id), "", "", vec![], w, cx)));
            let at = here.clone();
            v.push(icon_item(Icon::TREE_STRUCTURE, t("Move to…", "Chuyển tới…"), move |be, w, cx| move_menu(be, at.clone(), id, w, cx)).more());
            if !on { v.push(icon_item(Icon::CARET_UP, t("Up", "Lên"), move |be, w, cx| shift(be, id, -1, w, cx))); v.push(icon_item(Icon::CARET_DOWN, t("Down", "Xuống"), move |be, w, cx| shift(be, id, 1, w, cx))); }
            if !p.icon.is_empty() { v.push(icon_item(Icon::X_CIRCLE, t("Take the icon off", "Bỏ icon"), move |be, w, cx| { let s = act::set("page", id, json!({"icon": ""})); be.quiet(s, w, cx); })); }
        }
        let fav = be.s().favorites.values().any(|f| f.target_id == id);
        v.push(icon_item(if fav { Icon::STAR_FILL } else { Icon::STAR }, if fav { t("Remove from favourites", "Bỏ khỏi yêu thích") } else { t("Add to favourites", "Thêm vào yêu thích") }, move |be, w, cx| { let s = act::favorite(&be.e.store, FavKind::Page, id); be.quiet(s, w, cx); }));
        v.push(icon_item(Icon::LINK_SIMPLE, t("Copy link", "Chép link"), move |be, _, cx| { let l = format!("{}/page/{id}", be.e.url()); be.copy(l, t("Link copied", "Đã chép link"), cx); }));
        if p.kind != PageKind::Board { v.push(icon_item(Icon::COPY, t("Copy as Markdown", "Chép dạng Markdown"), move |be, _, cx| if let Some(d) = be.s().descriptions.get(&id).and_then(|d| d.doc.clone()) { be.copy(d.to_string(), t("Copied", "Đã chép"), cx); } else { be.say(t("Open the page first", "Hãy mở trang này trước"), cx); })); }
        if on && p.kind != PageKind::Board { v.push(icon_item(Icon::CLOCK, t("Earlier versions", "Bản trước đây"), move |be, w, cx| { close_text(be, cx); history(be, id, w, cx); })); }
        if can { v.push(icon_item(Icon::TRASH, t("Move to the trash", "Bỏ vào thùng rác"), move |be, w, cx| throw_away(be, id, w, cx)).bad()); }
        v
    }), w, cx);
}
pub fn purge(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    confirm(be, t("Delete for good?", "Xóa hẳn?"), t("This document, what lies in it and its files will be gone. This can't be undone.", "Trang này, các trang con và file của nó sẽ mất. Không hoàn tác được."), t("Delete", "Xóa hẳn"), w, cx, move |be, w, cx| { let s = act::purge_page(&be.e.store, id); be.act(s, w, cx); });
}

/// A page that is being dragged to another place in the tree.
struct HeldPage(Id);
struct Lifted { page: Arc<Page>, title: String }
impl Render for Lifted { fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { let c = th(); row().h(px(34.)).px(px(12.)).gap(px(8.)).rounded(px(9.)).bg(c.card).border_1().border_color(c.water).shadow_xl().font_family(SANS).text_size(px(13.5)).text_color(c.ink).child(sign(&self.page, 16.)).child(self.title.clone()) } }

impl Be {
    fn tree_row(&self, p: &Arc<Page>, depth: usize, kids: usize, open: bool, now: Ms, cx: &mut Context<Self>) -> AnyElement {
        let (c, id) = (th(), p.id);
        let who = p.updated_by.and_then(|u| self.s().users.get(&u)).cloned();
        let here: Vec<_> = others(self, id).into_iter().map(|x| x.0).collect();
        let at: SharedString = format!("pm-{id}").into();
        let (at2, key) = (at.clone(), format!("pg-{id}"));
        let (icon, title) = (p.clone(), act::page_name(&p.title));
        let name = title.clone();
        let d = row().id(id2("pg", id)).group("pg").relative().h(px(38.)).pl(px(8. + depth as f32 * 22.)).pr(px(8.)).gap(px(7.)).rounded(px(9.)).cursor_pointer().hover(move |s| s.bg(c.bg2)).child(spot(at.clone()))
            .child(row().id(id2("pf", id)).flex_none().justify_center().size(px(20.)).rounded(px(5.)).text_color(c.ink3).when(kids > 0, |d| d.hover(move |s| s.bg(c.bg3)).child(ic(if open { Icon::CARET_DOWN_BOLD } else { Icon::CARET_RIGHT_BOLD }, 10.)).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); if !be.prefs.shut.remove(&key) { be.prefs.shut.insert(key.clone()); } be.save_prefs(); cx.notify(); }))))
            .child(sign(p, 18.)).child(line(title).when(p.title.is_empty(), |d| d.text_color(c.ink3)).font_weight(FontWeight::MEDIUM)).when(!open && kids > 0, |d| d.child(count(kids))).when(!here.is_empty(), |d| d.child(faces(&here, 20., 4)).child(div().flex_none().text_size(px(12.)).text_color(c.ink3).child(t("here now", "đang xem")))).child(div().flex_1())
            .child(row().flex_none().gap(px(6.)).text_size(px(12.)).text_color(c.ink3).group_hover("pg", |s| s.opacity(0.)).child(date::ago(p.updated_at, now)).child(avatar(who.as_deref(), 18.)))
            .child(row().absolute().right(px(6.)).opacity(0.).group_hover("pg", |s| s.opacity(1.)).when(self.can(), |d| d.child(icon_btn(id2("pn", id), Icon::PLUS, t("New page inside", "Thêm trang con"), "").size(px(26.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); create(be, None, Some(id), "", "", w, cx); }))))
                .child(icon_btn(id2("po", id), Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").size(px(26.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); page_menu(be, Spot::Named(at2.clone()), id, w, cx); }))))
            .on_click(cx.listener(move |be, _, w, cx| be.go(Route::Page(id), w, cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |be, e: &MouseDownEvent, w, cx| { cx.stop_propagation(); page_menu(be, Spot::At(e.position), id, w, cx); }))
            .when(self.can(), |d| d.on_drag(HeldPage(id), move |_, _, _, cx| { let (icon, title) = (icon.clone(), name.clone()); cx.new(|_| Lifted { page: icon, title }) })
                .drag_over::<HeldPage>(move |s, h, _, _| if h.0 == id { s } else { s.bg(c.water_soft) })
                .on_drop(cx.listener(move |be, h: &HeldPage, w, cx| { cx.stop_propagation(); if let Some(s) = act::move_page(&be.e.store, h.0, Some(id), None, None) { be.act(s, w, cx); } })));
        glide(id, self.scroll.offset(), d).into_any_element()
    }
    fn tree(&self, by: &HashMap<(Option<Id>, Option<Id>), Vec<Arc<Page>>>, parent: Option<Id>, project: Option<Id>, depth: usize, now: Ms, out: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        for p in by.get(&(parent, if parent.is_some() { None } else { project })).into_iter().flatten() {
            let kids = by.get(&(Some(p.id), None)).map_or(0, Vec::len);
            let open = !self.prefs.shut.contains(&format!("pg-{}", p.id));
            out.push(self.tree_row(p, depth, kids, open, now, cx));
            if open && depth < 12 { self.tree(by, Some(p.id), None, depth + 1, now, out, cx); }
        }
    }
    fn trees(&self) -> HashMap<(Option<Id>, Option<Id>), Vec<Arc<Page>>> {
        let mut by: HashMap<_, Vec<Arc<Page>>> = HashMap::new();
        for p in self.s().pages.values().filter(|p| p.trashed_at.is_none()) {
            // A page whose own place is gone shows at the top instead of nowhere.
            let up = p.parent_id.filter(|x| self.s().pages.get(x).is_some_and(|x| x.trashed_at.is_none()));
            by.entry((up, if up.is_some() { None } else { p.project_id.filter(|x| self.s().projects.contains_key(x)) })).or_default().push(p.clone());
        }
        for l in by.values_mut() { l.sort_by(|a, b| query::by_sort((&a.sort, a.id), (&b.sort, b.id))); }
        by
    }
    fn land(&self, d: Stateful<Div>, project: Option<Id>, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = th();
        if !self.can() { return d; }
        d.drag_over::<HeldPage>(move |s, _, _, _| s.bg(c.water_soft)).on_drop(cx.listener(move |be, h: &HeldPage, w, cx| if let Some(s) = act::move_page(&be.e.store, h.0, None, project, None) { be.act(s, w, cx); }))
    }
    fn new_page_btn(&self, name: &'static str, project: Option<Id>, look: Look, cx: &mut Context<Self>) -> Div {
        row().child(btn(name, look).h(px(29.)).relative().child(spot(name)).child(ic(Icon::PLUS_BOLD, 12.)).child(t("New page", "Trang mới")).tooltip(tip(t("New page", "Trang mới"), "N")).on_click(cx.listener(move |be, _, w, cx| new_menu(be, name.into(), project, w, cx))))
    }
    pub fn docs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let by = self.trees();
        let top = self.top(t("Documents", "Tài liệu"), div().when(self.can() && !by.is_empty(), |d| d.child(self.new_page_btn("new-page", None, Look::Main, cx))), window, cx);
        if by.is_empty() {
            let can = self.can();
            let mut l = row().flex_wrap().justify_center().gap(px(8.));
            if can { for (n, (e, name, doc)) in starts().into_iter().enumerate() { l = l.child(btn(("start", n), Look::Plain).child(emoji(e, 15.)).child(name).on_click(cx.listener(move |be, _, w, cx| create(be, None, None, e, &doc, w, cx)))); } }
            return col().size_full().child(top).child(empty(Scene::Bottle, t("A place for everything longer than an issue", "Chỗ cho những gì dài hơn một issue"), t("Ideas, designs and notes. Several people can write in one page at once.", "Ý tưởng, thiết kế, ghi chú. Nhiều người viết chung một trang cùng lúc được."))
                .when(can, |d| d.child(btn("first-page", Look::Main).child(ic(Icon::PLUS_BOLD, 13.)).child(t("New page", "Trang mới")).on_click(cx.listener(|be, _, w, cx| create(be, None, None, "", "", w, cx)))).child(div().pt(px(12.)).child(l))));
        }
        let now = date::now();
        let mut p = self.page_col(900.).pt(px(20.)).pb(px(70.)).gap(px(22.));
        let part = |sign: AnyElement, name: String, project: Option<Id>, cx: &mut Context<Self>| {
            let mut l = vec![];
            self.tree(&by, None, project, 0, now, &mut l, cx);
            if l.is_empty() && project.is_some() { return None; }
            let key = project.map_or("whole".to_string(), |p| p.to_string());
            let n = l.len();
            let head = row().id(SharedString::from(format!("dh-{key}"))).h(px(34.)).gap(px(8.)).px(px(8.)).rounded(px(9.)).child(sign).child(line(name).font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(14.5))).child(div().flex_1())
                .when(self.can(), |d| d.child(icon_btn(SharedString::from(format!("da-{key}")), Icon::PLUS, t("New page here", "Thêm trang ở đây"), "").size(px(26.)).on_click(cx.listener(move |be, _, w, cx| create(be, project, None, "", "", w, cx)))));
            Some(col().w_full().gap(px(1.)).child(self.land(head, project, cx)).children(l).when(n == 0, |d| d.child(div().px(px(12.)).py(px(6.)).text_color(c.ink3).child(t("Nothing here yet. Drop a page here, or make one.", "Chưa có gì. Kéo một trang vào đây, hoặc tạo trang mới.")))))
        };
        let whole = part(row().justify_center().size(px(18.)).text_color(c.ink2).child(ic(Icon::USERS_THREE, 17.)).into_any_element(), t("The whole group", "Chung cả nhóm").into(), None, cx);
        p = p.children(whole);
        for x in query::projects(self.s()) { let s = part(crate::emoji::glyph(&x.icon, 18.), x.name.to_string(), Some(x.id), cx); p = p.children(s); }
        col().size_full().child(top).child(scroller("docs", &self.scroll, p))
    }
    /// The pages of one project, in its own tab.
    pub fn project_docs(&mut self, id: Id, cx: &mut Context<Self>) -> Div {
        let by = self.trees();
        let mut l = vec![];
        self.tree(&by, None, Some(id), 0, date::now(), &mut l, cx);
        if l.is_empty() {
            return empty(Scene::Bottle, t("No documents yet", "Chưa có trang nào"), t("Write down how this project should turn out, and mention its issues with #.", "Viết ra project này sẽ thành hình thế nào, và nhắc tới issue bằng dấu #."))
                .when(self.can(), |d| d.child(self.new_page_btn("first-doc", Some(id), Look::Main, cx)));
        }
        let p = self.page_col(900.).pt(px(18.)).pb(px(70.)).gap(px(1.)).children(l).when(self.can(), |d| d.child(div().pt(px(12.)).child(self.new_page_btn("more-doc", Some(id), Look::Plain, cx))));
        div().flex().flex_col().flex_1().min_h_0().child(scroller("p-docs", &self.scroll, p))
    }

    // ---- one page
    pub fn in_trash(&self, id: Id, cx: &mut Context<Self>) -> Div {
        let c = th();
        row().flex_none().gap(px(10.)).px(px(18.)).py(px(8.)).bg(c.warn_soft).text_color(c.warn).child(ic(Icon::TRASH, 16.)).child(div().flex_1().child(t("This document is in the trash. It is deleted for good after 30 days.", "Trang này đang ở thùng rác, sẽ bị xóa hẳn sau 30 ngày."))).when(self.can(), |d| d.child(btn("restore", Look::Plain).h(px(27.)).child(t("Restore", "Khôi phục")).on_click(cx.listener(move |be, _, w, cx| { let s = act::restore_page(&be.e.store, id); be.act(s, w, cx); }))))
    }
    /// What the bar over a page says: where it lies, who else is here, and what can be done with it.
    pub fn page_head(&self, p: &Arc<Page>, state: Option<Div>, cx: &mut Context<Self>) -> (Div, Div) {
        let (c, id) = (th(), p.id);
        let there = others(self, id);
        let fav = self.s().favorites.values().any(|f| f.target_id == id);
        // Where it lies.
        let crumb = |key: SharedString, g: Option<AnyElement>, name: String, to: Route, cx: &mut Context<Self>| {
            let d = row().id(key.clone()).min_w(px(20.)).max_w(px(170.)).gap(px(5.)).px(px(6.)).h(px(26.)).rounded(px(6.)).overflow_hidden().cursor_pointer().font_weight(FontWeight::MEDIUM).text_color(c.ink2).hover(move |s| s.bg(c.bg3)).children(g).child(line(name.clone())).tooltip(tip(name, "")).on_click(cx.listener(move |be, _, w, cx| be.go(to.clone(), w, cx)));
            #[cfg(test)]
            let d = d.relative().child(spot(key));
            row().min_w(px(28.)).gap(px(3.)).overflow_hidden().child(d).child(div().flex_none().text_color(c.ink3).child("/"))
        };
        let mut title = row().min_w_0().child(crumb("cr-docs".into(), None, t("Documents", "Tài liệu").into(), Route::Docs, cx));
        if let Some(x) = p.project_id.and_then(|x| self.s().projects.get(&x)).cloned() { title = title.child(crumb("cr-proj".into(), Some(crate::emoji::glyph(&x.icon, 15.)), x.name.to_string(), Route::Project(x.id), cx)); }
        let up = query::above(self.s(), id);
        if up.len() > 2 { title = title.child(div().px(px(4.)).text_color(c.ink3).child("… /")); }
        for x in up.iter().skip(up.len().saturating_sub(2)) { title = title.child(crumb(format!("cr-{}", x.id).into(), None, act::page_name(&x.title), Route::Page(x.id), cx)); }
        title = title.child(row().min_w_0().pl(px(5.)).gap(px(6.)).child(sign(p, 16.)).map(|d| if p.kind == PageKind::Board && let Some(x) = self.paper.as_ref().filter(|x| x.id == id) { d.flex_1().child(div().w(px(260.)).min_w_0().max_w_full().child(x.title.clone())) } else { d.child(line(act::page_name(&p.title))) }));
        let faces_: Vec<_> = there.iter().map(|x| x.0.clone()).collect();
        let right = row().gap(px(2.)).children(state).when(!faces_.is_empty(), |d| { let names = faces_.iter().map(|u| u.name.to_string()).collect::<Vec<_>>().join(", "); d.child(div().id("here").pr(px(8.)).child(faces(&faces_, 22., 4)).tooltip(tip(t(format!("{names} here too"), format!("{names} cũng ở đây")), ""))) })
            .child(icon_btn("fav", if fav { Icon::STAR_FILL } else { Icon::STAR }, if fav { t("Remove from favourites", "Bỏ khỏi yêu thích") } else { t("Add to favourites", "Thêm vào yêu thích") }, "").when(fav, |d| d.text_color(c.gold)).on_click(cx.listener(move |be, _, w, cx| { let s = act::favorite(&be.e.store, FavKind::Page, id); be.quiet(s, w, cx); })))
            .child(icon_btn("more", Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").child(spot("more")).on_click(cx.listener(move |be, _, w, cx| page_menu(be, Spot::Named("more".into()), id, w, cx))));
        (title, right)
    }
    pub fn paper(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(p) = self.s().pages.get(&id).cloned() else { return div() };
        if let Some(x) = &self.paper && !x.title_turn && x.title.read(cx).text() != &*p.title { let (f, n) = (x.title.clone(), p.title.to_string()); f.update(cx, |f, cx| f.set(n, cx)); }
        if p.kind == PageKind::Board { return self.canvas_page(p, window, cx); }
        let edit = self.can() && p.trashed_at.is_none();
        let desk = self.paper.as_ref().and_then(|x| x.desk.as_ref()).map(|d| d.field.clone());
        let doc: Str = match &desk { Some(f) => f.read(cx).text().into(), None => self.s().descriptions.get(&id).and_then(|d| d.doc.clone()).unwrap_or("".into()) };
        let heads = headings(&doc);
        let state = desk.as_ref().map(|_| {
            let d = self.paper.as_ref().and_then(|x| x.desk.as_ref());
            let waits = d.is_some_and(|d| d.since.is_some() || !d.pen.draft.sent.is_empty());
            let (i, s) = if !waits { (Icon::CLOUD_CHECK, t("Saved", "Đã lưu")) } else if self.e.net == Net::Online { (Icon::CLOUD_ARROW_UP, t("Saving…", "Đang lưu…")) } else { (Icon::CLOUD_SLASH, t("Kept here until you are online", "Giữ trên máy, có mạng sẽ gửi")) };
            row().flex_none().gap(px(5.)).pr(px(6.)).text_size(px(12.)).text_color(c.ink3).child(ic(i, 14.)).child(s)
        });
        let there = others(self, id);
        let (title, right) = self.page_head(&p, state, cx);

        // The sheet itself.
        let now = date::now();
        let who = |u: Option<Id>| u.and_then(|u| self.s().users.get(&u)).map_or(t("someone who left", "người đã rời nhóm").to_string(), |u| u.name.to_string());
        let (a, b) = (who(p.created_by), who(p.updated_by));
        let when = date::ago(p.updated_at, now);
        let mut m = col().flex_1().min_w_0().when(!self.prefs.wide, |d| d.max_w(px(760.))).pb(px(120.));
        let tile: AnyElement = if p.icon.is_empty() {
            if edit { row().id("add-icon").relative().gap(px(6.)).h(px(28.)).px(px(7.)).ml(px(-7.)).rounded(px(7.)).cursor_pointer().text_size(px(12.5)).text_color(c.ink3).hover(move |s| s.bg(c.bg3).text_color(c.ink)).child(spot("add-icon")).child(ic(Icon::SMILEY, 15.)).child(t("Add an icon", "Thêm icon"))
                .on_click(cx.listener(move |be, _, w, cx| crate::emoji::open(be, Spot::Named("add-icon".into()), true, w, cx, move |be, k, w, cx| { let s = act::set("page", id, json!({"icon": k.key()})); be.quiet(s, w, cx); }))).into_any_element() } else { div().into_any_element() }
        } else { div().ml(px(-6.)).child(crate::emoji::icon_of("page", id, &p.icon, 42., 54., edit, cx)).into_any_element() };
        m = m.child(row().child(tile));
        if let Some(x) = &self.paper { m = m.child(div().pt(px(6.)).child(x.title.clone())); }
        let writers = there.iter().filter(|x| x.1).map(|x| x.0.name.to_string()).collect::<Vec<_>>().join(", ");
        m = m.child(row().flex_wrap().gap(px(10.)).pt(px(6.)).pb(px(16.)).text_size(px(12.5)).text_color(c.ink3).child(if a == b { t(format!("Written by {a}, last changed {when}"), format!("{a} viết, sửa lần cuối {when}")) } else { t(format!("Begun by {a}, last changed by {b} {when}"), format!("{a} tạo, {b} sửa lần cuối {when}")) })
            .when(!writers.is_empty(), |d| d.child(row().gap(px(5.)).text_color(c.hot_text).child(ic(Icon::PENCIL_LINE, 14.)).child(t(format!("{writers} is writing"), format!("{writers} đang viết"))))));
        m = m.child(match &desk {
            Some(f) => { let h = f.read(cx).focus.clone(); div().id("desk").w_full().min_h(px(340.)).cursor_text().on_mouse_down(MouseButton::Left, move |_, w, cx| { w.focus(&h, cx); cx.stop_propagation(); }).child(f.clone()).into_any_element() }
            None if !known(self, id) => div().text_color(c.ink3).child(if self.e.loading.contains(&id) { t("Fetching the page…", "Đang tải trang…") } else { t("The page appears as soon as you are back online.", "Có mạng lại là trang hiện ngay.") }).into_any_element(),
            None => {
                let tick: Option<Tick> = edit.then(|| Rc::new(move |be: &mut Be, line: usize, _: &mut Window, cx: &mut Context<Be>| { let (mut pen, text) = Pen::new(&be.e, id); if let Some(x) = md::toggle_task(&text, line) { pen.write(&mut be.e, &x); } cx.notify(); }) as Tick);
                let blank = doc.trim().is_empty();
                div().id("sheet").w_full().min_h(px(300.)).when(edit, |d| d.cursor_text().on_mouse_down(MouseButton::Left, |_, _, _| {}).on_click(cx.listener(|be, _, w, cx| { let n = pressed_line(); open_text(be, n, w, cx); })))
                    .child(if blank { div().text_size(px(15.)).line_height(px(25.)).text_color(c.ink3).child(if edit { t("Press here and write.", "Bấm vào đây rồi viết.") } else { t("Nothing written yet", "Chưa viết gì") }) } else { self.sheet(&doc, Prose { name: format!("p{id}"), size: 15., tick, find: None }, window, cx) }).into_any_element()
            }
        });
        let jobs = self.jobs_view(Some(id), false, cx);
        m = m.children(jobs);
        let section = |name: &'static str| row().pt(px(26.)).pb(px(6.)).gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(13.5)).child(name));
        let kids = query::pages(self.s(), Some(id), None);
        if !kids.is_empty() || edit {
            let link = |k: &Arc<Page>, n: &'static str, cx: &mut Context<Self>| { let kid = k.id; row().id(id2(n, kid)).h(px(36.)).px(px(9.)).ml(px(-9.)).gap(px(8.)).rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(c.bg2)).child(sign(k, 17.)).child(line(act::page_name(&k.title)).font_weight(FontWeight::MEDIUM)).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Page(kid), w, cx))) };
            if !kids.is_empty() { m = m.child(section(t("Pages inside", "Trang con"))); for k in &kids { m = m.child(link(k, "kid", cx)); } }
            if edit { m = m.child(row().when(kids.is_empty(), |d| d.pt(px(20.))).child(row().id("add-kid").gap(px(6.)).h(px(28.)).px(px(7.)).ml(px(-7.)).rounded(px(7.)).cursor_pointer().text_size(px(13.)).text_color(c.ink3).hover(move |s| s.bg(c.bg3).text_color(c.ink)).child(ic(Icon::PLUS, 13.)).child(t("New page inside", "Thêm trang con")).on_click(cx.listener(move |be, _, w, cx| create(be, None, Some(id), "", "", w, cx))))); }
            let from = query::naming(self.s(), id);
            if !from.is_empty() { m = m.child(section(t("Mentioned in", "Được nhắc ở"))); for k in &from { m = m.child(link(k, "from", cx)); } }
        }
        let l: Vec<_> = p.refs.iter().filter_map(|r| self.s().issues.get(r)).filter(|i| i.trashed_at.is_none()).cloned().collect();
        if !l.is_empty() { let f = facts(self.s()); m = m.child(section(t("Issues mentioned here", "Issue được nhắc ở đây"))).child(self.rows_in_box(&l, &f, true, self.scroll.offset(), cx)); }

        // Its headings on the side, when there is room.
        let room = window.viewport_size().width.as_f32() - if self.prefs.slim { 0. } else { SIDE };
        let side = (heads.len() > 2 && room > 1010.).then(|| {
            let least = heads.iter().map(|h| h.0).min().unwrap_or(1);
            let mut d = col().flex_none().w(px(210.)).pt(px(98.)).max_h(window.viewport_size().height - px(BAR)).overflow_hidden().gap(px(1.)).text_size(px(12.5));
            for (n, (deep, name, line_)) in heads.iter().take(40).enumerate() {
                let line_ = *line_;
                d = d.child(row().id(("hd", n)).min_h(px(26.)).pl(px(10. + f32::from(deep - least) * 12.)).pr(px(6.)).rounded(px(6.)).cursor_pointer().text_color(c.ink3).hover(move |s| s.bg(c.bg2).text_color(c.ink)).child(line(name.clone())).on_click(cx.listener(move |be, _, _, cx| {
                    let (o, b) = (be.scroll.offset(), be.scroll.bounds());
                    let top = match be.paper.as_ref().and_then(|p| p.desk.as_ref()) { Some(d) => Some(d.field.read(cx).top_of(line_) - o.y), None => line_top(line_) };
                    let Some(top) = top else { return };
                    be.scroll.set_offset(point(o.x, (b.top() + px(22.) - top).clamp(-be.scroll.max_offset().y, px(0.))));
                    cx.notify();
                })));
            }
            d
        });
        // The headings stay in view while the text beside them scrolls: they lie over the page, in the room it leaves for them.
        let frame = || row().items_start().w_full().justify_center().gap(px(36.)).px(px(34.));
        let lane = side.as_ref().map(|_| div().flex_none().w(px(210.)));
        let body = frame().pt(px(26.)).child(m).children(lane);
        let side = side.map(|s| frame().absolute().left_0().top(px(BAR)).child(div().flex_1().when(!self.prefs.wide, |d| d.max_w(px(760.)))).child(s));
        col().size_full().relative().child(self.top(title, right, window, cx))
            .when(p.trashed_at.is_some(), |d| d.child(self.in_trash(id, cx)))
            .child(scroller("paper", &self.scroll, body)
                .when(edit, |d| d.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(c.water_soft)).on_drop(cx.listener(move |be, p: &ExternalPaths, w, cx| {
                    // Files land in the text, so the text opens.
                    open_text(be, None, w, cx);
                    let into = be.paper.as_ref().and_then(|p| p.desk.as_ref()).map(|d| d.field.clone());
                    be.send_files(p.paths().iter().cloned().map(media::From::Path).collect(), Some(id), into, false, w, cx);
                }))))
            .children(side)
            .when_some(desk, |d, f| d.child(row().absolute().bottom(px(16.)).left_0().right_0().justify_center().child(row().id("pen-bar").occlude().gap(px(6.)).pl(px(7.)).pr(px(6.)).h(px(42.)).rounded(px(13.)).border_1().border_color(c.line).bg(c.card).shadow_lg().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(tools(&f, "pt", cx)).child(div().w(px(1.)).h(px(20.)).bg(c.line)).child(btn("pen-done", Look::Main).h(px(28.)).child(t("Done", "Xong")).tooltip(tip(t("Done", "Xong"), "Esc")).on_click(cx.listener(|be, _, w, cx| { close_text(be, cx); let f = be.focus.clone(); w.focus(&f, cx); }))).with_animation("pen-in", anim(SLOW), |d, x| d.opacity(out(x)).mt(px((1. - out(x)) * 14.))))))
    }
    /// The documents that mention an issue, on that issue.
    pub fn docs_of(&self, id: Id, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        let l = query::naming(self.s(), id);
        if l.is_empty() { return None; }
        Some(row().flex_wrap().gap(px(8.)).children(l.iter().map(|p| { let pid = p.id; row().id(id2("doc", pid)).max_w(px(330.)).h(px(34.)).gap(px(8.)).px(px(11.)).rounded(px(9.)).border_1().border_color(c.line).bg(c.card).cursor_pointer().hover(move |s| s.border_color(c.line2)).child(sign(p, 16.)).child(line(act::page_name(&p.title)).font_weight(FontWeight::MEDIUM)).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Page(pid), w, cx))) })))
    }
}
pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    let Route::Page(id) = be.route else { return if name == "n" && be.can() { create(be, None, None, "", "", w, cx); true } else { false } };
    match name {
        "e" | "enter" => open_text(be, None, w, cx),
        "t" => if let Some(p) = &be.paper { let f = p.title.read(cx).focus.clone(); w.focus(&f, cx); },
        "n" => if be.can() { create(be, None, Some(id), "", "", w, cx); },
        "delete" => if be.can() { throw_away(be, id, w, cx); },
        "escape" if be.paper.as_ref().is_some_and(|p| p.desk.is_some()) => close_text(be, cx),
        "escape" => { if be.can_go().0 { be.go_back(w, cx); } else { be.go(Route::Docs, w, cx); } }
        "down" | "j" => { let o = be.scroll.offset(); be.scroll.set_offset(point(o.x, (o.y - px(60.)).max(-be.scroll.max_offset().y))); cx.notify(); }
        "up" | "k" => { let o = be.scroll.offset(); be.scroll.set_offset(point(o.x, (o.y + px(60.)).min(px(0.)))); cx.notify(); }
        _ => return false,
    }
    true
}
