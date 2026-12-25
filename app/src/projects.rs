//! Projects: work that leads to one result, with milestones on the way, short updates, and one calendar for all of them.

use std::{collections::HashMap, sync::Arc};

use raftmates_core::{act, query::{self, Progress}, *};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, dialogs::{Form, Of, confirm, save, wrong}, field::*, icons::Icon, issues::id2, menu::{self, Spot, icon_item}, raft::{Scene, river}, shell::*, theme::*, ui::*, view::Prose};

#[derive(Clone, Copy, PartialEq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Tab { #[default] Overview, Issues, Docs }
pub fn status_name(p: ProjectStatus) -> &'static str { match p { ProjectStatus::Planned => t("Planned", "Dự định"), ProjectStatus::Active => t("Active", "Đang chạy"), ProjectStatus::Paused => t("Paused", "Tạm dừng"), ProjectStatus::Done => t("Done", "Xong"), ProjectStatus::Canceled => t("Canceled", "Bỏ") } }
fn status_color(p: ProjectStatus) -> Hsla { rgb(match p { ProjectStatus::Planned => 0x8b9a97, ProjectStatus::Active => 0xe0900c, ProjectStatus::Paused => 0x6a6ff0, ProjectStatus::Done => 0x1d9a6c, ProjectStatus::Canceled => 0xa3aeac }).into() }
pub fn health_name(h: Health) -> &'static str { match h { Health::On => t("On track", "Đúng hướng"), Health::Risk => t("At risk", "Có rủi ro"), Health::Off => t("Off track", "Chệch hướng") } }
fn health_color(h: Health) -> Hsla { let c = th(); match h { Health::On => c.good, Health::Risk => c.gold, Health::Off => c.bad } }
pub const ICONS: &[&str] = &["🚣", "🎮", "🐟", "🏝️", "⚓", "🛠️", "🎨", "🧱", "🧭", "📦", "🎬", "📣", "🔬", "🧪", "🗺️", "🎵", "🧵", "🌱", "🏠", "💡", "🚀", "🔥", "🐛", "📚", "🧊", "🪵", "🐙", "☀️"];
/// How far each project and milestone is.
fn stats(s: &store::Store) -> HashMap<Id, Progress> {
    let mut by: HashMap<Id, Vec<Arc<Issue>>> = HashMap::new();
    for i in s.issues.values().filter(|i| i.trashed_at.is_none()) { for k in [i.project_id, i.milestone_id].into_iter().flatten() { by.entry(k).or_default().push(i.clone()); } }
    by.into_iter().map(|(k, l)| (k, query::progress(&l, s))).collect()
}
fn milestones(s: &store::Store, p: Id) -> Vec<Arc<Milestone>> { query::milestones(s).into_iter().filter(|m| m.project_id == p).collect() }

pub fn project_form(be: &mut Be, p: Option<Arc<Project>>, w: &mut Window, cx: &mut Context<Be>) {
    let n = be.s().projects.len();
    let id = p.as_ref().map(|p| p.id);
    let was = p.as_ref().map(|p| p.status);
    let people: Vec<(String, String)> = std::iter::once((String::new(), t("No one", "Chưa có").to_string())).chain(query::people(be.s(), false).into_iter().map(|u| (u.id.to_string(), u.name.to_string()))).collect();
    let status: Vec<(String, String)> = [ProjectStatus::Planned, ProjectStatus::Active, ProjectStatus::Paused, ProjectStatus::Done, ProjectStatus::Canceled].into_iter().map(|x| (json!(x).as_str().unwrap_or("").to_string(), status_name(x).to_string())).collect();
    let lead = match &p { Some(p) => p.lead_id, None => be.me() };
    Form::new(if id.is_some() { t("Edit project", "Sửa project") } else { t("New project", "Project mới") }, if id.is_some() { t("Save", "Lưu") } else { t("Create", "Tạo") }, move |be, mut m, w, cx| {
        let name = m["name"].as_str().unwrap_or("").to_string();
        if name.is_empty() { return wrong(be, t("Give the project a name", "Đặt tên cho project"), cx); }
        if let (Some(a), Some(b)) = (m["startDate"].as_str(), m["targetDate"].as_str()) && b < a { return wrong(be, lang::error("dates", ""), cx); }
        if m["leadId"] == json!("") { m["leadId"] = Value::Null; }
        match id {
            Some(id) => { let landed = m["status"] == json!("done") && was != Some(ProjectStatus::Done); let s = act::set("project", id, Value::Object(m)); save(be, s, w, cx, move |be, w, cx| if landed { be.cheer(true, w, cx); }); }
            None => { m.insert("sort".into(), json!(act::end(be.s().projects.values().map(|p| &p.sort)))); let (id, s) = act::add("project", Value::Object(m), json!({"health": null, "createdAt": date::now(), "archivedAt": null})); save(be, s, w, cx, move |be, w, cx| be.go(Route::Project(id), w, cx)); }
        }
    }).text(be, "name", t("Name", "Tên"), p.as_ref().map_or("", |p| &p.name), Kind::Line, "", w, cx)
        .with("icon", t("Picture", "Biểu tượng"), Of::Emoji(p.as_ref().map_or(ICONS[n % ICONS.len()].into(), |p| p.icon.to_string()), ICONS))
        .with("color", t("Colour", "Màu"), Of::Color(p.as_ref().map_or(PALETTE[n * 5 % PALETTE.len()].into(), |p| p.color.to_string())))
        .text(be, "summary", t("What is it for?", "Để làm gì?"), p.as_ref().map_or("", |p| &p.summary), Kind::Text, "", w, cx)
        .with("status", t("Status", "Trạng thái"), Of::Pick(p.as_ref().map_or("active".into(), |p| json!(p.status).as_str().unwrap_or("").into()), status))
        .with("leadId", t("Lead", "Người phụ trách"), Of::Pick(lead.map_or(String::new(), |l| l.to_string()), people))
        .with("startDate", t("Start", "Bắt đầu"), Of::Day(p.as_ref().and_then(|p| p.start_date.clone()), true)).with("targetDate", t("Target", "Đích"), Of::Day(p.as_ref().and_then(|p| p.target_date.clone()), true))
        .open(be, w, cx);
}
fn milestone_form(be: &mut Be, p: Id, m: Option<Arc<Milestone>>, w: &mut Window, cx: &mut Context<Be>) {
    let id = m.as_ref().map(|m| m.id);
    Form::new(if id.is_some() { t("Edit milestone", "Sửa milestone") } else { t("New milestone", "Milestone mới") }, t("Save", "Lưu"), move |be, mut m, w, cx| {
        if m["name"].as_str().unwrap_or("").is_empty() { return wrong(be, t("Give it a name", "Đặt tên đã nhé"), cx); }
        let s = match id { Some(id) => act::set("milestone", id, Value::Object(m)), None => { m.insert("projectId".into(), json!(p)); m.insert("sort".into(), json!(act::end(be.s().milestones.values().filter(|x| x.project_id == p).map(|x| &x.sort)))); act::add("milestone", Value::Object(m), json!({})).1 } };
        save(be, s, w, cx, |_, _, _| {});
    }).text(be, "name", t("Name", "Tên"), m.as_ref().map_or("", |m| &m.name), Kind::Line, t("Such as: first playable version", "Ví dụ: bản chơi thử đầu tiên"), w, cx)
        .text(be, "description", t("What is true when it is reached?", "Tới đó thì có được gì?"), m.as_ref().map_or("", |m| &m.description), Kind::Text, "", w, cx)
        .with("targetDate", t("Target", "Đích"), Of::Day(m.as_ref().and_then(|m| m.target_date.clone()), true)).open(be, w, cx);
}
fn update_form(be: &mut Be, p: Id, w: &mut Window, cx: &mut Context<Be>) {
    let now = be.s().projects.get(&p).and_then(|p| p.health).unwrap_or(Health::On);
    let list = [Health::On, Health::Risk, Health::Off].into_iter().map(|h| (json!(h).as_str().unwrap_or("").to_string(), health_name(h).to_string())).collect();
    Form::new(t("How is it going?", "Tình hình sao rồi?"), t("Post", "Đăng"), move |be, m, w, cx| {
        let body = m["body"].as_str().unwrap_or("").to_string();
        if body.is_empty() { return wrong(be, t("Write a line or two", "Viết một hai dòng nhé"), cx); }
        let (_, mut s) = act::add("projectUpdate", json!({"projectId": p, "health": m["health"], "body": body}), json!({"userId": be.me(), "at": date::now()}));
        s.patches.push(store::Patch::set("project", p, json!({"health": m["health"]})));
        save(be, s, w, cx, |_, _, _| {});
    }).with("health", t("Health", "Sức khỏe"), Of::Pick(json!(now).as_str().unwrap_or("on").into(), list)).text(be, "body", t("What moved, what is in the way?", "Đã tiến tới đâu, đang vướng gì?"), "", Kind::Markdown, "", w, cx).open(be, w, cx);
}

impl Be {
    fn turn_to(&mut self, id: Id, t: Tab) { self.tab = t; self.prefs.tabs.insert(id, t); self.save_prefs(); }
    pub fn projects(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let all = query::projects(self.s());
        let time = self.prefs.shut.contains("projects-time");
        let old = self.prefs.shut.contains("projects-old");
        let tools = row().gap(px(8.)).when(!all.is_empty(), |d| d.child(segment("p-kind").child(segment_item("p-cards", !time).child(ic(Icon::SQUARES_FOUR, 14.)).child(t("Cards", "Thẻ")).on_click(flip("projects-time", false, cx))).child(segment_item("p-time", time).child(ic(Icon::ROAD_HORIZON, 14.)).child(t("Timeline", "Lịch trình")).on_click(flip("projects-time", true, cx)))))
            .when(self.can(), |d| d.child(btn("new-project", Look::Main).h(px(29.)).child(ic(Icon::PLUS_BOLD, 12.)).child(t("New project", "Project mới")).on_click(cx.listener(|be, _, w, cx| project_form(be, None, w, cx)))));
        let top = self.top(t("Projects", "Project"), tools, window, cx);
        if all.is_empty() { return col().size_full().child(top).child(empty(Scene::Island, t("Pick an island to sail to", "Chọn một hòn đảo để chèo tới"), t("A project gathers issues that lead to one result, with milestones along the way.", "Project gom các issue cùng dẫn tới một kết quả, có các milestone dọc đường.")).when(self.can(), |d| d.child(btn("first-project", Look::Main).child(t("New project", "Tạo project")).on_click(cx.listener(|be, _, w, cx| project_form(be, None, w, cx)))))); }
        let st = stats(self.s());
        let live: Vec<_> = all.iter().filter(|p| p.archived_at.is_none()).cloned().collect();
        if time { return col().size_full().child(top).child(self.roadmap(&live, &st, cx)); }
        let shown = if old { &all } else { &live };
        let hidden = all.len() - live.len();
        let o = self.scroll.offset();
        let grid = row().items_stretch().flex_wrap().gap(px(14.)).children(shown.iter().map(|p| glide(p.id, o, self.project_card(p, st.get(&p.id).copied(), &st, cx))));
        let page = self.page_col(1080.).pt(px(24.)).pb(px(60.)).gap(px(18.)).child(grid)
            .when(hidden > 0, |d| d.child(row().child(btn("old-ones", Look::Quiet).child(if old { t("Hide archived", "Ẩn project đã cất").to_string() } else { t(format!("Show {hidden} archived"), format!("Hiện {hidden} project đã cất")) }).on_click(flip("projects-old", !old, cx)))));
        let _ = c;
        col().size_full().child(top).child(scroller("projects", &self.scroll, page))
    }
    fn project_card(&self, p: &Arc<Project>, s: Option<Progress>, st: &HashMap<Id, Progress>, cx: &mut Context<Self>) -> Stateful<Div> {
        let (c, id, s) = (th(), p.id, s.unwrap_or_default());
        let k = hex(&p.color);
        let lead = p.lead_id.and_then(|u| self.s().users.get(&u));
        let ms = milestones(self.s(), id);
        let next = ms.iter().find(|m| st.get(&m.id).is_none_or(|x| x.done < x.total || x.total == 0));
        let today = date::today();
        col().id(id2("pc", id)).w(px(312.)).gap(px(11.)).p(px(16.)).rounded(px(14.)).border_1().border_color(c.line).bg(c.card).cursor_pointer().hover(move |s| s.border_color(k.opacity(0.7)).shadow_md()).when(p.archived_at.is_some(), |d| d.opacity(0.6)).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Project(id), w, cx)))
            .child(row().gap(px(11.)).child(row().flex_none().justify_center().size(px(40.)).rounded(px(11.)).bg(k.opacity(0.16)).child(crate::emoji::glyph(&p.icon, 24.))).child(col().flex_1().min_w_0().child(line(p.name.to_string()).font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(15.))).child(row().gap(px(6.)).text_size(px(12.)).text_color(c.ink3).child(dot(status_color(p.status), 7.)).child(status_name(p.status)).when_some(p.health, |d, h| d.child("·").child(dot(health_color(h), 7.)).child(health_name(h))))).child(avatar(lead.map(|u| &**u), 24.)))
            .child(div().h(px(40.)).text_color(c.ink2).line_clamp(2).child(p.summary.to_string()))
            .child(row().gap(px(9.)).child(meter(s.part(), k, 6.).flex_1()).child(div().flex_none().text_size(px(12.)).text_color(c.ink2).child(format!("{}/{}", s.done, s.total))))
            .child(row().h(px(18.)).gap(px(6.)).text_size(px(12.)).text_color(c.ink3).when_some(next, |d, m| d.child(ic(Icon::FLAG_BANNER, 13.)).child(line(m.name.to_string()))).child(div().flex_1()).when_some(p.target_date.clone(), |d, x| { let late = x < today && !matches!(p.status, ProjectStatus::Done | ProjectStatus::Canceled); d.child(row().flex_none().gap(px(4.)).when(late, |d| d.text_color(c.bad)).child(ic(Icon::FLAG_CHECKERED, 13.)).child(date::near(&x, &today))) }))
    }
    pub fn project(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(p) = self.s().projects.get(&id).cloned() else { return div() };
        let st = stats(self.s());
        let s = st.get(&id).copied().unwrap_or_default();
        let k = hex(&p.color);
        let fav = self.s().favorites.values().any(|f| f.target_id == id);
        let tab = self.tab;
        let docs = query::pages(self.s(), None, Some(id)).iter().map(|p| query::under(self.s(), p.id).len()).sum::<usize>();
        let title = row().min_w_0().gap(px(6.)).child(crate::emoji::icon_of("project", id, &p.icon, 19., 28., self.can(), cx)).child(line(p.name.to_string())).child(div().w(px(70.)).child(meter(s.part(), k, 5.))).child(div().flex_none().text_size(px(12.)).text_color(c.ink3).font_weight(FontWeight::MEDIUM).child(format!("{}%", s.percent())));
        let tools = row().gap(px(6.)).child(segment("p-tab").child(segment_item("t-plan", tab == Tab::Overview).child(t("Plan", "Kế hoạch")).on_click(cx.listener(move |be, _, _, cx| { be.turn_to(id, Tab::Overview); be.scroll = ScrollHandle::new(); cx.notify(); }))).child(segment_item("t-issues", tab == Tab::Issues).relative().child(spot("t-issues")).child("Issue").child(count(s.total)).on_click(cx.listener(move |be, _, _, cx| { be.turn_to(id, Tab::Issues); be.list = Default::default(); cx.notify(); }))).child(segment_item("t-docs", tab == Tab::Docs).child(t("Documents", "Tài liệu")).when(docs > 0, |d| d.child(count(docs))).on_click(cx.listener(move |be, _, _, cx| { be.turn_to(id, Tab::Docs); be.scroll = ScrollHandle::new(); cx.notify(); }))))
            .child(icon_btn("p-chat", Icon::CHATS_CIRCLE, t("Chat about this project", "Chat của project này"), "").child(spot("p-chat")).on_click(cx.listener(move |be, _, w, cx| crate::chat::of_project(be, id, w, cx))))
            .child(icon_btn("fav", if fav { Icon::STAR_FILL } else { Icon::STAR }, if fav { t("Remove from favourites", "Bỏ khỏi yêu thích") } else { t("Add to favourites", "Thêm vào yêu thích") }, "").when(fav, |d| d.text_color(c.gold)).on_click(cx.listener(move |be, _, w, cx| { let s = act::favorite(&be.e.store, FavKind::Project, id); be.quiet(s, w, cx); })))
            .when(self.can(), |d| d.child(icon_btn("more", Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").child(spot("more")).on_click(cx.listener(move |be, _, w, cx| project_menu(be, id, w, cx)))));
        let top = self.top(title, tools, window, cx);
        if tab == Tab::Issues { return col().size_full().child(top).child(self.issues_view(window, cx)); }
        if tab == Tab::Docs { return col().size_full().child(top).child(self.project_docs(id, cx)); }
        let edit = self.can();
        let today = date::today();
        let time = match (&p.start_date, &p.target_date) { (Some(a), Some(b)) if b >= a => Some(((date::between(a, &today) + 1) as f32 / (date::between(a, b) + 1) as f32).clamp(0., 1.)), _ => None };
        let doing = if s.total > 0 { s.started as f32 / s.total as f32 } else { 0. };
        let lead = p.lead_id.and_then(|u| self.s().users.get(&u).cloned());
        let bit = |i: Icon, x: String| row().gap(px(5.)).child(ic(i, 14.)).child(x);
        let mut d = self.page_col(860.).pt(px(26.)).pb(px(70.));
        d = d.child(row().gap(px(15.)).child(row().flex_none().justify_center().size(px(58.)).rounded(px(16.)).bg(k.opacity(0.16)).child(crate::emoji::icon_of("project", id, &p.icon, 34., 58., self.can(), cx))).child(col().min_w_0().flex_1().child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(24.)).line_height(px(32.)).child(p.name.to_string()))
            .child(row().flex_wrap().gap(px(14.)).text_size(px(13.)).text_color(c.ink2).child(row().gap(px(6.)).child(dot(status_color(p.status), 8.)).child(status_name(p.status))).when_some(p.health, |d, h| d.child(row().gap(px(6.)).child(dot(health_color(h), 8.)).child(health_name(h)))).when_some(lead, |d, u| d.child(row().gap(px(6.)).child(avatar(Some(&u), 18.)).child(u.name.to_string())))
                .when_some(p.start_date.clone(), |d, x| d.child(bit(Icon::CALENDAR_BLANK, date::show(&x)))).when_some(p.target_date.clone(), |d, x| d.child(bit(Icon::FLAG_CHECKERED, date::show(&x)))))));
        if !p.summary.is_empty() { d = d.child(div().pt(px(16.)).text_size(px(14.5)).line_height(px(23.)).text_color(c.ink2).child(p.summary.to_string())); }
        d = d.child(div().pt(px(20.)).child(river(s.part(), doing, time, false))).child(div().pt(px(7.)).text_size(px(12.5)).text_color(c.ink3).child(if s.total == 0 { t("No issues yet. Add the first one in the Issue tab.", "Chưa có issue nào. Thêm cái đầu tiên ở tab Issue nhé.").to_string() } else { t(format!("{} of {} done, {} under way", s.done, s.total, s.started), format!("Xong {} trên {}, đang làm {}", s.done, s.total, s.started)) }));
        // Milestones.
        let ms = milestones(self.s(), id);
        let title = |s: &'static str| row().pt(px(32.)).pb(px(8.)).gap(px(8.)).child(div().flex_1().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(16.)).child(s));
        d = d.child(title("Milestone").when(edit, |d| d.child(btn("new-ms", Look::Quiet).h(px(28.)).child(ic(Icon::PLUS, 13.)).child(t("Add", "Thêm")).on_click(cx.listener(move |be, _, w, cx| milestone_form(be, id, None, w, cx))))));
        if ms.is_empty() { d = d.child(div().text_color(c.ink3).child(t("Milestones split the project into stages, such as a first playable version.", "Milestone chia project thành từng chặng, ví dụ bản chơi thử đầu tiên."))); }
        let (n, o) = (ms.len(), self.scroll.offset());
        for (at, m) in ms.iter().enumerate() {
            let x = st.get(&m.id).copied().unwrap_or_default();
            let (mid, full) = (m.id, x.total > 0 && x.done == x.total);
            let late = !full && m.target_date.as_ref().is_some_and(|d| **d < *today);
            let body = row().id(id2("ms", mid)).group("ms").items_start().gap(px(13.))
                // The rope from flag to flag.
                .child(col().flex_none().items_center().w(px(22.)).self_stretch().child(row().justify_center().size(px(22.)).rounded_full().border_2().border_color(k).when(full, |d| d.bg(k).text_color(on(k)).child(ic(Icon::CHECK_BOLD, 11.)))).when(at + 1 < n, |d| d.child(div().flex_1().w(px(2.)).min_h(px(18.)).bg(k.opacity(if full { 0.9 } else { 0.25 })))))
                .child(col().flex_1().min_w_0().pb(px(20.)).gap(px(4.)).child(row().min_h(px(24.)).gap(px(8.)).child(div().min_w_0().font_weight(FontWeight::SEMIBOLD).child(m.name.to_string())).when_some(m.target_date.clone(), |d, x| d.child(div().flex_none().text_size(px(12.)).text_color(if late { c.bad } else { c.ink3 }).child(date::near(&x, &today)))).child(div().flex_1())
                    .when(edit, |d| d.child(row().opacity(0.).group_hover("ms", |s| s.opacity(1.))
                        .child(icon_btn(id2("ma", mid), Icon::PLUS, t("New issue here", "Tạo issue ở đây"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| crate::create::open(be, json!({"projectId": id, "milestoneId": mid}), w, cx))))
                        .when(at > 0, |d| d.child(icon_btn(id2("mu", mid), Icon::CARET_UP, t("Up", "Lên"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| shift(be, id, at, -1, w, cx))))).when(at + 1 < n, |d| d.child(icon_btn(id2("md", mid), Icon::CARET_DOWN, t("Down", "Xuống"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| shift(be, id, at, 1, w, cx)))))
                        .child(icon_btn(id2("me", mid), Icon::PENCIL_SIMPLE, t("Edit", "Sửa"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| { let m = be.s().milestones.get(&mid).cloned(); milestone_form(be, id, m, w, cx); })))
                        .child(icon_btn(id2("mx", mid), Icon::TRASH, t("Delete", "Xóa"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| confirm(be, t("Delete this milestone?", "Xóa milestone này?"), t("Its issues stay in the project.", "Issue của nó vẫn ở trong project."), t("Delete", "Xóa"), w, cx, move |be, w, cx| { let s = act::delete("milestone", mid); be.act(s, w, cx); })))))))
                    .when(!m.description.is_empty(), |d| d.child(div().text_color(c.ink2).child(m.description.to_string()))).child(row().gap(px(9.)).child(meter(x.part(), k, 5.).max_w(px(320.)).flex_1()).child(div().text_size(px(12.)).text_color(c.ink3).child(format!("{}/{}", x.done, x.total)))));
            d = d.child(glide(mid, o, body));
        }
        // Updates.
        d = d.child(title(t("Updates", "Cập nhật")).when(edit, |d| d.child(btn("new-up", Look::Quiet).h(px(28.)).child(ic(Icon::PENCIL_LINE, 13.)).child(t("Write one", "Viết cập nhật")).on_click(cx.listener(move |be, _, w, cx| update_form(be, id, w, cx))))));
        let mut ups: Vec<_> = self.s().updates.values().filter(|u| u.project_id == id).cloned().collect();
        ups.sort_by_key(|u| (-u.at, u.id));
        if ups.is_empty() { d = d.child(div().text_color(c.ink3).child(t("A short note now and then tells everyone how it is going.", "Thỉnh thoảng một dòng ngắn để cả nhóm biết tình hình."))); }
        let now = date::now();
        for u in ups {
            let (uid, who) = (u.id, self.s().users.get(&u.user_id).cloned());
            let mine = Some(u.user_id) == self.me() || self.admin();
            d = d.child(col().id(id2("up", uid)).group("up").mb(px(10.)).p(px(14.)).gap(px(8.)).rounded(px(12.)).border_1().border_color(c.line)
                .child(row().gap(px(8.)).child(avatar(who.as_deref(), 22.)).child(div().font_weight(FontWeight::SEMIBOLD).child(who.as_ref().map_or(String::new(), |u| u.name.to_string()))).child(row().gap(px(5.)).px(px(8.)).h(px(21.)).rounded_full().bg(health_color(u.health).opacity(0.15)).text_size(px(12.)).child(dot(health_color(u.health), 7.)).child(health_name(u.health))).child(div().text_size(px(12.)).text_color(c.ink3).child(date::ago(u.at, now))).child(div().flex_1())
                    .when(mine, |d| d.child(div().opacity(0.).group_hover("up", |s| s.opacity(1.)).child(icon_btn(id2("ux", uid), Icon::TRASH, t("Delete", "Xóa"), "").size(px(24.)).on_click(cx.listener(move |be, _, w, cx| { let s = act::delete("projectUpdate", uid); be.quiet(s, w, cx); }))))))
                .child(self.prose(&u.body, Prose { name: format!("u{uid}"), size: 13.5, tick: None, find: None }, cx)));
        }
        col().size_full().child(top).child(scroller("project", &self.scroll, d))
    }
    /// Every project on one calendar, milestones as flags.
    fn roadmap(&mut self, l: &[Arc<Project>], st: &HashMap<Id, Progress>, cx: &mut Context<Self>) -> Div {
        const DAY: f32 = 5.2;
        const NAME: f32 = 210.;
        let c = th();
        let today = date::today();
        let all: Vec<_> = l.iter().map(|p| (p.clone(), milestones(self.s(), p.id))).collect();
        let (from, days) = span(&all, &today);
        let x = |d: &str| date::between(&from, d) as f32 * DAY;
        let (now_x, wide) = (x(&today), days as f32 * DAY);
        // Starts near today.
        if self.scroll.offset().x == px(0.) && self.ghost.is_none() && !self.kept.contains(&Id::WS) { self.kept.insert(Id::WS); self.scroll.set_offset(point(px(-(now_x - 200.).max(0.)), px(0.))); }
        let mut head = div().relative().h(px(34.)).w(px(wide));
        let (mut y, mut m) = { let mut p = from.split('-').map(|x| x.parse::<i64>().unwrap_or(1)); (p.next().unwrap_or(2026), p.next().unwrap_or(1)) };
        let mut lines = vec![];
        for n in 0..90 {
            let d = format!("{y:04}-{m:02}-01");
            let at = x(&d);
            if at > wide { break; }
            head = head.child(div().absolute().left(px(at + 6.)).top(px(9.)).text_size(px(12.)).text_color(c.ink3).child(if n == 0 || m == 1 { date::month_name(y, m) } else { t(date::month_name(y, m).split(' ').next().unwrap_or("").to_string(), format!("Tháng {m}")) }));
            lines.push(at);
            (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
        }
        let mut body = col().relative().w(px(wide)).children(lines.iter().map(|a| div().absolute().top_0().bottom_0().left(px(*a)).w(px(1.)).bg(c.line)));
        let mut names = col().flex_none().w(px(NAME)).border_r_1().border_color(c.line).bg(c.bg).child(div().h(px(34.)).border_b_1().border_color(c.line));
        for (p, ms) in &all {
            let id = p.id;
            let k = hex(&p.color);
            let s = st.get(&id).copied().unwrap_or_default();
            names = names.child(row().id(id2("rn", id)).h(px(52.)).px(px(14.)).gap(px(9.)).cursor_pointer().hover(move |s| s.bg(c.bg2)).child(crate::emoji::glyph(&p.icon, 19.)).child(col().min_w_0().child(line(p.name.to_string()).font_weight(FontWeight::MEDIUM)).child(div().text_size(px(11.5)).text_color(c.ink3).child(format!("{} · {}%", status_name(p.status), s.percent())))).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Project(id), w, cx))));
            let mut r = div().relative().h(px(52.)).w_full();
            if let Some((a, b)) = reach(p, ms) {
                let (l, w) = (x(&a), (x(&b) - x(&a) + DAY).max(16.));
                r = r.child(div().id(id2("rb", id)).absolute().left(px(l)).top(px(15.)).w(px(w)).h(px(22.)).rounded_full().bg(k.opacity(0.22)).overflow_hidden().cursor_pointer().tooltip(tip(format!("{} · {} → {} · {}/{}", p.name, date::show(&a), date::show(&b), s.done, s.total), "")).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Project(id), w, cx))).child(div().h_full().w(relative(s.part())).bg(k).rounded_full()));
                for m in ms { if let Some(d) = &m.target_date { let done = st.get(&m.id).is_some_and(|x| x.total > 0 && x.done == x.total); r = r.child(row().id(id2("rm", m.id)).absolute().left(px(x(d) - 7.)).top(px(5.)).size(px(17.)).justify_center().text_color(if done { c.good } else { c.ink }).child(ic(if done { Icon::FLAG_FILL } else { Icon::FLAG_BANNER }, 16.)).tooltip(tip(format!("{} · {}", m.name, date::show(d)), ""))); } }
            } else { r = r.child(div().absolute().left(px(now_x + 12.)).top(px(16.)).text_size(px(12.)).text_color(c.ink3).child(t("No dates yet", "Chưa đặt ngày"))); }
            body = body.child(r);
        }
        body = body.child(div().absolute().top_0().bottom_0().left(px(now_x)).w(px(2.)).bg(c.hot));
        col().flex_1().min_h_0().child(div().id("road-y").flex_1().min_h_0().overflow_y_scroll().child(row().items_stretch().min_h_full().child(names).child(div().id("road").flex_1().min_w_0().flex().flex_col().overflow_x_scroll().track_scroll(&self.scroll).child(col().flex_1().flex_none().min_h_full().w(px(wide)).child(head.border_b_1().border_color(c.line)).child(body.flex_1())))))
    }
}
fn flip(key: &'static str, on: bool, cx: &mut Context<Be>) -> Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static> { let be = cx.weak_entity(); Box::new(move |_, _, cx| { let _ = be.update(cx, |be, cx| { if on { be.prefs.shut.insert(key.into()); } else { be.prefs.shut.remove(key); } be.save_prefs(); cx.notify(); }); }) }
/// From when to when a project goes: its own dates, or those of its milestones.
fn reach(p: &Project, ms: &[Arc<Milestone>]) -> Option<(Day, Day)> {
    let mut d: Vec<Day> = ms.iter().filter_map(|m| m.target_date.clone()).chain(p.start_date.clone()).chain(p.target_date.clone()).collect();
    d.sort();
    let (a, b) = match (&p.start_date, &p.target_date) { (Some(a), Some(b)) => (a.clone(), b.clone()), _ => (d.first()?.clone(), d.last()?.clone()) };
    Some(if b < a { (b, a) } else { (a, b) })
}
/// The first day of the calendar and how many days it has.
fn span(l: &[(Arc<Project>, Vec<Arc<Milestone>>)], today: &str) -> (String, i64) {
    let mut a: Day = today.into();
    let mut b = a.clone();
    for (p, m) in l { if let Some((x, y)) = reach(p, m) { a = a.min(x); b = b.max(y); } }
    let from = format!("{}-01", &date::add(&a, -21)[..7]);
    let days = (date::between(&from, &b) + 45).clamp(240, 2000);
    (from, days)
}
pub fn meter(part: f32, k: Hsla, high: f32) -> Div { div().h(px(high)).rounded_full().bg(th().bg3).overflow_hidden().child(div().h_full().rounded_full().bg(k).w(relative(part.clamp(0., 1.)))) }
fn shift(be: &mut Be, p: Id, at: usize, by: i32, w: &mut Window, cx: &mut Context<Be>) {
    let mut l = milestones(be.s(), p);
    let m = l.remove(at);
    let to = (at as i32 + by).clamp(0, l.len() as i32) as usize;
    let sort = match rank::many(to.checked_sub(1).map(|i| &*l[i].sort), l.get(to).map(|m| &*m.sort), 1) { Some(k) if !k.is_empty() => k[0].clone(), _ => return };
    let s = act::set("milestone", m.id, json!({"sort": sort}));
    be.quiet(s, w, cx);
}
fn project_menu(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, Spot::Named("more".into()), None, std::rc::Rc::new(move |be, _| {
        let Some(p) = be.s().projects.get(&id).cloned() else { return vec![] };
        let (old, name) = (p.archived_at.is_some(), p.name.to_string());
        let mut v = vec![icon_item(Icon::PENCIL_SIMPLE, t("Edit", "Sửa"), move |be, w, cx| project_form(be, Some(p.clone()), w, cx)),
            icon_item(if old { Icon::ARROW_COUNTER_CLOCKWISE } else { Icon::STACK }, if old { t("Bring back", "Lấy lại") } else { t("Put away", "Cất đi") }, move |be, w, cx| { let mut s = act::set("project", id, json!({"archived": !old})); s.patches = vec![store::Patch::set("project", id, json!({"archivedAt": (!old).then(date::now)}))]; be.quiet(s, w, cx); be.say(if old { t("Brought back", "Đã lấy lại") } else { t("Put away. Find it under archived projects.", "Đã cất. Tìm lại trong phần project đã cất.") }, cx); })];
        if be.admin() { v.push(icon_item(Icon::TRASH, t("Delete", "Xóa"), move |be, w, cx| confirm(be, t("Delete this project?", "Xóa project này?"), t(format!("The milestones and updates of {name} are deleted. Its issues stay."), format!("Milestone và cập nhật của {name} sẽ bị xóa. Issue vẫn còn.")), t("Delete", "Xóa"), w, cx, move |be, w, cx| { be.go(Route::Projects, w, cx); let s = act::delete("project", id); be.quiet(s, w, cx); })).bad()); }
        v
    }), w, cx);
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use super::*;
    fn p(a: Option<&str>, b: Option<&str>) -> Arc<Project> { serde_json::from_value::<Project>(json!({"id": Id::new(), "name": "x", "summary": "", "icon": "🚣", "color": "#ff6b35", "status": "active", "leadId": null, "startDate": a, "targetDate": b, "sort": "a", "health": null, "createdAt": 1, "archivedAt": null})).unwrap().into() }
    fn m(d: Option<&str>) -> Arc<Milestone> { Milestone { id: Id::new(), project_id: Id::new(), name: "".into(), description: "".into(), target_date: d.map(Into::into), sort: "a".into() }.into() }
    #[test]
    fn dates_of_a_project() {
        let r = |a, b, l: &[Option<&str>]| reach(&p(a, b), &l.iter().map(|d| m(*d)).collect::<Vec<_>>()).map(|(a, b)| format!("{a} {b}"));
        assert_eq!(r(Some("2026-01-01"), Some("2026-02-01"), &[]).unwrap(), "2026-01-01 2026-02-01");
        assert_eq!(r(None, None, &[Some("2026-03-05"), None, Some("2026-01-09")]).unwrap(), "2026-01-09 2026-03-05");
        assert_eq!(r(Some("2026-05-01"), None, &[Some("2026-01-09")]).unwrap(), "2026-01-09 2026-05-01");
        assert!(r(None, None, &[None]).is_none());
        let (a, n) = span(&[(p(Some("2025-11-10"), Some("2027-02-01")), vec![])], "2026-12-24");
        assert_eq!((a.as_str(), n), ("2025-10-01", date::between("2025-10-01", "2027-02-01") + 45));
        assert_eq!(span(&[], "2026-12-24"), ("2026-12-01".into(), 240));
    }
}
