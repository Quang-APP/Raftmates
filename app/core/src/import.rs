//! Issues from another tool's CSV file, issues as CSV, and the group's data as one ZIP file.

use std::{collections::{HashMap, HashSet}, fs::File, io::{self, BufWriter, Read, Seek, SeekFrom, Write}, path::Path};

use serde_json::{Value, json};

use crate::{act, date, lang::t, model::*, query, rank, store::{Op, Store, op}, text::{self, fold}};

/// Reads CSV with quotes, line breaks inside cells, and commas, semicolons or tabs between them.
pub fn parse_csv(s: &str) -> Vec<Vec<String>> {
    let s = s.trim_start_matches('\u{feff}');
    let head = s.lines().next().unwrap_or("");
    let n = |c: char| head.matches(c).count();
    let sep = if n(';') > n(',') { ';' } else if n('\t') > n(',') { '\t' } else { ',' };
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = s.chars().peekable();
    let end = |row: &mut Vec<String>, cell: &mut String, rows: &mut Vec<Vec<String>>| { row.push(std::mem::take(cell)); let r = std::mem::take(row); if r.iter().any(|x| !x.is_empty()) { rows.push(r); } };
    while let Some(c) = it.next() {
        if quoted { if c == '"' { if it.peek() == Some(&'"') { it.next(); cell.push('"'); } else { quoted = false; } } else { cell.push(c); } }
        else if c == '"' && cell.is_empty() { quoted = true; }
        else if c == sep { row.push(std::mem::take(&mut cell)); }
        else if c == '\n' || c == '\r' { if c == '\r' && it.peek() == Some(&'\n') { it.next(); } end(&mut row, &mut cell, &mut rows); }
        else { cell.push(c); }
    }
    end(&mut row, &mut cell, &mut rows);
    rows
}
/// One issue as the file has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rec {
    pub code: String, pub title: String, pub desc: String, pub status: String, pub priority: u8, pub assignee: String, pub creator: String, pub labels: Vec<String>, pub project: String, pub milestone: String, pub parent: String,
    pub estimate: Option<i64>, pub due: Option<Day>, pub created: Option<Ms>, pub completed: Option<Ms>, pub cycle: String, pub cycle_start: Option<Day>, pub cycle_end: Option<Day>,
}
const COLS: [(&str, &[&str]); 19] = [
    ("code", &["id", "identifier", "key", "issue key"]), ("title", &["title", "name", "summary", "tieu de", "ten"]), ("desc", &["description", "mo ta"]), ("status", &["status", "state", "trang thai"]), ("priority", &["priority", "uu tien"]), ("assignee", &["assignee", "nguoi lam"]), ("creator", &["creator", "created by", "reporter"]),
    ("labels", &["labels", "label", "nhan"]), ("project", &["project"]), ("milestone", &["project milestone", "milestone"]), ("parent", &["parent issue", "parent", "viec cha"]), ("estimate", &["estimate", "points", "uoc luong"]), ("due", &["due date", "due", "han"]), ("created", &["created", "created at"]), ("completed", &["completed", "completed at", "done"]),
    ("cycle", &["cycle name", "cycle"]), ("cycleNo", &["cycle number"]), ("cycleStart", &["cycle start"]), ("cycleEnd", &["cycle end"]),
];
/// `2025-11-03`, `2025-11-03T08:12:33.000Z` and `Mon Nov 03 2025 08:12:33 GMT+0700 (Indochina Time)`.
pub fn read_time(s: &str) -> Option<Ms> {
    let clock = |s: &str| -> Option<i64> { let mut p = s.split(':').map(|x| x.split('.').next().unwrap_or("").parse::<i64>()); let (h, m, x) = (p.next()?.ok()?, p.next()?.ok()?, p.next().map_or(Ok(0), |x| x).ok()?); ((0..24).contains(&h) && (0..60).contains(&m) && (0..61).contains(&x)).then_some(h * 3600 + m * 60 + x) };
    let zone = |s: &str| -> Option<i64> { if s.is_empty() || s == "Z" { return Some(0); } let k = if s.starts_with('-') { -1 } else { 1 }; let d: String = s.chars().filter(char::is_ascii_digit).collect(); if d.len() != 4 { return None; } Some(k * (d[..2].parse::<i64>().ok()? * 3600 + d[2..].parse::<i64>().ok()? * 60)) };
    let s = s.trim();
    if let Some(d) = s.get(..10).and_then(date::parse) {
        let rest = s[10..].trim_start_matches(['T', ' ']);
        if rest.is_empty() { return Some(d * 86_400_000); }
        let at = rest.find(['Z', '+', '-']).unwrap_or(rest.len());
        return Some((d * 86_400 + clock(rest[..at].trim())? - zone(&rest[at..])?) * 1000);
    }
    let p: Vec<&str> = s.split_whitespace().collect();
    let at = p.iter().position(|x| ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].contains(x))?;
    let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|x| *x == p[at])? as i64 + 1;
    let (d, y) = (p.get(at + 1)?.trim_end_matches(',').parse().ok()?, p.get(at + 2)?.parse().ok()?);
    if !(1..=31).contains(&d) || !(1970..=9999).contains(&y) { return None; }
    let sec = p.get(at + 3).and_then(|c| clock(c)).unwrap_or(0);
    let z = p.get(at + 4).and_then(|z| zone(z.trim_start_matches("GMT").trim_start_matches("UTC"))).unwrap_or(0);
    Some((date::to_days(y, m, d) * 86_400 + sec - z) * 1000)
}
fn read_day(s: &str) -> Option<Day> { s.get(..10).filter(|d| date::parse(d).is_some()).map(Into::into).or_else(|| read_time(s).map(date::day_of)) }
pub fn read_issues(csv: &str) -> Result<Vec<Rec>, String> {
    let mut rows = parse_csv(csv).into_iter();
    let head: Vec<String> = rows.next().ok_or_else(|| t("The file is empty", "File rỗng").to_string())?.iter().map(|x| fold(x.trim())).collect();
    let at: HashMap<&str, usize> = COLS.iter().filter_map(|(k, names)| Some((*k, names.iter().find_map(|n| head.iter().position(|h| h == n))?))).collect();
    if !at.contains_key("title") { return Err(t("There is no “Title” column in this file", "File này không có cột “Title”").into()); }
    Ok(rows.map(|r| {
        let g = |k: &str| at.get(k).and_then(|i| r.get(*i)).map_or(String::new(), |x| plain(x.trim().into()));
        let some = |k: &str| Some(g(k)).filter(|x| !x.is_empty());
        let cut = |s: String, n: usize| s.chars().take(n).collect::<String>();
        Rec {
            code: g("code"), title: cut(g("title").split_whitespace().collect::<Vec<_>>().join(" "), 300), desc: at.get("desc").and_then(|i| r.get(*i)).cloned().map(plain).unwrap_or_default(), status: g("status"),
            priority: match fold(&g("priority")).as_str() { "urgent" | "highest" | "critical" | "khan cap" | "1" => 1, "high" | "cao" | "2" => 2, "medium" | "normal" | "vua" | "3" => 3, "low" | "lowest" | "thap" | "4" => 4, _ => 0 },
            assignee: g("assignee"), creator: g("creator"), labels: g("labels").split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(), project: g("project"), milestone: g("milestone"), parent: g("parent"),
            estimate: g("estimate").parse::<f64>().ok().filter(|n| (0.0..=100.0).contains(n)).map(|n| n.round() as i64), due: some("due").and_then(|x| read_day(&x)), created: some("created").and_then(|x| read_time(&x)), completed: some("completed").and_then(|x| read_time(&x)),
            cycle: some("cycle").or_else(|| some("cycleNo").map(|n| format!("Cycle {n}"))).unwrap_or_default(), cycle_start: some("cycleStart").and_then(|x| read_day(&x)), cycle_end: some("cycleEnd").and_then(|x| read_day(&x)),
        }
    }).filter(|r| !r.title.is_empty()).collect())
}
pub fn guess_kind(s: &str) -> StatusType {
    let f = fold(s);
    let has = |l: &[&str]| l.iter().any(|x| f.contains(x));
    if has(&["triage", "cho duyet", "cho xem xet"]) { StatusType::Triage } else if has(&["cancel", "duplicate", "wont", "won't", "bo qua", "trung", "huy"]) { StatusType::Canceled } else if has(&["done", "complete", "closed", "released", "merged", "hoan thanh"]) || f.starts_with("xong") { StatusType::Done }
    else if has(&["progress", "review", "doing", "started", "testing", "dang", "cho xem"]) && !f.contains("unstarted") { StatusType::Started } else if has(&["todo", "to do", "ready", "unstarted", "can lam"]) { StatusType::Todo } else { StatusType::Backlog }
}
/// Matches people by name or by the part of an address before the @.
pub fn guess_person(s: &Store, who: &str) -> Option<Id> {
    let f = fold(who);
    let bx = f.split('@').next().unwrap_or("").to_string();
    let l = query::people(s, false);
    l.iter().find(|u| fold(&u.name) == f || *u.handle == *bx).or_else(|| l.iter().find(|u| bx.len() > 2 && (fold(&u.name).replace(' ', "") == bx.replace(['.', '_', '-'], "") || fold(&u.name).split(' ').any(|w| w == bx)))).map(|u| u.id)
}
fn uniq<'a>(it: impl Iterator<Item = &'a String>) -> Vec<String> { let mut seen = HashSet::new(); it.filter(|x| !x.is_empty() && seen.insert((*x).clone())).cloned().collect() }
pub fn people(rs: &[Rec]) -> Vec<String> { uniq(rs.iter().flat_map(|r| [&r.assignee, &r.creator])) }

/// What to send, in parts small enough to be sent again safely. Cycles may be refused, so each goes alone.
pub struct Plan { pub parts: Vec<Vec<Op>>, pub added: usize, pub skipped: usize }
/// The same step under its usual English or Vietnamese name is not made twice.
const SAME: [&[&str]; 6] = [&["backlog", "de danh"], &["todo", "to do", "can lam"], &["in progress", "doing", "dang lam"], &["in review", "review", "cho xem lai"], &["done", "completed", "xong"], &["canceled", "cancelled", "bo qua"]];
pub fn plan(s: &Store, rs: &[Rec], who: &HashMap<String, Option<Id>>, today: &str) -> Plan {
    let num = |c: &str| c.rsplit_once('-').and_then(|x| x.1.parse::<i64>().ok()).unwrap_or(0);
    let cut = |x: &str, n: usize| x.chars().take(n).collect::<String>();
    let have: HashSet<(String, i64)> = s.issues.values().map(|i| (fold(&i.title), i.number)).collect();
    let fresh: Vec<(Id, &Rec)> = rs.iter().filter(|r| !have.contains(&(fold(&r.title), num(&r.code)))).map(|r| (Id::new(), r)).collect();
    let after = |last: &Option<String>| rank::between(last.as_deref(), None);
    let mut pre: Vec<Op> = vec![];
    // Statuses.
    let order = query::statuses(s);
    let mut st: HashMap<String, Id> = order.iter().map(|x| (fold(&x.name), x.id)).collect();
    let mut last = order.iter().map(|x| x.sort.to_string()).max();
    let names = uniq(fresh.iter().map(|r| &r.1.status));
    for n in &names {
        let f = fold(n);
        if st.contains_key(&f) { continue; }
        if let Some(id) = SAME.iter().find(|x| x.contains(&f.as_str())).and_then(|x| x.iter().find_map(|x| st.get(*x))).copied() { st.insert(f, id); continue; }
        let kind = guess_kind(n);
        let same: Vec<_> = order.iter().filter(|x| x.kind == kind).collect();
        // A single status of the same kind with another name is the same thing in another language.
        if same.len() == 1 && names.iter().filter(|x| guess_kind(x) == kind).count() == 1 { st.insert(f, same[0].id); continue; }
        let (id, sort) = (Id::new(), after(&last));
        let color = match kind { StatusType::Triage => "#9d5bd2", StatusType::Backlog => "#8b9a97", StatusType::Todo => "#6f7d7b", StatusType::Started => "#e0900c", StatusType::Done => "#1d9a6c", StatusType::Canceled => "#a3aeac" };
        pre.push(op("status.create", json!({"id": id, "name": cut(n, 40), "type": kind, "color": color, "sort": sort})));
        last = Some(sort); st.insert(f, id);
    }
    // "Area › Godot" or "Area/Godot" becomes a label inside a group.
    let split = |l: &str| -> (String, String) { match l.split_once(['›', '/']) { Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => (cut(a.trim(), 50), cut(b.trim(), 50)), _ => (String::new(), cut(l.trim(), 50)) } };
    let key = |l: &str| { let (g, n) = split(l); (fold(&g), fold(&n)) };
    let mut labels: HashMap<(String, String), Id> = s.labels.values().filter(|l| !l.is_group).map(|l| ((l.group_id.and_then(|g| s.labels.get(&g)).map_or(String::new(), |g| fold(&g.name)), fold(&l.name)), l.id)).collect();
    let mut groups: HashMap<String, Id> = s.labels.values().filter(|l| l.is_group).map(|l| (fold(&l.name), l.id)).collect();
    let mut n = s.labels.len();
    for l in uniq(fresh.iter().flat_map(|r| &r.1.labels)) {
        let k = key(&l);
        if labels.contains_key(&k) { continue; }
        if k.0.is_empty() && let Some(id) = labels.iter().find(|x| x.0.1 == k.1).map(|x| *x.1) { labels.insert(k, id); continue; }
        let (g, name) = split(&l);
        let group = (!g.is_empty()).then(|| *groups.entry(k.0.clone()).or_insert_with(|| { let id = Id::new(); pre.push(op("label.create", json!({"id": id, "name": g, "color": "#6f7d7b", "isGroup": true}))); id }));
        let id = Id::new();
        pre.push(op("label.create", json!({"id": id, "name": name, "color": PALETTE[n * 5 % PALETTE.len()], "groupId": group})));
        n += 1;
        labels.insert(k, id);
    }
    let mut projects: HashMap<String, Id> = s.projects.values().map(|p| (fold(&p.name), p.id)).collect();
    let mut last = s.projects.values().map(|p| p.sort.to_string()).max();
    for p in uniq(fresh.iter().map(|r| &r.1.project)) {
        if projects.contains_key(&fold(&p)) { continue; }
        let (id, sort) = (Id::new(), after(&last));
        pre.push(op("project.create", json!({"id": id, "name": cut(&p, 100), "sort": sort, "status": "active", "color": PALETTE[projects.len() * 5 % PALETTE.len()]})));
        last = Some(sort); projects.insert(fold(&p), id);
    }
    // Milestones are often numbered, so their names give the order.
    let mut miles: HashMap<(Id, String), Id> = s.milestones.values().map(|m| ((m.project_id, fold(&m.name)), m.id)).collect();
    let mut last = s.milestones.values().map(|m| m.sort.to_string()).max();
    let mut new: Vec<(Id, &String)> = fresh.iter().filter(|r| !r.1.milestone.is_empty()).filter_map(|r| Some((*projects.get(&fold(&r.1.project))?, &r.1.milestone))).collect();
    new.sort_by(|a, b| text::natural(a.1, b.1));
    for (p, m) in new {
        if miles.contains_key(&(p, fold(m))) { continue; }
        let (id, sort) = (Id::new(), after(&last));
        pre.push(op("milestone.create", json!({"id": id, "projectId": p, "name": cut(m, 100), "sort": sort})));
        last = Some(sort); miles.insert((p, fold(m)), id);
    }
    let mut parts: Vec<Vec<Op>> = pre.chunks(100).map(<[Op]>::to_vec).collect();
    // Finished cycles can't be opened again, so only those that still run or lie ahead come over, and only where there is room.
    let mut cycles: HashMap<String, Id> = s.cycles.values().map(|c| (fold(&c.title()), c.id)).collect();
    let mut taken: Vec<(Day, Day)> = s.cycles.values().filter(|c| c.completed_at.is_none()).map(|c| (c.start_date.clone(), c.end_date.clone())).collect();
    for (_, r) in &fresh {
        let (Some(a), Some(b)) = (&r.cycle_start, &r.cycle_end) else { continue };
        if r.cycle.is_empty() || &**b < today || b < a || cycles.contains_key(&fold(&r.cycle)) || taken.iter().any(|(x, y)| x <= b && y >= a) { continue; }
        let id = Id::new();
        parts.push(vec![op("cycle.create", json!({"id": id, "name": cut(&r.cycle, 60), "startDate": a, "endDate": b}))]);
        taken.push((a.clone(), b.clone())); cycles.insert(fold(&r.cycle), id);
    }
    let ids: HashMap<&str, Id> = fresh.iter().filter(|r| !r.1.code.is_empty()).map(|r| (r.1.code.as_str(), r.0)).collect();
    let mut sorted = fresh.clone();
    sorted.sort_by_key(|r| num(&r.1.code));
    let sorts = rank::many(s.issues.values().map(|i| &*i.sort).max(), None, sorted.len()).unwrap_or_default();
    let mut ops = vec![];
    for ((id, r), sort) in sorted.iter().zip(sorts) {
        let p = projects.get(&fold(&r.project));
        let mut v = json!({"id": id, "title": r.title, "priority": r.priority, "assigneeId": who.get(&r.assignee).copied().flatten(), "createdBy": who.get(&r.creator).copied().flatten(), "labelIds": one_each(s, &pre, r.labels.iter().filter_map(|l| labels.get(&key(l)).copied()).collect()), "projectId": p,
            "milestoneId": p.and_then(|p| miles.get(&(*p, fold(&r.milestone)))), "cycleId": cycles.get(&fold(&r.cycle)), "estimate": r.estimate, "dueDate": r.due, "sort": sort});
        if num(&r.code) > 0 { v["number"] = json!(num(&r.code)); }
        if let Some(x) = st.get(&fold(&r.status)) { v["statusId"] = json!(x); }
        if let Some(x) = r.created { v["createdAt"] = json!(x); }
        if let Some(x) = r.completed { v["completedAt"] = json!(x); }
        if !r.desc.trim().is_empty() { v["desc"] = json!(cut(r.desc.trim_end(), 60_000)); }
        ops.push(op("issue.import", v));
    }
    for (id, r) in &fresh { if let Some(p) = r.parent.split_whitespace().next().and_then(|p| ids.get(p)) && p != id { ops.push(op("issue.update", json!({"id": id, "parentId": p}))); } }
    parts.extend(ops.chunks(40).map(<[Op]>::to_vec));
    Plan { parts, added: fresh.len(), skipped: rs.len() - fresh.len() }
}
/// A group allows one label on each issue; the last one stays, as when they are clicked one by one.
fn one_each(s: &Store, new: &[Op], l: Vec<Id>) -> Vec<Id> {
    let group = |id: Id| s.labels.get(&id).map_or_else(|| new.iter().find(|o| o.args["id"] == json!(id)).and_then(|o| o.args["groupId"].as_str()).and_then(Id::parse), |l| l.group_id);
    let mut out: Vec<Id> = vec![];
    for id in l { let g = group(id); out.retain(|x| *x != id && (g.is_none() || group(*x) != g)); out.push(id); }
    out
}

/// Cells that start with = + - or @ would run as formulas in a spreadsheet, so they get a quote in front.
fn risky(s: &str) -> bool { s.trim_start_matches('\'').starts_with(['=', '+', '-', '@', '\t', '\r']) }
/// Takes that quote off again, for files that were exported here.
fn plain(s: String) -> String { match s.strip_prefix('\'') { Some(x) if risky(x) => x.into(), _ => s } }
fn cell(s: &str) -> String {
    let s = if risky(s) && s.parse::<f64>().is_err() { format!("'{s}") } else { s.into() };
    if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}
/// Every issue as CSV, in columns that this and other tools can read again.
pub fn to_csv(s: &Store, desc: &HashMap<Id, String>) -> String {
    let iso = |x: Option<Ms>| x.map_or(String::new(), |x| { let sec = x.div_euclid(1000); let (d, r) = (sec.div_euclid(86_400), sec.rem_euclid(86_400)); format!("{}T{:02}:{:02}:{:02}Z", date::day(d), r / 3600, r / 60 % 60, r % 60) });
    let user = |u: Option<Id>| u.and_then(|u| s.users.get(&u)).map_or(String::new(), |u| u.name.to_string());
    let mut l: Vec<_> = s.issues.values().filter(|i| i.trashed_at.is_none()).collect();
    l.sort_by_key(|i| i.number);
    let mut out = String::from("\u{feff}ID,Title,Description,Status,Priority,Assignee,Creator,Labels,Project,Project Milestone,Parent issue,Estimate,Due Date,Cycle Name,Cycle Start,Cycle End,Created,Completed,Canceled");
    for i in l {
        let c = i.cycle_id.and_then(|c| s.cycles.get(&c));
        let labels = i.label_ids.iter().filter_map(|l| s.labels.get(l)).map(|l| l.group_id.and_then(|g| s.labels.get(&g)).map_or(l.name.to_string(), |g| format!("{}/{}", g.name, l.name))).collect::<Vec<_>>().join(", ");
        let row = [
            s.issue_key(i), i.title.to_string(), desc.get(&i.id).cloned().unwrap_or_default(), s.statuses.get(&i.status_id).map_or(String::new(), |x| x.name.to_string()), ["", "Urgent", "High", "Medium", "Low"][(i.priority as usize).min(4)].into(), user(i.assignee_id), user(i.created_by), labels,
            i.project_id.and_then(|p| s.projects.get(&p)).map_or(String::new(), |p| p.name.to_string()), i.milestone_id.and_then(|p| s.milestones.get(&p)).map_or(String::new(), |p| p.name.to_string()), i.parent_id.and_then(|p| s.issues.get(&p)).map_or(String::new(), |p| s.issue_key(p)),
            i.estimate.map_or(String::new(), |n| n.to_string()), i.due_date.as_ref().map_or(String::new(), |d| d.to_string()), c.map_or(String::new(), |c| c.title()), c.map_or(String::new(), |c| c.start_date.to_string()), c.map_or(String::new(), |c| c.end_date.to_string()), iso(Some(i.created_at)), iso(i.completed_at), iso(i.canceled_at),
        ];
        out.push_str("\r\n");
        out.push_str(&row.iter().map(|x| cell(x)).collect::<Vec<_>>().join(","));
    }
    out
}

// ---- one file with everything: a plain ZIP without compression, since pictures and videos are small already
fn crc(d: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 })));
    !d.iter().fold(!0u32, |c, b| t[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
}
pub struct Zip { f: BufWriter<File>, at: u64, list: Vec<(String, u32, u32, u32)> }
impl Zip {
    pub fn create(p: &Path) -> io::Result<Zip> { Ok(Zip { f: BufWriter::new(File::create(p)?), at: 0, list: vec![] }) }
    fn head(sig: u32, middle: &[u8], name: &str, sum: u32, n: u32) -> Vec<u8> { let mut h = sig.to_le_bytes().to_vec(); h.extend(middle); for x in [sum, n, n] { h.extend(x.to_le_bytes()); } h.extend((name.len() as u16).to_le_bytes()); h.extend([0, 0]); h }
    pub fn add(&mut self, name: &str, d: &[u8]) -> io::Result<()> {
        let far = self.at + d.len() as u64 + 100_000;
        if far > u32::MAX as u64 || self.list.len() >= 65_000 { return Err(io::Error::other(t("This is too much for one file (4 GB at most)", "Quá lớn cho một file (tối đa 4 GB)"))); }
        let (sum, n) = (crc(d), d.len() as u32);
        // Version 2.0, names in UTF-8, stored as they are, 1 January 1980.
        let mut h = Self::head(0x0403_4b50, &[20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0], name, sum, n);
        h.extend(name.as_bytes());
        self.f.write_all(&h)?;
        self.f.write_all(d)?;
        self.list.push((name.into(), sum, n, self.at as u32));
        self.at += (h.len() + d.len()) as u64;
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<()> {
        let from = self.at as u32;
        let mut end = vec![];
        for (name, sum, n, at) in &self.list {
            end.extend(Self::head(0x0201_4b50, &[20, 0, 20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0], name, *sum, *n));
            end.extend([0u8; 10]); end.extend(at.to_le_bytes()); end.extend(name.as_bytes());
        }
        let size = end.len() as u32;
        end.extend(0x0605_4b50u32.to_le_bytes()); end.extend([0u8; 4]);
        for _ in 0..2 { end.extend((self.list.len() as u16).to_le_bytes()); }
        end.extend(size.to_le_bytes()); end.extend(from.to_le_bytes()); end.extend([0, 0]);
        self.f.write_all(&end)?;
        self.f.flush()?;
        self.f.get_ref().sync_all()
    }
}
/// Reads such a file again. Every length is checked against the file, since anyone may hand one over.
pub struct Unzip { f: File, list: HashMap<String, (u64, u32, u32)> }
impl Unzip {
    pub fn open(p: &Path) -> io::Result<Unzip> {
        let bad = || io::Error::other("zip");
        let mut f = File::open(p)?;
        let len = f.metadata()?.len();
        let tail = len.min(66_000);
        f.seek(SeekFrom::End(-(tail as i64)))?;
        let mut b = vec![0; tail as usize];
        f.read_exact(&mut b)?;
        let at = b.windows(4).rposition(|w| w == [0x50, 0x4b, 5, 6]).filter(|a| b.len() - a >= 22).ok_or_else(bad)?;
        let u = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let (size, from) = (u(&b, at + 12), u(&b, at + 16));
        if from as u64 + size as u64 > len || size > 64 << 20 { return Err(bad()); }
        f.seek(SeekFrom::Start(from as u64))?;
        let mut c = vec![0; size as usize];
        f.read_exact(&mut c)?;
        let (mut i, mut list) = (0, HashMap::new());
        while i + 46 <= c.len() && u(&c, i) == 0x0201_4b50 {
            let w = |k: usize| u16::from_le_bytes([c[i + k], c[i + k + 1]]) as usize;
            let (method, n, x, o) = (w(10), w(28), w(30), w(32));
            let name = c.get(i + 46..i + 46 + n).ok_or_else(bad)?;
            if method == 0 { list.insert(String::from_utf8_lossy(name).to_string(), (u(&c, i + 42) as u64, u(&c, i + 24), u(&c, i + 16))); }
            i += 46 + n + x + o;
        }
        Ok(Unzip { f, list })
    }
    pub fn has(&self, name: &str) -> bool { self.list.contains_key(name) }
    pub fn read(&mut self, name: &str) -> io::Result<Vec<u8>> {
        let bad = || io::Error::other("zip");
        let (at, n, sum) = *self.list.get(name).ok_or_else(bad)?;
        self.f.seek(SeekFrom::Start(at))?;
        let mut h = [0; 30];
        self.f.read_exact(&mut h)?;
        let skip = u16::from_le_bytes([h[26], h[27]]) as i64 + u16::from_le_bytes([h[28], h[29]]) as i64;
        self.f.seek(SeekFrom::Current(skip))?;
        if at + n as u64 > self.f.metadata()?.len() { return Err(bad()); }
        let mut d = vec![0; n as usize];
        self.f.read_exact(&mut d)?;
        if crc(&d) == sum { Ok(d) } else { Err(bad()) }
    }
}
/// The name for a file with the group's data.
pub fn file_name(s: &Store, what: &str, ext: &str, today: &str) -> String { let n = text::slug(s.ws().map_or("raftmates", |w| &w.name), 40); format!("{}{what}-{today}.{ext}", if n.is_empty() { "raftmates" } else { &n }) }
#[allow(unused)]
fn keep() { let _ = (act::plain, Value::Null); }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::issue;
    fn status(n: &str, k: &str, s: &str) -> Value { json!({"id": Id::new(), "name": n, "type": k, "color": "#111111", "sort": s}) }
    fn store() -> Store {
        let mut s = Store::default();
        let st = [status("Để dành", "backlog", "a1"), status("Cần làm", "todo", "a2"), status("Đang làm", "started", "a3"), status("Chờ xem lại", "started", "a4"), status("Xong", "done", "a5"), status("Bỏ qua", "canceled", "a6")];
        let first = Id::parse(st[0]["id"].as_str().unwrap()).unwrap();
        s.reset(Some(Id::new()), 1, json!({"status": st, "issue": [issue(7, first)], "workspace": [{"id": "ws", "name": "Bè Cá", "key": "BE", "tz": "Asia/Saigon", "cycleWeeks": 2, "cycleAuto": true, "createdAt": 1}],
            "user": [{"id": Id::new(), "handle": "linh", "name": "Nguyễn Thùy Linh", "role": "member", "color": "#111111", "avatarId": null, "active": true, "createdAt": 1}]}).as_object().unwrap());
        s
    }
    #[test]
    fn csv_as_people_write_it() {
        assert_eq!(parse_csv("\u{feff}a,b\r\n\"x, y\",\"nói \"\"to\"\"\nhai dòng\"\r\n\r\n,\r\n1,2"), vec![vec!["a", "b"], vec!["x, y", "nói \"to\"\nhai dòng"], vec!["1", "2"]]);
        assert_eq!(parse_csv("a;b;c\n1,5;2;3"), vec![vec!["a", "b", "c"], vec!["1,5", "2", "3"]]);
        assert_eq!(parse_csv("a\tb\n1\t2").len(), 2);
        assert!(parse_csv("").is_empty() && parse_csv("\n\n").is_empty());
    }
    #[test]
    fn times() {
        let d = date::parse("2025-11-03").unwrap() * 86_400_000;
        assert_eq!(read_time("2025-11-03"), Some(d));
        assert_eq!(read_time("2025-11-03T08:12:33.123Z"), Some(d + (8 * 3600 + 12 * 60 + 33) * 1000));
        assert_eq!(read_time("2025-11-03T08:00:00+07:00"), Some(d + 3_600_000));
        assert_eq!(read_time("Mon Nov 03 2025 08:12:33 GMT+0700 (Indochina Time)"), Some(d + (3600 + 12 * 60 + 33) * 1000));
        assert_eq!([read_time(""), read_time("hôm qua"), read_time("Nov"), read_time("2025-13-40")], [None; 4]);
    }
    #[test]
    fn a_file_from_linear() {
        let s = store();
        let csv = "ID,Title,Description,Status,Priority,Assignee,Creator,Labels,Project,Project Milestone,Parent issue,Estimate,Due Date,Cycle Name,Cycle Start,Cycle End,Created,Completed\n\
            FI-2,Vẽ thuyền,\"# Ý\n- một\",In Progress,High,thuy.linh@x.vn,ai@x.vn,\"Area › Art, bug\",Demo,M10 Cuối,,3,2026-12-30,Cycle 4,2026-12-20,2027-01-02,2025-11-03T08:12:33.000Z,\n\
            FI-3,Vẽ cá,,Todo,Urgent,,,Area/Art,Demo,M2 Đầu,FI-2 Vẽ thuyền,,,Cycle 1,2025-01-01,2025-01-14,,\n\
            FI-4,Xong rồi,,Shipped,No priority,,,\"Area/Art, Area/Code\",,,,900,,,,,,2025-12-01T00:00:00Z\n\
            BE-7,Việc 7,,Done,,,,,,,,,,,,,,\n";
        let r = read_issues(csv).unwrap();
        assert_eq!((r.len(), r[0].priority, r[0].estimate, r[2].estimate, r[2].priority), (4, 2, Some(3), None, 0));
        assert_eq!(people(&r), ["thuy.linh@x.vn", "ai@x.vn"]);
        let who: HashMap<_, _> = people(&r).into_iter().map(|p| { let g = guess_person(&s, &p); (p, g) }).collect();
        assert!(who["thuy.linh@x.vn"].is_none() && who["ai@x.vn"].is_none());
        assert!(guess_person(&s, "linh@x.vn").is_some() && guess_person(&s, "Nguyễn Thuỳ Linh").is_some() && guess_person(&s, "nguyen.thuy.linh@x.vn").is_some());
        let p = plan(&s, &r, &who, "2026-12-24");
        assert_eq!((p.added, p.skipped), (3, 1), "what is here already is left alone");
        let ops: Vec<&Op> = p.parts.iter().flatten().collect();
        let of = |n: &str| ops.iter().filter(|o| o.op == n).collect::<Vec<_>>();
        assert_eq!(of("status.create").len(), 0, "the usual names meet: {:?}", of("status.create"));
        assert_eq!((of("label.create").len(), of("project.create").len(), of("cycle.create").len()), (4, 1, 1));
        assert_eq!(of("milestone.create").iter().map(|o| o.args["name"].as_str().unwrap()).collect::<Vec<_>>(), ["M2 Đầu", "M10 Cuối"]);
        let i = of("issue.import");
        assert_eq!((i.len(), &i[0].args["number"], i[2].args["labelIds"].as_array().unwrap().len()), (3, &json!(2), 1));
        assert!(i.windows(2).all(|w| w[0].args["sort"].as_str() < w[1].args["sort"].as_str()));
        assert_eq!(of("issue.update")[0].args["parentId"], i[0].args["id"]);
        assert!(read_issues("a,b\n1,2").is_err() && read_issues("").is_err());
    }
    #[test]
    fn out_and_in_again() {
        let mut s = store();
        let i = s.issues.values().next().unwrap().clone();
        let mut v = serde_json::to_value(&*i).unwrap();
        v["title"] = json!("=HYPERLINK(\"x\"), hì"); v["dueDate"] = json!("2026-12-31");
        s.apply(2, &[Change { m: "issue".into(), id: i.id, v: Some(v) }]);
        let c = to_csv(&s, &HashMap::from([(i.id, "- một\n- \"hai\"".to_string())]));
        assert!(c.contains("\"'=HYPERLINK"), "{c}");
        let r = read_issues(&c).unwrap();
        assert_eq!(r[0].title, "=HYPERLINK(\"x\"), hì");
        assert_eq!((r[0].code.as_str(), r[0].desc.as_str(), r[0].due.as_deref()), ("BE-7", "- một\n- \"hai\"", Some("2026-12-31")));
        assert_eq!(file_name(&s, "-issues", "csv", "2026-12-24"), "be-ca-issues-2026-12-24.csv");
    }
    #[test]
    fn one_file_with_everything() {
        let d = std::env::temp_dir().join(format!("raftmates-zip-{}", Id::new()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.zip");
        let big: Vec<u8> = (0..300_000u32).map(|x| (x * 31 >> 3) as u8).collect();
        let mut z = Zip::create(&p).unwrap();
        z.add("data.json", b"{\"a\":1}").unwrap(); z.add("files/ảnh", &big).unwrap(); z.add("empty", b"").unwrap(); z.finish().unwrap();
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
        let mut u = Unzip::open(&p).unwrap();
        assert!(u.read("data.json").unwrap() == b"{\"a\":1}" && u.read("files/ảnh").unwrap() == big && u.read("empty").unwrap().is_empty());
        assert!(u.read("none").is_err() && !u.has("none"));
        if let Ok(o) = std::process::Command::new("python3").args(["-I", "-c", "import sys,zipfile;z=zipfile.ZipFile(sys.argv[1]);assert z.testzip() is None;print(len(z.namelist()))"]).arg(&p).output() { assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "3", "other programs read it too"); }
        // Damaged files are refused, not half read.
        let mut b = std::fs::read(&p).unwrap();
        b[60_000] ^= 1;
        std::fs::write(&p, &b).unwrap();
        assert!(Unzip::open(&p).unwrap().read("files/ảnh").is_err());
        for n in [0, 10, 100, b.len() - 30] { std::fs::write(&p, &b[..n]).unwrap(); assert!(Unzip::open(&p).is_err()); }
        std::fs::remove_dir_all(d).unwrap();
    }
}
