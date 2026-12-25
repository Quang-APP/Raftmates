//! One issue: its text, sub-issues, files, links, conversation and properties.

use std::rc::Rc;

use raftmates_core::{act, engine::Conflict, md, query, *};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, dialogs::{Dialog, confirm}, field::*, icons::Icon, issues::{due_chip, facts, id2, issue_key}, media, menu::{self, On, Spot, icon_item}, shell::*, theme::*, ui::*, view::Prose};

pub struct Desc { pub field: Entity<Field>, pub base: i64, dirty: bool, turn: u64 }
pub struct Page {
    pub id: Id,
    pub title: Entity<Field>,
    pub desc: Option<Desc>,
    pub comment: Entity<Field>,
    pub reply: Option<(Id, Entity<Field>)>,
    pub edit: Option<(Id, Entity<Field>)>,
    pub sub: Option<Entity<Field>>,
    pub link: Option<Entity<Field>>,
    all: bool,
    title_turn: bool,
    subs: Vec<Subscription>,
}
impl Page {
    pub fn new(be: &mut Be, id: Id, window: &mut Window, cx: &mut Context<Be>) -> Page {
        let name = be.s().issues.get(&id).map_or(String::new(), |i| i.title.to_string());
        let scroll = be.scroll.clone();
        let off = !be.can();
        let title = be.field(Kind::Text, t("Title", "Tiêu đề"), window, cx);
        title.update(cx, |f, cx| { (f.size, f.lead, f.weight, f.max, f.lines, f.off) = (23., 32., FontWeight::BOLD, MAX_TITLE, false, off); f.set(name, cx); });
        let comment = be.editor(t("Write a comment, @ to mention someone", "Viết bình luận, gõ @ để nhắc ai đó"), window, cx);
        let kept = be.prefs.texts.get(&format!("c.{id}")).cloned().unwrap_or_default();
        comment.update(cx, |f, cx| { f.reveal = Some(scroll); f.lines = true; f.set(kept, cx); });
        let subs = vec![
            cx.subscribe_in(&title, window, |be, _, e, w, cx| match e { FieldEvent::Submit | FieldEvent::Escape => { let f = be.focus.clone(); w.focus(&f, cx); } FieldEvent::Focus => if let Some(p) = &mut be.page { p.title_turn = true; }, FieldEvent::Blur => save_title(be, w, cx), _ => {} }),
            cx.subscribe_in(&comment, window, move |be, f, e, w, cx| match e {
                FieldEvent::Change => { let s = f.read(cx).text().to_string(); keep_text(be, format!("c.{id}"), s); cx.notify(); }
                FieldEvent::Submit => send_comment(be, None, w, cx),
                FieldEvent::Escape => { let f = be.focus.clone(); w.focus(&f, cx); }
                FieldEvent::Paste(c) => { let l = media::from_clipboard(c); be.send_files(l, Some(id), Some(f.clone()), false, w, cx); }
                FieldEvent::Open(to) => be.follow_target(to.clone(), w, cx),
                _ => {}
            }),
        ];
        Page { id, title, desc: None, comment, reply: None, edit: None, sub: None, link: None, all: false, title_turn: false, subs }
    }
    /// Nothing typed is lost by walking away.
    pub fn leave(self, be: &mut Be, window: &mut Window, cx: &mut Context<Be>) {
        be.page = Some(self);
        save_title(be, window, cx);
        close_desc(be, window, cx);
        if let Some(p) = &be.page && let Some((c, f)) = &p.reply { let (k, s) = (format!("c.{c}"), f.read(cx).text().to_string()); keep_text(be, k, s); }
        be.page = None;
        be.save_prefs();
    }
}
pub fn keep_text(be: &mut Be, k: String, s: String) { if s.trim().is_empty() { be.prefs.texts.remove(&k); } else { be.prefs.texts.insert(k, s); if be.prefs.texts.len() > 60 && let Some(k) = be.prefs.texts.keys().next().cloned() { be.prefs.texts.remove(&k); } } }
fn save_title(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = &mut be.page else { return };
    if !std::mem::take(&mut p.title_turn) { return; }
    let (id, f) = (p.id, p.title.clone());
    let new = f.read(cx).text().split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(old) = be.s().issues.get(&id).map(|i| i.title.to_string()) else { return };
    if new.is_empty() { f.update(cx, |f, cx| f.set(old, cx)); return; }
    f.update(cx, |f, cx| f.set(new.clone(), cx));
    if new != old && let Some(s) = act::update(&be.e.store, &[id], |_| json!({"title": new})) { be.quiet(s, w, cx); }
}
fn open_desc(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = &be.page else { return };
    let id = p.id;
    if p.desc.is_some() || !be.can() || be.s().issues.get(&id).is_some_and(|i| i.trashed_at.is_some()) { return; }
    let d = be.s().descriptions.get(&id).cloned();
    let f = be.editor(t("Add details, pictures, videos or links. Type / for blocks.", "Thêm chi tiết, ảnh, video hoặc link. Gõ / để chèn khối."), w, cx);
    let scroll = be.scroll.clone();
    f.update(cx, |f, cx| { f.size = 14.5; f.lead = 23.5; f.reveal = Some(scroll); f.set(d.as_ref().and_then(|d| d.doc.as_deref()).unwrap_or(""), cx); });
    let sub = cx.subscribe_in(&f, w, move |be, f, e, w, cx| match e {
        FieldEvent::Change => {
            let Some(d) = be.page.as_mut().and_then(|p| p.desc.as_mut()) else { return };
            (d.dirty, d.turn) = (true, d.turn + 1);
            let turn = d.turn;
            cx.spawn_in(w, async move |be, cx| { cx.background_executor().timer(std::time::Duration::from_millis(900)).await; let _ = be.update_in(cx, |be, w, cx| if be.page.as_ref().and_then(|p| p.desc.as_ref()).is_some_and(|d| d.turn == turn) { save_desc(be, w, cx); }); }).detach();
        }
        FieldEvent::Submit | FieldEvent::Escape => { close_desc(be, w, cx); let f = be.focus.clone(); w.focus(&f, cx); }
        FieldEvent::Paste(c) => { let l = media::from_clipboard(c); be.send_files(l, Some(id), Some(f.clone()), false, w, cx); }
        FieldEvent::Open(to) => be.follow_target(to.clone(), w, cx),
        _ => {}
    });
    let h = f.read(cx).focus.clone();
    if let Some(p) = &mut be.page { p.subs.push(sub); p.desc = Some(Desc { field: f, base: d.map_or(0, |d| d.version), dirty: false, turn: 0 }); }
    w.focus(&h, cx);
    be.e.at(Some(id), true);
    cx.notify();
}
fn save_desc(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = &mut be.page else { return };
    let id = p.id;
    let Some(d) = &mut p.desc else { return };
    if !std::mem::take(&mut d.dirty) { return; }
    let (text, base) = (d.field.read(cx).text().trim_end().to_string(), d.base);
    let s = act::describe(&be.e.store, id, &text, base, false);
    be.quiet(s, w, cx);
    // My own next save starts from this one.
    let v = be.s().descriptions.get(&id).map_or(base, |d| d.version);
    if let Some(d) = be.page.as_mut().and_then(|p| p.desc.as_mut()) { d.base = v; }
}
pub fn close_desc(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    save_desc(be, w, cx);
    if let Some(p) = &mut be.page && p.desc.take().is_some() { let id = p.id; be.e.at(Some(id), false); cx.notify(); }
}
fn send_comment(be: &mut Be, parent: Option<Id>, w: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = &be.page else { return };
    let id = p.id;
    let f = match (parent, &p.reply) { (Some(c), Some((r, f))) if *r == c => f.clone(), (None, _) => p.comment.clone(), _ => return };
    let s = f.read(cx).trimmed().to_string();
    if s.is_empty() { return; }
    if be.media.jobs.iter().any(|j| j.issue == Some(id) && !matches!(j.stage, media::Stage::Bad(_))) { return be.say(t("A file is still on its way. Wait a moment.", "File đang tải lên, chờ một chút nhé."), cx); }
    let (_, step) = act::comment(&be.e.store, id, &s, parent);
    be.quiet(step, w, cx);
    f.update(cx, |f, cx| f.set("", cx));
    be.prefs.texts.remove(&format!("c.{}", parent.unwrap_or(id)));
    if let Some(p) = &mut be.page && parent.is_some() { p.reply = None; }
    if parent.is_none() { let s = be.scroll.clone(); cx.on_next_frame(w, move |_, _, cx| { s.scroll_to_bottom(); cx.notify(); }); }
}
fn reply_to(be: &mut Be, c: Id, w: &mut Window, cx: &mut Context<Be>) {
    let f = be.editor(t("Write a reply", "Viết trả lời"), w, cx);
    let (scroll, kept) = (be.scroll.clone(), be.prefs.texts.get(&format!("c.{c}")).cloned().unwrap_or_default());
    f.update(cx, |f, cx| { f.reveal = Some(scroll); f.set(kept, cx); });
    let sub = cx.subscribe_in(&f, w, move |be, f, e, w, cx| match e {
        FieldEvent::Submit => send_comment(be, Some(c), w, cx),
        FieldEvent::Escape => { let s = f.read(cx).text().to_string(); keep_text(be, format!("c.{c}"), s); if let Some(p) = &mut be.page { p.reply = None; } let f = be.focus.clone(); w.focus(&f, cx); cx.notify(); }
        FieldEvent::Paste(x) => { let l = media::from_clipboard(x); let id = be.page.as_ref().map(|p| p.id); be.send_files(l, id, Some(f.clone()), false, w, cx); }
        _ => {}
    });
    let h = f.read(cx).focus.clone();
    if let Some(p) = &mut be.page { p.reply = Some((c, f)); p.subs.push(sub); }
    w.focus(&h, cx);
    cx.notify();
}
fn edit_comment(be: &mut Be, c: &Comment, w: &mut Window, cx: &mut Context<Be>) {
    let f = be.editor("", w, cx);
    let (scroll, body, id) = (be.scroll.clone(), c.body.to_string(), c.id);
    f.update(cx, |f, cx| { f.reveal = Some(scroll); f.set(body, cx); });
    let sub = cx.subscribe_in(&f, w, move |be, f, e, w, cx| match e { FieldEvent::Submit => keep_edit(be, w, cx), FieldEvent::Escape => { if let Some(p) = &mut be.page { p.edit = None; } let f = be.focus.clone(); w.focus(&f, cx); cx.notify(); } FieldEvent::Paste(x) => { let l = media::from_clipboard(x); let i = be.page.as_ref().map(|p| p.id); be.send_files(l, i, Some(f.clone()), false, w, cx); } _ => {} });
    let h = f.read(cx).focus.clone();
    if let Some(p) = &mut be.page { p.edit = Some((id, f)); p.subs.push(sub); }
    w.focus(&h, cx);
    cx.notify();
}
fn keep_edit(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some((id, f)) = be.page.as_ref().and_then(|p| p.edit.clone()) else { return };
    let s = f.read(cx).trimmed().to_string();
    let Some(c) = be.s().comments.get(&id).cloned() else { return };
    if s.is_empty() { return drop_comment(be, id, w, cx); }
    if s != *c.body { let x = act::edit_comment(&c, &s); be.quiet(x, w, cx); }
    if let Some(p) = &mut be.page { p.edit = None; }
    let f = be.focus.clone(); w.focus(&f, cx);
    cx.notify();
}
fn drop_comment(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    confirm(be, t("Delete this comment?", "Xóa bình luận này?"), t("Its replies go too. This can't be undone.", "Các trả lời cũng bị xóa theo. Không hoàn tác được."), t("Delete", "Xóa"), w, cx, move |be, w, cx| { if let Some(c) = be.s().comments.get(&id).cloned() { let s = act::delete_comment(&be.e.store, &c); be.act(s, w, cx); } if let Some(p) = &mut be.page { p.edit = None; } });
}
/// Two people saved different texts. Nothing is thrown away until I have looked at both.
pub fn conflict(be: &mut Be, c: Conflict, w: &mut Window, cx: &mut Context<Be>) {
    if let Some(p) = &mut be.page && p.id == c.issue { p.desc = None; }
    be.show(Dialog::Conflict(c), cx);
    let f = be.focus.clone(); w.focus(&f, cx);
}
fn pick_files(be: &mut Be, into: Option<Entity<Field>>, w: &mut Window, cx: &mut Context<Be>) {
    let id = be.page.as_ref().map(|p| p.id);
    crate::system::choose(cx, w, true, move |be, l, w, cx| be.send_files(l.into_iter().map(media::From::Path).collect(), id, into, false, w, cx));
    let _ = be;
}
fn add_link(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some((id, f)) = be.page.as_ref().and_then(|p| p.link.clone().map(|f| (p.id, f))) else { return };
    let raw = f.read(cx).trimmed().to_string();
    if raw.is_empty() { if let Some(p) = &mut be.page { p.link = None; } return cx.notify(); }
    let url = if raw.contains("://") { raw.clone() } else { format!("https://{raw}") };
    if md::safe_url(&url).is_none() || !raw.contains('.') { return be.bad(t("That is not a web address", "Địa chỉ này không đúng"), cx); }
    if let Some(p) = &mut be.page { p.link = None; }
    let fo = be.focus.clone(); w.focus(&fo, cx);
    let path = format!("preview?u={}", raftmates_core::io::encode(&url));
    be.ask(w, cx, move |h| h.get(&path), move |be, r, w, cx| {
        let title = r.ok().and_then(|v| v["title"].as_str().map(str::to_string)).unwrap_or_default();
        match act::link(&be.e.store, id, &url, &title) { Some(s) => be.quiet(s, w, cx), None => be.say(t("This link is already here", "Link này đã có rồi"), cx) }
    });
}
/// The buttons that change how words look, for those who don't know the signs.
pub fn pens(f: &Entity<Field>, name: &'static str) -> Div {
    let c = th();
    let mut d = row().gap(px(1.)).text_color(c.ink3);
    type F = fn(&mut Field, &mut Window, &mut Context<Field>);
    let l: [(Icon, &'static str, &'static str, F); 9] = [
        (Icon::TEXT_B, t("Bold", "Đậm"), "Ctrl B", |f, w, cx| f.wrap("**", w, cx)), (Icon::TEXT_ITALIC, t("Italic", "Nghiêng"), "Ctrl I", |f, w, cx| f.wrap("_", w, cx)), (Icon::TEXT_STRIKETHROUGH, t("Strike", "Gạch ngang"), "Ctrl ⇧ X", |f, w, cx| f.wrap("~~", w, cx)), (Icon::CODE, t("Code", "Mã"), "Ctrl E", |f, w, cx| f.wrap("`", w, cx)),
        (Icon::TEXT_H, t("Heading", "Tiêu đề"), "", |f, w, cx| f.prefix("## ", w, cx)), (Icon::LIST_BULLETS, t("List", "Danh sách"), "", |f, w, cx| f.prefix("- ", w, cx)), (Icon::CHECK_SQUARE, t("Checklist", "Việc cần tích"), "", |f, w, cx| f.prefix("- [ ] ", w, cx)), (Icon::QUOTES, t("Quote", "Trích dẫn"), "", |f, w, cx| f.prefix("> ", w, cx)), (Icon::LINK_SIMPLE, t("Link", "Link"), "Ctrl U", |f, w, cx| f.link(w, cx)),
    ];
    for (n, (i, l, k, go)) in l.into_iter().enumerate() { let f = f.clone(); d = d.child(icon_btn((name, n), i, l, k).size(px(26.)).tab_stop(false).on_mouse_down(MouseButton::Left, |_, w, cx| { w.prevent_default(); cx.stop_propagation(); }).on_click(move |_, w, cx| { let h = f.read(cx).focus.clone(); w.focus(&h, cx); f.update(cx, |f, cx| go(f, w, cx)); })); }
    d
}
/// All the buttons under a text.
pub fn tools(f: &Entity<Field>, name: &'static str, cx: &mut Context<Be>) -> Div {
    let mut d = pens(f, name);
    let (f, f2) = (f.clone(), f.clone());
    let at: SharedString = format!("emo-{name}").into();
    let at2 = at.clone();
    d = d.child(icon_btn((name, 21usize), Icon::SMILEY, "Emoji", ":").size(px(26.)).tab_stop(false).child(spot(at)).on_click(cx.listener(move |be, _, w, cx| crate::emoji::into_text(be, at2.clone(), f2.clone(), w, cx))));
    d.child(icon_btn((name, 20usize), Icon::PAPERCLIP, t("Attach files", "Đính kèm file"), "").size(px(26.)).tab_stop(false).on_click(cx.listener(move |be, _, w, cx| pick_files(be, Some(f.clone()), w, cx))))
}

impl Be {
    pub fn issue(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(i) = self.s().issues.get(&id).cloned() else { return div() };
        let edit = self.can() && i.trashed_at.is_none();
        // Someone else changed the title or the text while I was not typing there.
        if let Some(p) = &self.page {
            if !p.title_turn && p.title.read(cx).text() != &*i.title { let (f, n) = (p.title.clone(), i.title.to_string()); f.update(cx, |f, cx| f.set(n, cx)); }
        }
        if let Some(d) = self.s().descriptions.get(&id).cloned() && let Some(x) = self.page.as_mut().and_then(|p| p.desc.as_mut()) && !x.dirty && d.version > x.base { x.base = d.version; if d.user_id != self.e.store.me { let (f, s) = (x.field.clone(), d.doc.as_deref().unwrap_or("").to_string()); f.update(cx, |f, cx| f.set(s, cx)); } }
        let key = self.e.store.issue_key(&i);
        let fav = self.s().favorites.values().any(|f| f.target_id == id && Some(f.user_id) == self.me());
        let follow = self.me().is_some_and(|m| i.subscriber_ids.contains(&m));
        let here: Vec<_> = self.e.people.iter().filter(|p| Some(p.u) != self.me() && p.issues.iter().any(|x| x.id == id)).filter_map(|p| self.s().users.get(&p.u).cloned()).collect();
        let parent = i.parent_id.and_then(|p| self.s().issues.get(&p)).cloned();
        let proj = i.project_id.and_then(|p| self.s().projects.get(&p)).cloned();
        let crumb = |id: &'static str| row().id(id).flex_none().max_w(px(240.)).gap(px(5.)).px(px(6.)).h(px(26.)).rounded(px(6.)).cursor_pointer().font_weight(FontWeight::MEDIUM).text_color(c.ink2).hover(move |s| s.bg(c.bg3));
        let title = row().min_w_0().gap(px(3.))
            .when_some(proj, |d, p| { let id = p.id; d.child(crumb("cr-p").child(crate::emoji::glyph(&p.icon, 15.)).child(line(p.name.to_string())).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Project(id), w, cx)))).child(div().text_color(c.ink3).child("/")) })
            .when_some(parent, |d, p| { let id = p.id; d.child(crumb("cr-i").child(line(p.title.to_string())).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Issue(id), w, cx)))).child(div().text_color(c.ink3).child("/")) })
            .child(div().pl(px(5.)).font_family(MONO).text_size(px(12.5)).child(key));
        let link = self.link_to(&i);
        let right = row().gap(px(2.)).when(!here.is_empty(), |d| { let names = here.iter().map(|u| u.name.to_string()).collect::<Vec<_>>().join(", "); d.child(div().id("here").pr(px(8.)).child(faces(&here, 22., 4)).tooltip(tip(t(format!("{names} looking here too"), format!("{names} cũng đang xem")), ""))) })
            .child(icon_btn("follow", if follow { Icon::BELL_FILL } else { Icon::BELL }, if follow { t("Stop following", "Bỏ theo dõi") } else { t("Follow", "Theo dõi") }, "").when(follow, |d| d.text_color(c.water)).on_click(cx.listener(move |be, _, w, cx| if let Some(i) = be.s().issues.get(&id).cloned() { let s = act::subscribe(&be.e.store, &i, !follow); be.quiet(s, w, cx); be.say(if follow { t("You won't hear about this issue any more", "Bạn sẽ không nhận tin về issue này nữa") } else { t("You will hear about changes here", "Bạn sẽ nhận tin khi có thay đổi") }, cx); })))
            .child(icon_btn("fav", if fav { Icon::STAR_FILL } else { Icon::STAR }, if fav { t("Remove from favourites", "Bỏ khỏi yêu thích") } else { t("Add to favourites", "Thêm vào yêu thích") }, "").when(fav, |d| d.text_color(c.gold)).on_click(cx.listener(move |be, _, w, cx| { let s = act::favorite(&be.e.store, FavKind::Issue, id); be.quiet(s, w, cx); })))
            .child(icon_btn("link", Icon::LINK_SIMPLE, t("Copy link", "Chép link"), "Ctrl ⇧ ,").on_click(cx.listener(move |be, _, _, cx| be.copy(link.clone(), t("Link copied", "Đã chép link"), cx))))
            .child(icon_btn("more", Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").child(spot("more")).on_click(cx.listener(move |be, _, w, cx| menu::issue_menu(be, Spot::Named("more".into()), vec![id], w, cx))));
        let mut main = col().flex_1().min_w_0().when(!self.prefs.wide, |d| d.max_w(px(820.))).gap(px(4.)).px(px(34.)).pt(px(26.)).pb(px(90.));
        if let Some(p) = &self.page { main = main.child(p.title.clone()); }
        main = main.child(self.description(&i, edit, window, cx)).child(self.reactions(format!("i{id}"), &i.reactions, i.trashed_at.is_none(), cx, move |be, e, w, cx| if let Some(i) = be.s().issues.get(&id).cloned() { let s = act::react_issue(&be.e.store, &i, e); be.quiet(s, w, cx); }).pt(px(16.))).child(self.kids(&i, edit, window, cx)).child(self.attached(&i, edit, window, cx)).child(self.story(&i, edit, window, cx));
        let body = row().items_start().w_full().justify_center().child(main).child(self.props(&i, edit, cx));
        col().size_full().child(self.top(title, right, window, cx))
            .when(i.trashed_at.is_some(), |d| d.child(row().flex_none().gap(px(10.)).px(px(18.)).py(px(8.)).bg(c.warn_soft).text_color(c.warn).child(ic(Icon::TRASH, 16.)).child(div().flex_1().child(t("This issue is in the trash. It is deleted for good after 30 days.", "Issue này đang ở thùng rác, sẽ bị xóa hẳn sau 30 ngày."))).when(self.can(), |d| d.child(btn("restore", Look::Plain).h(px(27.)).child(t("Restore", "Khôi phục")).on_click(cx.listener(move |be, _, w, cx| { let s = act::restore(&[id]); be.act(s, w, cx); }))))))
            .child(scroller("issue", &self.scroll, body)
                .when(edit, |d| d.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(c.water_soft)).on_drop(cx.listener(move |be, p: &ExternalPaths, w, cx| { let into = be.page.as_ref().and_then(|p| p.desc.as_ref()).map(|d| d.field.clone()); be.send_files(p.paths().iter().cloned().map(media::From::Path).collect(), Some(id), into, false, w, cx); }))))
    }
    fn description(&self, i: &Issue, edit: bool, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let (c, id) = (th(), i.id);
        let d = self.s().descriptions.get(&id).cloned();
        let writers: Vec<String> = self.e.people.iter().filter(|p| Some(p.u) != self.me() && p.issues.iter().any(|x| x.id == id && x.edit)).filter_map(|p| self.s().users.get(&p.u)).map(|u| u.name.to_string()).collect();
        let mut out = col().w_full().pt(px(8.)).gap(px(8.));
        if !writers.is_empty() { let n = writers.join(", "); out = out.child(row().gap(px(7.)).text_size(px(12.5)).text_color(c.hot_text).child(ic(Icon::PENCIL_LINE, 14.)).child(t(format!("{n} is writing here"), format!("{n} đang viết ở đây"))).with_animation("writing", Animation::new(std::time::Duration::from_millis(1600)).repeat().with_max_fps(20.), |d, x| d.opacity(0.55 + 0.45 * (x * std::f32::consts::PI * 2.).cos().abs()))); }
        if let Some(e) = self.page.as_ref().and_then(|p| p.desc.as_ref()) {
            return out.child(col().w_full().rounded(px(11.)).border_1().border_color(c.water).bg(c.card)
                .child(row().px(px(8.)).py(px(5.)).border_b_1().border_color(c.line).child(tools(&e.field, "dt", cx)))
                .child(div().px(px(14.)).py(px(11.)).min_h(px(130.)).child(e.field.clone()))
                .child(row().px(px(10.)).py(px(8.)).gap(px(10.)).child(btn("desc-done", Look::Main).h(px(28.)).child(t("Done", "Xong")).on_click(cx.listener(|be, _, w, cx| { close_desc(be, w, cx); let f = be.focus.clone(); w.focus(&f, cx); }))).child(div().text_size(px(12.)).text_color(c.ink3).child(t("Saved as you type", "Tự lưu khi bạn gõ")))));
        }
        match d.as_ref().and_then(|d| d.doc.clone()).filter(|d| !d.trim().is_empty()) {
            Some(doc) => {
                let tick: Option<crate::view::Tick> = edit.then(|| Rc::new(move |be: &mut Be, line: usize, w: &mut Window, cx: &mut Context<Be>| if let Some(d) = be.s().descriptions.get(&id).cloned() && let Some(x) = d.doc.as_deref().and_then(|s| md::toggle_task(s, line)) { let s = act::describe(&be.e.store, id, &x, d.version, false); be.quiet(s, w, cx); }) as crate::view::Tick);
                let (done, all) = md::tasks(&doc);
                let links = md::links(&doc);
                out = out.child(div().id("desc").w_full().rounded(px(9.)).mx(px(-10.)).px(px(10.)).py(px(5.)).when(edit, |d| d.cursor_text().hover(move |s| s.bg(c.bg2)).on_click(cx.listener(|be, _, w, cx| open_desc(be, w, cx)))).child(self.prose(&doc, Prose { name: format!("d{id}"), size: 14.5, tick, find: None }, cx)))
                    .when(all > 0, |d| d.child(row().gap(px(7.)).text_size(px(12.)).text_color(c.ink3).child(ring(done as f32 / all as f32, 13., c.water)).child(t(format!("{done} of {all} ticked"), format!("Đã tích {done}/{all}")))))
                    .children(self.cards(&links, cx));
                if d.is_some_and(|d| d.version > 1) { out = out.child(row().child(row().id("older").gap(px(5.)).text_size(px(12.)).text_color(c.ink3).cursor_pointer().hover(move |s| s.text_color(c.ink)).child(ic(Icon::CLOCK, 13.)).child(t("Earlier versions", "Bản trước đây")).on_click(cx.listener(move |be, _, w, cx| history(be, id, w, cx))))); }
                out
            }
            None if !self.e.store.fresh.contains(&id) && i.has_desc && d.is_none() => out.child(div().text_color(c.ink3).child(if self.e.loading.contains(&id) { t("Fetching the details…", "Đang tải chi tiết…") } else { t("The details appear as soon as you are back online.", "Có mạng lại là chi tiết hiện ngay.") })),
            None if edit => out.child(div().id("desc-none").w_full().py(px(6.)).text_size(px(14.5)).text_color(c.ink3).cursor_text().child(t("Add details, pictures, videos or links…", "Thêm chi tiết, ảnh, video hoặc link…")).on_click(cx.listener(|be, _, w, cx| open_desc(be, w, cx)))),
            None => out.child(div().text_color(c.ink3).child(t("No description", "Không có mô tả"))),
        }
    }
    /// Web addresses of a text as cards.
    pub fn cards(&self, links: &[String], cx: &mut Context<Self>) -> Option<Div> {
        if links.is_empty() { return None; }
        Some(row().flex_wrap().gap(px(8.)).children(links.iter().take(4).map(|u| self.link_card(u, None, false, cx))))
    }
    fn link_card(&self, url: &str, l: Option<&Link>, edit: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = th();
        let known = self.previews.get(url);
        if l.is_none() && known.is_none() { let u = url.to_string(); let weak = cx.weak_entity(); cx.defer(move |cx| { let _ = weak.update(cx, |be, cx| be.preview(u, cx)); }); }
        let title = l.map(|l| l.title.to_string()).filter(|t| !t.is_empty()).or_else(|| known.map(|k| k.title.clone())).filter(|t| !t.is_empty()).unwrap_or_else(|| text::truncate(url.split_once("://").map_or(url, |x| x.1), 60));
        let site = l.map(|l| l.site.to_string()).filter(|t| !t.is_empty()).or_else(|| known.map(|k| k.site.clone())).filter(|t| !t.is_empty()).unwrap_or_else(|| act::site(url));
        let pic = l.map_or_else(|| known.is_some_and(|k| k.image), |l| l.has_image || known.is_some_and(|k| k.image)).then(|| media::web(url)).flatten();
        let git = l.is_some_and(|l| &*l.source == "github");
        let state = l.and_then(|l| l.state.as_deref()).map(|s| match s { "merged" => (Icon::GIT_MERGE, rgb(0x8250df).into(), t("Merged", "Đã merge")), "closed" => (Icon::GIT_PULL_REQUEST, c.bad, t("Closed", "Đã đóng")), "draft" => (Icon::GIT_PULL_REQUEST, c.ink3, t("Draft", "Bản nháp")), _ => (Icon::GIT_PULL_REQUEST, c.good, t("Open", "Đang mở")) });
        let (u, u2, id) = (url.to_string(), url.to_string(), l.map(|l| l.id));
        row().id(SharedString::from(format!("lk-{}-{url}", id.map_or(String::new(), |i| i.to_string())))).group("lk").relative().w(px(330.)).max_w_full().h(px(58.)).gap(px(10.)).pr(px(10.)).rounded(px(10.)).border_1().border_color(c.line).bg(c.card).overflow_hidden().cursor_pointer().hover(move |s| s.border_color(c.line2))
            .on_click(cx.listener(move |_, _, _, cx| { cx.stop_propagation(); cx.open_url(&u); }))
            .child(row().flex_none().justify_center().w(px(if pic.is_some() { 84. } else { 46. })).h_full().bg(c.bg2).text_color(c.ink3).child(match (pic, &state) { (Some(p), _) => img(p).size_full().object_fit(ObjectFit::Cover).into_any_element(), (None, Some(s)) => div().text_color(s.1).child(ic(s.0, 19.)).into_any_element(), _ => ic(if git { Icon::GITHUB_LOGO } else { Icon::GLOBE }, 19.).into_any_element() }))
            .child(col().flex_1().min_w_0().child(line(title).font_weight(FontWeight::MEDIUM)).child(row().gap(px(5.)).text_size(px(12.)).text_color(c.ink3).child(line(site)).when_some(state, |d, s| d.child(div().flex_none().text_color(s.1).child(s.2)))))
            .child(row().absolute().right(px(5.)).top(px(5.)).rounded(px(7.)).bg(c.card).opacity(0.).group_hover("lk", |s| s.opacity(1.)).child(icon_btn("lk-copy", Icon::COPY, t("Copy", "Chép"), "").size(px(24.)).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); be.copy(u2.clone(), t("Link copied", "Đã chép link"), cx); })))
                .when(edit && id.is_some(), |d| d.child(icon_btn("lk-x", Icon::X, t("Remove", "Bỏ"), "").size(px(24.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); if let Some(i) = id { let s = act::delete("link", i); be.act(s, w, cx); } })))))
            .into_any_element()
    }
    pub fn preview(&mut self, url: String, cx: &mut Context<Self>) {
        if self.previews.contains_key(&url) { return; }
        self.previews.insert(url.clone(), Preview::default());
        let path = format!("preview?u={}", raftmates_core::io::encode(&url));
        let rx = self.e.call(move |h| h.get(&path));
        cx.spawn(async move |be, cx| { if let Ok(Ok(v)) = rx.recv().await { let _ = be.update(cx, |be, cx| { let s = |k: &str| v[k].as_str().unwrap_or("").to_string(); be.previews.insert(url, Preview { title: s("title"), site: s("site"), image: v["image"].is_string() || v["image"] == json!(true) }); cx.notify(); }); } }).detach();
    }
    fn section(&self, name: impl Into<SharedString>) -> Div { row().pt(px(22.)).pb(px(6.)).gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(13.5)).child(name.into())) }
    fn link_btn(&self, id: &'static str, i: Icon, l: &'static str) -> Stateful<Div> { let c = th(); row().id(id).flex_none().gap(px(5.)).h(px(26.)).px(px(6.)).ml(px(-6.)).rounded(px(6.)).text_size(px(13.)).text_color(c.ink3).cursor_pointer().hover(move |s| s.bg(c.bg3).text_color(c.ink)).child(ic(i, 13.)).child(l) }
    fn kids(&self, i: &Issue, edit: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (c, id) = (th(), i.id);
        let mut l: Vec<_> = self.s().issues.values().filter(|x| x.parent_id == Some(id) && x.trashed_at.is_none()).cloned().collect();
        l.sort_by(|a, b| a.sort.cmp(&b.sort).then(a.id.cmp(&b.id)));
        if l.is_empty() && !edit { return div(); }
        let p = query::progress(&l, self.s());
        let f = facts(self.s());
        let o = self.scroll.offset();
        let mut d = col().w_full();
        if !l.is_empty() {
            d = d.child(self.section(t("Sub-issues", "Việc con")).child(ring(p.part(), 14., c.water)).child(div().text_size(px(12.)).text_color(c.ink3).child(format!("{}/{}", p.done, p.total))))
                .child(self.rows_in_box(&l, &f, false, o, cx));
        }
        match self.page.as_ref().and_then(|p| p.sub.as_ref()) {
            Some(s) => d.child(div().pt(px(8.)).child(boxed(s, window, cx))),
            None if edit => d.child(row().pt(px(8.)).child(self.link_btn("add-sub", Icon::PLUS, t("Add a sub-issue", "Thêm việc con")).on_click(cx.listener(|be, _, w, cx| new_sub(be, w, cx))))),
            None => d,
        }
    }
    fn attached(&self, i: &Issue, edit: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (c, s, id) = (th(), self.s(), i.id);
        // Files already shown inside a text are not listed a second time.
        let mut shown = s.descriptions.get(&id).and_then(|d| d.doc.as_deref()).map_or(vec![], md::files);
        for x in s.comments.values().filter(|x| x.issue_id == id) { shown.extend(md::files(&x.body)); }
        let mut files: Vec<_> = s.files.values().filter(|f| f.issue_id == Some(id) && f.deleted_at.is_none() && f.ready && !matches!(f.kind, FileKind::Thumb | FileKind::Avatar | FileKind::Emoji) && !shown.contains(&f.id)).cloned().collect();
        files.sort_by_key(|f| (f.created_at, f.id));
        let mut links: Vec<_> = s.links.values().filter(|l| l.issue_id == id).cloned().collect();
        links.sort_by_key(|l| (l.created_at, l.id));
        let jobs = self.jobs_view(Some(id), false, cx);
        if files.is_empty() && links.is_empty() && !edit { let d = col().w_full().gap(px(8.)); return match self.docs_of(id, cx) { Some(x) => d.child(self.section(t("Documents", "Tài liệu"))).child(x), None => d }; }
        let mut d = col().w_full().gap(px(8.));
        if !files.is_empty() || !links.is_empty() || jobs.is_some() { d = d.child(self.section(t("Files and links", "File và link"))); }
        if !links.is_empty() { d = d.child(row().flex_wrap().gap(px(8.)).children(links.iter().map(|l| self.link_card(&l.url, Some(l), edit, cx)))); }
        if !files.is_empty() {
            let g: Vec<Id> = files.iter().filter(|f| f.kind == FileKind::Image).map(|f| f.id).collect();
            d = d.child(row().flex_wrap().gap(px(8.)).children(files.iter().map(|f| {
                let (fid, mine) = (f.id, Some(f.created_by) == self.me() || self.admin());
                div().relative().group("tile").child(self.file_view(fid, &f.name, &g, media::Fit::Tile, cx))
                    .child(row().absolute().right(px(5.)).top(px(5.)).rounded(px(7.)).bg(c.card).shadow_sm().opacity(0.).group_hover("tile", |s| s.opacity(1.)).child(icon_btn(id2("dl", fid), Icon::DOWNLOAD_SIMPLE, t("Save to Downloads", "Lưu vào Downloads"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.save_file(fid, w, cx); }))).when(edit && mine, |d| d.child(icon_btn(id2("fx", fid), Icon::TRASH, t("Delete", "Xóa"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.delete_file(fid, w, cx); })))))
            })));
        }
        d = d.children(jobs);
        if let Some(x) = self.docs_of(id, cx) { d = d.child(self.section(t("Documents", "Tài liệu"))).child(x); }
        if !edit { return d; }
        match self.page.as_ref().and_then(|p| p.link.as_ref()) {
            Some(f) => d.child(row().gap(px(8.)).child(div().flex_1().child(boxed(f, window, cx))).child(btn("link-ok", Look::Main).child(t("Add", "Thêm")).on_click(cx.listener(|be, _, w, cx| add_link(be, w, cx))))),
            None => d.child(row().gap(px(16.)).child(self.link_btn("add-file", Icon::PAPERCLIP, t("Add files", "Thêm file")).on_click(cx.listener(|be, _, w, cx| pick_files(be, None, w, cx)))).child(self.link_btn("add-link", Icon::LINK_SIMPLE, t("Add a link", "Thêm link")).on_click(cx.listener(|be, _, w, cx| {
                let f = be.field(Kind::Line, "https://", w, cx);
                f.update(cx, |f, _| f.max = 2000);
                let sub = cx.subscribe_in(&f, w, |be, _, e, w, cx| match e { FieldEvent::Submit => add_link(be, w, cx), FieldEvent::Escape => { if let Some(p) = &mut be.page { p.link = None; } let f = be.focus.clone(); w.focus(&f, cx); cx.notify(); } _ => {} });
                let h = f.read(cx).focus.clone();
                if let Some(p) = &mut be.page { p.link = Some(f); p.subs.push(sub); }
                w.focus(&h, cx); cx.notify();
            })))),
        }
    }
    // ---- the conversation
    fn story(&self, i: &Issue, edit: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (c, s, id) = (th(), self.s(), i.id);
        enum X { C(std::sync::Arc<Comment>), A(std::sync::Arc<Activity>) }
        let mut l: Vec<(Ms, bool, Id, X)> = s.comments.values().filter(|x| x.issue_id == id && x.parent_id.is_none()).map(|x| (x.created_at, true, x.id, X::C(x.clone()))).chain(s.activity.values().filter(|a| a.issue_id == id).map(|a| (a.at, false, a.id, X::A(a.clone())))).collect();
        l.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
        let quiet = l.iter().filter(|x| !x.1).count();
        // A long history folds in the middle; every comment stays.
        let fold = !self.page.as_ref().is_some_and(|p| p.all) && quiet > 14;
        let now = date::now();
        let mut d = col().w_full().gap(px(3.)).child(self.section(t("Activity", "Diễn biến")));
        let mut n = 0;
        for (_, _, key, x) in &l {
            match x {
                X::A(a) => {
                    n += 1;
                    if fold && n > 1 && n <= quiet - 8 { if n == 2 { let k = quiet - 9; d = d.child(row().pl(px(27.)).child(self.link_btn("unfold", Icon::DOTS_THREE, "").child(t(format!("Show {k} earlier changes"), format!("Hiện {k} thay đổi trước"))).on_click(cx.listener(|be, _, _, cx| { if let Some(p) = &mut be.page { p.all = true; } cx.notify(); })))); } continue; }
                    let words = act::story(&self.e.store, a);
                    if words.is_empty() { continue; }
                    let u = a.user_id.and_then(|u| s.users.get(&u));
                    let who = u.map_or_else(|| if a.data.get("via").and_then(Value::as_str) == Some("github") { "GitHub".into() } else { "Raftmates".to_string() }, |u| u.name.to_string());
                    d = d.child(row().id(id2("a", *key)).gap(px(8.)).min_h(px(26.)).pl(px(4.)).text_size(px(12.5)).text_color(c.ink3).child(if u.is_some() { avatar(u.map(|u| &**u), 18.).into_any_element() } else { crate::sea::logo(18.).into_any_element() }).child(div().min_w_0().child(row().flex_wrap().gap(px(4.)).child(div().text_color(c.ink2).font_weight(FontWeight::MEDIUM).child(who)).children(a.data.get("via").and_then(Value::as_str).filter(|_| u.is_some()).map(by_agent)).child(words).child(div().opacity(0.8).child(format!("· {}", date::ago(a.at, now)))))));
                }
                X::C(x) => {
                    let mut kids: Vec<_> = s.comments.values().filter(|k| k.parent_id == Some(x.id)).cloned().collect();
                    kids.sort_by_key(|k| (k.created_at, k.id));
                    let mut b = col().w_full().my(px(6.)).rounded(px(12.)).border_1().border_color(c.line).bg(c.card).child(self.comment(x, x.id, edit, window, cx));
                    for k in &kids { b = b.child(div().h(px(1.)).bg(c.line)).child(self.comment(k, x.id, edit, window, cx)); }
                    if let Some((r, f)) = self.page.as_ref().and_then(|p| p.reply.as_ref()).filter(|r| r.0 == x.id) { let r = *r; b = b.child(div().h(px(1.)).bg(c.line)).child(div().p(px(12.)).child(self.composer(f, "rt", window, cx).child(self.composer_foot(f, "send-reply", Some(r), cx)))); }
                    d = d.child(b);
                }
            }
        }
        if edit && let Some(p) = &self.page { let f = p.comment.clone(); d = d.child(div().pt(px(10.)).child(self.composer(&f, "ct", window, cx).child(self.composer_foot(&f, "send", None, cx)))); }
        d
    }
    fn composer(&self, f: &Entity<Field>, name: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let on = f.read(cx).focus.is_focused(window);
        let h = f.read(cx).focus.clone();
        let _ = name;
        col().w_full().rounded(px(12.)).border_1().border_color(if on { c.water } else { c.line2 }).bg(c.card).cursor_text().on_mouse_down(MouseButton::Left, move |_, w, cx| { w.focus(&h, cx); cx.stop_propagation(); }).child(div().px(px(13.)).pt(px(11.)).pb(px(6.)).min_h(px(48.)).child(f.clone()))
    }
    fn composer_foot(&self, f: &Entity<Field>, name: &'static str, parent: Option<Id>, cx: &mut Context<Self>) -> Div {
        let has = !f.read(cx).is_empty();
        row().px(px(8.)).pb(px(8.)).child(tools(f, name, cx)).child(div().flex_1()).when(parent.is_some(), |d| d.child(btn("reply-no", Look::Quiet).h(px(28.)).child(t("Cancel", "Thôi")).on_click(cx.listener(|be, _, w, cx| { if let Some(p) = &mut be.page && let Some((c, _)) = p.reply.take() { be.prefs.texts.remove(&format!("c.{c}")); } let f = be.focus.clone(); w.focus(&f, cx); cx.notify(); }))))
            .child(btn(name, Look::Main).h(px(28.)).when(!has, |d| d.opacity(0.45)).child(ic(Icon::PAPER_PLANE_TILT_FILL, 13.)).child(t("Send", "Gửi")).tooltip(tip(t("Send", "Gửi"), "Ctrl ↵")).on_click(cx.listener(move |be, _, w, cx| send_comment(be, parent, w, cx))))
    }
    fn comment(&self, x: &Comment, root: Id, edit: bool, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let (c, s, id) = (th(), self.s(), x.id);
        let u = x.user_id.and_then(|u| s.users.get(&u));
        let mine = x.user_id.is_some() && x.user_id == self.me();
        let (can_drop, now) = (mine || self.admin(), date::now());
        let writing = self.page.as_ref().and_then(|p| p.edit.as_ref()).filter(|e| e.0 == id).map(|e| e.1.clone());
        let more: SharedString = format!("cm-{id}").into();
        let react: SharedString = format!("cr-{id}").into();
        let (m2, r2, body) = (more.clone(), react.clone(), x.body.to_string());
        let head = row().h(px(24.)).gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).child(u.map_or(t("Someone who left", "Người đã rời nhóm").to_string(), |u| u.name.to_string()))).children(x.via.as_deref().map(by_agent)).child(div().id(id2("ct", id)).text_size(px(12.)).text_color(c.ink3).child(date::ago(x.created_at, now)).tooltip(tip(date::moment(x.created_at), ""))).when(x.edited_at.is_some(), |d| d.child(div().text_size(px(12.)).text_color(c.ink3).child(t("edited", "đã sửa")))).child(div().flex_1())
            .when(edit, |d| d.child(row().opacity(0.).group_hover("cm", |s| s.opacity(1.))
                .children(crate::emoji::recent(self).into_iter().filter(|k| crate::emoji::read_key(k).is_none_or(|i| s.emojis.contains_key(&i))).take(3).map(|k| { let k2 = k.clone(); row().id(SharedString::from(format!("q-{id}-{k}"))).justify_center().size(px(25.)).rounded(px(7.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(crate::emoji::glyph(&k, 16.)).on_click(cx.listener(move |be, _, w, cx| flip(be, id, &k2, w, cx))) }))
                .child(icon_btn(react.clone(), Icon::SMILEY, t("React", "Thả cảm xúc"), "").size(px(25.)).child(spot(react)).on_click(cx.listener(move |be, _, w, cx| react_to(be, r2.clone(), id, w, cx))))
                .child(icon_btn(id2("re", id), Icon::ARROW_BEND_DOWN_LEFT, t("Reply", "Trả lời"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| reply_to(be, root, w, cx))))
                .child(icon_btn(more.clone(), Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").size(px(25.)).child(spot(more)).on_click(cx.listener(move |be, _, w, cx| {
                    let body = body.clone();
                    menu::open(be, Spot::Named(m2.clone()), None, Rc::new(move |_, _| {
                        let b = body.clone();
                        let mut v = vec![icon_item(Icon::COPY, t("Copy text", "Chép nội dung"), move |be, _, cx| be.copy(b.clone(), t("Copied", "Đã chép"), cx))];
                        if mine { v.push(icon_item(Icon::PENCIL_SIMPLE, t("Edit", "Sửa"), move |be, w, cx| if let Some(x) = be.s().comments.get(&id).cloned() { edit_comment(be, &x, w, cx); })); }
                        if can_drop { v.push(icon_item(Icon::TRASH, t("Delete", "Xóa"), move |be, w, cx| drop_comment(be, id, w, cx)).bad()); }
                        v
                    }), w, cx);
                })))));
        let mut b = col().flex_1().min_w_0().gap(px(4.)).child(head);
        b = match writing {
            Some(f) => b.child(self.composer(&f, "et", window, cx).child(row().px(px(8.)).pb(px(8.)).child(tools(&f, "etools", cx)).child(div().flex_1()).child(btn("edit-no", Look::Quiet).h(px(28.)).child(t("Cancel", "Thôi")).on_click(cx.listener(|be, _, w, cx| { if let Some(p) = &mut be.page { p.edit = None; } let f = be.focus.clone(); w.focus(&f, cx); cx.notify(); }))).child(btn("edit-ok", Look::Main).h(px(28.)).child(t("Save", "Lưu")).on_click(cx.listener(|be, _, w, cx| keep_edit(be, w, cx)))))),
            None => {
                let tick: Option<crate::view::Tick> = mine.then(|| Rc::new(move |be: &mut Be, line: usize, w: &mut Window, cx: &mut Context<Be>| if let Some(x) = be.s().comments.get(&id).cloned() && let Some(n) = md::toggle_task(&x.body, line) { let s = act::edit_comment(&x, &n); be.quiet(s, w, cx); }) as crate::view::Tick);
                b.child(self.prose(&x.body, Prose { name: format!("c{id}"), size: 13.5, tick, find: None }, cx)).children(self.cards(&md::links(&x.body), cx))
            }
        };
        if !x.reactions.is_empty() { b = b.child(self.reactions(format!("c{id}"), &x.reactions, edit, cx, move |be, e, w, cx| if let Some(x) = be.s().comments.get(&id).cloned() { let s = act::react(&be.e.store, &x, e); be.quiet(s, w, cx); }).pt(px(3.))); }
        row().id(id2("cm", id)).group("cm").items_start().gap(px(10.)).px(px(13.)).py(px(10.)).child(avatar(u.map(|u| &**u), 26.)).child(b)
    }
    // ---- the column on the right
    fn props(&self, i: &Issue, edit: bool, cx: &mut Context<Self>) -> Div {
        let (c, s, id) = (th(), self.s(), i.id);
        type P = fn(&mut Be, Spot, On, &mut Window, &mut Context<Be>);
        let line_of = |key: &'static str, name: &'static str, f: Option<P>, off: bool, body: AnyElement, cx: &mut Context<Self>| {
            row().items_start().gap(px(6.)).child(div().flex_none().w(px(78.)).pt(px(6.)).text_size(px(12.5)).text_color(c.ink3).child(name))
                .child(row().id(key).relative().flex_1().min_w_0().min_h(px(31.)).px(px(8.)).rounded(px(7.)).gap(px(7.)).when(off, |d| d.text_color(c.ink3)).when_some(f.filter(|_| edit), |d, f| d.cursor_pointer().hover(move |s| s.bg(c.bg3)).on_click(cx.listener(move |be, _, w, cx| f(be, Spot::Named(key.into()), On::Issues(vec![id]), w, cx)))).child(spot(key)).child(body))
        };
        let st = s.statuses.get(&i.status_id);
        let u = i.assignee_id.and_then(|u| s.users.get(&u));
        let ls: Vec<_> = i.label_ids.iter().filter_map(|l| s.labels.get(l)).collect();
        let p = i.project_id.and_then(|p| s.projects.get(&p));
        let m = i.milestone_id.and_then(|m| s.milestones.get(&m));
        let k = i.cycle_id.and_then(|m| s.cycles.get(&m));
        let two = |a: AnyElement, b: String| row().min_w_0().gap(px(7.)).child(a).child(line(b)).into_any_element();
        let today = date::today();
        let over = !s.kind_of(i).open();
        let mut d = col().flex_none().w(px(276.)).pt(px(26.)).pr(px(22.)).pb(px(60.)).gap(px(2.))
            .child(line_of("p-status", t("Status", "Trạng thái"), Some(menu::status), false, two(status_at(s, &i, 15.), st.map_or(String::new(), |x| x.name.to_string())), cx))
            .child(line_of("p-priority", t("Priority", "Ưu tiên"), Some(menu::priority), i.priority == 0, two(priority_glyph(i.priority, 14.), query::priority_name(i.priority).into()), cx))
            .child(line_of("p-assignee", t("Assignee", "Người làm"), Some(menu::assignee), u.is_none(), two(avatar(u.map(|u| &**u), 20.).into_any_element(), u.map_or(t("No one yet", "Chưa có ai").into(), |u| u.name.to_string())), cx))
            .child(line_of("p-labels", t("Labels", "Nhãn"), Some(menu::labels), ls.is_empty(), if ls.is_empty() { div().child(t("Add", "Thêm")).into_any_element() } else { row().flex_wrap().gap(px(4.)).py(px(5.)).children(ls.iter().map(|l| label_pill(l, 21.))).into_any_element() }, cx))
            .child(line_of("p-due", t("Due date", "Hạn"), Some(menu::due), i.due_date.is_none(), due_chip(i, over, &today).map_or_else(|| div().child(t("None", "Chưa đặt")).into_any_element(), |x| x.into_any_element()), cx))
            .child(line_of("p-project", "Project", Some(menu::project), p.is_none(), p.map_or_else(|| div().child(t("None", "Chưa có")).into_any_element(), |p| two(crate::emoji::glyph(&p.icon, 16.).into_any_element(), p.name.to_string())), cx));
        if p.is_some() || m.is_some() { d = d.child(line_of("p-ms", "Milestone", Some(menu::project), m.is_none(), m.map_or_else(|| div().child(t("None", "Chưa có")).into_any_element(), |m| two(ic(Icon::FLAG_BANNER, 14.).into_any_element(), m.name.to_string())), cx)); }
        d = d.child(line_of("p-cycle", "Cycle", Some(menu::cycle), k.is_none(), k.map_or_else(|| div().child(t("Not planned", "Chưa xếp")).into_any_element(), |k| two(ic(Icon::ARROWS_CLOCKWISE, 14.).into_any_element(), k.title())), cx))
            .child(line_of("p-est", t("Estimate", "Ước lượng"), Some(menu::estimate), i.estimate.is_none(), div().child(i.estimate.map_or(t("None", "Chưa có").into(), menu::points)).into_any_element(), cx))
            .child(line_of("p-parent", t("Part of", "Việc cha"), Some(|be, at, on, w, cx| { if let On::Issues(v) = on { let id = v[0]; let not = menu::below(be, id); let has = be.s().issues.get(&id).is_some_and(|i| i.parent_id.is_some()); menu::issue(be, at, t("Part of which issue?", "Thuộc việc nào?"), not, has.then_some(t("Stand alone", "Tách riêng")), move |be, p, w, cx| if let Some(s) = act::update(&be.e.store, &[id], |_| json!({"parentId": p})) { be.act(s, w, cx); }, w, cx); } }), i.parent_id.is_none(), i.parent_id.and_then(|p| s.issues.get(&p)).map_or_else(|| div().child(t("Nothing", "Không có")).into_any_element(), |x| two(status_at(s, &x, 14.), x.title.to_string())), cx));
        // Relations, from both sides.
        let mut rel: Vec<(&'static str, Icon, Hsla, Id, std::sync::Arc<Issue>)> = vec![];
        for r in s.relations.values() {
            let (o, out) = if r.issue_id == id { (r.related_id, true) } else if r.related_id == id { (r.issue_id, false) } else { continue };
            let Some(x) = s.issues.get(&o).filter(|x| x.trashed_at.is_none()) else { continue };
            let open = s.kind_of(x).open();
            let (n, i, k) = match (r.kind, out) { (RelationType::Blocks, true) => (t("Blocks", "Chặn"), Icon::PROHIBIT_INSET, c.warn), (RelationType::Blocks, false) => (t("Blocked by", "Bị chặn bởi"), Icon::PROHIBIT_INSET, if open { c.bad } else { c.ink3 }), (RelationType::Related, _) => (t("Related", "Liên quan"), Icon::ARROWS_MERGE, c.ink3), (RelationType::Duplicate, true) => (t("Duplicate of", "Trùng với"), Icon::COPY, c.ink3), (RelationType::Duplicate, false) => (t("Duplicated by", "Bị trùng bởi"), Icon::COPY, c.ink3) };
            rel.push((n, i, k, r.id, x.clone()));
        }
        rel.sort_by(|a, b| a.0.cmp(b.0).then(a.4.number.cmp(&b.4.number)));
        let mut r = col().pt(px(14.)).gap(px(2.));
        let mut last = "";
        for (n, i, k, rid, x) in rel {
            if n != last { r = r.child(row().pt(px(6.)).pb(px(2.)).gap(px(6.)).text_size(px(12.)).text_color(k).child(ic(i, 13.)).child(n)); last = n; }
            let o = x.id;
            r = r.child(row().id(id2("rel", rid)).group("rel").h(px(29.)).gap(px(7.)).px(px(8.)).rounded(px(7.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(status_at(s, &x, 14.)).child(line(x.title.to_string()).flex_1().when(!s.kind_of(&x).open(), |d| d.text_color(c.ink3).line_through()))
                .when(edit, |d| d.child(div().opacity(0.).group_hover("rel", |s| s.opacity(1.)).child(icon_btn(id2("rx", rid), Icon::X, t("Remove", "Bỏ"), "").size(px(22.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); let s = act::delete("relation", rid); be.act(s, w, cx); }))))).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Issue(o), w, cx))));
        }
        if edit { r = r.child(row().pt(px(6.)).pl(px(6.)).child(self.link_btn("add-rel", Icon::PLUS, t("Relate to an issue", "Liên kết issue")).child(spot("add-rel")).on_click(cx.listener(move |be, _, w, cx| relate(be, id, w, cx))))); }
        let maker = i.created_by.and_then(|u| s.users.get(&u)).map(|u| u.name.to_string());
        let now = date::now();
        let fact = |a: &'static str, b: String| row().gap(px(6.)).text_size(px(12.)).text_color(c.ink3).child(div().w(px(78.)).flex_none().child(a)).child(line(b));
        let mut foot = col().mt(px(14.)).pt(px(12.)).gap(px(5.)).border_t_1().border_color(c.line).child(fact(t("Created", "Tạo"), format!("{}{}", maker.map_or(String::new(), |m| m + ", "), date::ago(i.created_at, now)))).child(fact(t("Changed", "Cập nhật"), date::ago(i.updated_at, now)));
        if let Some(x) = i.completed_at { foot = foot.child(fact(t("Finished", "Xong"), date::moment(x))); }
        let fs: Vec<_> = i.subscriber_ids.iter().filter_map(|u| s.users.get(u).cloned()).collect();
        if !fs.is_empty() { foot = foot.child(row().gap(px(6.)).text_size(px(12.)).text_color(c.ink3).child(div().w(px(78.)).flex_none().child(t("Following", "Theo dõi"))).child(faces(&fs, 18., 6))); }
        d.child(r).child(foot)
    }
}
#[derive(Default, Clone)]
pub struct Preview { pub title: String, pub site: String, pub image: bool }
fn relate(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, Spot::Named("add-rel".into()), None, Rc::new(move |_, _| {
        [(t("Blocks…", "Chặn…"), Icon::PROHIBIT_INSET, RelationType::Blocks, false), (t("Is blocked by…", "Bị chặn bởi…"), Icon::PROHIBIT_INSET, RelationType::Blocks, true), (t("Related to…", "Liên quan tới…"), Icon::ARROWS_MERGE, RelationType::Related, false), (t("Is a duplicate of…", "Trùng với…"), Icon::COPY, RelationType::Duplicate, false)].map(|(n, i, k, back)| icon_item(i, n, move |be, w, cx| {
            menu::issue(be, Spot::Named("add-rel".into()), n, vec![id], None, move |be, x, w, cx| if let Some(x) = x { let (a, b) = if back { (x, id) } else { (id, x) }; let s = act::relate(&be.e.store, a, b, k); be.act(s, w, cx); }, w, cx);
        }).more()).into()
    }), w, cx);
}
/// Opens the picker for a comment.
/// Beside a name: the agent that did it for this person.
pub fn by_agent(name: &str) -> Div { let c = th(); row().flex_none().gap(px(3.)).px(px(6.)).h(px(18.)).rounded_full().bg(c.bg3).text_size(px(11.5)).text_color(c.ink2).child(ic(Icon::ROBOT, 12.)).child(line(name.to_string()).max_w(px(150.))) }
fn react_to(be: &mut Be, at: SharedString, id: Id, w: &mut Window, cx: &mut Context<Be>) { crate::emoji::open(be, Spot::Named(at), true, w, cx, move |be, p, w, cx| flip(be, id, &p.key(), w, cx)); }
fn flip(be: &mut Be, id: Id, e: &str, w: &mut Window, cx: &mut Context<Be>) { if let Some(x) = be.s().comments.get(&id).cloned() { let s = act::react(&be.e.store, &x, e); be.quiet(s, w, cx); } }
fn new_sub(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let f = be.field(Kind::Line, t("Title of the sub-issue, then Enter", "Tên việc con, rồi Enter"), w, cx);
    let sub = cx.subscribe_in(&f, w, |be, f, e, w, cx| {
        let close = |be: &mut Be, w: &mut Window, cx: &mut Context<Be>| { if let Some(p) = &mut be.page { p.sub = None; } let f = be.focus.clone(); w.focus(&f, cx); cx.notify(); };
        match e {
            FieldEvent::Submit => {
                let s = f.read(cx).trimmed().to_string();
                if s.is_empty() { return close(be, w, cx); }
                let Some(i) = be.page.as_ref().and_then(|p| be.s().issues.get(&p.id)).cloned() else { return };
                let (_, step) = act::create(&be.e.store, &s, json!({"parentId": i.id, "projectId": i.project_id, "milestoneId": i.milestone_id, "cycleId": i.cycle_id}), "", &[]);
                be.quiet(step, w, cx);
                f.update(cx, |f, cx| f.set("", cx));
            }
            FieldEvent::Escape => close(be, w, cx),
            FieldEvent::Blur if f.read(cx).is_empty() => { if let Some(p) = &mut be.page { p.sub = None; } cx.notify(); }
            _ => {}
        }
    });
    let h = f.read(cx).focus.clone();
    if let Some(p) = &mut be.page { p.sub = Some(f); p.subs.push(sub); }
    w.focus(&h, cx);
    cx.notify();
}
pub fn history(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    be.show(Dialog::History { issue: id, list: None, at: 0 }, cx);
    be.ask(w, cx, move |h| h.get(&format!("history/{id}")), move |be, r, w, cx| match r {
        Ok(v) => { let l = v.as_array().map(|a| a.iter().map(|x| (x["at"].as_i64().unwrap_or(0), x["userId"].as_str().and_then(Id::parse), x["doc"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default(); if let Some(Dialog::History { list, .. }) = &mut be.dialog { *list = Some(l); } }
        Err(e) => { be.close_dialog(w, cx); be.bad(e.text(), cx); }
    });
}
pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    let Some(id) = be.page.as_ref().map(|p| p.id) else { return false };
    match name {
        "e" => open_desc(be, w, cx),
        "m" | "r" => if let Some(p) = &be.page { let f = p.comment.read(cx).focus.clone(); w.focus(&f, cx); be.scroll.scroll_to_bottom(); cx.notify(); },
        "escape" => { if be.can_go().0 { be.go_back(w, cx); } else { be.go(Route::All, w, cx); } }
        "t" => if let Some(p) = &be.page { let f = p.title.read(cx).focus.clone(); w.focus(&f, cx); },
        "shift-s" => new_sub(be, w, cx),
        "down" | "j" => { let o = be.scroll.offset(); be.scroll.set_offset(point(o.x, (o.y - px(60.)).max(-be.scroll.max_offset().y))); cx.notify(); }
        "up" | "k" => { let o = be.scroll.offset(); be.scroll.set_offset(point(o.x, (o.y + px(60.)).min(px(0.)))); cx.notify(); }
        _ => { let at = match name { "s" => "p-status", "p" => "p-priority", "a" => "p-assignee", "l" => "p-labels", "d" | "shift-d" => "p-due", "shift-p" => "p-project", "shift-c" => "p-cycle", "shift-e" => "p-est", _ => "more" }; return issue_key(be, name, vec![id], Spot::Named(at.into()), w, cx); }
    }
    true
}
