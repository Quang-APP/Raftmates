//! Menus, pickers, the calendar and the command palette: one list that is searched by typing.

use std::{collections::HashSet, rc::Rc};

use raftmates_core::{act, io, query, *};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, dialogs::{Dialog, confirm}, field::*, icons::Icon, theme::*, ui::*};

pub type Act = Rc<dyn Fn(&mut Be, &mut Window, &mut Context<Be>)>;
#[derive(Clone)]
pub enum Sign { None, Icon(Icon, Hsla), Emoji(Str), Dot(Hsla), Person(Option<std::sync::Arc<User>>), Status(StatusType, Hsla, f32), Priority(u8), Space(SharedString, SharedString) }
impl Sign {
    pub fn show(&self, size: f32) -> AnyElement {
        match self {
            Sign::None => div().into_any_element(),
            Sign::Icon(i, c) => div().text_color(*c).child(ic(*i, size)).into_any_element(),
            Sign::Emoji(e) => crate::emoji::glyph(e, size + 2.),
            Sign::Dot(c) => row().justify_center().size(px(size)).child(dot(*c, size * 0.62)).into_any_element(),
            Sign::Person(u) => avatar(u.as_deref(), size + 3.).into_any_element(),
            Sign::Status(k, c, p) => status_glyph(*k, *c, *p, size),
            Sign::Space(id, name) => crate::spaces::sign(id, name, size + 3.),
            Sign::Priority(p) => priority_glyph(*p, size),
        }
    }
    pub fn status(s: &store::Store, id: Id) -> Sign { s.statuses.get(&id).map_or(Sign::None, |x| Sign::Status(x.kind, hex(&x.color), step_part(s, x))) }
}
#[derive(Clone)]
pub struct Item { pub sign: Sign, pub label: String, pub side: String, pub key: &'static str, pub on: bool, pub bad: bool, pub head: bool, pub more: bool, pub act: Option<Act> }
pub fn item(sign: Sign, label: impl Into<String>, f: impl Fn(&mut Be, &mut Window, &mut Context<Be>) + 'static) -> Item { Item { sign, label: label.into(), side: String::new(), key: "", on: false, bad: false, head: false, more: false, act: Some(Rc::new(f)) } }
pub fn icon_item(i: Icon, label: impl Into<String>, f: impl Fn(&mut Be, &mut Window, &mut Context<Be>) + 'static) -> Item { item(Sign::Icon(i, th().ink2), label, f) }
pub fn head(label: impl Into<String>) -> Item { Item { head: true, act: None, ..item(Sign::None, label, |_, _, _| {}) } }
impl Item {
    pub fn key(mut self, k: &'static str) -> Self { self.key = k; self }
    pub fn on(mut self, x: bool) -> Self { self.on = x; self }
    pub fn side(mut self, x: impl Into<String>) -> Self { self.side = x.into(); self }
    pub fn bad(mut self) -> Self { self.bad = true; if let Sign::Icon(_, c) = &mut self.sign { *c = th().bad; } self }
    pub fn more(mut self) -> Self { self.more = true; self }
}
pub type Items = Rc<dyn Fn(&Be, &str) -> Vec<Item>>;
pub struct Menu {
    pub spot: Spot,
    pub items: Items,
    pub field: Option<Entity<Field>>,
    pub at: usize,
    /// Stays open after a choice, for picking several.
    pub keep: bool,
    pub wide: f32,
    pub was: Option<FocusHandle>,
    pub month: Option<Month>,
    pub grand: bool,
    pub hits: Vec<(String, Vec<(Id, Option<Id>, String)>)>,
    /// Messages the server found for these words: see chat::found.
    pub said: Vec<(Id, Id, i64, Option<Id>, Ms, String)>,
    scroll: ScrollHandle,
    asked: String,
    _sub: Option<Subscription>,
}
#[derive(Clone)]
pub enum Spot { Named(SharedString), At(Point<Pixels>), Middle }
#[derive(Clone)]
pub struct Month { pub year: i64, pub month: i64, pub value: Option<Day>, pub pick: Rc<dyn Fn(&mut Be, Option<Day>, &mut Window, &mut Context<Be>)> }

/// `search` is the grey text of the search line; without it there is none.
pub fn open(be: &mut Be, spot: Spot, search: Option<&str>, items: Items, window: &mut Window, cx: &mut Context<Be>) {
    let was = window.focused(cx).filter(|_| be.menus.is_empty());
    be.menus.clear();
    let (field, sub) = match search {
        Some(h) => {
            let f = be.field(Kind::Line, h.to_string(), window, cx);
            let sub = cx.subscribe_in(&f, window, |be, f, e, window, cx| match e {
                FieldEvent::Change => { if let Some(m) = be.menus.last_mut() { m.at = 0; m.scroll.scroll_to_item(0); } let q = f.read(cx).trimmed().to_string(); deep(be, q, window, cx); first(be, cx); cx.notify(); }
                FieldEvent::Down => step(be, 1, cx), FieldEvent::Up => step(be, -1, cx),
                FieldEvent::Submit => choose(be, None, window, cx),
                FieldEvent::Escape => be.close_menu(window, cx),
                _ => {}
            });
            window.focus(&f.read(cx).focus.clone(), cx);
            (Some(f), Some(sub))
        }
        None => { window.focus(&be.focus.clone(), cx); (None, None) }
    };
    be.menus.push(Menu { spot, items, field, at: 0, keep: false, wide: 236., was, month: None, grand: false, hits: vec![], said: vec![], scroll: ScrollHandle::new(), asked: String::new(), _sub: sub });
    first(be, cx);
    cx.notify();
}
fn query_text(m: &Menu, cx: &App) -> String { m.field.as_ref().map_or(String::new(), |f| f.read(cx).trimmed().to_string()) }
/// Starts on the chosen value, or on the first thing that can be chosen.
fn first(be: &mut Be, cx: &App) {
    let Some(m) = be.menus.last() else { return };
    let q = query_text(m, cx);
    let l = (m.items.clone())(be, &q);
    let at = if q.is_empty() && !m.keep { l.iter().position(|i| i.on && i.act.is_some()) } else { None }.or(l.iter().position(|i| i.act.is_some())).unwrap_or(0);
    if let Some(m) = be.menus.last_mut() { m.at = at; if at > 6 { m.scroll.scroll_to_item(at); } }
}
fn step(be: &mut Be, by: i32, cx: &mut Context<Be>) {
    let Some(m) = be.menus.last() else { return };
    let l = (m.items.clone())(be, &query_text(m, cx));
    let n = l.len() as i32;
    if n == 0 { return; }
    let mut at = m.at as i32;
    for _ in 0..n { at = (at + by).rem_euclid(n); if l[at as usize].act.is_some() { break; } }
    if let Some(m) = be.menus.last_mut() { m.at = at as usize; m.scroll.scroll_to_item(if at == 1 { 0 } else { at as usize }); }
    cx.notify();
}
fn choose(be: &mut Be, i: Option<usize>, window: &mut Window, cx: &mut Context<Be>) {
    let Some(m) = be.menus.last() else { return };
    let q = query_text(m, cx);
    // A date can be typed.
    if i.is_none() && !q.is_empty() && let Some(mo) = &m.month && let Some(d) = date::read(&q, &date::today()) { let p = mo.pick.clone(); be.close_menu(window, cx); return p(be, Some(d), window, cx); }
    let l = (m.items.clone())(be, &q);
    let Some(it) = l.get(i.unwrap_or(m.at)) else { return };
    let Some(f) = it.act.clone() else { return };
    let (keep, more) = (m.keep, it.more);
    if !keep && !more { be.close_menu(window, cx); }
    f(be, window, cx);
    if keep && let Some(m) = be.menus.last_mut() { if let Some(i) = i { m.at = i; } if let Some(f) = &m.field { f.update(cx, |f, cx| f.select_all(cx)); } }
    cx.notify();
}
pub fn key(be: &mut Be, name: &str, window: &mut Window, cx: &mut Context<Be>) -> bool {
    // Where there is something to type into, letters and spaces belong to it.
    if matches!(name, "j" | "k" | "space") && be.menus.last().is_some_and(|m| m.field.is_some()) { return false; }
    match name { "escape" | "ctrl-k" => be.close_menu(window, cx), "down" | "j" => step(be, 1, cx), "up" | "k" => step(be, -1, cx), "enter" | "space" => choose(be, None, window, cx), _ => return false }
    true
}

impl Be {
    pub fn menu_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = th();
        let m = self.menus.last()?;
        let q = query_text(m, cx);
        let items = (m.items.clone())(self, &q);
        let (at, grand, wide, spot, field, month, scroll) = (m.at, m.grand, m.wide, m.spot.clone(), m.field.clone(), m.month.clone(), m.scroll.clone());
        let h = if grand { 38. } else { 31. };
        // A list of actions shows all of them where the window has room; one to search in stays short.
        let room = f32::from(window.viewport_size().height);
        let tall = if grand { 430f32.min(room * 0.87 - 70.) } else if field.is_none() { 560f32.min(room - 30.) } else { 330f32.min(room - 70.) };
        let mut list = div().id("menu-list").track_scroll(&scroll).flex().flex_col().p(px(5.)).max_h(px(tall)).overflow_y_scroll();
        if items.is_empty() { list = list.child(div().p(px(10.)).text_color(c.ink3).child(t("Nothing found", "Không tìm thấy"))); }
        for (i, it) in items.into_iter().enumerate() {
            if it.head && it.label.is_empty() { if i > 0 { list = list.child(div().flex_none().h(px(1.)).mx(px(6.)).my(px(5.)).bg(th().line)); } continue; }
            if it.head { list = list.child(div().flex_none().px(px(9.)).pt(px(if i == 0 { 4. } else { 10. })).pb(px(4.)).child(small_title(it.label))); continue; }
            if it.label.is_empty() { list = list.child(div().flex_none().h(px(1.)).my(px(5.)).mx(px(4.)).bg(c.line)); continue; }
            let ink = if it.bad { c.bad } else { c.ink };
            list = list.child(row().id(i).flex_none().gap(px(9.)).h(px(h)).px(px(9.)).rounded(px(7.)).text_color(ink).cursor_pointer().when(i == at, |d| d.bg(if it.bad { c.bad_soft } else { c.bg3 }))
                .on_mouse_move(cx.listener(move |be, _, _, cx| if let Some(m) = be.menus.last_mut() && m.at != i { m.at = i; cx.notify(); }))
                .on_click(cx.listener(move |be, _, w, cx| choose(be, Some(i), w, cx)))
                .when(!matches!(it.sign, Sign::None), |d| d.child(it.sign.show(if grand { 16. } else { 15. }))).child(line(it.label).flex_1())
                .when(!it.side.is_empty(), |d| d.child(line(it.side).max_w(relative(0.5)).flex_shrink_1().text_size(px(12.)).text_color(c.ink3)))
                .when(!it.key.is_empty(), |d| d.child(keys(it.key))).when(it.on, |d| d.child(div().text_color(c.water).child(ic(Icon::CHECK_BOLD, 13.)))).when(it.more, |d| d.child(div().text_color(c.ink3).child(ic(Icon::CARET_RIGHT, 12.)))));
        }
        let body = sheet().id("menu").w(px(if grand { 620. } else { wide })).overflow_hidden()
            .when_some(field, |d, f| d.child(row().gap(px(9.)).px(px(if grand { 16. } else { 13. })).h(px(if grand { 50. } else { 39. })).border_b_1().border_color(c.line).when(grand, |d| d.child(div().text_color(c.ink3).child(ic(Icon::MAGNIFYING_GLASS, 18.)))).child(div().flex_1().child(f)).when(grand, |d| d.child(keycap("Esc")))))
            .when_some(month.filter(|_| q.is_empty()), |d, mo| d.child(self.calendar(mo, cx)))
            .child(list).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let size = window.viewport_size();
        let shut = div().id("menu-shut").absolute().inset_0().occlude().when(grand, |d| d.bg(rgba(0x06100fff).opacity(0.38)))
            .on_mouse_down(MouseButton::Left, cx.listener(|be, _, w, cx| { cx.stop_propagation(); be.close_menu(w, cx); })).on_mouse_down(MouseButton::Right, cx.listener(|be, _, w, cx| { cx.stop_propagation(); be.close_menu(w, cx); }));
        let key = SharedString::from(format!("menu-in-{}", match &spot { Spot::Named(n) => n.to_string(), _ => String::new() }));
        let body = body.with_animation(key, anim(FAST), |d, x| d.opacity(out(x)).mt(px((1. - out(x)) * -6.)));
        let placed = match spot {
            Spot::Middle => div().absolute().inset_0().flex().justify_center().pt(px((f32::from(size.height) * 0.13).max(20.))).items_start().child(body).into_any_element(),
            Spot::At(p) => anchored().position(p).snap_to_window_with_margin(px(8.)).child(body).into_any_element(),
            Spot::Named(n) => { let b = spot_of(&n).unwrap_or(Bounds::centered_at(point(size.width / 2., size.height / 3.), gpui::size(px(1.), px(1.)))); anchored().position(point(b.left(), b.bottom() + px(5.))).snap_to_window_with_margin(px(8.)).child(body).into_any_element() }
        };
        Some(deferred(div().absolute().inset_0().child(shut).child(placed)).with_priority(5).into_any_element())
    }
    fn calendar(&self, mo: Month, cx: &mut Context<Self>) -> Div {
        let c = th();
        let (y, m) = (mo.year, mo.month);
        let first = date::to_days(y, m, 1);
        let start = first - date::weekday(first);
        let today = date::today();
        let turn = |by: i64| cx.listener(move |be: &mut Be, _: &ClickEvent, _, cx: &mut Context<Be>| if let Some(mo) = be.menus.last_mut().and_then(|m| m.month.as_mut()) { let n = mo.year * 12 + mo.month - 1 + by; (mo.year, mo.month) = (n.div_euclid(12), n.rem_euclid(12) + 1); cx.notify(); });
        let mut grid = col().gap(px(1.));
        let mut names = row();
        for i in 0..7 { names = names.child(row().justify_center().w(px(30.)).h(px(22.)).text_size(px(11.)).text_color(c.ink3).child(t(["M", "T", "W", "T", "F", "S", "S"], ["T2", "T3", "T4", "T5", "T6", "T7", "CN"])[i])); }
        grid = grid.child(names);
        for w in 0..6 {
            if w == 5 && start + 35 >= first + 31 { break; }
            let mut r = row();
            for d in 0..7 {
                let n = start + w * 7 + d;
                let (day, (_, dm, dd)) = (date::day(n), date::from_days(n));
                let (sel, now, pick) = (mo.value.as_deref() == Some(&*day), *day == *today, mo.pick.clone());
                r = r.child(row().id(n as usize).justify_center().w(px(30.)).h(px(28.)).rounded(px(7.)).cursor_pointer().text_size(px(12.5)).text_color(if sel { c.on_hot } else if dm != m { c.ink3.opacity(0.6) } else if now { c.hot_text } else { c.ink }).when(sel, |d| d.bg(c.hot)).when(now, |d| d.font_weight(FontWeight::BOLD)).when(!sel, |d| d.hover(move |s| s.bg(c.bg3)))
                    .on_click(cx.listener(move |be, _, w, cx| { be.close_menu(w, cx); pick(be, Some(day.clone()), w, cx); })).child(dd.to_string()));
            }
            grid = grid.child(r);
        }
        col().px(px(12.)).pt(px(8.)).items_center().child(row().w_full().justify_between().pb(px(4.)).child(icon_btn("cal-prev", Icon::CARET_LEFT, t("Earlier", "Trước"), "").on_click(turn(-1))).child(div().font_weight(FontWeight::SEMIBOLD).child(date::month_name(y, m))).child(icon_btn("cal-next", Icon::CARET_RIGHT, t("Later", "Sau"), "").on_click(turn(1)))).child(grid)
    }
}

// ---- which issues a picker changes
#[derive(Clone)]
pub enum On { Issues(Vec<Id>), /** The issue that is being written. */ Draft }
impl On {
    fn read(&self, be: &Be) -> Vec<Issue> { match self { On::Issues(v) => v.iter().filter_map(|i| be.s().issues.get(i)).map(|i| (**i).clone()).collect(), On::Draft => be.draft.iter().map(|d| d.issue.clone()).collect() } }
    /// The value all of them share.
    fn same<T: PartialEq>(&self, be: &Be, f: impl Fn(&Issue) -> T) -> Option<T> { let mut it = self.read(be).into_iter().map(|i| f(&i)); let a = it.next()?; it.all(|b| b == a).then_some(a) }
    fn put(&self, be: &mut Be, v: Value, w: &mut Window, cx: &mut Context<Be>) { self.each(be, move |_| v.clone(), w, cx); }
    fn each(&self, be: &mut Be, f: impl Fn(&Issue) -> Value, w: &mut Window, cx: &mut Context<Be>) {
        match self {
            On::Issues(ids) => if let Some(s) = act::update(&be.e.store, ids, f) { be.act(s, w, cx); },
            On::Draft => if let Some(d) = &mut be.draft { let v = f(&d.issue); d.patch(&v); cx.notify(); },
        }
    }
}
fn fits(q: &str, words: &str) -> bool { q.is_empty() || text::score(&text::fold(words), &text::fold(q)).is_some() }

pub fn status(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) {
    open(be, spot, Some(t("Set the status", "Đổi trạng thái")), Rc::new(move |be, q| {
        let now = on.same(be, |i| i.status_id);
        query::statuses(be.s()).into_iter().filter(|s| fits(q, &s.name)).map(|s| { let (on, id) = (on.clone(), s.id); item(Sign::status(be.s(), id), s.name.to_string(), move |be, w, cx| on.put(be, json!({"statusId": id}), w, cx)).on(now == Some(id)) }).collect()
    }), w, cx);
}
pub fn priority(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) {
    open(be, spot, Some(t("Set the priority", "Đổi độ ưu tiên")), Rc::new(move |be, q| {
        let now = on.same(be, |i| i.priority);
        [1u8, 2, 3, 4, 0].into_iter().filter(|p| fits(q, query::priority_name(*p))).map(|p| { let on = on.clone(); item(Sign::Priority(p), query::priority_name(p), move |be, w, cx| on.put(be, json!({"priority": p}), w, cx)).on(now == Some(p)) }).collect()
    }), w, cx);
}
pub fn assignee(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) {
    open(be, spot, Some(t("Give it to someone", "Giao cho ai")), Rc::new(move |be, q| {
        let now = on.same(be, |i| i.assignee_id);
        let mut v = vec![];
        if fits(q, t("Nobody", "Chưa giao ai")) { let on = on.clone(); v.push(item(Sign::Person(None), t("Nobody", "Chưa giao ai"), move |be, w, cx| on.put(be, json!({"assigneeId": null}), w, cx)).on(now == Some(None))); }
        for u in query::people(be.s(), false) { if !fits(q, &format!("{} {}", u.name, u.handle)) { continue; } let (on, id) = (on.clone(), u.id); let me = Some(id) == be.me(); v.push(item(Sign::Person(Some(u.clone())), u.name.to_string(), move |be, w, cx| on.put(be, json!({"assigneeId": id}), w, cx)).on(now == Some(Some(id))).side(if me { t("me", "mình") } else { "" })); }
        v
    }), w, cx);
}
pub fn labels(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) {
    open(be, spot, Some(t("Add or remove labels", "Thêm hoặc bỏ nhãn")), Rc::new(move |be, q| {
        let all = query::labels(be.s());
        let has: Vec<HashSet<Id>> = on.read(be).iter().map(|i| i.label_ids.iter().copied().collect()).collect();
        let mut v: Vec<Item> = vec![];
        for l in all.iter().filter(|l| !l.is_group) {
            let group = l.group_id.and_then(|g| be.s().labels.get(&g)).map_or(String::new(), |g| g.name.to_string());
            if !fits(q, &format!("{group} {}", l.name)) { continue; }
            let (on2, id) = (on.clone(), l.id);
            let full = !has.is_empty() && has.iter().all(|h| h.contains(&id));
            v.push(item(Sign::Dot(hex(&l.color)), l.name.to_string(), move |be, w, cx| {
                let next: std::collections::HashMap<Id, Vec<Id>> = on2.read(be).iter().map(|i| (i.id, if full { i.label_ids.iter().copied().filter(|x| *x != id).collect() } else if i.label_ids.contains(&id) { i.label_ids.clone() } else { act::toggle_label(&be.e.store, &i.label_ids, id) })).collect();
                on2.each(be, |i| json!({"labelIds": next[&i.id]}), w, cx);
            }).on(full).side(group));
        }
        if !q.is_empty() && be.can() && !all.iter().any(|l| text::fold(&l.name) == text::fold(q)) {
            let (on, name) = (on.clone(), q.to_string());
            v.push(icon_item(Icon::PLUS, t(format!("New label “{q}”"), format!("Tạo nhãn “{q}”")), move |be, w, cx| {
                let color = PALETTE[be.s().labels.len() % PALETTE.len()];
                let (id, s) = act::new_label(&be.e.store, &name, color, None, false);
                be.e.step(s);
                on.each(be, |i| { let mut l = i.label_ids.clone(); l.push(id); json!({"labelIds": l}) }, w, cx);
            }));
        }
        v
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.keep = true; m.wide = 260.; }
}
pub fn project(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) {
    open(be, spot, Some(t("Move to a project", "Chuyển vào project")), Rc::new(move |be, q| {
        let now = on.same(be, |i| (i.project_id, i.milestone_id));
        let mut v = vec![];
        if fits(q, t("No project", "Không thuộc project")) { let on = on.clone(); v.push(item(Sign::Icon(Icon::PROHIBIT, th().ink3), t("No project", "Không thuộc project"), move |be, w, cx| on.put(be, json!({"projectId": null, "milestoneId": null}), w, cx)).on(now.is_some_and(|n| n.0.is_none()))); }
        for p in query::projects(be.s()) {
            let here = now.is_some_and(|n| n.0 == Some(p.id));
            if p.archived_at.is_some() && !here { continue; }
            if fits(q, &p.name) { let (on, id) = (on.clone(), p.id); v.push(item(Sign::Emoji(p.icon.clone()), p.name.to_string(), move |be, w, cx| on.put(be, json!({"projectId": id, "milestoneId": null}), w, cx)).on(here && now.is_some_and(|n| n.1.is_none()))); }
            for m in query::milestones(be.s()).into_iter().filter(|m| m.project_id == p.id) {
                if q.is_empty() && !here || !fits(q, &format!("{} {}", p.name, m.name)) { continue; }
                let (on, pid, mid) = (on.clone(), p.id, m.id);
                v.push(item(Sign::Icon(Icon::FLAG_BANNER, th().ink3), m.name.to_string(), move |be, w, cx| on.put(be, json!({"projectId": pid, "milestoneId": mid}), w, cx)).on(now.is_some_and(|n| n.1 == Some(mid))).side(p.name.to_string()));
            }
        }
        v
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.wide = 290.; }
}
pub fn cycle(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) {
    open(be, spot, Some(t("Move to a cycle", "Chuyển vào cycle")), Rc::new(move |be, q| {
        let (now, today) = (on.same(be, |i| i.cycle_id), date::today());
        let mut v = vec![];
        if fits(q, t("No cycle", "Không thuộc cycle")) { let on = on.clone(); v.push(item(Sign::Icon(Icon::PROHIBIT, th().ink3), t("No cycle", "Không thuộc cycle"), move |be, w, cx| on.put(be, json!({"cycleId": null}), w, cx)).on(now == Some(None))); }
        for k in query::cycles(be.s()) {
            let here = now == Some(Some(k.id));
            if k.completed_at.is_some() && !here && q.is_empty() || !fits(q, &k.title()) { continue; }
            let (on, id) = (on.clone(), k.id);
            let side = if &*k.start_date <= &*today && &*k.end_date >= &*today && k.completed_at.is_none() { t("now", "đang chạy").to_string() } else { format!("{} – {}", date::show(&k.start_date), date::show(&k.end_date)) };
            v.push(item(Sign::Icon(Icon::ARROWS_CLOCKWISE, th().ink2), k.title(), move |be, w, cx| on.put(be, json!({"cycleId": id}), w, cx)).on(here).side(side));
        }
        v
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.wide = 280.; }
}
pub fn estimate(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) {
    open(be, spot, None, Rc::new(move |be, _| {
        let now = on.same(be, |i| i.estimate);
        std::iter::once(None).chain(ESTIMATES.map(Some)).map(|e| { let on = on.clone(); icon_item(if e.is_none() { Icon::PROHIBIT } else { Icon::HOURGLASS_MEDIUM }, e.map_or(t("No estimate", "Không ước lượng").to_string(), points), move |be, w, cx| on.put(be, json!({"estimate": e}), w, cx)).on(now == Some(e)) }).collect()
    }), w, cx);
}
pub fn points(n: i64) -> String { plural(n as usize, "point", "points", "điểm") }
/// A calendar with the usual days beside it. Dates can be typed too.
pub fn day(be: &mut Be, spot: Spot, value: Option<Day>, clear: bool, pick: impl Fn(&mut Be, Option<Day>, &mut Window, &mut Context<Be>) + 'static, w: &mut Window, cx: &mut Context<Be>) {
    let pick: Rc<dyn Fn(&mut Be, Option<Day>, &mut Window, &mut Context<Be>)> = Rc::new(pick);
    let (p, v) = (pick.clone(), value.clone());
    open(be, spot, Some(t("Fri, 24/12, 3 days…", "Thứ 6, 24/12, 3 ngày…")), Rc::new(move |_, q| {
        let today = date::today();
        let it = |label: String, d: Day| { let p = p.clone(); let side = date::show(&d); icon_item(Icon::CALENDAR_BLANK, label, move |be, w, cx| p(be, Some(d.clone()), w, cx)).side(side) };
        if !q.is_empty() { return date::read(q, &today).map(|d| it(date::near(&d, &today), d)).into_iter().collect(); }
        let n = date::parse(&today).unwrap_or(0);
        let fri = n + (4 - date::weekday(n)).rem_euclid(7);
        let mut l = vec![it(t("Today", "Hôm nay").into(), today.clone()), it(t("Tomorrow", "Ngày mai").into(), date::day(n + 1)), it(t("End of the week", "Cuối tuần này").into(), date::day(fri)), it(t("In a week", "Một tuần nữa").into(), date::day(n + 7))];
        if clear && v.is_some() { let p = p.clone(); l.push(icon_item(Icon::CALENDAR_X, t("Remove the date", "Bỏ ngày"), move |be, w, cx| p(be, None, w, cx)).bad()); }
        l
    }), w, cx);
    let (y, m, _) = date::from_days(date::parse(value.as_deref().unwrap_or(&date::today())).unwrap_or(0));
    if let Some(x) = be.menus.last_mut() { x.month = Some(Month { year: y, month: m, value, pick }); x.at = usize::MAX; x.wide = 244.; }
}
pub fn due(be: &mut Be, spot: Spot, on: On, w: &mut Window, cx: &mut Context<Be>) { let v = on.same(be, |i| i.due_date.clone()).flatten(); day(be, spot, v, true, move |be, d, w, cx| on.put(be, json!({"dueDate": d}), w, cx), w, cx); }

/// Issues by key or title, the freshest first when the words fit equally well.
pub fn find_issues(be: &Be, q: &str, n: usize) -> Vec<std::sync::Arc<Issue>> {
    let q = q.trim();
    let num = q.rsplit('-').next().and_then(|x| x.parse::<i64>().ok());
    let f = text::fold(q);
    let mut v: Vec<(i32, Ms, _)> = be.s().issues.values().filter(|i| i.trashed_at.is_none()).filter_map(|i| {
        if q.is_empty() { return Some((0, i.updated_at, i)); }
        if num == Some(i.number) { return Some((10_000, i.updated_at, i)); }
        text::score(&text::fold(&i.title), &f).map(|k| (k, i.updated_at, i))
    }).collect();
    v.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    v.into_iter().take(n).map(|x| x.2.clone()).collect()
}
/// Picks another issue, for parents and relations.
pub fn issue(be: &mut Be, spot: Spot, hint: &'static str, not: Vec<Id>, none: Option<&'static str>, pick: impl Fn(&mut Be, Option<Id>, &mut Window, &mut Context<Be>) + 'static, w: &mut Window, cx: &mut Context<Be>) {
    let pick = Rc::new(pick);
    open(be, spot, Some(hint), Rc::new(move |be, q| {
        let mut v = vec![];
        if let Some(n) = none && q.is_empty() { let p = pick.clone(); v.push(icon_item(Icon::PROHIBIT, n, move |be, w, cx| p(be, None, w, cx))); }
        v.extend(find_issues(be, q, 30).into_iter().filter(|i| !not.contains(&i.id)).take(9).map(|i| { let (p, id) = (pick.clone(), i.id); item(Sign::status(be.s(), i.status_id), i.title.to_string(), move |be, w, cx| p(be, Some(id), w, cx)).side(be.e.store.issue_key(&i)) }));
        v
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.wide = 380.; }
}
/// Everything below an issue, so it can't become its own grandparent.
pub fn below(be: &Be, id: Id) -> Vec<Id> { let mut v = vec![id]; let mut i = 0; while i < v.len() { let at = v[i]; for x in be.s().issues.values() { if x.parent_id == Some(at) && !v.contains(&x.id) { v.push(x.id); } } i += 1; } v }

/// What can be done with some issues, from a right click, from the three dots, and from the bar for many.
pub fn issue_menu(be: &mut Be, spot: Spot, ids: Vec<Id>, w: &mut Window, cx: &mut Context<Be>) {
    let at = spot.clone();
    open(be, spot, None, Rc::new(move |be, _| {
        let one = if ids.len() == 1 { be.s().issues.get(&ids[0]).cloned() } else { None };
        let mut v = vec![];
        if let Some(i) = &one && i.trashed_at.is_some() {
            let (a, b) = (ids.clone(), ids.clone());
            v.push(icon_item(Icon::ARROW_COUNTER_CLOCKWISE, t("Restore", "Khôi phục"), move |be, w, cx| { let s = act::restore(&a); be.act(s, w, cx); }));
            v.push(icon_item(Icon::TRASH, t("Delete for good", "Xóa hẳn"), move |be, w, cx| purge(be, b.clone(), w, cx)).bad());
            return v;
        }
        if let Some(i) = &one && be.route != Route::Issue(i.id) { let id = i.id; v.push(icon_item(Icon::ARROW_UP_RIGHT, t("Open", "Mở"), move |be, w, cx| be.go(Route::Issue(id), w, cx)).key("↵")); }
        if be.can() {
            type P = fn(&mut Be, Spot, On, &mut Window, &mut Context<Be>);
            for (i, l, k, f) in [(Icon::CIRCLE_HALF, t("Status", "Trạng thái"), "S", status as P), (Icon::CELL_SIGNAL_FULL, t("Priority", "Độ ưu tiên"), "P", priority), (Icon::USER, t("Assignee", "Người làm"), "A", assignee), (Icon::TAG, t("Labels", "Nhãn"), "L", labels), (Icon::FOLDER, "Project", "⇧ P", project), (Icon::ARROWS_CLOCKWISE, "Cycle", "⇧ C", cycle), (Icon::CALENDAR_BLANK, t("Due date", "Hạn"), "⇧ D", due), (Icon::HOURGLASS_MEDIUM, t("Estimate", "Ước lượng"), "⇧ E", estimate)] { let (ids, at) = (ids.clone(), at.clone()); v.push(icon_item(i, l, move |be, w, cx| f(be, at.clone(), On::Issues(ids.clone()), w, cx)).key(k).more()); }
            v.push(Item { act: None, ..head("") }); v.last_mut().unwrap().head = false;
        }
        if let Some(i) = &one {
            let (link, key, branch, id) = (be.link_to(i), be.e.store.issue_key(i), act::branch(&be.e.store, i), i.id);
            let fav = be.s().favorites.values().any(|f| f.target_id == id && Some(f.user_id) == be.me());
            v.push(icon_item(if fav { Icon::STAR_FILL } else { Icon::STAR }, if fav { t("Remove from favourites", "Bỏ khỏi yêu thích") } else { t("Add to favourites", "Thêm vào yêu thích") }, move |be, w, cx| { let s = act::favorite(&be.e.store, FavKind::Issue, id); be.quiet(s, w, cx); }));
            v.push(icon_item(Icon::LINK_SIMPLE, t("Copy link", "Chép link"), move |be, _, cx| be.copy(link.clone(), t("Link copied", "Đã chép link"), cx)));
            v.push(icon_item(Icon::HASH, t("Copy key", "Chép mã"), move |be, _, cx| { let k = key.clone(); be.copy(k.clone(), &t(format!("{k} copied"), format!("Đã chép {k}")), cx); }));
            v.push(icon_item(Icon::GIT_BRANCH, t("Copy branch name", "Chép tên nhánh git"), move |be, _, cx| be.copy(branch.clone(), t("Branch name copied", "Đã chép tên nhánh"), cx)).key("Ctrl ⇧ ."));
            if be.can() {
                v.push(icon_item(Icon::TREE_STRUCTURE, t("New sub-issue", "Tạo việc con"), move |be, w, cx| { let p = be.s().issues.get(&id).map(|i| json!({"parentId": id, "projectId": i.project_id, "milestoneId": i.milestone_id, "cycleId": i.cycle_id})); if let Some(p) = p { crate::create::open(be, p, w, cx); } }));
                v.push(icon_item(Icon::COPY, t("Duplicate", "Nhân bản"), move |be, w, cx| { if let Some(i) = be.s().issues.get(&id).cloned() { let (n, s) = act::duplicate(&be.e.store, &i); be.act(s, w, cx); be.go(Route::Issue(n), w, cx); } }));
            }
        }
        if be.can() { let ids = ids.clone(); v.push(icon_item(Icon::TRASH, t("Move to trash", "Bỏ vào thùng rác"), move |be, w, cx| trash(be, &ids, w, cx)).key("Del").bad()); }
        v
    }), w, cx);
}
pub fn trash(be: &mut Be, ids: &[Id], w: &mut Window, cx: &mut Context<Be>) {
    if let Some(s) = act::trash(&be.e.store, ids) { be.act(s, w, cx); be.list.sel.clear(); if let Route::Issue(i) = be.route && ids.contains(&i) { be.go_back(w, cx); if be.route == Route::Issue(i) { be.go(Route::All, w, cx); } } }
}
pub fn purge(be: &mut Be, ids: Vec<Id>, w: &mut Window, cx: &mut Context<Be>) {
    let n = ids.len();
    confirm(be, t("Delete for good?", "Xóa hẳn?"), t(format!("{} with every comment and file will be gone. This can't be undone.", plural(n, "issue", "issues", "issue")), format!("{n} issue cùng mọi bình luận và file sẽ mất. Không hoàn tác được.")), t("Delete", "Xóa hẳn"), w, cx, move |be, w, cx| { let s = act::purge(&ids); be.act(s, w, cx); be.say(t("Deleted for good", "Đã xóa hẳn"), cx); if matches!(be.route, Route::Issue(_)) { be.go(Route::Trash, w, cx); } });
}

// ---- the palette
/// Words inside descriptions and comments are found by the server, after a short rest from typing.
fn deep(be: &mut Be, q: String, window: &mut Window, cx: &mut Context<Be>) {
    let Some(m) = be.menus.last_mut().filter(|m| m.grand) else { return };
    m.asked = q.clone();
    if q.chars().count() < 2 { m.hits.clear(); m.said.clear(); return; }
    cx.spawn_in(window, async move |be, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(240)).await;
        let _ = be.update_in(cx, |be, w, cx| {
            if be.menus.last().is_none_or(|m| m.asked != q) { return; }
            let path = format!("search?q={}&pages=1&chat=1", io::encode(&q));
            be.ask(w, cx, move |h| h.get(&path), move |be, r, _, _| {
                let Ok(v) = r else { return };
                let hits = v.as_array().or(v["hits"].as_array()).map(|a| a.iter().filter_map(|h| Some((Id::parse(h["pageId"].as_str().or(h["issueId"].as_str())?)?, h["commentId"].as_str().and_then(Id::parse), h["snippet"].as_str().unwrap_or("").to_string()))).collect()).unwrap_or_default();
                if let Some(m) = be.menus.last_mut().filter(|m| m.asked == q) { (m.hits, m.said) = (vec![(q, hits)], crate::chat::found(&v)); }
            });
        });
    }).detach();
}
pub fn palette(be: &mut Be, window: &mut Window, cx: &mut Context<Be>) {
    let spaces: Vec<Item> = crate::spaces::items(be, cx).into_iter().filter(|i| !i.head && !i.on).collect();
    open(be, Spot::Middle, Some(t("Find an issue, a document, a room, a word somebody wrote, or a command", "Tìm issue, tài liệu, đoạn chat, một chữ ai đó đã viết, hoặc lệnh")), Rc::new(move |be, q| {
        let mut v = vec![];
        let near = if q.is_empty() { be.prefs.recent.iter().filter_map(|i| be.s().issues.get(i)).filter(|i| i.trashed_at.is_none()).take(6).cloned().collect() } else { find_issues(be, q, 8) };
        if !near.is_empty() {
            v.push(head(if q.is_empty() { t("Opened lately", "Vừa mở") } else { "Issue" }));
            for i in &near { let id = i.id; v.push(item(Sign::status(be.s(), i.status_id), i.title.to_string(), move |be, w, cx| be.go(Route::Issue(id), w, cx)).side(be.e.store.issue_key(i))); }
        }
        let papers = if q.is_empty() { be.prefs.recent.iter().filter_map(|i| be.s().pages.get(i)).filter(|p| p.trashed_at.is_none()).take(3).cloned().collect() } else { crate::doc::find_pages(be, q, 5) };
        if !papers.is_empty() { v.push(head(t("Documents", "Tài liệu"))); for p in &papers { v.push(crate::doc::page_item(be, p)); } }
        if let Some((_, hits)) = be.menus.last().and_then(|m| m.hits.iter().find(|h| h.0 == q)) {
            let l: Vec<_> = hits.iter().filter(|h| !near.iter().any(|i| i.id == h.0)).filter_map(|h| Some((be.s().issues.get(&h.0).filter(|i| i.trashed_at.is_none())?.clone(), h))).take(8).collect();
            let in_pages: Vec<_> = hits.iter().filter(|h| !papers.iter().any(|p| p.id == h.0)).filter_map(|h| Some((be.s().pages.get(&h.0).filter(|p| p.trashed_at.is_none())?.clone(), h))).take(6).collect();
            if !in_pages.is_empty() { v.push(head(t("In documents", "Trong tài liệu"))); for (p, h) in in_pages { let id = p.id; let name = act::page_name(&p.title); v.push(item(crate::doc::menu_sign(&p), if h.2.is_empty() { name.clone() } else { md::plain(&h.2).replace(['|', '*'], " ").split_whitespace().collect::<Vec<_>>().join(" ") }, move |be, w, cx| be.go(Route::Page(id), w, cx)).side(text::truncate(&name, 28))); } }
            if !l.is_empty() { v.push(head(t("In texts and comments", "Trong mô tả và bình luận"))); for (i, h) in l { let (id, at) = (i.id, h.1); v.push(item(Sign::Icon(if h.1.is_some() { Icon::CHAT_CIRCLE } else { Icon::FILE_TEXT }, th().ink3), if h.2.is_empty() { i.title.to_string() } else { md::plain(&h.2) }, move |be, w, cx| { be.go(Route::Issue(id), w, cx); if let Some(c) = at { crate::issue::aim(be, c, cx); } }).side(format!("{} {}", be.e.store.issue_key(&i), text::truncate(&i.title, 28)))); } }
        }
        if !q.is_empty() {
            let f = text::fold(q);
            let l: Vec<_> = raftmates_core::chat::rooms(be.s(), false).into_iter().filter(|r| text::score(&text::fold(&raftmates_core::chat::title(be.s(), r)), &f).is_some()).take(5).collect();
            if !l.is_empty() { v.push(head("Chat")); for r in l { let id = r.id; v.push(item(crate::chat::sign(be, &r), raftmates_core::chat::title(be.s(), &r), move |be, w, cx| be.go(Route::Room(id), w, cx)).side(text::truncate(&r.topic, 40))); } }
            if let Some(m) = be.menus.last().filter(|m| m.hits.iter().any(|h| h.0 == q) && !m.said.is_empty()) {
                v.push(head(t("Said in the chat", "Trong tin nhắn")));
                for (room, id, n, u, at, words) in m.said.iter().take(8).cloned() { let Some(r) = be.s().rooms.get(&room) else { continue }; let who = u.and_then(|u| be.s().users.get(&u)).cloned(); v.push(item(Sign::Person(who), md::plain(&words), move |be, w, cx| { be.go(Route::Room(room), w, cx); crate::chat::jump(be, id, n, cx); }).side(format!("{} · {}", text::truncate(&raftmates_core::chat::title(be.s(), r), 24), date::ago(at, date::now())))); }
            }
        }
        let to: Vec<Item> = spaces.iter().filter(|i| !q.is_empty() && fits(q, &format!("{} space khong gian", i.label))).cloned().collect();
        if !to.is_empty() { v.push(head(t("Spaces", "Không gian"))); v.extend(to); }
        let cmds: Vec<Item> = commands(be).into_iter().filter(|(_, w)| fits(q, w)).map(|x| x.0).take(if q.is_empty() { 14 } else { 9 }).collect();
        if !cmds.is_empty() { v.push(head(t("Commands", "Lệnh"))); v.extend(cmds); }
        v
    }), window, cx);
    if let Some(m) = be.menus.last_mut() { m.grand = true; }
}
fn commands(be: &Be) -> Vec<(Item, String)> {
    let mut v = vec![];
    let mut add = |i: Item, words: &str| { let w = format!("{} {words}", i.label); v.push((i, w)); };
    let go = |i: Icon, l: &str, r: Route| icon_item(i, l, move |be, w, cx| be.go(r.clone(), w, cx));
    if be.e.phase == raftmates_core::engine::Phase::Ready { for i in crate::spaces::makers() { add(i, "space khong gian group nhom project moi rieng"); } }
    if be.can() { add(icon_item(Icon::PENCIL_SIMPLE, t("New issue", "Tạo issue"), |be, w, cx| crate::create::open(be, json!({}), w, cx)).key("C"), "create them viec new"); }
    add(go(Icon::HOUSE, t("My work", "Việc của mình"), Route::Home).key("G M"), "home");
    add(go(Icon::TRAY, t("Inbox", "Hộp thư"), Route::Inbox).key("G I"), "inbox thong bao");
    add(go(Icon::LIST_CHECKS, t("All issues", "Mọi issue"), Route::All).key("G A"), "tat ca issue board");
    if let Some(k) = query::current_cycle(be.s(), &date::today()) { add(go(Icon::ARROWS_CLOCKWISE, &k.title(), Route::Cycle(k.id)).key("G C"), "cycle now"); }
    add(go(Icon::CALENDAR_CHECK, t("All cycles", "Mọi cycle"), Route::Cycles), "sprint");
    add(go(Icon::FOLDER, t("Projects", "Project"), Route::Projects).key("G P"), "roadmap");
    add(go(Icon::FILE_TEXT, t("Documents", "Tài liệu"), Route::Docs).key("G D"), "wiki docs notes ghi chu");
    if be.can() { add(icon_item(Icon::FILE_TEXT, t("New document", "Tạo trang tài liệu"), |be, w, cx| crate::doc::create(be, None, None, "", "", w, cx)), "create page doc them trang moi"); add(icon_item(Icon::SHAPES, t("New canvas", "Tạo canvas"), |be, w, cx| crate::board::create(be, None, None, "", "", vec![], w, cx)), "create canvas board whiteboard them bang ve moi"); }
    add(go(Icon::CHATS_CIRCLE, t("All chats", "Mọi đoạn chat"), Route::Chat).key("G R"), "chat nhan tin message rooms");
    if be.can() { add(icon_item(Icon::CHATS_CIRCLE, t("New room", "Tạo nhóm chat"), |be, w, cx| crate::chat::room_form(be, None, "", None, None, w, cx)), "chat room create nhom them"); }
    add(go(Icon::TRASH, t("Trash", "Thùng rác"), Route::Trash), "deleted");
    add(go(Icon::GEAR_SIX, t("Settings", "Cài đặt"), Route::Settings(Tab::Me)).key("G S"), "settings");
    if be.admin() { add(go(Icon::USER_PLUS, t("Invite someone", "Mời bạn bè"), Route::Settings(Tab::People)), "invite moi people"); }
    for p in query::projects(be.s()).into_iter().filter(|p| p.archived_at.is_none()) { let id = p.id; add(item(Sign::Emoji(p.icon.clone()), p.name.to_string(), move |be, w, cx| be.go(Route::Project(id), w, cx)).side("Project"), "project"); }
    for x in query::views(be.s()) { let id = x.id; add(item(Sign::Emoji(x.icon.clone()), x.name.to_string(), move |be, w, cx| be.go(Route::View(id), w, cx)).side(t("View", "Bộ lọc")), "view"); }
    let dark = th().dark;
    add(icon_item(if dark { Icon::SUN } else { Icon::MOON }, if dark { t("Light theme", "Giao diện sáng") } else { t("Dark theme", "Giao diện tối") }, move |be, w, cx| crate::settings::set_theme(be, if dark { 1 } else { 2 }, w, cx)), "theme dark light");
    for (n, (en, vi)) in LOOKS.into_iter().enumerate() { if n as u8 != be.prefs.look { add(icon_item(Icon::PALETTE, t(format!("Theme: {en}"), format!("Giao diện: {vi}")), move |be, _, cx| crate::settings::set_look(be, n as u8, cx)), "theme look color giao dien mau canh bien nen"); } }
    add(icon_item(Icon::SPARKLE, if be.prefs.calm { t("Turn animations on", "Bật hiệu ứng") } else { t("Turn animations off", "Tắt hiệu ứng") }, |be, _, cx| crate::settings::set_still(be, !be.prefs.calm, cx)), "motion animation chuyen dong");
    add(icon_item(Icon::SPEAKER_HIGH, if be.prefs.mute { t("Turn sounds on", "Bật âm thanh") } else { t("Turn sounds off", "Tắt âm thanh") }, |be, _, cx| { be.prefs.mute = !be.prefs.mute; be.save_prefs(); cx.notify(); }), "sound mute am thanh tieng");
    if !be.prefs.calm { add(icon_item(Icon::BOAT, t("Watch the opening scene", "Xem lại màn mở app"), |be, _, cx| { be.replay = true; cx.notify(); }), "splash intro man mo app"); }
    add(icon_item(Icon::TRANSLATE, t("Tiếng Việt", "English"), |be, w, cx| crate::settings::set_english(be, !be.prefs.en, w, cx)), "language ngon ngu");
    add(icon_item(Icon::ARROW_COUNTER_CLOCKWISE, t("Undo", "Hoàn tác"), |be, _, cx| be.undo(cx)).key("Ctrl Z"), "");
    add(icon_item(Icon::KEYBOARD, t("Keyboard shortcuts", "Phím tắt"), |be, _, cx| be.show(Dialog::Keys, cx)).key("?"), "help shortcuts");
    add(icon_item(Icon::SIGN_OUT, t("Sign out", "Đăng xuất"), crate::settings::sign_out), "log out");
    v
}
