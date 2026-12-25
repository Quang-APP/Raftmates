//! My work, and the inbox.

use std::sync::Arc;

use raftmates_core::{act, query, *};
use gpui::{prelude::*, *};
use serde_json::json;

use crate::{app::*, icons::Icon, issues::{facts, id2}, raft::{Scene, river}, sea::{self, View}, shell::*, theme::*, ui::*};

/// What needs me now, in the order I should look at it.
pub fn sections(s: &store::Store, today: &str) -> Vec<(&'static str, &'static str, Vec<Arc<Issue>>)> {
    let blocked = query::blocked(s);
    let mut left: Vec<Arc<Issue>> = s.issues.values().filter(|i| i.assignee_id.is_some() && i.assignee_id == s.me && i.trashed_at.is_none() && s.kind_of(i).open()).cloned().collect();
    left.sort_by(query::order(SortBy::Priority));
    let (week, cur) = (date::add(today, 7), query::current_cycle(s, today).map(|c| c.id));
    let mut take = |f: &dyn Fn(&Issue) -> bool| { let (a, b): (Vec<_>, Vec<_>) = std::mem::take(&mut left).into_iter().partition(|i| f(i)); left = b; a };
    vec![
        ("late", t("Due now", "Đến hạn"), take(&|i| i.due_date.as_deref().is_some_and(|d| d <= today))),
        ("doing", t("In progress", "Đang làm"), take(&|i| s.kind_of(i) == StatusType::Started)),
        ("wait", t("Waiting on something else", "Đang chờ việc khác"), take(&|i| blocked.contains(&i.id))),
        ("soon", t("Due this week", "Đến hạn tuần này"), take(&|i| i.due_date.as_deref().is_some_and(|d| *d <= *week))),
        ("next", t("Up next", "Làm tiếp theo"), take(&|i| matches!(i.priority, 1 | 2) || s.kind_of(i) == StatusType::Todo || i.cycle_id.is_some() && i.cycle_id == cur)),
        ("later", t("Later", "Để sau"), take(&|_| true)),
    ].into_iter().filter(|x| !x.2.is_empty()).collect()
}
pub fn note_text(n: &Notification) -> String {
    match n.kind {
        NoteKind::Assigned => t("assigned this to you", "đã giao việc này cho bạn").into(),
        NoteKind::Mention => if n.data.get("where").and_then(|v| v.as_str()) == Some("description") { t("mentioned you in the description", "đã nhắc bạn trong mô tả") } else if n.data.get("where").and_then(|v| v.as_str()) == Some("page") { t("mentioned you in a document", "đã nhắc bạn trong tài liệu") } else { t("mentioned you", "đã nhắc bạn") }.into(),
        NoteKind::Comment => match n.data.get("count").and_then(|v| v.as_i64()) { Some(k) if k > 1 => t(format!("left {k} comments"), format!("đã viết {k} bình luận")), _ => t("commented", "đã bình luận").into() },
        NoteKind::Status => { let s = n.data.get("name").and_then(|v| v.as_str()).unwrap_or(""); t(format!("moved it to {s}"), format!("đã chuyển sang {s}")) }
        NoteKind::Due => match n.data.get("dueDate").and_then(|v| v.as_str()) { Some(d) => t(format!("Due {}", date::show(d)), format!("Hạn {}", date::show(d))), None => t("Due soon", "Sắp đến hạn").into() },
        NoteKind::Chat => match n.data.get("why").and_then(|v| v.as_str()) { Some("reply") => t("answered you in the chat", "đã trả lời bạn trong chat"), Some("everyone") => t("called everyone in the chat", "đã gọi mọi người trong chat"), _ => t("mentioned you in the chat", "đã nhắc bạn trong chat") }.into(),
        NoteKind::Blocked => t("Nothing is blocking this any more", "Không còn gì chặn việc này nữa").into(),
    }
}
/// The greeting, written on a sea without a raft: that one is at home in the sidebar.
fn greeting(hello: String, words: String, late: bool) -> Div {
    let side = of(mood(), true).side;
    let v = View { horizon: 0.60, sun: 0.80, unit: 0.62, round: Corners::all(px(16.)), ..View::new(mood()) };
    div().relative().mt(px(18.)).mb(px(16.)).h(px(148.)).rounded(px(16.)).overflow_hidden()
        .child(sea::view(v).absolute().inset_0())
        .child(div().absolute().inset_0().rounded(px(16.)).bg(linear_gradient(90., linear_color_stop(side.opacity(0.86), 0.), linear_color_stop(side.opacity(0.), 0.72))))
        .child(col().absolute().inset_0().justify_center().px(px(26.)).gap(px(5.)).text_color(white()).child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(26.)).line_height(px(35.)).child(hello))
            .child(row().gap(px(8.)).text_size(px(14.)).when(late, |d| d.child(dot(rgb(0xff8d85).into(), 8.))).child(words)))
}
impl Be {
    pub fn home(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let today = date::today();
        let secs = sections(self.s(), &today);
        self.list.order = secs.iter().flat_map(|s| s.2.iter().map(|i| i.id)).collect();
        let f = facts(self.s());
        let me = self.s().my().map_or(String::new(), |u| u.name.split_whitespace().last().unwrap_or("").to_string());
        let hour = date::local(date::now()).hour;
        let hello = match hour { 0..=10 => t("Good morning", "Chào buổi sáng"), 11..=13 => t("Good day", "Chào buổi trưa"), 14..=17 => t("Good afternoon", "Chào buổi chiều"), _ => t("Good evening", "Chào buổi tối") };
        let (n, late) = (self.list.order.len(), secs.iter().find(|s| s.0 == "late").map_or(0, |s| s.2.len()));
        let words = if late > 0 { plural(late, "issue is due.", "issues are due.", "việc đang đến hạn.") } else if n > 0 { plural(n, "open issue, none of them late.", "open issues, none of them late.", "việc đang mở, không việc nào trễ.") } else { t("Nothing is assigned to you.", "Bạn chưa có việc nào.").into() };
        let mut p = self.page_col(1080.).pb(px(60.))
            .child(greeting(format!("{hello}, {me}"), words, late > 0)).children(self.strip(&today, cx));
        for (k, name, l) in &secs {
            let more = l.len().saturating_sub(40);
            p = p.child(row().pt(px(22.)).pb(px(7.)).gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(14.)).when(*k == "late", |d| d.text_color(c.bad)).child(*name)).child(count(l.len())))
                .child(self.rows_in_box(&l[..l.len().min(40)], &f, true, self.scroll.offset(), cx))
                .when(more > 0, |d| d.child(div().pt(px(6.)).text_color(c.ink3).child(t(format!("and {more} more"), format!("và {more} việc nữa")))));
        }
        if secs.is_empty() {
            p = p.child(empty(Scene::Island, t("The island is all yours", "Cả hòn đảo là của bạn"), t("Pick something up from the list, or start something new.", "Chọn một việc trong danh sách, hoặc tạo việc mới."))
                .child(row().gap(px(8.)).child(btn("see", Look::Plain).child(t("See all issues", "Xem mọi issue")).on_click(cx.listener(|be, _, w, cx| be.go(Route::All, w, cx)))).when(self.can(), |d| d.child(btn("make", Look::Main).child(ic(Icon::PLUS_BOLD, 13.)).child(t("New issue", "Tạo issue")).on_click(cx.listener(|be, _, w, cx| { let me = be.me(); crate::create::open(be, json!({"assigneeId": me}), w, cx); }))))));
        }
        col().size_full().child(self.top(t("My work", "Việc của mình"), div(), window, cx)).child(scroller("home", &self.scroll, p))
    }
    /// The cycle that runs now, as one line of river.
    fn strip(&self, today: &str, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let c = th();
        let k = query::current_cycle(self.s(), today)?;
        let l: Vec<_> = self.s().issues.values().filter(|i| i.cycle_id == Some(k.id)).cloned().collect();
        let p = query::progress(&l, self.s());
        let (total, day) = (date::between(&k.start_date, &k.end_date) + 1, date::between(&k.start_date, today) + 1);
        let left = total - day;
        let id = k.id;
        Some(col().id("strip").px(px(18.)).py(px(13.)).gap(px(2.)).rounded(px(13.)).border_1().border_color(c.line).bg(c.card).cursor_pointer().hover(move |s| s.border_color(c.line2).shadow_md()).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Cycle(id), w, cx)))
            .child(row().gap(px(9.)).child(div().font_weight(FontWeight::SEMIBOLD).child(k.title())).child(div().text_color(c.ink3).child(format!("{}/{} {}", p.done, p.total, t("done", "xong")))).child(div().flex_1()).child(div().text_color(c.ink3).child(if left > 0 { plural(left as usize, "day left", "days left", "ngày nữa") } else { t("last day", "ngày cuối").into() })))
            .child(river(p.part(), if p.total > 0 { p.started as f32 / p.total as f32 } else { 0. }, Some(day as f32 / total as f32), false)))
    }

    pub fn notes(&self) -> Vec<Arc<Notification>> {
        let me = self.me();
        let mut l: Vec<_> = self.s().notes.values().filter(|n| Some(n.user_id) == me && (self.s().issues.get(&n.issue_id).is_some_and(|i| i.trashed_at.is_none()) || self.s().pages.get(&n.issue_id).is_some_and(|p| p.trashed_at.is_none()) || self.s().rooms.contains_key(&n.issue_id)) && (self.inbox_all || n.read_at.is_none() || self.kept.contains(&n.id))).cloned().collect();
        l.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
        l
    }
    fn read(&mut self, id: Id, on: bool, cx: &mut Context<Self>) { self.kept.insert(id); self.e.step(act::read_notes(&[id], on)); cx.notify(); }
    pub fn inbox(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let l = self.notes();
        let unread: Vec<Id> = self.s().notes.values().filter(|n| n.read_at.is_none() && Some(n.user_id) == self.me()).map(|n| n.id).collect();
        self.list.order = l.iter().map(|n| n.id).collect();
        let seg = |all: bool, l: &'static str| segment_item(l, self.inbox_all == all).h(px(24.)).child(l).on_click(cx.listener(move |be, _, _, cx| { be.inbox_all = all; be.kept.clear(); cx.notify(); }));
        let tools = row().gap(px(8.)).child(segment("which").child(seg(false, t("Unread", "Chưa đọc"))).child(seg(true, t("All", "Tất cả")))).when(!unread.is_empty(), |d| { let u = unread.clone(); d.child(btn("read-all", Look::Quiet).h(px(28.)).child(ic(Icon::CHECK, 14.)).child(t("Mark all read", "Đọc hết")).on_click(cx.listener(move |be, _, _, cx| { be.kept.extend(u.iter().copied()); for x in u.chunks(400) { be.e.step(act::read_notes(x, true)); } cx.notify(); }))) });
        let top = self.top(t("Inbox", "Hộp thư"), tools, window, cx);
        if l.is_empty() { return col().size_full().child(top).child(empty(Scene::Bottle, t("No messages in bottles", "Không có thư trong chai nào"), t("You are up to date.", "Bạn đã xem hết rồi."))); }
        let now = date::now();
        let mut p = self.page_col(860.).py(px(14.)).gap(px(2.));
        for n in l {
            let (id, issue) = (n.id, n.issue_id);
            let u = n.actor_id.and_then(|u| self.s().users.get(&u)).cloned();
            let what = row().gap(px(7.)).min_w_0().text_size(px(12.5)).text_color(c.ink3);
            let what = match (self.s().issues.get(&issue), self.s().pages.get(&issue)) {
                (Some(i), _) => what.child(status_at(self.s(), i, 13.)).child(div().flex_none().font_family(MONO).text_size(px(11.)).child(self.e.store.issue_key(i))).child(line(i.title.to_string())),
                (_, Some(p)) => what.child(crate::doc::sign(p, 13.)).child(line(act::page_name(&p.title))),
                _ => match self.s().rooms.get(&issue) { Some(r) => what.child(crate::chat::sign(self, r).show(13.)).child(div().flex_none().child(raftmates_core::chat::title(self.s(), r))).when_some(n.data.get("snippet").and_then(|v| v.as_str()).filter(|s| !s.is_empty() && n.data.get("k").is_none_or(|k| k.is_null())), |d, s| d.child(line(s.to_string()))), None => what },
            };
            let new = n.read_at.is_none();
            p = p.child(row().id(id2("n", id)).group("note").relative().gap(px(11.)).px(px(12.)).py(px(9.)).rounded(px(10.)).cursor_pointer().when(self.list.at == Some(id), |d| d.bg(c.bg3)).when(self.list.at != Some(id), |d| d.hover(move |s| s.bg(c.bg2))).child(spot(format!("i-{id}")))
                .child(dot(if new { c.hot } else { transparent_black() }, 8.)).child(if u.is_some() { avatar(u.as_deref(), 30.) } else { row().justify_center().size(px(30.)).rounded_full().bg(c.bg3).text_color(c.ink2).child(ic(if n.kind == NoteKind::Due { Icon::CLOCK } else { Icon::BELL }, 16.)) })
                .child(col().flex_1().min_w_0().child(row().gap(px(5.)).min_w_0().when_some(u, |d, u| d.child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(u.name.to_string()))).child(line(note_text(&n)).when(!new, |d| d.text_color(c.ink2))))
                    .child(what))
                .child(div().flex_none().text_size(px(12.)).text_color(c.ink3).child(date::ago(n.at, now)))
                .child(row().opacity(0.).group_hover("note", |s| s.opacity(1.)).child(icon_btn(id2("nr", id), if new { Icon::CHECK } else { Icon::CIRCLE_FILL }, if new { t("Mark read", "Đánh dấu đã đọc") } else { t("Mark unread", "Đánh dấu chưa đọc") }, "U").on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); be.read(id, new, cx); }))).child(icon_btn(id2("nx", id), Icon::X, t("Remove", "Bỏ"), "Del").on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); let s = act::clear_notes(&[id]); be.act(s, w, cx); }))))
                .on_click(cx.listener(move |be, _, w, cx| { be.read(id, true, cx); open_note(be, id, issue, w, cx); })));
        }
        col().size_full().child(top).child(scroller("inbox", &self.scroll, p))
    }
}
/// The comment that a notification is about.
pub fn note_at(n: &Notification) -> Option<Id> { n.data.get("commentId").and_then(|v| v.as_str()).and_then(Id::parse) }
fn open_note(be: &mut Be, id: Id, about: Id, w: &mut Window, cx: &mut Context<Be>) {
    let to = be.s().notes.get(&id).and_then(|n| note_at(n));
    let at = be.s().notes.get(&id).filter(|n| n.kind == NoteKind::Chat).and_then(|n| Some((n.data.get("messageId")?.as_str().and_then(Id::parse)?, n.data.get("n")?.as_i64()?)));
    let r = be.place_of(about);
    be.go(r, w, cx);
    if let Some((m, n)) = at { crate::chat::jump(be, m, n, cx); }
    if let Some(c) = to { crate::issue::aim(be, c, cx); }
}
pub fn inbox_key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    match name {
        "enter" | "o" => if let Some(n) = be.list.at.and_then(|i| be.s().notes.get(&i)).cloned() { be.read(n.id, true, cx); open_note(be, n.id, n.issue_id, w, cx); },
        "u" => if let Some(n) = be.list.at.and_then(|i| be.s().notes.get(&i)).cloned() { be.read(n.id, n.read_at.is_none(), cx); },
        "delete" | "backspace" => if let Some(i) = be.list.at { let k = be.list.order.iter().position(|x| *x == i); let next = k.and_then(|k| be.list.order.get(k + 1).or(k.checked_sub(1).and_then(|k| be.list.order.get(k)))).copied(); be.list.at = next; let s = act::clear_notes(&[i]); be.act(s, w, cx); },
        "down" | "j" | "up" | "k" | "home" | "end" | "escape" | "pagedown" | "pageup" => return crate::issues::key(be, name, w, cx),
        _ => return false,
    }
    true
}
