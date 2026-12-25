//! Everything a person can do, as operations for the server plus what the screen shows in the meantime, plus the way back.

use std::{collections::HashMap, sync::Arc};

use serde_json::{Map, Value, json};

use crate::{date, lang::{plural, t}, md, model::*, query, rank, store::{Op, Patch, Store, op}, text};

/// One thing I did. `back` undoes it.
#[derive(Clone, Debug, Default)]
pub struct Step { pub label: String, pub ops: Vec<Op>, pub patches: Vec<Patch>, pub back: Option<(Vec<Op>, Vec<Patch>)>, /** Some issue became done. */ pub finished: bool }
impl Step {
    fn one(name: &str, args: Value, patches: Vec<Patch>) -> Step { Step { ops: vec![op(name, args)], patches, ..Step::default() } }
}
fn obj(v: Value) -> Map<String, Value> { match v { Value::Object(m) => m, _ => Map::new() } }
fn val<T: serde::Serialize>(v: &T) -> Value { serde_json::to_value(v).unwrap_or(Value::Null) }

const FIELDS: [&str; 12] = ["title", "statusId", "priority", "assigneeId", "labelIds", "projectId", "milestoneId", "cycleId", "parentId", "estimate", "dueDate", "sort"];
fn status_kind(s: &Store, v: &Value) -> Option<StatusType> { v.as_str().and_then(Id::parse).and_then(|i| s.statuses.get(&i)).map(|x| x.kind) }

/// The same follow-up fields the server sets, so the screen is right before the answer comes.
fn derive(s: &Store, i: &Issue, p: &Map<String, Value>) -> Map<String, Value> {
    let now = date::now();
    let mut o = p.clone();
    o.insert("updatedAt".into(), json!(now));
    if let Some(k) = p.get("statusId").and_then(|v| status_kind(s, v)) {
        o.insert("startedAt".into(), json!(i.started_at.or(matches!(k, StatusType::Started | StatusType::Done).then_some(now))));
        o.insert("completedAt".into(), json!((k == StatusType::Done).then(|| i.completed_at.unwrap_or(now))));
        o.insert("canceledAt".into(), json!((k == StatusType::Canceled).then(|| i.canceled_at.unwrap_or(now))));
    }
    if p.get("projectId").is_some_and(|v| *v != val(&i.project_id)) && !p.contains_key("milestoneId") { o.insert("milestoneId".into(), Value::Null); }
    if let Some(m) = p.get("milestoneId").and_then(Value::as_str).and_then(Id::parse).and_then(|m| s.milestones.get(&m)) { o.insert("projectId".into(), json!(m.project_id)); }
    if let Some(c) = p.get("cycleId") { o.insert("cycleAddedAt".into(), if c.is_null() { Value::Null } else { json!(now) }); }
    o
}
/// Changes some issues. `f` gives the new fields for each.
pub fn update(s: &Store, ids: &[Id], f: impl Fn(&Issue) -> Value) -> Option<Step> {
    let (mut st, mut back) = (Step::default(), (vec![], vec![]));
    for id in ids {
        let Some(i) = s.issues.get(id).filter(|i| i.trashed_at.is_none()) else { continue };
        let now = obj(val(i.as_ref()));
        let ch: Map<String, Value> = obj(f(i)).into_iter().filter(|(k, v)| now.get(k) != Some(v)).collect();
        if ch.is_empty() { continue; }
        let d = derive(s, i, &ch);
        let mut b: Map<String, Value> = FIELDS.iter().filter(|k| ch.contains_key(**k) || matches!(**k, "milestoneId" | "projectId") && d.contains_key(**k)).map(|k| ((*k).to_string(), now[*k].clone())).collect();
        if d.get("completedAt").is_some_and(|v| !v.is_null()) && i.completed_at.is_none() { st.finished = true; }
        st.ops.push(op("issue.update", with_id(*id, &ch)));
        st.patches.push(Patch::set("issue", *id, Value::Object(d)));
        back.0.push(op("issue.update", with_id(*id, &b)));
        for k in ["startedAt", "completedAt", "canceledAt", "cycleAddedAt"] { b.insert(k.into(), now[k].clone()); }
        back.1.push(Patch::set("issue", *id, Value::Object(b)));
    }
    if st.ops.is_empty() { return None; }
    st.label = if st.ops.len() == 1 { t("Updated", "Đã cập nhật").into() } else { plural(st.ops.len(), "issue updated", "issues updated", "issue đã cập nhật") };
    st.back = Some(back);
    Some(st)
}
fn with_id(id: Id, m: &Map<String, Value>) -> Value { let mut m = m.clone(); m.insert("id".into(), json!(id)); Value::Object(m) }

pub fn default_status(s: &Store, first: &[StatusType]) -> Option<Id> {
    let all = query::statuses(s);
    first.iter().chain(&[StatusType::Todo, StatusType::Backlog, StatusType::Triage]).find_map(|k| all.iter().find(|x| x.kind == *k)).or(all.first()).map(|x| x.id)
}
fn top<'a>(it: impl Iterator<Item = &'a Str>) -> String { rank::between(None, it.min().map(|s| &**s)) }
pub fn end<'a>(it: impl Iterator<Item = &'a Str>) -> String { rank::between(it.max().map(|s| &**s), None) }

/// A new issue. `fields` may hold any of the issue's own fields; the rest gets sensible values.
pub fn create(s: &Store, title: &str, fields: Value, desc: &str, files: &[Id]) -> (Id, Step) {
    let (id, now) = (Id::new(), date::now());
    let mut f: Map<String, Value> = obj(fields).into_iter().filter(|(k, _)| FIELDS.contains(&k.as_str())).collect();
    f.insert("title".into(), json!(title.trim()));
    if !f.contains_key("statusId") { f.insert("statusId".into(), json!(default_status(s, &[]))); }
    if !f.contains_key("sort") { let st = f["statusId"].as_str().and_then(Id::parse); f.insert("sort".into(), json!(top(s.issues.values().filter(|i| Some(i.status_id) == st).map(|i| &i.sort)))); }
    let blank = json!({
        "id": id, "number": 0, "title": "", "statusId": f["statusId"], "priority": 0, "assigneeId": null, "labelIds": [], "projectId": null, "milestoneId": null, "cycleId": null, "parentId": null, "estimate": null, "dueDate": null,
        "sort": "a0", "createdBy": s.me, "createdAt": now, "updatedAt": now, "startedAt": null, "completedAt": null, "canceledAt": null, "trashedAt": null, "cycleAddedAt": null, "subscriberIds": s.me.into_iter().collect::<Vec<_>>(),
        "hasDesc": !desc.trim().is_empty(), "commentCount": 0, "fileCount": files.len(), "reactions": {},
    });
    let mut put = obj(blank.clone());
    if let Ok(b) = serde_json::from_value::<Issue>(blank) { put.extend(derive(s, &b, &f)); }
    let mut args = with_id(id, &f);
    if !desc.trim().is_empty() { args["desc"] = json!(desc.trim_end()); }
    if !files.is_empty() { args["fileIds"] = json!(files); }
    let mut patches = vec![Patch::put("issue", id, Value::Object(put))];
    if !desc.trim().is_empty() { patches.push(Patch::put("description", id, json!({"id": id, "doc": desc.trim_end(), "version": 0, "userId": s.me, "at": now}))); }
    let back = (vec![op("issue.trash", json!({"id": id}))], vec![Patch::set("issue", id, json!({"trashedAt": now}))]);
    (id, Step { label: t("Issue created", "Đã tạo issue").into(), ops: vec![op("issue.create", args)], patches, back: Some(back), finished: false })
}
pub fn trash(s: &Store, ids: &[Id]) -> Option<Step> {
    let l: Vec<&Arc<Issue>> = ids.iter().filter_map(|i| s.issues.get(i)).filter(|i| i.trashed_at.is_none()).collect();
    if l.is_empty() { return None; }
    let each = |name: &str| l.iter().map(|i| op(name, json!({"id": i.id}))).collect::<Vec<_>>();
    let set = |v: Value| l.iter().map(|i| Patch::set("issue", i.id, json!({"trashedAt": v}))).collect::<Vec<_>>();
    let label = if let [i] = l[..] { let k = s.issue_key(i); t(format!("{k} moved to the trash"), format!("Đã chuyển {k} vào thùng rác")) } else { plural(l.len(), "issue in the trash", "issues in the trash", "issue vào thùng rác") };
    Some(Step { label, ops: each("issue.trash"), patches: set(json!(date::now())), back: Some((each("issue.restore"), set(Value::Null))), finished: false })
}
pub fn restore(ids: &[Id]) -> Step { Step { label: t("Restored", "Đã khôi phục").into(), ops: ids.iter().map(|i| op("issue.restore", json!({"id": i}))).collect(), patches: ids.iter().map(|i| Patch::set("issue", *i, json!({"trashedAt": null}))).collect(), ..Step::default() } }
pub fn purge(ids: &[Id]) -> Step { Step { label: t("Deleted for good", "Đã xóa hẳn").into(), ops: ids.iter().map(|i| op("issue.purge", json!({"id": i}))).collect(), patches: ids.iter().map(|i| Patch::del("issue", *i)).collect(), ..Step::default() } }
pub fn duplicate(s: &Store, i: &Issue) -> (Id, Step) {
    let mut f = obj(val(i));
    f.remove("sort");
    if !s.kind_of(i).open() { f.remove("statusId"); }
    let d = s.descriptions.get(&i.id).and_then(|d| d.doc.clone()).unwrap_or("".into());
    create(s, &i.title, Value::Object(f), &d, &[])
}
/// Adds or removes one label. Inside a group there is one at a time.
pub fn toggle_label(s: &Store, cur: &[Id], id: Id) -> Vec<Id> {
    if cur.contains(&id) { return cur.iter().filter(|x| **x != id).copied().collect(); }
    let group = s.labels.get(&id).and_then(|l| l.group_id);
    cur.iter().filter(|x| group.is_none() || s.labels.get(x).and_then(|l| l.group_id) != group).copied().chain([id]).collect()
}
/// Puts `ids` before position `at` of `list` (which no longer holds them). Neighbours with the same key are spread out.
pub fn place(list: &[Arc<Issue>], at: usize, ids: &[Id]) -> HashMap<Id, String> {
    let at = at.min(list.len());
    let (a, b) = (at.checked_sub(1).map(|k| &*list[k].sort), list.get(at).map(|i| &*i.sort));
    let fits = !matches!((a, b), (Some(a), Some(b)) if a >= b);
    if fits && let Some(k) = rank::many(a, b, ids.len()) && k.iter().all(|k| k.len() < 60) { return ids.iter().copied().zip(k).collect(); }
    let all: Vec<Id> = list[..at].iter().map(|i| i.id).chain(ids.iter().copied()).chain(list[at..].iter().map(|i| i.id)).collect();
    let keys = rank::many(None, None, all.len()).unwrap_or_default();
    all.into_iter().zip(keys).collect()
}

// ---- texts, comments, links
pub fn describe(s: &Store, id: Id, doc: &str, base: i64, force: bool) -> Step {
    let doc = doc.trim_end();
    let v = if doc.trim().is_empty() { Value::Null } else { json!(doc) };
    let mut args = json!({"id": id, "doc": v, "base": base});
    if force { args["force"] = json!(true); }
    let shown = if s.descriptions.contains_key(&id) { Patch::set("description", id, json!({"doc": v})) } else { Patch::put("description", id, json!({"id": id, "doc": v, "version": base, "userId": s.me, "at": date::now()})) };
    Step::one("issue.describe", args, vec![shown, Patch::set("issue", id, json!({"hasDesc": !v.is_null()}))])
}
pub fn subscribe(s: &Store, i: &Issue, on: bool) -> Step {
    let mut l: Vec<Id> = i.subscriber_ids.iter().copied().filter(|x| Some(*x) != s.me).collect();
    if on { l.extend(s.me); }
    Step::one("issue.subscribe", json!({"id": i.id, "on": on}), vec![Patch::set("issue", i.id, json!({"subscriberIds": l}))])
}
pub fn comment(s: &Store, issue: Id, body: &str, parent: Option<Id>) -> (Id, Step) {
    let (id, body) = (Id::new(), body.trim_end());
    let n = s.issues.get(&issue).map_or(0, |i| i.comment_count);
    let put = json!({"id": id, "issueId": issue, "userId": s.me, "parentId": parent, "body": body, "createdAt": date::now(), "editedAt": null, "reactions": {}});
    (id, Step::one("comment.create", json!({"id": id, "issueId": issue, "parentId": parent, "body": body}), vec![Patch::put("comment", id, put), Patch::set("issue", issue, json!({"commentCount": n + 1}))]))
}
pub fn edit_comment(c: &Comment, body: &str) -> Step { let b = body.trim_end(); Step::one("comment.update", json!({"id": c.id, "body": b}), vec![Patch::set("comment", c.id, json!({"body": b, "editedAt": date::now()}))]) }
/// Settles a talk, or opens it again.
pub fn close_comment(s: &Store, c: &Comment, on: bool) -> Step { Step::one("comment.close", json!({"id": c.id, "on": on}), vec![Patch::set("comment", c.id, json!({"closedAt": on.then(date::now), "closedBy": s.me.filter(|_| on)}))]) }
pub fn delete_comment(s: &Store, c: &Comment) -> Step {
    let mut p = vec![Patch::del("comment", c.id)];
    p.extend(s.comments.values().filter(|x| x.parent_id == Some(c.id)).map(|x| Patch::del("comment", x.id)));
    if let Some(i) = s.issues.get(&c.issue_id) { p.push(Patch::set("issue", i.id, json!({"commentCount": (i.comment_count - p.len() as i64).max(0)}))); }
    Step::one("comment.delete", json!({"id": c.id}), p)
}
/// Adds my reaction, or takes it back. Works on issues and on comments.
pub fn react(s: &Store, c: &Comment, emoji: &str) -> Step { flip(s, "comment", c.id, &c.reactions, emoji) }
pub fn react_issue(s: &Store, i: &Issue, emoji: &str) -> Step { flip(s, "issue", i.id, &i.reactions, emoji) }
pub(crate) fn flip(s: &Store, what: &str, id: Id, now: &std::collections::BTreeMap<String, Vec<Id>>, emoji: &str) -> Step {
    let mut r = now.clone();
    let l = r.entry(emoji.into()).or_default();
    let on = !s.me.is_some_and(|m| l.contains(&m));
    l.retain(|x| Some(*x) != s.me);
    if on { l.extend(s.me); }
    r.retain(|_, l| !l.is_empty());
    Step::one(&format!("{what}.react"), json!({"id": id, "emoji": emoji, "on": on}), vec![Patch::set(what, id, json!({"reactions": r}))])
}
pub fn relate(s: &Store, issue: Id, related: Id, kind: RelationType) -> Step {
    let id = Id::new();
    let mut p: Vec<Patch> = s.relations.values().filter(|r| (r.issue_id, r.related_id) == (issue, related) || (r.issue_id, r.related_id) == (related, issue)).map(|r| Patch::del("relation", r.id)).collect();
    let v = json!({"id": id, "issueId": issue, "relatedId": related, "type": kind});
    p.push(Patch::put("relation", id, v.clone()));
    Step::one("relation.create", v, p)
}
pub fn link(s: &Store, issue: Id, url: &str, title: &str) -> Option<Step> {
    let url = md::safe_url(url).filter(|u| u.starts_with("http"))?;
    let id = Id::new();
    let site = site(url);
    Some(Step::one("link.create", json!({"id": id, "issueId": issue, "url": url, "title": title}), vec![Patch::put("link", id, json!({"id": id, "issueId": issue, "url": url, "title": if title.is_empty() { &site } else { title }, "description": "", "site": site, "hasImage": false, "source": "user", "state": null, "createdBy": s.me, "createdAt": date::now()}))]))
}
pub fn site(url: &str) -> String { url.split_once("://").map_or(url, |x| x.1).split(['/', '?', '#', ':']).next().unwrap_or("").trim_start_matches("www.").into() }
pub fn delete_file(s: &Store, f: &FileMeta) -> Step {
    let count = |d: i64| f.issue_id.and_then(|i| s.issues.get(&i)).map(|i| Patch::set("issue", i.id, json!({"fileCount": (i.file_count + d).max(0)})));
    let mut p = vec![Patch::set("file", f.id, json!({"deletedAt": date::now()}))];
    p.extend(count(-1));
    Step { label: t(format!("Deleted {}", f.name), format!("Đã xóa {}", f.name)), ops: vec![op("file.delete", json!({"id": f.id}))], patches: p, back: Some((vec![op("file.restore", json!({"id": f.id}))], vec![Patch::set("file", f.id, json!({"deletedAt": null}))])), finished: false }
}

// ---- the small tables: labels, projects, milestones, cycles, views, statuses
/// `extra` is what the server fills in by itself.
pub fn add(m: &str, v: Value, extra: Value) -> (Id, Step) {
    let id = Id::new();
    let mut a = obj(v);
    a.insert("id".into(), json!(id));
    let mut put = a.clone();
    put.extend(obj(extra));
    (id, Step::one(&format!("{m}.create"), Value::Object(a), vec![Patch::put(m, id, Value::Object(put))]))
}
pub fn set(m: &str, id: Id, v: Value) -> Step { let v = obj(v); Step::one(&format!("{m}.update"), with_id(id, &v), vec![Patch::set(m, id, Value::Object(v))]) }
pub fn delete(m: &str, id: Id) -> Step { Step::one(&format!("{m}.delete"), json!({"id": id}), vec![Patch::del(m, id)]) }
/// An operation with nothing to show until the server answers.
pub fn plain(name: &str, args: Value) -> Step { Step::one(name, args, vec![]) }

pub fn new_project(s: &Store, name: &str, icon: &str, color: &str) -> (Id, Step) {
    let sort = end(s.projects.values().map(|p| &p.sort));
    add("project", json!({"name": name.trim(), "summary": "", "icon": icon, "color": color, "status": "active", "leadId": s.me, "startDate": null, "targetDate": null, "sort": sort}), json!({"health": null, "createdAt": date::now(), "archivedAt": null}))
}
pub fn new_milestone(s: &Store, project: Id, name: &str) -> (Id, Step) {
    let sort = end(s.milestones.values().filter(|m| m.project_id == project).map(|m| &m.sort));
    add("milestone", json!({"projectId": project, "name": name.trim(), "description": "", "targetDate": null, "sort": sort}), json!({}))
}
pub fn new_label(s: &Store, name: &str, color: &str, group: Option<Id>, is_group: bool) -> (Id, Step) { let _ = s; add("label", json!({"name": name.trim(), "color": color, "description": "", "isGroup": is_group, "groupId": group}), json!({})) }
pub fn new_view(s: &Store, name: &str, icon: &str, shared: bool, config: &ViewConfig) -> (Id, Step) {
    add("view", json!({"name": name.trim(), "icon": icon, "shared": shared, "config": config, "sort": end(s.views.values().map(|v| &v.sort))}), json!({"ownerId": s.me}))
}
pub fn new_emoji(s: &Store, name: &str, file: Id) -> (Id, Step) { add("emoji", json!({"name": name, "fileId": file}), json!({"createdBy": s.me, "createdAt": date::now()})) }
/// A short name for an emoji that nothing else has, made from a file's name.
pub fn emoji_name(s: &Store, from: &str, also: &[String]) -> String {
    let stem = from.rsplit_once('.').map_or(from, |x| x.0);
    let mut n: String = text::fold(stem).chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '-' }).collect::<String>().split('-').filter(|x| !x.is_empty()).collect::<Vec<_>>().join("-").chars().take(28).collect();
    if n.len() < 2 { n = format!("emoji{n}"); }
    let taken = |x: &str| s.emojis.values().any(|e| &*e.name == x) || also.iter().any(|a| a == x);
    if !taken(&n) { return n; }
    (2..).map(|k| format!("{n}{k}")).find(|x| !taken(x)).unwrap_or(n)
}
// ---- documents
pub fn new_page(s: &Store, title: &str, project: Option<Id>, parent: Option<Id>, doc: &str) -> (Id, Step) {
    let now = date::now();
    let project = parent.and_then(|p| s.pages.get(&p)).map_or(project, |p| p.project_id);
    let sort = end(s.pages.values().filter(|p| p.parent_id == parent && p.project_id == project).map(|p| &p.sort));
    let (id, mut st) = add("page", json!({"kind": "doc", "title": title.trim(), "icon": "", "projectId": project, "parentId": parent, "sort": sort}), json!({"createdBy": s.me, "createdAt": now, "updatedBy": s.me, "updatedAt": now, "trashedAt": null, "refs": []}));
    if !doc.trim().is_empty() { st.ops[0].args["doc"] = json!(doc.trim_end()); st.patches.push(Patch::put("description", id, json!({"id": id, "doc": doc.trim_end(), "version": 0, "userId": s.me, "at": now}))); }
    let back = (vec![op("page.trash", json!({"id": id}))], vec![Patch::set("page", id, json!({"trashedAt": now}))]);
    (id, Step { label: t("Document created", "Đã tạo trang").into(), back: Some(back), ..st })
}
pub fn new_board(s: &Store, title: &str, project: Option<Id>, parent: Option<Id>) -> (Id, Step) {
    let (id, mut st) = new_page(s, title, project, parent, "");
    st.ops[0].args["kind"] = json!("board");
    if let Some(v) = st.patches[0].put.as_mut() { v["kind"] = json!("board"); }
    (id, st)
}
/// Puts things on a canvas as they are given, and takes others away.
pub fn draw(s: &Store, page: Id, put: &[crate::board::Item], del: &[crate::board::Key]) -> Option<Step> {
    let none = crate::board::Board::default();
    let (o, back) = s.board(page).unwrap_or(&none).edit(page, put, del)?;
    Some(Step { ops: vec![o], back: Some((vec![back], vec![])), ..Step::default() })
}
/// Moves a page, with all that lies in it: into another page, or to a project's or the group's own pages.
pub fn move_page(s: &Store, id: Id, parent: Option<Id>, project: Option<Id>, sort: Option<String>) -> Option<Step> {
    let p = s.pages.get(&id)?;
    let project = parent.and_then(|p| s.pages.get(&p)).map_or(project, |p| p.project_id);
    if parent.is_some_and(|x| query::under(s, id).contains(&x)) || (p.parent_id, p.project_id) == (parent, project) && sort.is_none() { return None; }
    let sort = sort.unwrap_or_else(|| end(s.pages.values().filter(|x| x.id != id && x.parent_id == parent && x.project_id == project).map(|x| &x.sort)));
    let step = |parent: Option<Id>, project: Option<Id>, sort: &str| {
        let v = json!({"parentId": parent, "projectId": project, "sort": sort});
        let mut a = obj(v.clone()); a.insert("id".into(), json!(id));
        let patches = query::under(s, id).into_iter().map(|x| if x == id { Patch::set("page", id, v.clone()) } else { Patch::set("page", x, json!({"projectId": project})) }).collect::<Vec<_>>();
        (vec![op("page.update", Value::Object(a))], patches)
    };
    let (ops, patches) = step(parent, project, &sort);
    Some(Step { label: t("Moved", "Đã chuyển").into(), ops, patches, back: Some(step(p.parent_id, p.project_id, &p.sort)), finished: false })
}
pub fn trash_page(s: &Store, id: Id) -> Option<Step> {
    let p = s.pages.get(&id).filter(|p| p.trashed_at.is_none())?;
    let l: Vec<Id> = query::under(s, id).into_iter().filter(|x| s.pages.get(x).is_some_and(|p| p.trashed_at.is_none())).collect();
    let set = |v: Value| l.iter().map(|x| Patch::set("page", *x, json!({"trashedAt": v}))).collect::<Vec<_>>();
    let n = text::truncate(&page_name(&p.title), 40);
    Some(Step { label: t(format!("“{n}” moved to the trash"), format!("Đã chuyển “{n}” vào thùng rác")), ops: vec![op("page.trash", json!({"id": id}))], patches: set(json!(date::now())), back: Some((vec![op("page.restore", json!({"id": id}))], set(Value::Null))), finished: false })
}
pub fn restore_page(s: &Store, id: Id) -> Step {
    let at = s.pages.get(&id).and_then(|p| p.trashed_at);
    let l = query::under(s, id).into_iter().filter(|x| s.pages.get(x).is_some_and(|p| p.trashed_at == at)).map(|x| Patch::set("page", x, json!({"trashedAt": null}))).collect();
    Step { label: t("Restored", "Đã khôi phục").into(), ..Step::one("page.restore", json!({"id": id}), l) }
}
pub fn purge_page(s: &Store, id: Id) -> Step { Step { label: t("Deleted for good", "Đã xóa hẳn").into(), ..Step::one("page.purge", json!({"id": id}), query::under(s, id).into_iter().filter(|x| s.pages.get(x).is_some_and(|p| p.trashed_at.is_some())).map(|x| Patch::del("page", x)).collect()) } }
pub fn page_name(title: &str) -> String { if title.trim().is_empty() { t("Untitled", "Chưa đặt tên").into() } else { title.into() } }

/// The dates a new cycle would have: right after the last one, as long as the group's setting says.
pub fn suggest_cycle(s: &Store, today: &str) -> (Day, Day) {
    let last = s.cycles.values().filter(|c| c.completed_at.is_none()).map(|c| c.end_date.clone()).max();
    let start = match last { Some(e) if &*e >= today => date::add(&e, 1), _ => today.into() };
    let end = date::add(&start, s.ws().map_or(2, |w| w.cycle_weeks) * 7 - 1);
    (start, end)
}
pub fn new_cycle(s: &Store, start: &str, end: &str, name: &str, goal: &str) -> (Id, Step) {
    let n = s.cycles.values().map(|c| c.number).max().unwrap_or(0) + 1;
    add("cycle", json!({"startDate": start, "endDate": end, "name": name.trim(), "goal": goal.trim()}), json!({"number": n, "completedAt": null, "stats": null}))
}
/// Another cycle that would overlap these days.
pub fn cycle_clash(s: &Store, except: Option<Id>, start: &str, end: &str) -> Option<Arc<Cycle>> { s.cycles.values().find(|c| Some(c.id) != except && c.completed_at.is_none() && &*c.start_date <= end && &*c.end_date >= start).cloned() }

pub fn favorite(s: &Store, kind: FavKind, target: Id) -> Step {
    let (id, old) = (Id::new(), s.favorites.values().find(|f| f.target_id == target));
    let sort = end(s.favorites.values().map(|f| &f.sort));
    let p = match old { Some(f) => Patch::del("favorite", f.id), None => Patch::put("favorite", id, json!({"id": id, "userId": s.me, "kind": kind, "targetId": target, "sort": sort})) };
    Step::one("favorite.set", json!({"id": id, "kind": kind, "targetId": target, "on": old.is_none(), "sort": sort}), vec![p])
}
pub fn read_notes(ids: &[Id], read: bool) -> Step { let ids = &ids[..ids.len().min(500)]; Step::one("notification.read", json!({"ids": ids, "read": read}), ids.iter().map(|i| Patch::set("notification", *i, json!({"readAt": read.then(date::now)}))).collect()) }
pub fn clear_notes(ids: &[Id]) -> Step { let ids = &ids[..ids.len().min(500)]; Step::one("notification.clear", json!({"ids": ids}), ids.iter().map(|i| Patch::del("notification", *i)).collect()) }

pub fn branch(s: &Store, i: &Issue) -> String { format!("{}-{}", s.issue_key(i).to_lowercase(), text::slug(&i.title, 50)).trim_end_matches('-').into() }

/// One line of an issue's story.
pub fn story(s: &Store, a: &Activity) -> String {
    let g = |k: &str| a.data.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let list = |k: &str| a.data.get(k).and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>()).unwrap_or_default();
    let (to, from) = (g("toName"), g("fromName"));
    let cycle = |x: &str| x.strip_prefix('#').map_or(x.to_string(), |n| format!("Cycle {n}"));
    let some = |en: String, vi: String, en0: &str, vi0: &str| if to.is_empty() { t(en0, vi0).to_string() } else { t(en, vi) };
    match &*a.kind {
        "created" => t("created this issue", "đã tạo issue này").into(),
        "title" => { let f = g("from"); t(format!("renamed it from “{f}”"), format!("đã đổi tên từ “{f}”")) }
        "statusId" => t(format!("moved it from {from} to {to}"), format!("đã chuyển từ {from} sang {to}")),
        "priority" => { let p = query::priority_name(a.data.get("to").and_then(Value::as_u64).unwrap_or(0) as u8); t(format!("set priority to {p}"), format!("đã đặt ưu tiên: {p}")) }
        "assigneeId" => some(format!("assigned it to {to}"), format!("đã giao cho {to}"), "removed the assignee", "đã bỏ người làm"),
        "labelIds" => {
            let (new, old) = (list("toName"), list("fromName"));
            let (add, rem): (Vec<_>, Vec<_>) = (new.iter().filter(|x| !old.contains(x)).cloned().collect(), old.iter().filter(|x| !new.contains(x)).cloned().collect());
            let mut out = vec![];
            if !add.is_empty() { let x = add.join(", "); out.push(t(format!("added {x}"), format!("đã thêm nhãn {x}"))); }
            if !rem.is_empty() { let x = rem.join(", "); out.push(t(format!("removed {x}"), format!("đã bỏ nhãn {x}"))); }
            if out.is_empty() { t("changed the labels", "đã đổi nhãn").into() } else { out.join(t(" and ", " và ")) }
        }
        "projectId" => some(format!("added it to {to}"), format!("đã đưa vào project {to}"), "removed it from its project", "đã bỏ khỏi project"),
        "milestoneId" => some(format!("set milestone {to}"), format!("đã đặt milestone {to}"), "removed the milestone", "đã bỏ milestone"),
        "cycleId" => { let c = cycle(&to); some(format!("planned it into {c}"), format!("đã xếp vào {c}"), "took it out of the cycle", "đã bỏ khỏi cycle") }
        "parentId" => some(format!("made it part of {to}"), format!("đã đặt làm việc con của {to}"), "made it stand alone", "đã tách khỏi việc cha"),
        "estimate" => match a.data.get("to").and_then(Value::as_i64) { Some(n) => t(format!("estimated it at {n}"), format!("đã ước lượng {n} điểm")), None => t("removed the estimate", "đã bỏ ước lượng").into() },
        "dueDate" => match a.data.get("to").and_then(Value::as_str) { Some(d) => { let d = date::show(d); t(format!("set the due date to {d}"), format!("đã đặt hạn {d}")) } None => t("removed the due date", "đã bỏ hạn").into() },
        "relation" => {
            let r = a.data.get("id").and_then(Value::as_str).and_then(Id::parse).and_then(|i| s.issues.get(&i)).map_or("…".into(), |i| s.issue_key(i));
            match g("type").as_str() { "blocks" => t(format!("marked it as blocking {r}"), format!("đã đánh dấu chặn {r}")), "duplicate" => t(format!("marked it as a duplicate of {r}"), format!("đã đánh dấu trùng với {r}")), _ => t(format!("linked it to {r}"), format!("đã nối với {r}")) }
        }
        "described" => t("rewrote the description", "đã viết lại mô tả").into(),
        "trashed" => t("moved it to the trash", "đã chuyển vào thùng rác").into(),
        "restored" => t("restored it", "đã khôi phục").into(),
        k => k.into(),
    }
}
