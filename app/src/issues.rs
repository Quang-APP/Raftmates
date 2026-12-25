//! Lists and boards of issues: rows, cards, groups, filters, dragging, and what the keys do here.

use std::{collections::{HashMap, HashSet}, rc::Rc, sync::Arc};

use raftmates_core::{act, query::{self, Group, World}, *};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, icons::Icon, menu::{self, On, Spot, head, icon_item, item}, theme::*, ui::*};

pub const ROW: f32 = 40.0;
pub const CARD: f32 = 116.0;
const COL: f32 = 292.0;

#[derive(Default)]
pub struct Facts { pub kids: HashMap<Id, (usize, usize)>, pub blocked: HashSet<Id> }
#[derive(Clone)]
pub enum Line { Head(usize), One(usize, Arc<Issue>), Gap }
#[derive(Default)]
pub struct ListState {
    made: Option<(u64, String, String, Day)>,
    pub groups: Rc<Vec<Group>>,
    pub hidden: usize,
    pub facts: Rc<Facts>,
    pub order: Vec<Id>,
    pub at: Option<Id>,
    pub sel: HashSet<Id>,
    pub scroll: UniformListScrollHandle,
    pub cols: HashMap<String, UniformListScrollHandle>,
    pub side: ScrollHandle,
    pub moving: Vec<Id>,
}
/// Where the held cards would land.
#[derive(Clone, PartialEq, Debug)]
pub struct Drop { pub group: String, pub at: usize }
/// What is being dragged.
pub struct Held(pub Vec<Id>);
struct Ghost { be: WeakEntity<Be>, id: Id, n: usize, grab: Point<Pixels> }
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (c, n) = (th(), self.n);
        let Some(be) = self.be.upgrade() else { return div() };
        let b = be.read(cx);
        let Some(i) = b.s().issues.get(&self.id).cloned() else { return div() };
        let card = col().w(px(COL - 20.)).p(px(11.)).gap(px(5.)).rounded(px(10.)).border_1().border_color(c.water).bg(c.card).shadow_xl().font_family(SANS).text_size(px(13.)).text_color(c.ink)
            .child(div().font_family(MONO).text_size(px(11.)).text_color(c.ink3).child(b.e.store.issue_key(&i))).child(row().gap(px(7.)).child(status_at(b.s(), &i, 15.)).child(line(i.title.to_string()).font_weight(FontWeight::MEDIUM)));
        let _ = self.grab;
        div().relative().child(card.with_animation("lift", anim(FAST), |d, x| d.opacity(0.6 + 0.4 * x))).when(n > 1, |d| d.child(row().absolute().top(px(-8.)).right(px(-8.)).justify_center().size(px(22.)).rounded_full().bg(c.hot).text_color(c.on_hot).font_weight(FontWeight::BOLD).text_size(px(12.)).child(n.to_string())))
    }
}

pub struct View { pub key: String, pub scope: Vec<Filter>, pub base: Value, pub cfg: ViewConfig, pub default: ViewConfig }

pub fn field_name(f: FilterField) -> &'static str {
    match f {
        FilterField::Status => t("Status", "Trạng thái"), FilterField::StatusType => t("Kind of status", "Loại trạng thái"), FilterField::Assignee => t("Assignee", "Người làm"), FilterField::Priority => t("Priority", "Độ ưu tiên"), FilterField::Label => t("Label", "Nhãn"), FilterField::Project => "Project", FilterField::Milestone => "Milestone",
        FilterField::Cycle => "Cycle", FilterField::Creator => t("Created by", "Người tạo"), FilterField::Due => t("Due date", "Hạn"), FilterField::Text => t("Words", "Chữ"), FilterField::Relation => t("Relation", "Quan hệ"),
    }
}
pub fn kind_name(k: StatusType) -> &'static str { match k { StatusType::Triage => t("Triage", "Chờ xem xét"), StatusType::Backlog => "Backlog", StatusType::Todo => t("To do", "Cần làm"), StatusType::Started => t("In progress", "Đang làm"), StatusType::Done => t("Done", "Xong"), StatusType::Canceled => t("Canceled", "Bỏ qua") } }
/// The values a filter can have.
pub fn values(be: &Be, f: FilterField) -> Vec<(String, String, menu::Sign)> {
    use menu::Sign;
    let (s, c) = (be.s(), th());
    let i = |v: &str, l: &str, k: Icon| (v.to_string(), l.to_string(), Sign::Icon(k, c.ink2));
    let person = |u: Arc<User>| (u.id.to_string(), u.name.to_string(), Sign::Person(Some(u)));
    match f {
        FilterField::Status => query::statuses(s).iter().map(|x| (x.id.to_string(), x.name.to_string(), Sign::status(s, x.id))).collect(),
        FilterField::StatusType => std::iter::once(i("open", t("Open", "Chưa xong"), Icon::CIRCLE)).chain(StatusType::ALL.iter().map(|k| (k.as_str().into(), kind_name(*k).into(), Sign::Status(*k, c.ink2, 0.5)))).collect(),
        FilterField::Assignee => std::iter::once(("me".to_string(), t("Me", "Mình").to_string(), Sign::Person(be.me().and_then(|m| s.users.get(&m)).cloned()))).chain([("none".to_string(), t("Nobody", "Chưa giao ai").to_string(), Sign::Person(None))]).chain(query::people(s, true).into_iter().filter(|u| Some(u.id) != be.me()).map(person)).collect(),
        FilterField::Creator => std::iter::once(("me".to_string(), t("Me", "Mình").to_string(), Sign::Person(be.me().and_then(|m| s.users.get(&m)).cloned()))).chain(query::people(s, true).into_iter().filter(|u| Some(u.id) != be.me()).map(person)).collect(),
        FilterField::Priority => [1u8, 2, 3, 4, 0].iter().map(|p| (p.to_string(), query::priority_name(*p).to_string(), Sign::Priority(*p))).collect(),
        FilterField::Label => std::iter::once(i("none", t("No label", "Không có nhãn"), Icon::PROHIBIT)).chain(query::labels(s).iter().map(|l| (l.id.to_string(), if l.is_group { t(format!("Any in {}", l.name), format!("Bất kỳ trong {}", l.name)) } else { l.name.to_string() }, Sign::Dot(hex(&l.color))))).collect(),
        FilterField::Project => std::iter::once(i("none", t("No project", "Không thuộc project"), Icon::PROHIBIT)).chain(query::projects(s).iter().map(|p| (p.id.to_string(), p.name.to_string(), Sign::Emoji(p.icon.clone())))).collect(),
        FilterField::Milestone => std::iter::once(i("none", t("No milestone", "Không có milestone"), Icon::PROHIBIT)).chain(query::milestones(s).iter().map(|m| (m.id.to_string(), m.name.to_string(), Sign::Icon(Icon::FLAG_BANNER, c.ink2)))).collect(),
        FilterField::Cycle => [i("current", t("Current cycle", "Cycle hiện tại"), Icon::ARROWS_CLOCKWISE), i("next", t("Next cycle", "Cycle kế tiếp"), Icon::ARROWS_CLOCKWISE), i("none", t("Not planned", "Chưa xếp cycle"), Icon::PROHIBIT)].into_iter().chain(query::cycles(s).iter().rev().map(|k| (k.id.to_string(), k.title(), Sign::Icon(Icon::ARROWS_CLOCKWISE, c.ink3)))).collect(),
        FilterField::Due => vec![i("overdue", t("Overdue", "Quá hạn"), Icon::WARNING), i("today", t("Today", "Hôm nay"), Icon::CALENDAR_BLANK), i("week", t("In the next 7 days", "Trong 7 ngày tới"), Icon::CALENDAR_BLANK), i("any", t("Has a date", "Có hạn"), Icon::CALENDAR_CHECK), i("none", t("No date", "Không có hạn"), Icon::CALENDAR_X)],
        FilterField::Relation => vec![i("blocked", t("Blocked", "Bị chặn"), Icon::PROHIBIT_INSET), i("sub", t("Is a sub-issue", "Là việc con"), Icon::TREE_STRUCTURE), i("parent", t("Top level only", "Không phải việc con"), Icon::STACK)],
        FilterField::Text => vec![],
    }
}

impl Be {
    /// The list of the page I'm on, with its settings.
    pub fn view(&self) -> Option<View> {
        let d = ViewConfig::default();
        let (key, scope, base, d) = match self.route {
            Route::All => ("all".to_string(), vec![], json!({}), d),
            Route::View(id) => (format!("view-{id}"), vec![], json!({}), self.s().views.get(&id)?.config.clone()),
            Route::Cycle(id) => ("cycle".into(), vec![Filter::is(FilterField::Cycle, id)], json!({"cycleId": id}), ViewConfig { show_done: ShowDone::All, ..d }),
            Route::Project(id) => ("project".into(), vec![Filter::is(FilterField::Project, id)], json!({"projectId": id}), ViewConfig { layout: Layout::List, show_done: ShowDone::All, ..d }),
            _ => return None,
        };
        let cfg = self.prefs.lists.get(&key).cloned().unwrap_or_else(|| d.clone());
        Some(View { key, scope, base, cfg, default: d })
    }
    pub fn set_view(&mut self, f: impl FnOnce(&mut ViewConfig), cx: &mut Context<Self>) {
        let Some(mut v) = self.view() else { return };
        f(&mut v.cfg);
        if v.cfg == v.default { self.prefs.lists.remove(&v.key); } else { self.prefs.lists.insert(v.key, v.cfg); }
        self.save_prefs();
        cx.notify();
    }
    fn arrange(&mut self, v: &View) {
        let today = date::today();
        let key = (self.e.store.rev, v.key.clone(), serde_json::to_string(&(&v.cfg, &v.scope)).unwrap_or_default(), today.clone());
        if self.list.made.as_ref() == Some(&key) { return; }
        let mut w = World::new(&self.e.store);
        let shown = query::select(&v.cfg, &v.scope, &mut w);
        let mut gs = query::group(shown.issues, &v.cfg, &v.scope, self.s());
        if !v.cfg.show_empty || v.cfg.layout == Layout::List { gs.retain(|g| !g.issues.is_empty()); }
        self.list.hidden = shown.hidden;
        self.list.facts = Rc::new(facts(&self.e.store));
        self.list.order = gs.iter().filter(|g| v.cfg.layout == Layout::Board || !self.prefs.shut.contains(&shut_key(&v.key, g))).flat_map(|g| g.issues.iter().map(|i| i.id)).collect();
        self.list.groups = Rc::new(gs);
        self.list.made = Some(key);
        let known: HashSet<Id> = self.list.order.iter().copied().collect();
        self.list.sel.retain(|i| known.contains(i));
    }
    /// The issues a key or a menu acts on.
    pub fn targets(&self) -> Vec<Id> { if !self.list.sel.is_empty() { self.list.order.iter().copied().filter(|i| self.list.sel.contains(i)).chain(self.list.sel.iter().copied().filter(|i| !self.list.order.contains(i))).collect() } else { self.list.at.into_iter().collect() } }

    /// The bar with filters and settings, then the list or the board.
    pub fn issues_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(v) = self.view() else { return div() };
        if !cx.has_active_drag() { self.ghost = None; self.list.moving.clear(); }
        self.arrange(&v);
        let empty = self.list.groups.iter().all(|g| g.issues.is_empty());
        let body = if empty && (v.cfg.layout == Layout::List || !v.cfg.filters.is_empty()) { self.nothing(&v, cx).into_any_element() } else if v.cfg.layout == Layout::Board { self.board(&v, cx).into_any_element() } else { self.rows(&v, cx).into_any_element() };
        col().flex_1().min_h_0().relative().child(self.view_bar(&v, cx)).child(body).children(self.many_bar(window, cx))
    }
    fn nothing(&self, v: &View, cx: &mut Context<Self>) -> Div {
        let filtered = !v.cfg.filters.is_empty() || self.list.hidden > 0;
        let base = v.base.clone();
        crate::shell::empty(crate::raft::Scene::Net, if filtered { t("Nothing in the net", "Lưới trống trơn") } else { t("Nothing here yet", "Chưa có gì ở đây") }, if filtered { t("No issue fits these filters.", "Không issue nào khớp bộ lọc này.") } else { t("The first issue starts the trip.", "Issue đầu tiên sẽ mở đầu chuyến đi.") })
            .child(row().gap(px(8.)).when(filtered, |d| d.child(btn("clear", Look::Plain).child(t("Clear the filters", "Xóa bộ lọc")).on_click(cx.listener(|be, _, _, cx| be.set_view(|c| { c.filters.clear(); c.show_done = ShowDone::All; }, cx)))))
                .when(self.can(), |d| d.child(btn("first", Look::Main).child(ic(Icon::PLUS_BOLD, 13.)).child(t("New issue", "Tạo issue")).on_click(cx.listener(move |be, _, w, cx| crate::create::open(be, base.clone(), w, cx))))))
    }
    fn view_bar(&self, v: &View, cx: &mut Context<Self>) -> Div {
        let c = th();
        let mut bar = row().flex_none().flex_wrap().gap(px(6.)).px(px(16.)).py(px(8.)).border_b_1().border_color(c.line);
        bar = bar.child(chip("filter", !v.cfg.filters.is_empty()).child(spot("filter")).child(ic(Icon::FUNNEL_SIMPLE, 14.)).child(t("Filter", "Lọc")).tooltip(tip(t("Filter", "Lọc"), "F")).on_click(cx.listener(|be, _, w, cx| add_filter(be, w, cx))));
        for (n, f) in v.cfg.filters.iter().enumerate() {
            let all = values(self, f.field);
            let names: Vec<String> = f.values.iter().map(|x| all.iter().find(|a| a.0 == *x).map_or_else(|| if f.field == FilterField::Text { format!("“{x}”") } else { "?".into() }, |a| a.1.clone())).collect();
            let text = if names.len() > 2 { t(format!("{} chosen", names.len()), format!("{} mục", names.len())) } else { names.join(", ") };
            let (field, spot_name) = (f.field, format!("filter-{n}"));
            let part = |i: usize| row().id(("fp", n * 4 + i)).h_full().px(px(8.)).cursor_pointer().hover(move |s| s.bg(c.bg3));
            bar = bar.child(row().relative().flex_none().h(px(26.)).rounded(px(7.)).border_1().border_color(c.line2).bg(c.card).text_size(px(12.5)).overflow_hidden().child(spot(spot_name.clone()))
                .child(row().h_full().pl(px(9.)).text_color(c.ink3).child(field_name(f.field)))
                .child(part(0).text_color(c.ink3).child(if f.not { t("is not", "không phải") } else { t("is", "là") }).on_click(cx.listener(move |be, _, _, cx| be.set_view(|c| if let Some(f) = c.filters.get_mut(n) { f.not = !f.not; }, cx))))
                .child(part(1).font_weight(FontWeight::MEDIUM).child(line(text).max_w(px(190.))).when(field != FilterField::Text, |d| d.on_click(cx.listener(move |be, _, w, cx| pick_values(be, Spot::Named(spot_name.clone().into()), field, Some(n), w, cx)))))
                .child(part(2).text_color(c.ink3).child(ic(Icon::X, 12.)).on_click(cx.listener(move |be, _, _, cx| be.set_view(|c| { if n < c.filters.len() { c.filters.remove(n); } }, cx)))));
        }
        let changed = v.cfg != v.default;
        let (is_view, own) = match self.route { Route::View(id) => (true, self.s().views.get(&id).is_some_and(|x| Some(x.owner_id) == self.me() || self.admin())), _ => (false, false) };
        bar = bar.child(div().flex_1());
        if self.list.hidden > 0 { bar = bar.child(row().id("hidden").flex_none().h(px(26.)).px(px(8.)).rounded(px(7.)).text_size(px(12.)).text_color(c.ink3).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(t(format!("{} older hidden", self.list.hidden), format!("Ẩn {} việc đã xong", self.list.hidden))).tooltip(tip(t("Show finished issues too", "Hiện cả việc đã xong"), "")).on_click(cx.listener(|be, _, _, cx| be.set_view(|c| c.show_done = ShowDone::All, cx)))); }
        if changed && is_view { bar = bar.child(btn("view-reset", Look::Quiet).h(px(26.)).child(t("Reset", "Đặt lại")).on_click(cx.listener(|be, _, _, cx| { let d = be.view().map(|v| v.default); if let Some(d) = d { be.set_view(|c| *c = d, cx); } }))); }
        if changed && is_view && own { let cfg = v.cfg.clone(); bar = bar.child(btn("view-keep", Look::Plain).h(px(26.)).child(ic(Icon::FLOPPY_DISK, 14.)).child(t("Save", "Lưu")).on_click(cx.listener(move |be, _, w, cx| if let Route::View(id) = be.route { let s = act::set("view", id, json!({"config": cfg})); be.act(s, w, cx); be.prefs.lists.remove(&format!("view-{id}")); be.save_prefs(); be.say(t("View saved", "Đã lưu bộ lọc"), cx); }))); }
        if changed && self.route == Route::All && self.can() { let cfg = v.cfg.clone(); bar = bar.child(btn("view-new", Look::Quiet).h(px(26.)).child(ic(Icon::FLOPPY_DISK, 14.)).child(t("Save as a view", "Lưu bộ lọc")).on_click(cx.listener(move |be, _, w, cx| crate::dialogs::view_form(be, None, cfg.clone(), w, cx)))); }
        let layout = |l: Layout, i: Icon, name: &'static str| segment_item(name, v.cfg.layout == l).h(px(22.)).px(px(9.)).child(ic(i, 15.)).tooltip(tip(if l == Layout::List { t("List", "Danh sách") } else { t("Board", "Bảng") }, "V")).on_click(cx.listener(move |be, _, _, cx| { forget_places(); be.set_view(|c| c.layout = l, cx); }));
        bar.child(segment("layout").child(layout(Layout::List, Icon::ROWS, "as-list")).child(layout(Layout::Board, Icon::KANBAN, "as-board")))
            .child(chip("show", true).child(spot("show")).child(ic(Icon::SLIDERS_HORIZONTAL, 14.)).child(t("Display", "Hiển thị")).on_click(cx.listener(|be, _, w, cx| display(be, w, cx))))
    }

    // ---- rows
    pub fn row(&self, i: &Arc<Issue>, facts: &Facts, project: bool, glide_off: Option<Point<Pixels>>, cx: &mut Context<Self>) -> AnyElement { self.row_in(i, facts, project, glide_off, (false, false), cx) }
    /// Rows in a box with round corners: the first and the last follow them.
    pub fn rows_in_box(&self, l: &[Arc<Issue>], facts: &Facts, project: bool, off: Point<Pixels>, cx: &mut Context<Self>) -> Div {
        col().rounded(px(11.)).border_1().border_color(th().line).overflow_hidden().children(l.iter().enumerate().map(|(n, i)| self.row_in(i, facts, project, Some(off), (n == 0, n + 1 == l.len()), cx)))
    }
    fn row_in(&self, i: &Arc<Issue>, facts: &Facts, project: bool, glide_off: Option<Point<Pixels>>, ends: (bool, bool), cx: &mut Context<Self>) -> AnyElement {
        let (c, s, id) = (th(), self.s(), i.id);
        let (at, sel) = (self.list.at == Some(id), self.list.sel.contains(&id));
        let over = !self.e.store.kind_of(i).open();
        let small = |f: Div| row().flex_none().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).border_1().border_color(c.line).text_size(px(11.5)).text_color(c.ink2).child(f);
        let today = date::today();
        let mut d = row().id(id2("r", id)).group("row").relative().w_full().h(px(ROW)).px(px(14.)).gap(px(9.)).cursor_pointer().bg(if sel { c.water_soft } else if at { c.bg2 } else { c.bg }).when(!ends.1, |d| d.border_b_1().border_color(c.line.opacity(0.7))).when(ends.0, |d| d.rounded_t(px(10.))).when(ends.1, |d| d.rounded_b(px(10.)))
            .child(spot(format!("i-{id}")))
            .when(!sel && !at, |d| d.hover(move |s| s.bg(c.bg2.opacity(0.7))))
            .when(at, |d| d.child(div().absolute().left_0().top(px(8.)).bottom(px(8.)).w(px(3.)).rounded_r(px(3.)).bg(c.hot)))
            .child(div().when(!sel, |d| d.opacity(0.).group_hover("row", |s| s.opacity(1.))).child(check(id2("k", id), sel).on_click(cx.listener(move |be, e: &ClickEvent, _, cx| { cx.stop_propagation(); be.mark(id, e.modifiers().shift, cx); }))))
            .child(self.press(("p", id), id, menu::priority).child(priority_glyph(i.priority, 14.)))
            .child(div().flex_none().w(px(62.)).font_family(MONO).text_size(px(11.5)).text_color(c.ink3).truncate().child(self.e.store.issue_key(i)))
            .child(self.press(("s", id), id, menu::status).child(status_at(s, &i, 15.)))
            .child(line(i.title.to_string()).flex_1().font_weight(FontWeight::MEDIUM).when(over, |d| d.text_color(c.ink3)));
        if facts.blocked.contains(&id) && !over { d = d.child(row().flex_none().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).bg(c.bad_soft).text_color(c.bad).text_size(px(11.5)).child(ic(Icon::PROHIBIT_INSET, 12.)).child(t("Blocked", "Bị chặn"))); }
        if let Some((a, b)) = facts.kids.get(&id) { d = d.child(small(row().gap(px(4.)).child(ring(*a as f32 / *b as f32, 12., c.water)).child(format!("{a}/{b}")))); }
        if i.comment_count > 0 { d = d.child(self.talk_count(id, i.comment_count, 13., 11.5, cx)); }
        for l in i.label_ids.iter().filter_map(|l| s.labels.get(l)).take(2) { d = d.child(label_pill(l, 20.)); }
        if i.label_ids.len() > 2 { d = d.child(count(i.label_ids.len() - 2)); }
        if project && let Some(p) = i.project_id.and_then(|p| s.projects.get(&p)) { d = d.child(small(row().gap(px(3.)).child(crate::emoji::glyph(&p.icon, 14.)).child(line(p.name.to_string()).max_w(px(110.))))); }
        if let Some(x) = due_chip(i, over, &today) { d = d.child(x); }
        if let Some(n) = i.estimate { d = d.child(small(div().child(n.to_string()))); }
        d = d.child(self.press(("a", id), id, menu::assignee).child(avatar(i.assignee_id.and_then(|u| s.users.get(&u)).map(|u| &**u), 22.)));
        let d = self.pressable(d, id, cx);
        match glide_off { Some(o) => glide(id, o, d).into_any_element(), None => d.into_any_element() }
    }
    /// How much was said. A press leads straight to the newest word.
    fn talk_count(&self, id: Id, n: i64, icon: f32, size: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = th();
        row().id(id2("talk", id)).flex_none().gap(px(3.)).px(px(4.)).mx(px(-4.)).h(px(18.)).rounded(px(5.)).text_size(px(size)).text_color(c.ink3).hover(move |s| s.bg(c.bg3).text_color(c.ink)).child(ic(Icon::CHAT_CIRCLE, icon)).child(n.to_string()).tooltip(tip(t("Go to the newest comment", "Tới bình luận mới nhất"), ""))
            .on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.go(Route::Issue(id), w, cx); crate::issue::aim_last(be, cx); }))
    }
    /// A part of a row that opens a picker instead of the issue.
    fn press(&self, name: (&'static str, Id), id: Id, f: fn(&mut Be, Spot, On, &mut Window, &mut Context<Be>)) -> Press { Press { name: id2(name.0, name.1), id, f, weak: self.me_weak() } }
    fn me_weak(&self) -> WeakEntity<Be> { crate::be().expect("the window is open") }
    fn pressable(&self, d: Stateful<Div>, id: Id, cx: &mut Context<Self>) -> Stateful<Div> {
        let weak = cx.weak_entity();
        let ids = if self.list.sel.contains(&id) { self.targets() } else { vec![id] };
        d.on_click(cx.listener(move |be, e: &ClickEvent, w, cx| { let m = e.modifiers(); if m.shift || m.control { be.mark(id, m.shift, cx); } else { be.list.at = Some(id); be.go(Route::Issue(id), w, cx); } }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |be, e: &MouseDownEvent, w, cx| { cx.stop_propagation(); be.list.at = Some(id); let ids = if be.list.sel.contains(&id) { be.targets() } else { vec![id] }; menu::issue_menu(be, Spot::At(e.position), ids, w, cx); }))
            .when(self.can(), |d| d.on_drag(Held(ids.clone()), move |h, grab, _, cx| { let (n, be) = (h.0.len(), weak.clone()); let ids = h.0.clone(); cx.defer({ let be = be.clone(); move |cx| { let _ = be.update(cx, |be, cx| { be.list.moving = ids; cx.notify(); }); } }); cx.new(|_| Ghost { be, id, n, grab }) }))
    }
    pub fn mark(&mut self, id: Id, range: bool, cx: &mut Context<Self>) {
        let o = &self.list.order;
        if range && let Some(a) = self.list.at.and_then(|x| o.iter().position(|y| *y == x)) && let Some(b) = o.iter().position(|y| *y == id) { self.list.sel.extend(o[a.min(b)..=a.max(b)].iter().copied()); }
        else if !self.list.sel.remove(&id) { self.list.sel.insert(id); }
        self.list.at = Some(id);
        cx.notify();
    }
    fn group_head(&self, v: &View, g: &Group, open: Option<bool>, cx: &mut Context<Self>) -> Div {
        let (c, s) = (th(), self.s());
        let gid = Id::parse(&g.key);
        let sign = match v.cfg.group_by {
            GroupBy::Status => gid.map(|i| status_of(s, i, 15.)),
            GroupBy::Assignee => Some(avatar(gid.and_then(|i| s.users.get(&i)).map(|u| &**u), 20.).into_any_element()),
            GroupBy::Priority => g.key.parse().ok().map(|p| priority_glyph(p, 14.)),
            GroupBy::Project => None,
            _ => g.color.as_ref().map(|k| dot(hex(k), 9.).into_any_element()),
        };
        let points: i64 = g.issues.iter().filter_map(|i| i.estimate).sum();
        let (mut base, key) = (v.base.clone(), shut_key(&v.key, g));
        if let (Some(b), Some(Value::Object(x))) = (base.as_object_mut(), &g.set) { b.extend(x.clone()); }
        row().w_full().gap(px(8.))
            .when_some(open, |d, o| d.child(row().id(SharedString::from(format!("shut-{key}"))).justify_center().size(px(20.)).rounded(px(5.)).cursor_pointer().text_color(c.ink3).hover(move |s| s.bg(c.bg3)).child(ic(if o { Icon::CARET_DOWN_BOLD } else { Icon::CARET_RIGHT_BOLD }, 11.)).on_click(cx.listener(move |be, _, _, cx| { if !be.prefs.shut.remove(&key) { be.prefs.shut.insert(key.clone()); } be.list.made = None; cx.notify(); }))))
            .children(sign).child(line(g.name.clone()).font_weight(FontWeight::SEMIBOLD)).child(count(g.issues.len())).when(points > 0, |d| d.child(div().flex_none().text_size(px(11.5)).text_color(c.ink3).child(menu::points(points)))).child(div().flex_1())
            .when(g.set.is_some() && self.can(), |d| d.child(icon_btn(SharedString::from(format!("add-{}", g.key)), Icon::PLUS, t("New issue here", "Tạo issue ở đây"), "").size(px(24.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); crate::create::open(be, base.clone(), w, cx); }))))
    }
    fn lines(&self, v: &View) -> Vec<Line> {
        let mut out = vec![];
        for (n, g) in self.list.groups.iter().enumerate() {
            if v.cfg.group_by != GroupBy::None { out.push(Line::Head(n)); if self.prefs.shut.contains(&shut_key(&v.key, g)) { continue; } }
            out.extend(self.with_gap(g).into_iter().map(|x| x.map_or(Line::Gap, |i| Line::One(n, i))));
        }
        out
    }
    /// A group's issues without the held ones, and with a hole where they would land.
    fn with_gap(&self, g: &Group) -> Vec<Option<Arc<Issue>>> {
        let mut l: Vec<Option<Arc<Issue>>> = g.issues.iter().filter(|i| !self.list.moving.contains(&i.id)).cloned().map(Some).collect();
        if let Some(d) = self.ghost.as_ref().filter(|d| d.group == g.key) { l.insert(d.at.min(l.len()), None); }
        l
    }
    fn hole(&self) -> Div { let c = th(); div().size_full().rounded(px(9.)).border_1().border_dashed().border_color(c.water).bg(c.water_soft.opacity(0.6)) }
    fn rows(&mut self, v: &View, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let lines = Rc::new(self.lines(v));
        let (facts, scroll, l2, l3) = (self.list.facts.clone(), self.list.scroll.clone(), lines.clone(), lines.clone());
        let project = !matches!(self.route, Route::Project(_)) && v.cfg.group_by != GroupBy::Project;
        div().flex_1().min_h_0().relative()
            .on_drag_move::<Held>(cx.listener(move |be, e: &DragMoveEvent<Held>, _, cx| {
                let y = f32::from(e.event.position.y - e.bounds.top() - be.list.scroll.0.borrow().base_handle.offset().y);
                let hold = e.drag(cx).0.clone();
                be.hover_row(&l2, (y / ROW).max(0.), &hold, cx);
            }))
            .on_drop(cx.listener(|be, h: &Held, w, cx| be.drop_here(h.0.clone(), w, cx)))
            .child(uniform_list("rows", lines.len(), cx.processor(move |be, r: std::ops::Range<usize>, _, cx| {
                let Some(v) = be.view() else { return vec![] };
                let gs = be.list.groups.clone();
                let off = be.list.scroll.0.borrow().base_handle.offset();
                r.filter_map(|n| Some(match l3.get(n)? {
                    Line::Head(g) => { let g = gs.get(*g)?; let open = !be.prefs.shut.contains(&shut_key(&v.key, g)); let c = th(); div().w_full().h(px(ROW)).px(px(14.)).flex().items_center().bg(c.bg2).border_b_1().border_color(c.line).child(be.group_head(&v, g, Some(open), cx)).into_any_element() }
                    Line::One(_, i) => be.row(i, &facts, project, Some(off), cx),
                    Line::Gap => div().w_full().h(px(ROW)).px(px(8.)).py(px(3.)).child(be.hole()).into_any_element(),
                })).collect()
            })).size_full().track_scroll(&scroll))
            .child(crate::shell::bar_for(scroll.0.borrow().base_handle.clone()))
    }
    fn hover_row(&mut self, lines: &[Line], y: f32, hold: &[Id], cx: &mut Context<Self>) {
        let n = (y as usize).min(lines.len());
        let mut at = 0;
        let mut g = None;
        for l in lines.iter().take(n + 1) { match l { Line::Head(x) => { g = Some(*x); at = 0; } Line::One(x, i) => { g = Some(*x); if !hold.contains(&i.id) { at += 1; } } Line::Gap => {} } }
        if let Some(Line::One(_, i)) = lines.get(n) && !hold.contains(&i.id) && y.fract() < 0.5 { at -= 1; }
        let new = g.and_then(|g| self.list.groups.get(g)).filter(|g| g.set.is_some()).map(|g| Drop { group: g.key.clone(), at });
        if new != self.ghost { self.ghost = new; cx.notify(); }
    }

    // ---- the board
    fn board(&mut self, v: &View, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut b = div().id("board").track_scroll(&self.list.side).flex().flex_1().min_h_0().gap(px(10.)).px(px(14.)).py(px(12.)).overflow_x_scroll();
        for g in self.list.groups.clone().iter() { b = b.child(self.column(v, g, cx)); }
        b
    }
    fn column(&mut self, v: &View, g: &Group, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = th();
        let scroll = self.list.cols.entry(g.key.clone()).or_default().clone();
        let l = Rc::new(self.with_gap(g));
        let (facts, key, l2, s2, s3) = (self.list.facts.clone(), g.key.clone(), l.clone(), scroll.clone(), scroll.clone());
        let project = !matches!(self.route, Route::Project(_)) && v.cfg.group_by != GroupBy::Project;
        let (over, takes, held) = (self.ghost.as_ref().is_some_and(|d| d.group == g.key), g.set.is_some(), !self.list.moving.is_empty());
        let manual = v.cfg.sort_by == SortBy::Manual;
        col().id(SharedString::from(format!("col-{}", g.key))).flex_none().w(px(COL)).h_full().rounded(px(12.)).bg(if over { c.water_soft.opacity(0.55) } else { c.bg2 }).when(held && !takes, |d| d.opacity(0.45))
            .on_drag_move::<Held>(cx.listener(move |be, e: &DragMoveEvent<Held>, _, cx| {
                if !e.bounds.contains(&e.event.position) { return; }
                let base = s2.0.borrow().base_handle.clone();
                let y = f32::from(e.event.position.y - e.bounds.top()) - 44. - f32::from(base.offset().y);
                let n = l2.iter().filter(|x| x.is_some()).count();
                let at = if manual { ((y / CARD).round().max(0.) as usize).min(n) } else { 0 };
                // Near the edge the column moves along.
                let near = f32::from(e.event.position.y - e.bounds.top());
                let push = if near < 84. { 14. } else if near > f32::from(e.bounds.size.height) - 40. { -14. } else { 0. };
                if push != 0. { let o = base.offset(); let max = base.max_offset().y; base.set_offset(point(o.x, (o.y + px(push)).clamp(-max, px(0.)))); cx.notify(); }
                let new = takes.then(|| Drop { group: key.clone(), at });
                if be.ghost != new { be.ghost = new; cx.notify(); }
            }))
            .on_drop(cx.listener(|be, h: &Held, w, cx| be.drop_here(h.0.clone(), w, cx)))
            .child(div().flex_none().h(px(44.)).pl(px(13.)).pr(px(8.)).flex().items_center().child(self.group_head(v, g, None, cx)))
            .child(div().flex_1().min_h_0().relative().px(px(8.)).when(l.is_empty(), |d| d.child(row().justify_center().h(px(70.)).text_size(px(12.5)).text_color(c.ink3).child(t("Nothing here", "Chưa có gì"))))
                .child(uniform_list(SharedString::from(format!("cards-{}", g.key)), l.len(), cx.processor(move |be, r: std::ops::Range<usize>, _, cx| {
                    let off = s3.0.borrow().base_handle.offset();
                    r.filter_map(|n| Some(div().w_full().h(px(CARD)).pb(px(8.)).child(match l.get(n)? { Some(i) => be.card(i, &facts, project, off, cx), None => be.hole().into_any_element() }))).collect()
                })).size_full().track_scroll(&scroll))
                .child(crate::shell::bar_for(scroll.0.borrow().base_handle.clone())))
    }
    fn card(&self, i: &Arc<Issue>, facts: &Facts, project: bool, off: Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let (c, s, id) = (th(), self.s(), i.id);
        let (at, sel, over) = (self.list.at == Some(id), self.list.sel.contains(&id), !self.e.store.kind_of(i).open());
        let today = date::today();
        let mut foot = row().w_full().h(px(20.)).gap(px(6.)).overflow_hidden().child(self.press(("p", id), id, menu::priority).child(priority_glyph(i.priority, 14.)));
        if let Some(x) = due_chip(i, over, &today) { foot = foot.child(x); }
        if let Some((a, b)) = facts.kids.get(&id) { foot = foot.child(row().flex_none().gap(px(4.)).text_size(px(11.5)).text_color(c.ink2).child(ring(*a as f32 / *b as f32, 12., c.water)).child(format!("{a}/{b}"))); }
        for l in i.label_ids.iter().filter_map(|l| s.labels.get(l)).take(2) { foot = foot.child(label_pill(l, 19.)); }
        if project && let Some(p) = i.project_id.and_then(|p| s.projects.get(&p)) { foot = foot.child(row().gap(px(3.)).min_w_0().text_size(px(11.5)).text_color(c.ink2).child(crate::emoji::glyph(&p.icon, 14.)).child(line(p.name.to_string()))); }
        let head = row().w_full().gap(px(6.)).h(px(20.)).child(div().font_family(MONO).text_size(px(11.)).text_color(c.ink3).child(self.e.store.issue_key(i))).when(facts.blocked.contains(&id) && !over, |d| d.child(div().text_color(c.bad).child(ic(Icon::PROHIBIT_INSET, 13.)))).child(div().flex_1())
            .when(i.file_count > 0, |d| d.child(row().gap(px(2.)).text_size(px(11.)).text_color(c.ink3).child(ic(Icon::PAPERCLIP, 12.)).child(i.file_count.to_string()))).when(i.comment_count > 0, |d| d.child(self.talk_count(id, i.comment_count, 12., 11., cx)))
            .when_some(i.estimate, |d, n| d.child(div().text_size(px(11.)).text_color(c.ink3).child(n.to_string())))
            .child(self.press(("a", id), id, menu::assignee).child(avatar(i.assignee_id.and_then(|u| s.users.get(&u)).map(|u| &**u), 20.)));
        let d = col().id(id2("c", id)).relative().size_full().px(px(11.)).py(px(9.)).gap(px(5.)).rounded(px(10.)).border_1().border_color(if sel || at { c.water } else { c.line }).bg(if sel { c.water_soft } else { c.card }).cursor_pointer().shadow_xs().hover(move |s| s.border_color(if sel || at { c.water } else { c.line2 }).shadow_md())
            .child(spot(format!("i-{id}"))).child(head)
            .child(div().flex_1().min_h_0().flex().gap(px(7.)).child(div().pt(px(1.5)).child(self.press(("s", id), id, menu::status).child(status_at(s, &i, 15.)))).child(div().flex_1().min_w_0().line_clamp(2).text_ellipsis().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM).when(over, |d| d.text_color(c.ink3)).child(i.title.to_string())))
            .child(foot);
        glide(id, off, self.pressable(d, id, cx)).into_any_element()
    }
    /// What letting go means: the group's value, and in manual order also the exact place.
    pub fn drop_here(&mut self, ids: Vec<Id>, w: &mut Window, cx: &mut Context<Self>) {
        let (Some(d), Some(v)) = (self.ghost.take(), self.view()) else { return };
        self.list.moving.clear();
        cx.notify();
        let groups = self.list.groups.clone();
        let Some(g) = groups.iter().find(|g| g.key == d.group) else { return };
        let Some(set) = g.set.clone() else { return };
        if v.cfg.sort_by != SortBy::Manual { if let Some(s) = act::update(&self.e.store, &ids, |_| set.clone()) { self.act(s, w, cx); } return; }
        let rest: Vec<Arc<Issue>> = g.issues.iter().filter(|i| !ids.contains(&i.id)).cloned().collect();
        let mut moving: Vec<_> = ids.iter().filter_map(|i| self.s().issues.get(i)).cloned().collect();
        moving.sort_by(|a, b| a.sort.cmp(&b.sort));
        let ids: Vec<Id> = moving.iter().map(|i| i.id).collect();
        let at = d.at.min(rest.len());
        let next: Vec<Id> = rest[..at].iter().map(|i| i.id).chain(ids.iter().copied()).chain(rest[at..].iter().map(|i| i.id)).collect();
        if next.iter().eq(g.issues.iter().map(|i| &i.id)) { return; }
        let keys = act::place(&rest, at, &ids);
        let all: Vec<Id> = keys.keys().copied().collect();
        if let Some(mut s) = act::update(&self.e.store, &all, |i| { let mut x = json!({"sort": keys[&i.id]}); if ids.contains(&i.id) && let (Some(o), Some(y)) = (x.as_object_mut(), set.as_object()) { o.extend(y.clone()); } x }) { s.label = if ids.iter().all(|i| g.issues.iter().any(|x| x.id == *i)) { String::new() } else { s.label }; self.act(s, w, cx); }
    }
    /// What to do with several at once.
    fn many_bar(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let c = th();
        let n = self.list.sel.len();
        if n == 0 { return None; }
        type P = fn(&mut Be, Spot, On, &mut Window, &mut Context<Be>);
        let mut b = row().gap(px(4.)).p(px(6.)).pl(px(14.)).rounded(px(12.)).bg(if c.dark { c.bg3 } else { c.ink }).text_color(white()).shadow_xl().occlude().child(div().pr(px(8.)).font_weight(FontWeight::SEMIBOLD).child(t(format!("{n} selected"), format!("Đã chọn {n}"))));
        for (k, i, l, f) in [("bs", Icon::CIRCLE_HALF, t("Status", "Trạng thái"), menu::status as P), ("ba", Icon::USER, t("Assignee", "Người làm"), menu::assignee), ("bp", Icon::CELL_SIGNAL_FULL, t("Priority", "Độ ưu tiên"), menu::priority), ("bl", Icon::TAG, t("Labels", "Nhãn"), menu::labels), ("bj", Icon::FOLDER, "Project", menu::project), ("bc", Icon::ARROWS_CLOCKWISE, "Cycle", menu::cycle)] {
            b = b.child(row().id(k).relative().justify_center().size(px(32.)).rounded(px(8.)).cursor_pointer().hover(|s| s.bg(white().opacity(0.16))).child(spot(k)).child(ic(i, 17.)).tooltip(tip(l, "")).on_click(cx.listener(move |be, _, w, cx| { let ids = be.targets(); f(be, Spot::Named(k.into()), On::Issues(ids), w, cx); })));
        }
        let b = b.child(row().id("bt").justify_center().size(px(32.)).rounded(px(8.)).cursor_pointer().hover(|s| s.bg(white().opacity(0.16))).child(ic(Icon::TRASH, 17.)).tooltip(tip(t("Move to trash", "Bỏ vào thùng rác"), "Del")).on_click(cx.listener(|be, _, w, cx| { let ids = be.targets(); menu::trash(be, &ids, w, cx); })))
            .child(row().id("bx").justify_center().size(px(32.)).rounded(px(8.)).cursor_pointer().hover(|s| s.bg(white().opacity(0.16))).child(ic(Icon::X, 15.)).tooltip(tip(t("Unselect", "Bỏ chọn"), "Esc")).on_click(cx.listener(|be, _, _, cx| { be.list.sel.clear(); cx.notify(); })));
        Some(div().absolute().bottom(px(18.)).left_0().right_0().flex().justify_center().child(b.with_animation("many", anim(SLOW), |d, x| d.opacity(out(x)).mb(px((back(x) - 1.) * 26.)))))
    }
}
pub fn facts(s: &raftmates_core::store::Store) -> Facts {
    let mut f = Facts { blocked: query::blocked(s), ..Facts::default() };
    for i in s.issues.values() { if let Some(p) = i.parent_id && i.trashed_at.is_none() { let k = f.kids.entry(p).or_default(); k.1 += 1; if s.statuses.get(&i.status_id).is_some_and(|x| !x.kind.open()) { k.0 += 1; } } }
    f
}
fn shut_key(view: &str, g: &Group) -> String { format!("{view}/{}", g.key) }
pub fn id2(a: &'static str, i: Id) -> ElementId { ElementId::Name(format!("{a}{i}").into()) }
pub fn due_chip(i: &Issue, over: bool, today: &str) -> Option<Div> {
    let c = th();
    let d = i.due_date.as_ref()?;
    let (bg, ink) = if over { (c.bg3, c.ink3) } else if &**d < today { (c.bad_soft, c.bad) } else if &**d == today { (c.warn_soft, c.warn) } else { (c.bg3, c.ink2) };
    Some(row().flex_none().gap(px(4.)).h(px(20.)).px(px(6.)).rounded(px(6.)).bg(bg).text_color(ink).text_size(px(11.5)).child(ic(Icon::CALENDAR_BLANK, 12.)).child(date::near(d, today)))
}

/// A small target inside a row: pressing it never opens the row.
#[derive(IntoElement)]
pub struct Press { name: ElementId, id: Id, f: fn(&mut Be, Spot, On, &mut Window, &mut Context<Be>), weak: WeakEntity<Be> }
impl Press { fn child(self, e: impl IntoElement) -> Div { let (id, f, weak) = (self.id, self.f, self.weak); let c = th(); let name = SharedString::from(format!("{:?}", self.name)); div().flex_none().child(div().id(self.name).relative().rounded(px(6.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(spot(name.clone())).child(e).on_click(move |_, w, cx| { cx.stop_propagation(); let _ = weak.update(cx, |be, cx| { let ids = if be.list.sel.contains(&id) { be.targets() } else { vec![id] }; f(be, Spot::Named(name.clone()), On::Issues(ids), w, cx); }); })) } }
impl RenderOnce for Press { fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement { div() } }

// ---- filters and display
pub fn add_filter(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, Spot::Named("filter".into()), Some(t("Filter by…", "Lọc theo…")), Rc::new(|be, q| {
        let f = text::fold(q);
        let icon = |x: FilterField| match x { FilterField::Status | FilterField::StatusType => Icon::CIRCLE_HALF, FilterField::Assignee => Icon::USER, FilterField::Priority => Icon::CELL_SIGNAL_FULL, FilterField::Label => Icon::TAG, FilterField::Project => Icon::FOLDER, FilterField::Milestone => Icon::FLAG_BANNER, FilterField::Cycle => Icon::ARROWS_CLOCKWISE, FilterField::Creator => Icon::PENCIL_SIMPLE, FilterField::Due => Icon::CALENDAR_BLANK, FilterField::Relation => Icon::TREE_STRUCTURE, FilterField::Text => Icon::TEXT_ALIGN_LEFT };
        let mut v: Vec<menu::Item> = FilterField::ALL.iter().filter(|x| **x != FilterField::Text && (q.is_empty() || text::score(&text::fold(field_name(**x)), &f).is_some())).map(|x| { let x = *x; icon_item(icon(x), field_name(x), move |be, w, cx| pick_values(be, Spot::Named("filter".into()), x, None, w, cx)).more() }).collect();
        if !q.is_empty() {
            for x in FilterField::ALL { for (val, l, sign) in values(be, *x) { if text::score(&text::fold(&l), &f).is_some() && v.len() < 40 { let x = *x; v.push(item(sign, l, move |be, _, cx| put_filter(be, x, val.clone(), None, cx)).side(field_name(x))); } } }
            let words = q.to_string();
            v.push(icon_item(Icon::MAGNIFYING_GLASS, t(format!("Title has “{q}”"), format!("Tiêu đề có “{q}”")), move |be, _, cx| be.set_view(|c| c.filters.push(Filter::is(FilterField::Text, &words)), cx)));
        }
        v
    }), w, cx);
}
fn put_filter(be: &mut Be, x: FilterField, val: String, at: Option<usize>, cx: &mut Context<Be>) {
    be.set_view(|c| {
        let n = at.or_else(|| c.filters.iter().position(|f| f.field == x && !f.not));
        match n.and_then(|n| c.filters.get_mut(n)) {
            Some(f) => { if let Some(k) = f.values.iter().position(|v| *v == val) { f.values.remove(k); } else { f.values.push(val); } if f.values.is_empty() { c.filters.remove(n.unwrap()); } }
            None => c.filters.push(Filter::is(x, val)),
        }
    }, cx);
}
fn pick_values(be: &mut Be, at: Spot, x: FilterField, n: Option<usize>, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, at, Some(field_name(x)), Rc::new(move |be, q| {
        let f = text::fold(q);
        let cur = be.view().and_then(|v| { let i = n.or_else(|| v.cfg.filters.iter().position(|f| f.field == x && !f.not)); i.and_then(|i| v.cfg.filters.get(i).cloned()) }).map_or(vec![], |f| f.values);
        values(be, x).into_iter().filter(|v| q.is_empty() || text::score(&text::fold(&v.1), &f).is_some()).map(|(val, l, sign)| { let on = cur.contains(&val); item(sign, l, move |be, _, cx| put_filter(be, x, val.clone(), n, cx)).on(on) }).collect()
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.keep = true; }
}
pub fn group_name(g: GroupBy) -> &'static str { match g { GroupBy::Status => t("Status", "Trạng thái"), GroupBy::Assignee => t("Assignee", "Người làm"), GroupBy::Priority => t("Priority", "Độ ưu tiên"), GroupBy::Project => "Project", GroupBy::Milestone => "Milestone", GroupBy::Cycle => "Cycle", GroupBy::Label => t("Label", "Nhãn"), GroupBy::None => t("No grouping", "Không nhóm") } }
pub fn sort_name(s: SortBy) -> &'static str { match s { SortBy::Manual => t("By hand", "Tự sắp xếp"), SortBy::Priority => t("Priority", "Độ ưu tiên"), SortBy::Updated => t("Last change", "Mới thay đổi"), SortBy::Created => t("Newest", "Mới tạo"), SortBy::Due => t("Due date", "Hạn"), SortBy::Title => t("Title", "Tiêu đề") } }
fn display(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, Spot::Named("show".into()), None, Rc::new(|be, _| {
        let Some(v) = be.view() else { return vec![] };
        let c = v.cfg;
        let mut l = vec![head(t("Group by", "Nhóm theo"))];
        l.extend(GroupBy::ALL.iter().map(|g| { let g = *g; item(menu::Sign::None, group_name(g), move |be, _, cx| { forget_places(); be.set_view(|c| c.group_by = g, cx); }).on(c.group_by == g) }));
        l.push(head(t("Order", "Thứ tự")));
        l.extend(SortBy::ALL.iter().map(|g| { let g = *g; item(menu::Sign::None, sort_name(g), move |be, _, cx| be.set_view(|c| c.sort_by = g, cx)).on(c.sort_by == g) }));
        l.push(head(t("Finished issues", "Việc đã xong")));
        l.extend([(ShowDone::All, t("Show all", "Hiện hết")), (ShowDone::Recent, t("From the last two weeks", "Trong hai tuần gần đây")), (ShowDone::None, t("Hide", "Ẩn"))].map(|(d, n)| item(menu::Sign::None, n, move |be, _, cx| be.set_view(|c| c.show_done = d, cx)).on(c.show_done == d)));
        l.push(head(t("Also show", "Hiện thêm")));
        l.push(item(menu::Sign::None, t("Sub-issues", "Việc con"), |be, _, cx| be.set_view(|c| c.show_sub = !c.show_sub, cx)).on(c.show_sub));
        if c.layout == Layout::Board { l.push(item(menu::Sign::None, t("Empty columns", "Cột trống"), |be, _, cx| be.set_view(|c| c.show_empty = !c.show_empty, cx)).on(c.show_empty)); }
        l
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.keep = true; m.at = usize::MAX; }
}

// ---- keys
/// The keys that act on issues, wherever some are at hand.
pub fn issue_key(be: &mut Be, name: &str, ids: Vec<Id>, at: Spot, w: &mut Window, cx: &mut Context<Be>) -> bool {
    if ids.is_empty() { return false; }
    let on = On::Issues(ids.clone());
    match name {
        "s" => menu::status(be, at, on, w, cx), "p" => menu::priority(be, at, on, w, cx), "a" => menu::assignee(be, at, on, w, cx), "l" => menu::labels(be, at, on, w, cx),
        "shift-p" => menu::project(be, at, on, w, cx), "shift-c" => menu::cycle(be, at, on, w, cx), "shift-d" | "d" => menu::due(be, at, on, w, cx), "shift-e" => menu::estimate(be, at, on, w, cx),
        "i" => { let me = be.me(); if let Some(s) = act::update(&be.e.store, &ids, |i| json!({"assigneeId": if i.assignee_id == me { None } else { me }})) { be.act(s, w, cx); } }
        "delete" | "backspace" => menu::trash(be, &ids, w, cx),
        "ctrl-c" => if let Some(i) = be.s().issues.get(&ids[0]).cloned() { let l = ids.iter().filter_map(|x| be.s().issues.get(x)).map(|i| format!("{} {}", be.e.store.issue_key(i), i.title)).collect::<Vec<_>>().join("\n"); let _ = i; be.copy(l, t("Copied", "Đã chép"), cx); },
        "ctrl-shift-." => if let Some(i) = be.s().issues.get(&ids[0]).cloned() { let b = act::branch(&be.e.store, &i); be.copy(b, t("Branch name copied", "Đã chép tên nhánh"), cx); },
        "ctrl-shift-," => if let Some(i) = be.s().issues.get(&ids[0]).cloned() { let b = be.link_to(&i); be.copy(b, t("Link copied", "Đã chép link"), cx); },
        _ => return false,
    }
    true
}
pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    let (order, n) = (be.list.order.clone(), be.list.order.len());
    let cur = be.list.at.and_then(|x| order.iter().position(|y| *y == x));
    let to = |k: usize, be: &mut Be, cx: &mut Context<Be>| if let Some(i) = order.get(k.min(n.saturating_sub(1))) { be.list.at = Some(*i); be.reveal(*i); cx.notify(); };
    let board = be.view().is_some_and(|v| v.cfg.layout == Layout::Board);
    match name {
        "down" | "j" => to(cur.map_or(0, |x| x + 1), be, cx),
        "up" | "k" => to(cur.map_or(0, |x| x.saturating_sub(1)), be, cx),
        "shift-down" | "shift-j" | "shift-up" | "shift-k" => { if let Some(c) = cur { be.list.sel.insert(order[c]); let k = if name.ends_with("down") || name.ends_with('j') { (c + 1).min(n - 1) } else { c.saturating_sub(1) }; be.list.sel.insert(order[k]); to(k, be, cx); } }
        "home" => to(0, be, cx), "end" => to(n, be, cx),
        "pagedown" => to(cur.unwrap_or(0) + 12, be, cx), "pageup" => to(cur.unwrap_or(0).saturating_sub(12), be, cx),
        "left" | "right" if board => {
            let gs = be.list.groups.clone();
            let Some(at) = be.list.at else { to(0, be, cx); return true };
            let Some((g, k)) = gs.iter().enumerate().find_map(|(g, x)| x.issues.iter().position(|i| i.id == at).map(|k| (g, k))) else { return true };
            let next = if name == "right" { gs.iter().skip(g + 1).find(|g| !g.issues.is_empty()) } else { gs[..g].iter().rev().find(|g| !g.issues.is_empty()) };
            if let Some(x) = next { let i = x.issues[k.min(x.issues.len() - 1)].id; be.list.at = Some(i); be.reveal(i); cx.notify(); }
        }
        "enter" | "o" => if let Some(i) = be.list.at { be.go(Route::Issue(i), w, cx); },
        "x" | "space" => if let Some(i) = be.list.at { be.mark(i, false, cx); },
        "ctrl-a" => { be.list.sel = order.into_iter().collect(); cx.notify(); }
        "escape" => { if !be.list.sel.is_empty() { be.list.sel.clear(); } else if be.list.at.is_some() { be.list.at = None; } else { return false; } cx.notify(); }
        "f" if be.view().is_some() => add_filter(be, w, cx),
        "v" if be.view().is_some() => { forget_places(); be.set_view(|c| c.layout = if c.layout == Layout::Board { Layout::List } else { Layout::Board }, cx); }
        "shift-f" => be.set_view(|c| c.filters.clear(), cx),
        _ => { let ids = be.targets(); let at = be.list.at.map_or(Spot::Middle, |i| Spot::Named(format!("i-{i}").into())); return issue_key(be, name, ids, at, w, cx); }
    }
    true
}
impl Be {
    /// Scrolls so that an issue can be seen.
    pub fn reveal(&mut self, id: Id) {
        let Some(v) = self.view() else {
            // On other pages the rows are laid out as they are, so their place is known.
            if let Some(b) = spot_of(&format!("i-{id}")) { let (h, o) = (self.scroll.bounds(), self.scroll.offset()); let by = if b.top() < h.top() + px(60.) { h.top() + px(60.) - b.top() } else if b.bottom() > h.bottom() - px(20.) { h.bottom() - px(20.) - b.bottom() } else { px(0.) }; self.scroll.set_offset(point(o.x, (o.y + by).min(px(0.)))); }
            return;
        };
        if v.cfg.layout == Layout::Board {
            for (n, g) in self.list.groups.iter().enumerate() { if let Some(k) = g.issues.iter().position(|i| i.id == id) { if let Some(h) = self.list.cols.get(&g.key) { h.scroll_to_item(k, ScrollStrategy::Nearest); } self.list.side.scroll_to_item(n); return; } }
        } else if let Some(n) = self.lines(&v).iter().position(|l| matches!(l, Line::One(_, i) if i.id == id)) { self.list.scroll.scroll_to_item(n, ScrollStrategy::Nearest); }
    }
}
