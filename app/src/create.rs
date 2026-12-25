//! The form for a new issue.

use std::{collections::HashMap, rc::Rc};

use raftmates_core::{act, md, query, *};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, field::*, icons::Icon, issue::tools, issues::{due_chip, id2}, media, menu::{self, On, Spot, item}, theme::*, ui::*};

pub struct Draft { pub issue: Issue, pub title: Entity<Field>, pub body: Entity<Field>, pub files: Vec<Id>, pub more: bool, plain: bool, warn: bool, _subs: Vec<Subscription> }
impl Draft {
    pub fn patch(&mut self, v: &Value) {
        let (Ok(Value::Object(mut m)), Some(p)) = (serde_json::to_value(&self.issue), v.as_object()) else { return };
        m.extend(p.clone());
        if let Ok(i) = serde_json::from_value(Value::Object(m)) { self.issue = i; }
    }
}
/// The properties that a new issue starts with; the rest is worked out when it is made.
const FIELDS: [&str; 9] = ["statusId", "priority", "assigneeId", "labelIds", "projectId", "milestoneId", "cycleId", "estimate", "dueDate"];
fn values(i: &Issue) -> serde_json::Map<String, Value> { let mut m = serde_json::to_value(i).ok().and_then(|v| v.as_object().cloned()).unwrap_or_default(); m.retain(|k, _| FIELDS.contains(&k.as_str()) || k == "parentId"); m }

pub fn open(be: &mut Be, base: Value, w: &mut Window, cx: &mut Context<Be>) {
    if !be.can() { return be.bad(t("You can look, but not change things. Ask an admin for a member seat.", "Bạn chỉ có quyền xem. Hãy nhờ quản trị đổi vai trò nếu cần."), cx); }
    let Some(st) = act::default_status(&be.e.store, &[StatusType::Backlog, StatusType::Todo, StatusType::Triage]) else { return };
    let plain = base.as_object().is_none_or(|o| o.is_empty());
    let blank: Issue = serde_json::from_value(json!({"id": Id::new(), "number": 0, "title": "", "statusId": st, "priority": 0, "assigneeId": null, "labelIds": [], "projectId": null, "milestoneId": null, "cycleId": null, "parentId": null, "estimate": null, "dueDate": null, "sort": "", "createdBy": be.me(), "createdAt": 0, "updatedAt": 0, "startedAt": null, "completedAt": null, "canceledAt": null, "trashedAt": null, "cycleAddedAt": null, "subscriberIds": [], "hasDesc": false, "commentCount": 0, "fileCount": 0})).expect("a whole issue");
    let title = be.field(Kind::Text, t("What needs doing?", "Cần làm gì?"), w, cx);
    title.update(cx, |f, _| (f.size, f.lead, f.weight, f.max, f.lines) = (19., 27., FontWeight::BOLD, MAX_TITLE, false));
    let body = be.editor(t("Add details, pictures, videos or links. Type / for blocks.", "Thêm chi tiết, ảnh, video hoặc link. Gõ / để chèn khối."), w, cx);
    let subs = vec![
        cx.subscribe_in(&title, w, |be, f, e, w, cx| match e {
            FieldEvent::Submit => if f.read(cx).strong { make(be, w, cx) } else if let Some(d) = &be.draft { let f = d.body.read(cx).focus.clone(); w.focus(&f, cx); },
            FieldEvent::Change => if let Some(d) = &mut be.draft { d.warn = false; cx.notify(); }, FieldEvent::Escape => shut(be, w, cx),
            FieldEvent::Down => if let Some(d) = &be.draft { let f = d.body.read(cx).focus.clone(); w.focus(&f, cx); },
            FieldEvent::Paste(c) => { let l = media::from_clipboard(c); let b = be.draft.as_ref().map(|d| d.body.clone()); be.send_files(l, None, b, true, w, cx); }
            _ => {}
        }),
        cx.subscribe_in(&body, w, |be, f, e, w, cx| match e { FieldEvent::Submit => make(be, w, cx), FieldEvent::Escape => shut(be, w, cx), FieldEvent::Paste(c) => { let l = media::from_clipboard(c); be.send_files(l, None, Some(f.clone()), true, w, cx); } FieldEvent::Up => if let Some(d) = &be.draft { let f = d.title.read(cx).focus.clone(); w.focus(&f, cx); }, _ => {} }),
    ];
    let mut d = Draft { issue: blank, title: title.clone(), body: body.clone(), files: vec![], more: be.prefs.again, plain, warn: false, _subs: subs };
    d.patch(&base);
    if let Some(m) = d.issue.milestone_id && d.issue.project_id.is_none() { d.issue.project_id = be.s().milestones.get(&m).map(|m| m.project_id); }
    if plain && let Some(v) = be.prefs.draft.take() {
        // What a draft pointed to may be gone by now.
        d.patch(&v["fields"]);
        let s = be.s();
        let i = &mut d.issue;
        if !s.statuses.contains_key(&i.status_id) { i.status_id = st; }
        i.assignee_id = i.assignee_id.filter(|x| s.users.contains_key(x)); i.project_id = i.project_id.filter(|x| s.projects.contains_key(x)); i.milestone_id = i.milestone_id.filter(|x| s.milestones.contains_key(x)); i.cycle_id = i.cycle_id.filter(|x| s.cycles.contains_key(x)); i.label_ids.retain(|x| s.labels.contains_key(x));
        title.update(cx, |f, cx| f.set(v["title"].as_str().unwrap_or(""), cx));
        body.update(cx, |f, cx| f.set(v["body"].as_str().unwrap_or(""), cx));
    }
    be.menus.clear();
    let f = title.read(cx).focus.clone();
    be.draft = Some(d);
    w.focus(&f, cx);
    cx.notify();
}
/// Keeps what was typed for the next time.
pub fn keep(be: &mut Be, cx: &mut Context<Be>) {
    let Some(d) = &be.draft else { return };
    if !d.plain { return; }
    let (a, b) = (d.title.read(cx).text().to_string(), d.body.read(cx).text().to_string());
    be.prefs.draft = (!a.trim().is_empty() || !b.trim().is_empty()).then(|| json!({"title": a, "body": b, "fields": values(&d.issue)}));
    be.save_prefs();
}
fn shut(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    keep(be, cx);
    let kept = be.prefs.draft.is_some() && be.draft.as_ref().is_some_and(|d| d.plain);
    be.draft = None;
    let f = be.focus.clone(); w.focus(&f, cx);
    if kept { be.say(t("Kept as a draft", "Đã giữ lại bản nháp"), cx); }
    cx.notify();
}
fn make(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(d) = &mut be.draft else { return };
    let title = d.title.read(cx).text().split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() { d.warn = true; let f = d.title.read(cx).focus.clone(); w.focus(&f, cx); return cx.notify(); }
    if be.media.jobs.iter().any(|j| j.tell.part() >= 0. && be.media.busy() && !matches!(j.stage, media::Stage::Bad(_))) { return be.say(t("A file is still on its way. Wait a moment.", "File đang tải lên, chờ một chút nhé."), cx); }
    let body = d.body.read(cx).text().trim_end().to_string();
    let mut files = md::files(&body);
    files.extend(d.files.iter().copied().filter(|f| !md::files(&body).contains(f)));
    let (more, plain, fields) = (d.more, d.plain, Value::Object(values(&d.issue)));
    let (id, step) = act::create(&be.e.store, &title, fields, &body, &files);
    be.quiet(step, w, cx);
    if plain { be.prefs.draft = None; be.save_prefs(); }
    be.list.at = Some(id);
    if more {
        if let Some(d) = &mut be.draft { d.files.clear(); d.title.update(cx, |f, cx| f.set("", cx)); d.body.update(cx, |f, cx| f.set("", cx)); let f = d.title.read(cx).focus.clone(); w.focus(&f, cx); }
        be.say(t("Created", "Đã tạo"), cx);
    } else {
        be.draft = None;
        let f = be.focus.clone(); w.focus(&f, cx);
        let s = text::truncate(&title, 48);
        be.toast_open(t(format!("Created “{s}”"), format!("Đã tạo “{s}”")), id, cx);
    }
    cx.notify();
}
pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool { match name { "escape" => shut(be, w, cx), "ctrl-enter" => make(be, w, cx), _ => return false } true }

/// A row of buttons that shows and changes the properties of an issue.
pub fn props(be: &Be, i: &Issue, cx: &mut Context<Be>) -> Div {
    let (c, s) = (th(), be.s());
    type P = fn(&mut Be, Spot, On, &mut Window, &mut Context<Be>);
    let mut d = row().flex_wrap().gap(px(6.));
    let mut add = |k: &'static str, on: bool, sign: Option<AnyElement>, words: String, f: P| { d = std::mem::replace(&mut d, div()).child(chip(k, on).child(spot(k)).children(sign).child(line(words)).on_click(cx.listener(move |be, _, w, cx| f(be, Spot::Named(k.into()), On::Draft, w, cx)))); };
    let small = |i: Icon| Some(div().text_color(c.ink3).child(ic(i, 13.)).into_any_element());
    let u = i.assignee_id.and_then(|u| s.users.get(&u));
    add("n-status", true, Some(status_at(s, &i, 14.)), s.statuses.get(&i.status_id).map_or(String::new(), |x| x.name.to_string()), menu::status);
    add("n-prio", i.priority > 0, Some(priority_glyph(i.priority, 13.)), if i.priority > 0 { query::priority_name(i.priority).into() } else { t("Priority", "Ưu tiên").into() }, menu::priority);
    add("n-who", u.is_some(), Some(avatar(u.map(|u| &**u), 17.).into_any_element()), u.map_or(t("Assignee", "Người làm").into(), |u| u.name.to_string()), menu::assignee);
    let ls: Vec<_> = i.label_ids.iter().filter_map(|l| s.labels.get(l)).collect();
    add("n-label", !ls.is_empty(), if ls.is_empty() { small(Icon::TAG) } else { Some(row().gap(px(2.)).children(ls.iter().take(3).map(|l| dot(hex(&l.color), 8.))).into_any_element()) }, if ls.is_empty() { t("Labels", "Nhãn").into() } else { ls.iter().map(|l| l.name.to_string()).collect::<Vec<_>>().join(", ") }, menu::labels);
    let p = i.project_id.and_then(|p| s.projects.get(&p));
    let m = i.milestone_id.and_then(|p| s.milestones.get(&p));
    add("n-proj", p.is_some(), p.map(|p| crate::emoji::glyph(&p.icon, 15.).into_any_element()).or_else(|| small(Icon::FOLDER)), p.map_or("Project".into(), |p| m.map_or(p.name.to_string(), |m| format!("{} › {}", p.name, m.name))), menu::project);
    let k = i.cycle_id.and_then(|p| s.cycles.get(&p));
    add("n-cycle", k.is_some(), small(Icon::ARROWS_CLOCKWISE), k.map_or("Cycle".into(), |k| k.title()), menu::cycle);
    add("n-due", i.due_date.is_some(), small(Icon::CALENDAR_BLANK), i.due_date.as_ref().map_or(t("Due date", "Hạn").into(), |d| date::near(d, &date::today())), menu::due);
    add("n-est", i.estimate.is_some(), small(Icon::HOURGLASS_MEDIUM), i.estimate.map_or(t("Estimate", "Ước lượng").into(), menu::points), menu::estimate);
    let _ = due_chip;
    d
}
impl Be {
    pub fn draft_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = th();
        let d = self.draft.as_ref()?;
        let parent = d.issue.parent_id.and_then(|p| self.s().issues.get(&p)).cloned();
        let has = !query::templates(self.s()).is_empty();
        let (more, warn) = (d.more, d.warn);
        let (title, body, issue, files) = (d.title.clone(), d.body.clone(), d.issue.clone(), d.files.clone());
        let mut top = row().px(px(18.)).pt(px(13.)).gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).text_color(c.ink2).child(t("New issue", "Issue mới")));
        if let Some(p) = parent { top = top.child(row().gap(px(5.)).h(px(24.)).px(px(8.)).rounded(px(7.)).bg(c.bg3).text_size(px(12.)).child(t("Part of", "Việc con của")).child(line(p.title.to_string()).max_w(px(260.)).font_weight(FontWeight::MEDIUM)).child(div().id("no-parent").cursor_pointer().child(ic(Icon::X, 11.)).on_click(cx.listener(|be, _, _, cx| { if let Some(d) = &mut be.draft { d.issue.parent_id = None; } cx.notify(); })))); }
        top = top.child(div().flex_1()).when(has, |d| d.child(btn("template", Look::Quiet).relative().h(px(27.)).child(spot("template")).child(t("Use a template", "Dùng mẫu")).child(ic(Icon::CARET_DOWN, 11.)).on_click(cx.listener(templates)))).child(icon_btn("draft-x", Icon::X, t("Close", "Đóng"), "Esc").on_click(cx.listener(|be, _, w, cx| shut(be, w, cx))));
        let loose: Vec<Id> = files.into_iter().filter(|f| !md::files(body.read(cx).text()).contains(f)).collect();
        let sheet = sheet().w(px(720.)).max_h(relative(0.86)).child(top)
            .child(div().id("draft-body").flex_1().min_h_0().overflow_y_scroll().px(px(18.)).pt(px(10.)).pb(px(12.)).child(col().gap(px(6.)).child(title).when(warn, |d| d.child(div().text_size(px(12.5)).text_color(c.bad).child(t("Give it a short title first", "Đặt một tiêu đề ngắn trước nhé"))))
                .child(div().min_h(px(120.)).child(body.clone())).children(self.jobs_view(None, true, cx)).when(!loose.is_empty(), |d| d.child(row().flex_wrap().gap(px(8.)).children(loose.iter().map(|f| self.file_view(*f, "", &[], media::Fit::Tile, cx)))))))
            .child(col().flex_none().px(px(18.)).pb(px(12.)).gap(px(9.)).child(tools(&body, "nt", cx)).child(props(self, &issue, cx)))
            .child(row().flex_none().px(px(18.)).py(px(12.)).gap(px(9.)).border_t_1().border_color(c.line).child(toggle("again", more).on_click(cx.listener(|be, _, _, cx| { if let Some(d) = &mut be.draft { d.more = !d.more; be.prefs.again = d.more; } cx.notify(); }))).child(div().text_color(c.ink2).child(t("Create another", "Tạo tiếp"))).child(div().flex_1())
                .child(btn("discard", Look::Quiet).child(t("Discard", "Bỏ")).on_click(cx.listener(|be, _, w, cx| { be.prefs.draft = None; be.draft = None; be.save_prefs(); let f = be.focus.clone(); w.focus(&f, cx); cx.notify(); })))
                .child(btn("make-it", Look::Main).child(t("Create issue", "Tạo issue")).tooltip(tip(t("Create issue", "Tạo issue"), "Ctrl ↵")).on_click(cx.listener(|be, _, w, cx| make(be, w, cx)))));
        Some(crate::dialogs::over("draft", sheet, window, cx.listener(|be, _: &MouseDownEvent, w, cx| shut(be, w, cx))).on_drop(cx.listener(|be, p: &ExternalPaths, w, cx| { let b = be.draft.as_ref().map(|d| d.body.clone()); be.send_files(p.paths().iter().cloned().map(media::From::Path).collect(), None, b, true, w, cx); })).into_any_element()).map(|e| deferred(e).with_priority(2).into_any_element())
    }
}
fn templates(be: &mut Be, _: &ClickEvent, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, Spot::Named("template".into()), None, Rc::new(|be, _| query::templates(be.s()).into_iter().map(|x| { let x2 = x.clone(); item(menu::Sign::Icon(Icon::FILE_TEXT, th().ink3), x.name.to_string(), move |be, w, cx| {
        let Some(d) = &mut be.draft else { return };
        let v: HashMap<_, _> = x2.props.iter().filter(|(k, v)| !v.is_null() && FIELDS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
        d.patch(&json!(v));
        if !x2.title.is_empty() { d.title.update(cx, |f, cx| f.set(x2.title.to_string(), cx)); }
        if let Some(b) = &x2.body { d.body.update(cx, |f, cx| f.set(b.to_string(), cx)); }
        let f = d.title.read(cx).focus.clone(); w.focus(&f, cx);
    }) }).collect()), w, cx);
    let _ = id2;
}
