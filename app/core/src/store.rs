//! What this computer knows. Two layers: `base` is what the server confirmed, `view` is that plus my unsent changes on
//! top. Screens read only `view`; when the server refuses a change its patch is dropped and the truth shows again.

use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasherDefault, Hasher},
    ops::Deref,
    sync::Arc,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{board::{self, Board, Tile}, model::*};

/// Ids are already random, so a very cheap hash spreads them well.
#[derive(Default, Clone)]
pub struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, b: &[u8]) { for c in b.chunks(8) { let mut x = [0; 8]; x[..c.len()].copy_from_slice(c); self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(x)).wrapping_mul(0x517c_c1b7_2722_0a95); } }
}
pub type Table<T> = HashMap<Id, Arc<T>, BuildHasherDefault<IdHasher>>;

/// What a change will look like before the server has answered.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Patch {
    pub m: String,
    pub id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<Map<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put: Option<Value>,
    #[serde(default)]
    pub del: bool,
}
impl Patch {
    pub fn set(m: &str, id: Id, v: Value) -> Patch { Patch { m: m.into(), id, set: v.as_object().cloned(), put: None, del: false } }
    pub fn put(m: &str, id: Id, v: Value) -> Patch { Patch { m: m.into(), id, set: None, put: Some(v), del: false } }
    pub fn del(m: &str, id: Id) -> Patch { Patch { m: m.into(), id, set: None, put: None, del: true } }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Op { pub op: String, pub args: Value }
pub fn op(name: &str, args: Value) -> Op { Op { op: name.into(), args } }
/// A change of mine that the server has not confirmed yet.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pending { pub id: Id, pub ops: Vec<Op>, pub patches: Vec<Patch>, pub at: Ms, #[serde(default)] pub tries: u32, #[serde(default)] pub paused: bool }

macro_rules! tables {
    ($($f:ident : $t:ident = $s:literal),+ $(,)?) => {
        #[derive(Default, Clone)]
        pub struct Tables { $(pub $f: Table<$t>),+ }
        impl Tables {
            /// Stores a row, or removes it. A row this version can't read is skipped, never fatal.
            fn write(&mut self, m: &str, id: Id, v: Option<&Value>) -> bool {
                match m {
                    $($s => match v {
                        None => { self.$f.remove(&id); true }
                        Some(v) => match $t::deserialize(v) { Ok(x) => { self.$f.insert(id, Arc::new(x)); true } Err(_) => false },
                    },)+
                    _ => false,
                }
            }
            /// A known row must decode completely before any sync cursor advances. Unknown models remain forward compatible.
            fn valid(m: &str, v: &Value) -> bool { match m { $($s => $t::deserialize(v).is_ok(),)+ _ => true } }
            fn json(&self, m: &str, id: Id) -> Option<Value> { match m { $($s => serde_json::to_value(self.$f.get(&id)?.as_ref()).ok(),)+ _ => None } }
            fn copy_from(&mut self, o: &Tables, m: &str, id: Id) { match m { $($s => match o.$f.get(&id) { Some(x) => { self.$f.insert(id, x.clone()); } None => { self.$f.remove(&id); } },)+ _ => {} } }
        }
    };
}
tables! {
    workspace: Workspace = "workspace", users: User = "user", statuses: Status = "status", labels: Label = "label", projects: Project = "project", milestones: Milestone = "milestone",
    cycles: Cycle = "cycle", issues: Issue = "issue", relations: Relation = "relation", views: SavedView = "view", favorites: Favorite = "favorite", notes: Notification = "notification",
    templates: Template = "template", updates: ProjectUpdate = "projectUpdate", comments: Comment = "comment", activity: Activity = "activity", files: FileMeta = "file", links: Link = "link",
    descriptions: Description = "description", emojis: Emoji = "emoji", pages: Page = "page", tiles: Tile = "tile",
    rooms: Room = "room", messages: Message = "message", seats: Seat = "seat",
}

/// The rows kept on disk, so the app opens at once with everything in lists. Texts and comments load per issue.
#[derive(Serialize, Deserialize)]
pub struct Cache {
    pub v: u32,
    pub me: Id,
    pub cursor: i64,
    workspace: Vec<Arc<Workspace>>, users: Vec<Arc<User>>, statuses: Vec<Arc<Status>>, labels: Vec<Arc<Label>>, projects: Vec<Arc<Project>>, milestones: Vec<Arc<Milestone>>,
    cycles: Vec<Arc<Cycle>>, issues: Vec<Arc<Issue>>, relations: Vec<Arc<Relation>>, views: Vec<Arc<SavedView>>, favorites: Vec<Arc<Favorite>>, notes: Vec<Arc<Notification>>,
    templates: Vec<Arc<Template>>, updates: Vec<Arc<ProjectUpdate>>,
    #[serde(default)]
    emojis: Vec<Arc<Emoji>>,
    #[serde(default)]
    pages: Vec<Arc<Page>>,
    /// The issues opened last, with all that belongs to them, so they open without a connection too.
    #[serde(default)]
    details: Vec<Detail>,
    #[serde(default)]
    rooms: Vec<Arc<Room>>,
    #[serde(default)]
    seats: Vec<Arc<Seat>>,
    /// The end of each room that was open.
    #[serde(default)]
    talks: Vec<Talk>,
}
#[derive(Serialize, Deserialize)]
struct Talk { id: Id, log: Log, messages: Vec<Arc<Message>> }
/// Which messages of a room are here: all from number `lo` to `hi`. `start` and `end` say that nothing comes before or after them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Log { pub lo: i64, pub hi: i64, pub start: bool, pub end: bool }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want { Latest, Before(i64), After(i64), Around(i64) }
/// How much of a room stays in memory when it is left, and on disk.
const KEPT_MESSAGES: i64 = 200;
const SAVED_MESSAGES: i64 = 60;
#[derive(Serialize, Deserialize)]
struct Detail { id: Id, comments: Vec<Arc<Comment>>, activity: Vec<Arc<Activity>>, files: Vec<Arc<FileMeta>>, links: Vec<Arc<Link>>, description: Option<Arc<Description>>, #[serde(default, skip_serializing_if = "Vec::is_empty")] tiles: Vec<Arc<Tile>> }
pub const CACHE_VERSION: u32 = 1;
const KEPT_DETAILS: usize = 60;

#[derive(Default)]
pub struct Store {
    pub me: Option<Id>,
    /// The number of the last change that is in here.
    pub cursor: i64,
    pub base: Tables,
    pub view: Tables,
    pub pending: Vec<Pending>,
    /// Issues whose comments and files are here, the latest opened last.
    pub details: Vec<Id>,
    /// Of those, the ones read from the server since the app started or came back online.
    pub fresh: HashSet<Id>,
    /// The canvases that are here.
    boards: HashMap<Id, Board>,
    logs: HashMap<Id, Log>,
    /// How far I have read, when the server may not know yet.
    marks: HashMap<Id, i64>,
    seq_of: HashMap<(String, Id), i64>,
    /// Goes up with every change, so screens know when to work things out again.
    pub rev: u64,
}
impl Deref for Store { type Target = Tables; fn deref(&self) -> &Tables { &self.view } }

const DETAIL: [&str; 5] = ["comment", "activity", "file", "link", "tile"];

impl Store {
    pub fn emptied(&self) -> Store { Store { rev: self.rev + 1, ..Store::default() } }
    pub fn ws(&self) -> Option<&Workspace> { self.view.workspace.get(&Id::WS).map(|x| &**x) }
    pub fn my(&self) -> Option<&User> { self.me.and_then(|m| self.view.users.get(&m)).map(|x| &**x) }
    pub fn role(&self) -> Role { self.my().map_or(Role::Viewer, |u| u.role) }
    pub fn can_edit(&self) -> bool { self.role() >= Role::Member }
    pub fn is_admin(&self) -> bool { self.role() >= Role::Admin }
    pub fn key(&self) -> &str { self.ws().map_or("", |w| &w.key) }
    pub fn issue_key(&self, i: &Issue) -> String { if i.number == 0 { format!("{}-…", self.key()) } else { format!("{}-{}", self.key(), i.number) } }
    pub fn by_number(&self, n: i64) -> Option<&Arc<Issue>> { self.view.issues.values().find(|i| i.number == n) }
    pub fn kind_of(&self, i: &Issue) -> StatusType { self.view.statuses.get(&i.status_id).map_or(StatusType::Backlog, |s| s.kind) }

    fn rebuild(&mut self, m: &str, id: Id) {
        let touched: Vec<&Patch> = self.pending.iter().flat_map(|p| &p.patches).filter(|x| x.id == id && x.m == m).collect();
        if touched.is_empty() { self.view.copy_from(&self.base, m, id); } else {
            let mut v = self.base.json(m, id);
            for x in touched {
                if x.del { v = None; }
                // Once the server has it, the server's copy is the real one.
                else if let Some(p) = &x.put { if v.is_none() { v = Some(p.clone()); } }
                else if let (Some(Value::Object(o)), Some(s)) = (&mut v, &x.set) { for (k, n) in s { o.insert(k.clone(), n.clone()); } }
            }
            if !self.view.write(m, id, v.as_ref()) { self.view.copy_from(&self.base, m, id); }
        }
        self.rev += 1;
    }
    pub fn valid_changes(changes: &[Change]) -> bool {
        changes.iter().all(|c| c.v.as_ref().is_none_or(|v| v.get("id").and_then(Value::as_str).and_then(Id::parse) == Some(c.id) && Tables::valid(&c.m, v)))
    }
    pub fn valid_full(full: &Map<String, Value>) -> bool {
        full.contains_key("workspace") && full.contains_key("user") && full.values().all(Value::is_array) && full.iter().all(|(m, rows)| rows.as_array().is_some_and(|rows| rows.iter().all(|v| v.get("id").and_then(Value::as_str).and_then(Id::parse).is_some() && Tables::valid(m, v))))
    }
    pub fn reset(&mut self, me: Option<Id>, cursor: i64, full: &Map<String, Value>) {
        *self = Store { me, cursor, pending: std::mem::take(&mut self.pending), marks: std::mem::take(&mut self.marks), rev: self.rev + 1, ..Store::default() };
        for (m, rows) in full {
            for v in rows.as_array().into_iter().flatten() {
                if let Some(id) = v.get("id").and_then(Value::as_str).and_then(Id::parse) { self.base.write(m, id, Some(v)); }
            }
        }
        self.overlay();
    }
    /// Lays the unsent changes over a fresh base.
    fn overlay(&mut self) {
        self.view = self.base.clone();
        let ids: HashSet<(String, Id)> = self.pending.iter().flat_map(|p| p.patches.iter().map(|x| (x.m.clone(), x.id))).collect();
        for (m, id) in ids { self.rebuild(&m, id); }
        let mut mine: HashMap<Id, Vec<board::Key>> = HashMap::new();
        for o in self.pending.iter().flat_map(|p| &p.ops) { if let Some(page) = board::page_of(o) { mine.entry(page).or_default().extend(Board::named(o)); } }
        for page in mine.keys() { self.boards.entry(*page).or_default(); }
        for (page, b) in &mut self.boards { let mut k = b.known(); k.extend(mine.remove(page).unwrap_or_default()); b.redo(*page, &k, &self.pending); }
        self.rev += 1;
    }
    fn owner(m: &str, id: Id, v: &Value) -> Option<Id> { if m == "description" { Some(id) } else { v.get(if m == "tile" { "pageId" } else { "issueId" }).and_then(Value::as_str).and_then(Id::parse) } }
    /// Takes in news from the server. Older news about the same thing never replaces newer news.
    pub fn apply(&mut self, seq: i64, changes: &[Change]) {
        for Change { m, id, v } in changes {
            if m == "message" && !v.as_ref().is_some_and(|v| self.hears(v)) { continue; }
            let k = (m.clone(), *id);
            if self.seq_of.get(&k).is_some_and(|was| seq < *was) { continue; }
            // Comments and the like only matter for issues that are here.
            if let Some(v) = v && (DETAIL.contains(&m.as_str()) || m == "description") {
                let here = Self::owner(m, *id, v).is_some_and(|o| self.details.contains(&o));
                if !here && !(m == "file" && self.base.files.contains_key(id)) { continue; }
            }
            self.seq_of.insert(k, seq);
            self.lay(m, *id, v.as_ref());
            if m == "message" && let Some(x) = self.base.messages.get(id).cloned() { self.learn(&x.files); }
            if m == "room" && v.is_none() { self.drop_room(*id); }
            if (m == "issue" || m == "page") && v.is_none() { self.drop_details(*id); }
        }
    }
    // ---- chat
    /// A message belongs here when it lies in the part of its room that is here, or continues its end.
    fn hears(&mut self, v: &Value) -> bool {
        let (Some(room), Some(n)) = (v["roomId"].as_str().and_then(Id::parse), v["n"].as_i64()) else { return false };
        let Some(l) = self.logs.get_mut(&room) else { return false };
        // The answer to my own message may overtake one from somebody else. That one is on its way too.
        if l.end && n > l.hi { l.hi = n; }
        (l.lo..=l.hi).contains(&n)
    }
    /// A message brings its files along.
    pub fn learn(&mut self, l: &[FileMeta]) { for f in l { let f = Arc::new(f.clone()); for t in [&mut self.base, &mut self.view] { t.files.entry(f.id).or_insert_with(|| f.clone()); } } }
    pub fn log(&self, room: Id) -> Option<Log> { self.logs.get(&room).copied() }
    /// A page of a room, as the server answered.
    pub fn load_page(&mut self, room: Id, want: Want, seq: i64, changes: &[Change], start: bool, end: bool) {
        let ns: Vec<i64> = changes.iter().filter_map(|c| c.v.as_ref()?["n"].as_i64()).collect();
        let was = self.logs.get(&room).copied();
        let page = match (ns.iter().min(), ns.iter().max()) { (Some(&lo), Some(&hi)) => Some(Log { lo, hi, start, end }), _ => None };
        let near = |a: Log, b: Log| a.lo <= b.hi + 1 && b.lo <= a.hi + 1;
        let now = match (was, page, want) {
            (Some(w), None, Want::Before(_)) => Log { start: true, ..w },
            (Some(w), None, Want::After(_)) => Log { end: true, ..w },
            (_, None, _) => Log { lo: 1, hi: 0, start: true, end: true },
            (Some(w), Some(p), _) if w.hi >= w.lo && near(w, p) => Log { lo: w.lo.min(p.lo), hi: w.hi.max(p.hi), start: if p.lo <= w.lo { p.start } else { w.start }, end: if p.hi >= w.hi { p.end } else { w.end } },
            // It is somewhere else by now, and this page has no place.
            (_, _, Want::Before(_) | Want::After(_)) => return,
            // Too far from what is here: the old part goes.
            (_, Some(p), _) => { self.forget(room, i64::MAX); p }
        };
        self.logs.insert(room, now);
        self.apply(seq, changes);
        self.rev += 1;
    }
    /// Lets go of the messages before number `to`.
    fn forget(&mut self, room: Id, to: i64) {
        let old: Vec<Id> = self.base.messages.values().filter(|m| m.room_id == room && m.n < to).map(|m| m.id).collect();
        for id in old { self.lay("message", id, None); }
    }
    /// Somebody leaves a room on the screen: its end stays at hand, the rest can be asked for again.
    pub fn trim(&mut self, room: Id) {
        let Some(l) = self.logs.get(&room).copied() else { return };
        if !l.end { self.logs.remove(&room); self.forget(room, i64::MAX); }
        else if l.hi - l.lo >= KEPT_MESSAGES { let lo = l.hi - KEPT_MESSAGES + 1; self.logs.insert(room, Log { lo, start: false, ..l }); self.forget(room, lo); }
    }
    fn drop_room(&mut self, room: Id) {
        self.logs.remove(&room); self.marks.remove(&room);
        self.forget(room, i64::MAX);
        for id in self.base.seats.values().filter(|s| s.room_id == room).map(|s| s.id).collect::<Vec<_>>() { self.lay("seat", id, None); }
    }
    /// Somebody has read as far as this.
    pub fn read_by(&mut self, room: Id, user: Id, n: i64) {
        let id = mix(room, user);
        let s = self.base.seats.get(&id).map_or(Seat { id, room_id: room, user_id: user, read: 0, level: Level::All, star: false }, |s| (**s).clone());
        if s.read < n { self.base.seats.insert(id, Arc::new(Seat { read: n, ..s })); self.rebuild("seat", id); }
    }
    pub fn seat(&self, room: Id) -> Option<&Arc<Seat>> { self.view.seats.get(&mix(room, self.me?)) }
    /// How far I have read.
    pub fn my_mark(&self, room: Id) -> i64 { self.seat(room).map_or(0, |s| s.read).max(self.marks.get(&room).copied().unwrap_or(0)) }
    pub fn unread(&self, room: Id) -> i64 { self.view.rooms.get(&room).map_or(0, |r| (r.n - self.my_mark(room)).max(0)) }
    /// `true` when that is news.
    pub fn mark(&mut self, room: Id, n: i64) -> bool { if n <= self.my_mark(room) { return false; } self.marks.insert(room, n); self.rev += 1; true }
    pub fn unmark(&mut self, room: Id) { self.marks.remove(&room); }
    /// What the server may not have heard: room and number.
    pub fn marks(&self) -> Vec<(Id, i64)> { self.marks.iter().filter(|(r, n)| self.seat(**r).is_none_or(|s| s.read < **n)).map(|(r, n)| (*r, *n)).collect() }

    /// Takes in one row the server has now, or lost.
    fn lay(&mut self, m: &str, id: Id, v: Option<&Value>) {
        let old = if m == "tile" { self.base.tiles.get(&id).cloned() } else { None };
        self.base.write(m, id, v);
        self.rebuild(m, id);
        if m == "tile" {
            let new = self.base.tiles.get(&id).cloned();
            if let Some(page) = new.as_ref().or(old.as_ref()).map(|t| t.page_id) { let b = self.boards.entry(page).or_default(); let k = b.news(old.as_deref(), new.as_deref()); b.redo(page, &k, &self.pending); }
        }
    }
    pub fn board(&self, page: Id) -> Option<&Board> { self.boards.get(&page) }
    /// Works out again what these changes of mine are about.
    fn redraw(&mut self, ops: &[Op]) { for o in ops { if let Some(page) = board::page_of(o) { self.boards.entry(page).or_default().redo(page, &Board::named(o), &self.pending); self.rev += 1; } } }
    fn detail_ids(&self, issue: Id) -> Vec<(&'static str, Id)> {
        let b = &self.base;
        let mut out: Vec<(&'static str, Id)> = vec![];
        out.extend(b.comments.values().filter(|x| x.issue_id == issue).map(|x| ("comment", x.id)));
        out.extend(b.activity.values().filter(|x| x.issue_id == issue).map(|x| ("activity", x.id)));
        out.extend(b.files.values().filter(|x| x.issue_id == Some(issue)).map(|x| ("file", x.id)));
        out.extend(b.links.values().filter(|x| x.issue_id == issue).map(|x| ("link", x.id)));
        out.extend(b.tiles.values().filter(|x| x.page_id == issue).map(|x| ("tile", x.id)));
        out
    }
    /// All that belongs to one issue, as the server answered.
    pub fn load_details(&mut self, issue: Id, seq: i64, changes: &[Change]) {
        self.details.retain(|x| *x != issue);
        self.details.push(issue);
        self.fresh.insert(issue);
        let keep: HashSet<(&str, Id)> = changes.iter().map(|c| (c.m.as_str(), c.id)).collect();
        for (m, id) in self.detail_ids(issue) {
            if !keep.contains(&(m, id)) && self.seq_of.get(&(m.to_string(), id)).is_none_or(|s| *s <= seq) { self.lay(m, id, None); }
        }
        self.apply(seq, changes);
        if self.details.len() > KEPT_DETAILS * 2 { let old = self.details.remove(0); self.drop_details(old); }
    }
    fn drop_details(&mut self, issue: Id) {
        for (m, id) in self.detail_ids(issue) { self.lay(m, id, None); }
        self.base.write("description", issue, None);
        self.rebuild("description", issue);
        self.details.retain(|x| *x != issue);
        self.fresh.remove(&issue);
        self.boards.remove(&issue);
    }
    pub fn push(&mut self, p: Pending) {
        let ids: Vec<(String, Id)> = p.patches.iter().map(|x| (x.m.clone(), x.id)).collect();
        let ops = p.ops.clone();
        self.pending.push(p);
        for (m, id) in ids { self.rebuild(&m, id); }
        self.redraw(&ops);
    }
    pub fn replace_pending(&mut self, id: Id, ops: Vec<Op>, patches: Vec<Patch>) {
        let Some(p) = self.pending.iter_mut().find(|p| p.id == id) else { return };
        (p.ops, p.patches) = (ops, patches);
        let ids: Vec<(String, Id)> = p.patches.iter().map(|x| (x.m.clone(), x.id)).collect();
        for (m, id) in ids { self.rebuild(&m, id); }
    }
    pub fn drop_pending(&mut self, id: Id) -> Option<Pending> {
        let p = self.pending.remove(self.pending.iter().position(|p| p.id == id)?);
        for x in &p.patches { self.rebuild(&x.m, x.id); }
        self.redraw(&p.ops);
        Some(p)
    }

    // ---- to and from disk
    pub fn cache(&self) -> Option<Cache> {
        fn all<T>(t: &Table<T>) -> Vec<Arc<T>> { t.values().cloned().collect() }
        fn of<T>(t: &Table<T>, f: impl Fn(&T) -> bool) -> Vec<Arc<T>> { t.values().filter(|x| f(x)).cloned().collect() }
        let b = &self.base;
        Some(Cache {
            v: CACHE_VERSION, me: self.me?, cursor: self.cursor, workspace: all(&b.workspace), users: all(&b.users), statuses: all(&b.statuses), labels: all(&b.labels), projects: all(&b.projects),
            milestones: all(&b.milestones), cycles: all(&b.cycles), issues: all(&b.issues), relations: all(&b.relations), views: all(&b.views), favorites: all(&b.favorites), notes: all(&b.notes),
            emojis: all(&b.emojis), pages: all(&b.pages), rooms: all(&b.rooms), seats: all(&b.seats),
            talks: self.logs.iter().filter(|(_, l)| l.end).map(|(id, l)| { let lo = l.lo.max(l.hi - SAVED_MESSAGES + 1); Talk { id: *id, log: Log { lo, start: l.start && lo == l.lo, ..*l }, messages: of(&b.messages, |m| m.room_id == *id && m.n >= lo) } }).collect(),
            templates: all(&b.templates), updates: all(&b.updates),
            details: self.details.iter().rev().take(KEPT_DETAILS).map(|&i| Detail {
                id: i, comments: of(&b.comments, |x| x.issue_id == i), activity: of(&b.activity, |x| x.issue_id == i), files: of(&b.files, |x| x.issue_id == Some(i)), links: of(&b.links, |x| x.issue_id == i),
                description: b.descriptions.get(&i).cloned(), tiles: of(&b.tiles, |x| x.page_id == i),
            }).collect(),
        })
    }
    pub fn from_cache(c: Cache, pending: Vec<Pending>) -> Store {
        macro_rules! put { ($t:expr, $v:expr) => { for x in $v { $t.insert(x.id, x); } } }
        let mut s = Store { me: Some(c.me), cursor: c.cursor, pending, ..Store::default() };
        let b = &mut s.base;
        put!(b.workspace, c.workspace); put!(b.users, c.users); put!(b.statuses, c.statuses); put!(b.labels, c.labels); put!(b.projects, c.projects); put!(b.milestones, c.milestones);
        put!(b.cycles, c.cycles); put!(b.issues, c.issues); put!(b.relations, c.relations); put!(b.views, c.views); put!(b.favorites, c.favorites); put!(b.notes, c.notes);
        put!(b.templates, c.templates); put!(b.emojis, c.emojis); put!(b.pages, c.pages); put!(b.updates, c.updates); put!(b.rooms, c.rooms); put!(b.seats, c.seats);
        for t in c.talks { s.logs.insert(t.id, t.log); for m in t.messages { for f in &m.files { b.files.entry(f.id).or_insert_with(|| Arc::new(f.clone())); } b.messages.insert(m.id, m); } }
        for d in c.details.into_iter().rev() {
            put!(b.comments, d.comments); put!(b.activity, d.activity); put!(b.files, d.files); put!(b.links, d.links);
            for t in &d.tiles { s.boards.entry(d.id).or_default().news(None, Some(t)); }
            put!(b.tiles, d.tiles);
            if let Some(x) = d.description { b.descriptions.insert(x.id, x); }
            s.details.push(d.id);
        }
        s.overlay();
        s
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    pub fn issue(n: i64, status: Id) -> Value {
        json!({"id": Id::new(), "number": n, "title": format!("Việc {n}"), "statusId": status, "priority": 0, "assigneeId": null, "labelIds": [], "projectId": null, "milestoneId": null, "cycleId": null, "parentId": null, "estimate": null, "dueDate": null, "sort": format!("a{n}"), "createdBy": null, "createdAt": 1, "updatedAt": 1, "startedAt": null, "completedAt": null, "canceledAt": null, "trashedAt": null, "cycleAddedAt": null, "subscriberIds": [], "hasDesc": false, "commentCount": 0, "fileCount": 0})
    }
    fn id(v: &Value) -> Id { Id::parse(v["id"].as_str().unwrap()).unwrap() }
    fn ch(m: &str, v: &Value) -> Change { Change { m: m.into(), id: id(v), v: Some(v.clone()) } }
    fn pend(patches: Vec<Patch>) -> Pending { Pending { id: Id::new(), ops: vec![], patches, at: 0, tries: 0, paused: false } }

    #[test]
    fn my_change_shows_at_once_and_yields_to_the_truth() {
        let (st, mut s) = (Id::new(), Store::default());
        let i = issue(1, st);
        s.reset(Some(Id::new()), 5, json!({"issue": [i]}).as_object().unwrap());
        let p = pend(vec![Patch::set("issue", id(&i), json!({"title": "Mới", "priority": 1}))]);
        s.push(p.clone());
        assert_eq!(&*s.issues[&id(&i)].title, "Mới");
        // Someone else changes another field meanwhile: both show.
        let mut other = i.clone(); other["estimate"] = json!(3);
        s.apply(6, &[ch("issue", &other)]);
        assert_eq!((&*s.issues[&id(&i)].title, s.issues[&id(&i)].estimate), ("Mới", Some(3)));
        // Refused: the old title comes back.
        s.drop_pending(p.id);
        assert_eq!((&*s.issues[&id(&i)].title, s.issues[&id(&i)].priority), ("Việc 1", 0));
    }
    #[test]
    fn a_new_row_is_replaced_by_the_servers_copy() {
        let (st, mut s) = (Id::new(), Store::default());
        let mut i = issue(0, st);
        let p = pend(vec![Patch::put("issue", id(&i), i.clone())]);
        s.push(p.clone());
        assert_eq!(s.issue_key(&s.issues[&id(&i)]), "-…");
        i["number"] = json!(12);
        s.apply(1, &[ch("issue", &i)]);
        assert_eq!(s.issues[&id(&i)].number, 12);
        s.drop_pending(p.id);
        assert_eq!(s.issues[&id(&i)].number, 12);
    }
    #[test]
    fn late_news_and_bad_rows_do_no_harm() {
        let (st, mut s) = (Id::new(), Store::default());
        let mut i = issue(1, st);
        i["title"] = json!("mới nhất");
        s.apply(9, &[ch("issue", &i)]);
        let mut old = i.clone(); old["title"] = json!("cũ");
        s.apply(8, &[ch("issue", &old)]);
        assert_eq!(&*s.issues[&id(&i)].title, "mới nhất");
        s.apply(10, &[Change { m: "issue".into(), id: id(&i), v: Some(json!({"id": id(&i), "title": 5})) }, Change { m: "future".into(), id: id(&i), v: Some(json!({})) }]);
        assert_eq!(&*s.issues[&id(&i)].title, "mới nhất");
        // A patch that makes no sense leaves the row as it was.
        s.push(pend(vec![Patch::set("issue", id(&i), json!({"priority": "cao"}))]));
        assert_eq!(s.issues[&id(&i)].priority, 0);
    }
    #[test]
    fn details_come_and_go_with_their_issue() {
        let (st, mut s) = (Id::new(), Store::default());
        let i = issue(1, st);
        s.apply(1, &[ch("issue", &i)]);
        let c = json!({"id": Id::new(), "issueId": id(&i), "userId": null, "parentId": null, "body": "x", "createdAt": 1, "editedAt": null, "reactions": {}});
        s.apply(2, &[ch("comment", &c)]);
        assert!(s.comments.is_empty(), "nobody opened this issue");
        s.load_details(id(&i), 3, &[ch("comment", &c)]);
        assert_eq!(s.comments.len(), 1);
        // Read again without the comment: someone deleted it while we were away.
        s.load_details(id(&i), 4, &[]);
        assert!(s.comments.is_empty());
        s.load_details(id(&i), 5, &[ch("comment", &c)]);
        s.apply(6, &[Change { m: "issue".into(), id: id(&i), v: None }]);
        assert!(s.comments.is_empty() && s.details.is_empty() && s.issues.is_empty());
    }
    #[test]
    fn disk_and_back() {
        let (st, me, mut s) = (Id::new(), Id::new(), Store::default());
        let i = issue(7, st);
        s.reset(Some(me), 42, json!({"issue": [i], "status": [{"id": st, "name": "Làm", "type": "started", "color": "#fff000", "sort": "a0"}]}).as_object().unwrap());
        let d = json!({"id": id(&i), "doc": "mô tả", "version": 2, "userId": me, "at": 5});
        s.load_details(id(&i), 42, &[ch("description", &d)]);
        let p = pend(vec![Patch::set("issue", id(&i), json!({"title": "chưa gửi"}))]);
        s.push(p.clone());
        let bytes = serde_json::to_vec(&s.cache().unwrap()).unwrap();
        let back = Store::from_cache(serde_json::from_slice(&bytes).unwrap(), vec![p.clone()]);
        assert_eq!((back.me, back.cursor), (Some(me), 42));
        assert_eq!(&*back.issues[&id(&i)].title, "chưa gửi");
        assert_eq!(&*back.base.issues[&id(&i)].title, "Việc 7");
        assert_eq!(back.descriptions[&id(&i)].doc.as_deref(), Some("mô tả"));
        assert_eq!(back.kind_of(&back.issues[&id(&i)]), StatusType::Started);
    }
}
