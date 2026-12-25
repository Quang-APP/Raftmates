//! What a list or a board shows: filters, order, groups, and the numbers for progress.

use std::{cmp::Ordering, collections::HashSet, sync::Arc};

use serde_json::{Value, json};

use crate::{date, lang::t, model::*, store::Store, text::{fold, natural}};

/// Finished work leaves the lists after two weeks.
const RECENT: Ms = 14 * date::DAY;

pub struct Group {
    pub key: String,
    pub name: String,
    pub color: Option<Str>,
    pub issues: Vec<Arc<Issue>>,
    /// What an issue gets when it is dropped here, or made here. `None` when that has no single meaning.
    pub set: Option<Value>,
}
pub struct Shown { pub issues: Vec<Arc<Issue>>, pub hidden: usize }

pub fn by_sort(a: (&str, Id), b: (&str, Id)) -> Ordering { a.0.cmp(b.0).then_with(|| a.1.cmp(&b.1)) }
macro_rules! sorted { ($n:ident, $f:ident, $t:ident) => { pub fn $n(s: &Store) -> Vec<Arc<$t>> { let mut v: Vec<_> = s.$f.values().cloned().collect(); v.sort_by(|a, b| by_sort((&a.sort, a.id), (&b.sort, b.id))); v } }; }
sorted!(milestones, milestones, Milestone);
sorted!(views, views, SavedView);
sorted!(favorites, favorites, Favorite);
sorted!(templates, templates, Template);
sorted!(projects, projects, Project);
pub fn statuses(s: &Store) -> Vec<Arc<Status>> { let mut v: Vec<_> = s.statuses.values().cloned().collect(); v.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| by_sort((&a.sort, a.id), (&b.sort, b.id)))); v }
/// Me first, then by name; people who left stay out unless asked for.
pub fn people(s: &Store, all: bool) -> Vec<Arc<User>> {
    let mut v: Vec<_> = s.users.values().filter(|u| all || u.active).cloned().collect();
    v.sort_by(|a, b| (Some(b.id) == s.me).cmp(&(Some(a.id) == s.me)).then_with(|| b.active.cmp(&a.active)).then_with(|| natural(&a.name, &b.name)));
    v
}
pub fn labels(s: &Store) -> Vec<Arc<Label>> {
    let mut v: Vec<_> = s.labels.values().cloned().collect();
    let group = |l: &Label| if l.is_group { Some(l.name.clone()) } else { l.group_id.and_then(|g| s.labels.get(&g)).map(|g| g.name.clone()) };
    // Loose labels first, then each group with its own.
    v.sort_by(|a, b| match (group(a), group(b)) { (None, None) => natural(&a.name, &b.name), (None, _) => Ordering::Less, (_, None) => Ordering::Greater, (Some(x), Some(y)) => natural(&x, &y).then(b.is_group.cmp(&a.is_group)).then_with(|| natural(&a.name, &b.name)) });
    v
}
pub fn cycles(s: &Store) -> Vec<Arc<Cycle>> { let mut v: Vec<_> = s.cycles.values().cloned().collect(); v.sort_by(|a, b| a.start_date.cmp(&b.start_date).then(a.number.cmp(&b.number))); v }
/// The pages that lie in this one, or directly in a project or the group, in their order.
pub fn pages(s: &Store, parent: Option<Id>, project: Option<Id>) -> Vec<Arc<Page>> {
    let mut v: Vec<_> = s.pages.values().filter(|p| p.trashed_at.is_none() && p.parent_id == parent && (parent.is_some() || p.project_id == project)).cloned().collect();
    v.sort_by(|a, b| by_sort((&a.sort, a.id), (&b.sort, b.id)));
    v
}
/// A page and all that lies in it.
pub fn under(s: &Store, id: Id) -> Vec<Id> {
    let mut out = vec![id];
    let mut n = 0;
    while n < out.len() { let at = out[n]; let more: Vec<Id> = s.pages.values().filter(|p| p.parent_id == Some(at) && !out.contains(&p.id)).map(|p| p.id).collect(); out.extend(more); n += 1; }
    out
}
/// The pages around a page, the outermost first.
pub fn above(s: &Store, id: Id) -> Vec<Arc<Page>> {
    let mut out: Vec<Arc<Page>> = vec![];
    let mut at = s.pages.get(&id).and_then(|p| p.parent_id);
    while let Some(p) = at.and_then(|x| s.pages.get(&x)) && !out.iter().any(|x| x.id == p.id) && p.id != id { at = p.parent_id; out.push(p.clone()); }
    out.reverse();
    out
}
/// Pages whose text names this issue or page.
pub fn naming(s: &Store, id: Id) -> Vec<Arc<Page>> {
    let mut v: Vec<_> = s.pages.values().filter(|p| p.trashed_at.is_none() && p.refs.contains(&id)).cloned().collect();
    v.sort_by_key(|p| (std::cmp::Reverse(p.updated_at), p.id));
    v
}
pub fn current_cycle(s: &Store, today: &str) -> Option<Arc<Cycle>> { cycles(s).into_iter().find(|c| c.completed_at.is_none() && &*c.start_date <= today && &*c.end_date >= today) }
pub fn next_cycle(s: &Store, today: &str) -> Option<Arc<Cycle>> { cycles(s).into_iter().find(|c| c.completed_at.is_none() && &*c.start_date > today) }

/// What stays the same while one list is worked out.
pub struct World<'a> { pub s: &'a Store, pub today: Str, pub now: Ms, blocked: Option<HashSet<Id>>, next: Option<Id> }
impl<'a> World<'a> {
    pub fn new(s: &'a Store) -> World<'a> { World::at(s, date::today(), date::now()) }
    pub fn at(s: &'a Store, today: Str, now: Ms) -> World<'a> { let next = next_cycle(s, &today).map(|c| c.id); World { s, today, now, blocked: None, next } }
}
/// Issues that wait for another open issue.
pub fn blocked(s: &Store) -> HashSet<Id> {
    s.relations.values().filter(|r| r.kind == RelationType::Blocks).filter(|r| s.issues.get(&r.issue_id).is_some_and(|b| b.trashed_at.is_none() && s.kind_of(b).open())).map(|r| r.related_id).collect()
}
pub fn matches(i: &Issue, f: &Filter, w: &World) -> bool {
    if f.values.is_empty() { return true; }
    let s = w.s;
    let is = |v: &str, id: Option<Id>| if v == "none" { id.is_none() } else if v == "me" { id.is_some() && id == s.me } else { id.is_some_and(|x| x.as_str() == v) };
    let one = |v: &str| -> bool {
        match f.field {
            FilterField::Status => i.status_id.as_str() == v,
            FilterField::StatusType => { let k = s.kind_of(i); v == k.as_str() || v == "open" && k.open() }
            FilterField::Assignee => is(v, i.assignee_id),
            FilterField::Creator => is(v, i.created_by),
            FilterField::Priority => v.parse() == Ok(i.priority),
            FilterField::Label => if v == "none" { i.label_ids.is_empty() } else { i.label_ids.iter().any(|l| l.as_str() == v || s.labels.get(l).and_then(|x| x.group_id).is_some_and(|g| g.as_str() == v)) },
            FilterField::Project => is(v, i.project_id),
            FilterField::Milestone => is(v, i.milestone_id),
            FilterField::Cycle => match v {
                "current" => i.cycle_id.and_then(|c| s.cycles.get(&c)).is_some_and(|c| c.completed_at.is_none() && c.start_date <= w.today && c.end_date >= w.today),
                "next" => i.cycle_id.is_some() && i.cycle_id == w.next,
                v => is(v, i.cycle_id),
            },
            FilterField::Due => match (&i.due_date, v) {
                (d, "none") => d.is_none(),
                (None, _) => false,
                (Some(d), "overdue") => *d < w.today && s.kind_of(i).open(),
                (Some(d), "today") => *d == w.today,
                (Some(d), "week") => *d >= w.today && *d <= date::add(&w.today, 7),
                (_, v) => v == "any",
            },
            FilterField::Relation => match v { "blocked" => w.blocked.as_ref().is_some_and(|b| b.contains(&i.id)), "parent" => i.parent_id.is_none(), "sub" => i.parent_id.is_some(), _ => false },
            FilterField::Text => { let h = format!("{} {}", fold(&i.title), fold(&s.issue_key(i))); fold(v).split_whitespace().all(|x| h.contains(x)) }
        }
    };
    f.values.iter().any(|v| one(v)) != f.not
}
pub fn select(c: &ViewConfig, scope: &[Filter], w: &mut World) -> Shown {
    let s = w.s;
    let fs: Vec<&Filter> = scope.iter().chain(&c.filters).collect();
    if w.blocked.is_none() && fs.iter().any(|f| f.field == FilterField::Relation) { w.blocked = Some(blocked(s)); }
    let closed: HashSet<Id> = s.statuses.values().filter(|x| !x.kind.open()).map(|x| x.id).collect();
    // Asking for finished work by name shows all of it.
    let asked = fs.iter().any(|f| !f.not && match f.field { FilterField::Status => f.values.iter().any(|v| Id::parse(v).is_some_and(|v| closed.contains(&v))), FilterField::StatusType => f.values.iter().any(|v| v == "done" || v == "canceled"), _ => false });
    let (mut issues, mut hidden) = (vec![], 0);
    for i in s.issues.values() {
        if i.trashed_at.is_some() || !c.show_sub && i.parent_id.is_some() || !fs.iter().all(|f| matches(i, f, w)) { continue; }
        if !asked && c.show_done != ShowDone::All && closed.contains(&i.status_id) && (c.show_done == ShowDone::None || w.now - i.completed_at.or(i.canceled_at).unwrap_or(i.updated_at) > RECENT) { hidden += 1; continue; }
        issues.push(i.clone());
    }
    Shown { issues, hidden }
}
fn weight(p: u8) -> u8 { if p == 0 { 5 } else { p } }
pub fn order(by: SortBy) -> impl Fn(&Arc<Issue>, &Arc<Issue>) -> Ordering {
    move |a, b| {
        let own = || a.sort.cmp(&b.sort).then_with(|| b.number.cmp(&a.number)).then_with(|| a.id.cmp(&b.id));
        let due = || match (&a.due_date, &b.due_date) { (Some(x), Some(y)) => x.cmp(y), (Some(_), None) => Ordering::Less, (None, Some(_)) => Ordering::Greater, _ => Ordering::Equal };
        match by {
            SortBy::Manual => own(),
            SortBy::Priority => weight(a.priority).cmp(&weight(b.priority)).then_with(due).then_with(own),
            SortBy::Updated => b.updated_at.cmp(&a.updated_at).then_with(own),
            SortBy::Created => b.created_at.cmp(&a.created_at).then_with(own),
            SortBy::Due => due().then_with(|| weight(a.priority).cmp(&weight(b.priority))).then_with(own),
            SortBy::Title => natural(&a.title, &b.title).then_with(own),
        }
    }
}
pub fn priority_name(p: u8) -> &'static str { t(["No priority", "Urgent", "High", "Medium", "Low"], ["Không ưu tiên", "Khẩn cấp", "Cao", "Vừa", "Thấp"])[(p as usize).min(4)] }

pub fn group(mut list: Vec<Arc<Issue>>, c: &ViewConfig, scope: &[Filter], s: &Store) -> Vec<Group> {
    if c.sort_by == SortBy::Title { list.sort_by_cached_key(|i| fold(&i.title)); }
    list.sort_by(order(c.sort_by));
    let g = |key: String, name: String, color: Option<&Str>, set: Option<Value>| Group { key, name, color: color.cloned(), issues: vec![], set };
    let none = |name: &str, field: &str| Group { key: "none".into(), name: name.into(), color: None, issues: vec![], set: (!field.is_empty()).then(|| json!({field: null})) };
    let used = |f: &dyn Fn(&Issue) -> bool| list.iter().any(|i| f(i));
    let mut gs: Vec<Group> = match c.group_by {
        GroupBy::Status => statuses(s).iter().map(|x| g(x.id.to_string(), x.name.to_string(), Some(&x.color), Some(json!({"statusId": x.id})))).collect(),
        GroupBy::Assignee => std::iter::once(none(t("No one yet", "Chưa có ai"), "assigneeId")).chain(people(s, true).iter().filter(|u| u.active || used(&|i| i.assignee_id == Some(u.id))).map(|u| g(u.id.to_string(), u.name.to_string(), Some(&u.color), u.active.then(|| json!({"assigneeId": u.id}))))).collect(),
        GroupBy::Priority => [1, 2, 3, 4, 0].iter().map(|&p| g(p.to_string(), priority_name(p).into(), None, Some(json!({"priority": p})))).collect(),
        GroupBy::Project => projects(s).iter().filter(|p| p.archived_at.is_none() || used(&|i| i.project_id == Some(p.id))).map(|p| g(p.id.to_string(), format!("{} {}", p.icon, p.name), Some(&p.color), Some(json!({"projectId": p.id})))).chain([none(t("No project", "Không có project"), "projectId")]).collect(),
        GroupBy::Milestone => {
            let only = scope.iter().find(|f| f.field == FilterField::Project && !f.not).map(|f| &f.values);
            let place = |m: &Milestone| s.projects.get(&m.project_id).map_or("".into(), |p| p.sort.clone());
            let mut ms: Vec<_> = milestones(s).into_iter().filter(|m| match only { Some(v) => v.iter().any(|x| x == m.project_id.as_str()), None => used(&|i| i.milestone_id == Some(m.id)) }).collect();
            ms.sort_by_key(|m| place(m));
            ms.iter().map(|m| g(m.id.to_string(), m.name.to_string(), s.projects.get(&m.project_id).map(|p| &p.color), Some(json!({"milestoneId": m.id})))).chain([none(t("No milestone", "Không có milestone"), "milestoneId")]).collect()
        }
        GroupBy::Cycle => cycles(s).iter().filter(|x| x.completed_at.is_none() || used(&|i| i.cycle_id == Some(x.id))).map(|x| g(x.id.to_string(), x.title(), None, x.completed_at.is_none().then(|| json!({"cycleId": x.id})))).chain([none(t("Not planned", "Chưa xếp cycle"), "cycleId")]).collect(),
        GroupBy::Label => labels(s).iter().filter(|l| !l.is_group && used(&|i| i.label_ids.contains(&l.id))).map(|l| g(l.id.to_string(), l.name.to_string(), Some(&l.color), None)).chain([none(t("No label", "Không có nhãn"), "")]).collect(),
        GroupBy::None => vec![g("all".into(), String::new(), None, Some(json!({})))],
    };
    for i in &list {
        let one = |id: Option<Id>, known: bool| vec![id.filter(|_| known).map_or("none".to_string(), |x| x.to_string())];
        let keys = match c.group_by {
            GroupBy::Status => vec![i.status_id.to_string()],
            GroupBy::Assignee => one(i.assignee_id, i.assignee_id.is_some_and(|x| s.users.contains_key(&x))),
            GroupBy::Priority => vec![i.priority.to_string()],
            GroupBy::Project => one(i.project_id, i.project_id.is_some_and(|x| s.projects.contains_key(&x))),
            GroupBy::Milestone => one(i.milestone_id, i.milestone_id.is_some_and(|x| s.milestones.contains_key(&x))),
            GroupBy::Cycle => one(i.cycle_id, i.cycle_id.is_some_and(|x| s.cycles.contains_key(&x))),
            GroupBy::Label => { let l: Vec<_> = i.label_ids.iter().filter(|l| s.labels.contains_key(l)).map(ToString::to_string).collect(); if l.is_empty() { vec!["none".into()] } else { l } }
            GroupBy::None => vec!["all".into()],
        };
        for k in keys { if let Some(g) = gs.iter_mut().find(|g| g.key == k) { g.issues.push(i.clone()); } }
    }
    gs
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Progress { pub done: usize, pub started: usize, pub total: usize }
impl Progress {
    pub fn part(self) -> f32 { if self.total == 0 { 0.0 } else { self.done as f32 / self.total as f32 } }
    /// 100 only when everything is finished.
    pub fn percent(self) -> usize { if self.total == 0 { 0 } else { self.done * 100 / self.total } }
}
/// Dropped work does not count.
pub fn progress<'a>(list: impl IntoIterator<Item = &'a Arc<Issue>>, s: &Store) -> Progress {
    let mut p = Progress::default();
    for i in list {
        if i.trashed_at.is_some() { continue; }
        match s.kind_of(i) { StatusType::Canceled => continue, StatusType::Done => p.done += 1, StatusType::Started => p.started += 1, _ => {} }
        p.total += 1;
    }
    p
}
/// For each day of a cycle up to today: how much was planned and how much was finished by its end.
pub fn burnup(c: &Cycle, s: &Store, today: &str) -> Vec<(usize, usize)> {
    let list: Vec<(Str, Option<Str>)> = s.issues.values().filter(|i| i.cycle_id == Some(c.id) && i.trashed_at.is_none() && s.kind_of(i) != StatusType::Canceled).map(|i| (i.cycle_added_at.map_or("".into(), date::day_of), i.completed_at.map(date::day_of))).collect();
    let days = date::between(&c.start_date, &c.end_date).clamp(0, 370);
    (0..=days).map(|n| date::add(&c.start_date, n)).take_while(|d| &**d <= today).map(|d| (list.iter().filter(|x| x.0 <= d).count(), list.iter().filter(|x| x.1.as_ref().is_some_and(|y| *y <= d)).count())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::issue;
    fn world() -> (Store, Vec<Id>) {
        let ids: Vec<Id> = (0..12).map(|_| Id::new()).collect();
        let st = |i: usize, name: &str, kind: &str, sort: &str| json!({"id": ids[i], "name": name, "type": kind, "color": "#112233", "sort": sort});
        let mut v = vec![];
        for (n, (status, extra)) in [
            (0, json!({"priority": 3, "assigneeId": ids[4], "dueDate": "2026-12-20"})), (0, json!({"priority": 1, "labelIds": [ids[7]], "dueDate": "2026-12-24"})), (1, json!({"projectId": ids[5], "milestoneId": ids[6], "title": "Sửa lỗi Đăng nhập"})),
            (2, json!({"completedAt": 1000, "projectId": ids[5]})), (2, json!({"completedAt": 100 * date::DAY})), (3, json!({"canceledAt": 100 * date::DAY})), (0, json!({"trashedAt": 5})), (0, json!({"cycleId": ids[9], "cycleAddedAt": 1})),
        ].into_iter().enumerate() {
            let mut i = issue(n as i64 + 1, ids[status]);
            for (k, x) in extra.as_object().unwrap() { i[k] = x.clone(); }
            v.push(i);
        }
        let parent = v[0]["id"].clone(); v[1]["parentId"] = parent;
        let mut s = Store::default();
        s.reset(Some(ids[4]), 1, json!({
            "workspace": [{"id": "ws", "name": "N", "key": "BE", "tz": "UTC", "cycleWeeks": 2, "cycleAuto": false, "createdAt": 0}],
            "status": [st(2, "Xong", "done", "a0"), st(0, "Làm", "todo", "a1"), st(1, "Đang", "started", "a0"), st(3, "Bỏ", "canceled", "a0")],
            "user": [{"id": ids[4], "handle": "z", "name": "Zoe", "role": "owner", "color": "#112233", "avatarId": null, "active": true, "createdAt": 0}, {"id": ids[8], "handle": "a", "name": "An", "role": "member", "color": "#112233", "avatarId": null, "active": true, "createdAt": 0}],
            "project": [{"id": ids[5], "name": "P", "summary": "", "icon": "x", "color": "#112233", "status": "active", "leadId": null, "startDate": null, "targetDate": null, "sort": "a0", "health": null, "createdAt": 0, "archivedAt": null}],
            "milestone": [{"id": ids[6], "projectId": ids[5], "name": "M", "description": "", "targetDate": null, "sort": "a0"}],
            "label": [{"id": ids[10], "name": "Mảng", "color": "#112233", "description": "", "isGroup": true, "groupId": null}, {"id": ids[7], "name": "UI", "color": "#112233", "description": "", "isGroup": false, "groupId": ids[10]}],
            "cycle": [{"id": ids[9], "number": 3, "name": "", "goal": "", "startDate": "2026-12-20", "endDate": "2026-12-30", "completedAt": null, "stats": null}],
            "relation": [{"id": ids[11], "issueId": v[0]["id"], "relatedId": v[1]["id"], "type": "blocks"}],
            "issue": v,
        }).as_object().unwrap());
        (s, ids)
    }
    fn nums(s: &Store, c: &ViewConfig, scope: &[Filter]) -> (Vec<i64>, usize) {
        let mut w = World::at(s, "2026-12-24".into(), 101 * date::DAY);
        let r = select(c, scope, &mut w);
        let mut v: Vec<i64> = r.issues.iter().map(|i| i.number).collect();
        v.sort();
        (v, r.hidden)
    }
    #[test]
    fn filters() {
        let (s, ids) = world();
        let c = ViewConfig::default();
        let one = |f: FilterField, v: &str| nums(&s, &c, &[Filter::is(f, v)]).0;
        assert_eq!(nums(&s, &c, &[]), (vec![1, 2, 3, 5, 6, 8], 1));
        assert_eq!(nums(&s, &ViewConfig { show_done: ShowDone::None, ..c.clone() }, &[]), (vec![1, 2, 3, 8], 3));
        assert_eq!(nums(&s, &ViewConfig { show_done: ShowDone::All, show_sub: false, ..c.clone() }, &[]).0, [1, 3, 4, 5, 6, 8]);
        assert_eq!(one(FilterField::StatusType, "done"), [4, 5]);
        assert_eq!(one(FilterField::StatusType, "open"), [1, 2, 3, 8]);
        assert_eq!(one(FilterField::Assignee, "me"), [1]);
        assert_eq!(one(FilterField::Assignee, "none"), [2, 3, 5, 6, 8]);
        assert_eq!(one(FilterField::Priority, "1"), [2]);
        assert_eq!(one(FilterField::Label, ids[10].as_str()), [2]);
        assert_eq!(one(FilterField::Label, "none"), [1, 3, 5, 6, 8]);
        assert_eq!(one(FilterField::Due, "overdue"), [1]);
        assert_eq!(one(FilterField::Due, "today"), [2]);
        assert_eq!(one(FilterField::Due, "week"), [2]);
        assert_eq!(one(FilterField::Cycle, "current"), [8]);
        assert_eq!(one(FilterField::Cycle, "next"), Vec::<i64>::new());
        assert_eq!(one(FilterField::Relation, "blocked"), [2]);
        assert_eq!(one(FilterField::Relation, "sub"), [2]);
        assert_eq!(one(FilterField::Text, "dang nhap LOI"), [3]);
        assert_eq!(one(FilterField::Text, "be-8"), [8]);
        assert_eq!(nums(&s, &c, &[Filter { field: FilterField::Assignee, not: true, values: vec!["me".into()] }]).0, [2, 3, 5, 6, 8]);
        assert_eq!(nums(&s, &c, &[Filter { field: FilterField::Assignee, not: false, values: vec![] }]).0.len(), 6);
    }
    #[test]
    fn groups_and_order() {
        let (s, _) = world();
        for by in GroupBy::ALL {
            let c = ViewConfig { group_by: *by, show_done: ShowDone::All, ..Default::default() };
            let list = select(&c, &[], &mut World::new(&s)).issues;
            let n = list.len();
            let gs = group(list, &c, &[], &s);
            assert_eq!(gs.iter().map(|g| g.issues.len()).sum::<usize>(), n, "{by:?}");
        }
        let c = ViewConfig { show_done: ShowDone::All, ..Default::default() };
        let gs = group(select(&c, &[], &mut World::new(&s)).issues, &c, &[], &s);
        assert_eq!(gs.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Làm", "Đang", "Xong", "Bỏ"]);
        assert_eq!(gs[0].issues.iter().map(|i| i.number).collect::<Vec<_>>(), [1, 2, 8]);
        let c = ViewConfig { sort_by: SortBy::Priority, group_by: GroupBy::None, ..c };
        assert_eq!(group(select(&c, &[], &mut World::new(&s)).issues, &c, &[], &s)[0].issues[0].number, 2);
        assert_eq!(&*people(&s, true)[0].name, "Zoe");
        assert_eq!(labels(&s).iter().map(|l| &*l.name).collect::<Vec<_>>(), ["Mảng", "UI"]);
    }
    #[test]
    fn numbers() {
        let (s, ids) = world();
        let all = s.issues.values().collect::<Vec<_>>();
        assert_eq!(progress(all, &s), Progress { done: 2, started: 1, total: 6 });
        assert_eq!(Progress { done: 199, started: 0, total: 200 }.percent(), 99);
        let c = s.cycles[&ids[9]].clone();
        assert_eq!(burnup(&c, &s, "2026-12-22"), [(1, 0); 3]);
        assert_eq!(burnup(&c, &s, "2026-12-01"), []);
    }
}
