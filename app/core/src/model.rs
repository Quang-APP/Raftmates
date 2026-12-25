//! The shapes the server sends and takes. `server/src/shared/model.ts` is the other side of this file.

use std::{collections::BTreeMap, fmt, sync::Arc};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use serde_json::{Map, Value};

pub type Str = Arc<str>;
/// Milliseconds since 1970.
pub type Ms = i64;
/// A calendar day, `2026-12-24`. The order of the text is the order of the days.
pub type Day = Str;

pub const MAX_MESSAGE: usize = 10_000;
/// The other end's `mix`: one id made of two, letter by letter, the same whichever comes first.
pub fn mix(a: Id, b: Id) -> Id {
    const B32: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let at = |x: Id, i: usize| if i < x.1 as usize { B32.iter().position(|c| *c == x.0[i]).unwrap_or(0) } else { 0 };
    let mut out = [0u8; 23];
    for (i, o) in out.iter_mut().enumerate().take(22) { *o = B32[(at(a, i) + at(b, i)) % 32]; }
    Id(out, 22)
}
/// Ids are at most 23 bytes, so they are kept in place and copied like a number.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id([u8; 23], u8);

impl Id {
    pub const WS: Id = Id::known("ws");
    /// In place of a person: everyone in the room.
    pub const EVERYONE: Id = Id::known("everyone-here");
    const fn known(s: &str) -> Id {
        let (b, mut out, mut i) = (s.as_bytes(), [0; 23], 0);
        while i < b.len() {
            out[i] = b[i];
            i += 1;
        }
        Id(out, b.len() as u8)
    }
    pub fn parse(s: &str) -> Option<Id> {
        let ok = (2..=23).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        ok.then(|| Id::known(s))
    }
    /// Nine letters of time and thirteen of chance, so ids made later sort later.
    pub fn new() -> Id {
        const B32: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
        let (mut out, mut now) = ([0u8; 23], crate::date::now() as u64);
        for i in (0..9).rev() {
            out[i] = B32[(now % 32) as usize];
            now /= 32;
        }
        let mut r = [0u8; 13];
        getrandom::fill(&mut r).expect("the system gives random numbers");
        for (o, b) in out[9..22].iter_mut().zip(r) {
            *o = B32[(b & 31) as usize];
        }
        Id(out, 22)
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0[..self.1 as usize]).expect("checked when it was made")
    }
}
impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str(self.as_str()) }
}
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str(self.as_str()) }
}
impl Serialize for Id {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(self.as_str()) }
}
impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Id, D::Error> {
        let s = std::borrow::Cow::<str>::deserialize(d)?;
        Id::parse(&s).ok_or_else(|| D::Error::custom("not an id"))
    }
}

macro_rules! names {
    ($(#[$m:meta])* $n:ident { $($v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])* #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum $n { $(#[serde(rename = $s)] $v),+ }
        impl $n {
            pub const ALL: &'static [$n] = &[$($n::$v),+];
            pub fn as_str(self) -> &'static str { match self { $($n::$v => $s),+ } }
        }
    };
}
names!(Role { Viewer = "viewer", Member = "member", Admin = "admin", Owner = "owner" });
names!(
    /// In the order the steps are shown.
    StatusType { Triage = "triage", Backlog = "backlog", Todo = "todo", Started = "started", Done = "done", Canceled = "canceled" }
);
names!(ProjectStatus { Planned = "planned", Active = "active", Paused = "paused", Done = "done", Canceled = "canceled" });
names!(Health { On = "on", Risk = "risk", Off = "off" });
names!(RelationType { Blocks = "blocks", Related = "related", Duplicate = "duplicate" });
names!(NoteKind { Assigned = "assigned", Mention = "mention", Comment = "comment", Status = "status", Due = "due", Blocked = "blocked", Chat = "chat" });
names!(RoomKind { Room = "room", Dm = "dm" });
names!(
    /// What I want to hear of a room.
    Level { All = "all", Mentions = "mentions", None = "none" }
);
names!(GlimpseKind { Poll = "poll", File = "file" });
names!(FavKind { Issue = "issue", Project = "project", View = "view", Cycle = "cycle", Page = "page" });
names!(PageKind { Doc = "doc", Board = "board" });
names!(FileKind { Image = "image", Video = "video", Audio = "audio", File = "file", Thumb = "thumb", Avatar = "avatar", Emoji = "emoji" });
names!(Layout { List = "list", Board = "board" });
names!(GroupBy { Status = "status", Assignee = "assignee", Priority = "priority", Project = "project", Milestone = "milestone", Cycle = "cycle", Label = "label", None = "none" });
names!(SortBy { Manual = "manual", Priority = "priority", Updated = "updated", Created = "created", Due = "due", Title = "title" });
names!(ShowDone { All = "all", Recent = "recent", None = "none" });
names!(FilterField {
    Status = "status", StatusType = "statusType", Assignee = "assignee", Priority = "priority", Label = "label", Project = "project", Milestone = "milestone",
    Cycle = "cycle", Creator = "creator", Due = "due", Text = "text", Relation = "relation",
});

impl StatusType {
    pub fn open(self) -> bool { !matches!(self, StatusType::Done | StatusType::Canceled) }
}

macro_rules! rows {
    ($($(#[$m:meta])* $n:ident { $($(#[$fm:meta])* $f:ident : $t:ty),+ $(,)? })+) => {$(
        $(#[$m])* #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase")]
        pub struct $n { $($(#[$fm])* pub $f: $t),+ }
    )+};
}
rows! {
    Workspace { id: Id, name: Str, key: Str, tz: Str, cycle_weeks: i64, cycle_auto: bool, created_at: Ms }
    User { id: Id, handle: Str, name: Str, role: Role, color: Str, avatar_id: Option<Id>, active: bool, created_at: Ms }
    Status { id: Id, name: Str, #[serde(rename = "type")] kind: StatusType, color: Str, sort: Str }
    Label { id: Id, name: Str, color: Str, description: Str, is_group: bool, group_id: Option<Id> }
    Project {
        id: Id, name: Str, summary: Str, icon: Str, color: Str, status: ProjectStatus, lead_id: Option<Id>, start_date: Option<Day>, target_date: Option<Day>,
        sort: Str, health: Option<Health>, created_at: Ms, archived_at: Option<Ms>,
    }
    Milestone { id: Id, project_id: Id, name: Str, description: Str, target_date: Option<Day>, sort: Str }
    CycleStats { total: i64, done: i64 }
    Cycle {
        id: Id, number: i64, name: Str, goal: Str, start_date: Day, end_date: Day, completed_at: Option<Ms>,
        /// Written when the cycle is finished, and never changed after that.
        stats: Option<CycleStats>,
    }
    Issue {
        id: Id, number: i64, title: Str, status_id: Id, priority: u8, assignee_id: Option<Id>, label_ids: Vec<Id>, project_id: Option<Id>, milestone_id: Option<Id>,
        cycle_id: Option<Id>, parent_id: Option<Id>, estimate: Option<i64>, due_date: Option<Day>, sort: Str, created_by: Option<Id>, created_at: Ms, updated_at: Ms,
        started_at: Option<Ms>, completed_at: Option<Ms>, canceled_at: Option<Ms>, trashed_at: Option<Ms>, cycle_added_at: Option<Ms>, subscriber_ids: Vec<Id>,
        has_desc: bool, comment_count: i64, file_count: i64,
        #[serde(default)] reactions: BTreeMap<String, Vec<Id>>,
    }
    /// A document of the group. It may lie in another one, and belong to a project. Its text is the description with the same id.
    Page {
        id: Id, kind: PageKind, title: Str, icon: Str, project_id: Option<Id>, parent_id: Option<Id>, sort: Str, created_by: Option<Id>, created_at: Ms,
        updated_by: Option<Id>, updated_at: Ms, trashed_at: Option<Ms>,
        /// The issues and pages its text names.
        refs: Vec<Id>,
    }
    /// A place to talk. `n` is the number of its latest message, so what is unread is a subtraction.
    Room {
        id: Id, kind: RoomKind, name: Str, icon: Str, topic: Str, project_id: Option<Id>, /** Nobody named: it is for everyone. */ member_ids: Option<Vec<Id>>, created_by: Option<Id>, created_at: Ms, archived_at: Option<Ms>,
        n: i64, last_at: Ms, last: Option<Glimpse>, pins: Vec<Glimpse>,
    }
    /// A message in short, for a list, a quote or a pin. `k` says what it is when that is not its words.
    Glimpse { id: Id, n: i64, u: Option<Id>, text: Str, at: Ms, #[serde(default, skip_serializing_if = "Option::is_none")] k: Option<GlimpseKind>, #[serde(default, skip_serializing_if = "Option::is_none")] by: Option<Id> }
    /// Numbered in its room from 1 on, without holes. 0 while the server has not seen it. A deleted one stays as an empty place.
    Message {
        id: Id, room_id: Id, n: i64, user_id: Option<Id>, body: Str, reply_to: Option<Id>, quote: Option<Glimpse>, files: Vec<FileMeta>, poll: Option<Poll>, fwd: Option<Id>, created_at: Ms, edited_at: Option<Ms>, deleted_at: Option<Ms>,
        reactions: BTreeMap<String, Vec<Id>>, #[serde(default)] via: Option<Str>, /** What a call left behind. */ #[serde(default)] call: Option<CallLog>,
    }
    CallLog { at: Ms, end: Ms, who: Vec<Id>, missed: bool }
    Choice { id: Str, text: Str, #[serde(default)] by: Option<Id> }
    Poll { q: Str, opts: Vec<Choice>, multi: bool, anon: bool, add: bool, ends: Option<Ms>, closed: Option<Ms>, votes: BTreeMap<String, Vec<Id>> }
    /// One person in one room: how far they have read, and what they want to hear. Its id is `mix(room, person)`.
    Seat { id: Id, room_id: Id, user_id: Id, read: i64, level: Level, star: bool }
    Relation { id: Id, issue_id: Id, related_id: Id, #[serde(rename = "type")] kind: RelationType }
    SavedView { id: Id, name: Str, icon: Str, owner_id: Id, shared: bool, config: ViewConfig, sort: Str }
    Favorite { id: Id, user_id: Id, kind: FavKind, target_id: Id, sort: Str }
    Notification { id: Id, user_id: Id, actor_id: Option<Id>, issue_id: Id, kind: NoteKind, data: Map<String, Value>, at: Ms, read_at: Option<Ms> }
    Template { id: Id, name: Str, title: Str, body: Option<Str>, props: Map<String, Value>, sort: Str }
    /// A picture of the group's own, used like an emoji: `:id:` in a reaction, `:[name](emoji:id)` in a text.
    Emoji { id: Id, name: Str, file_id: Id, created_by: Option<Id>, created_at: Ms }
    ProjectUpdate { id: Id, project_id: Id, user_id: Id, health: Health, body: Str, at: Ms }
    Comment { id: Id, issue_id: Id, user_id: Option<Id>, parent_id: Option<Id>, body: Str, created_at: Ms, edited_at: Option<Ms>, reactions: BTreeMap<String, Vec<Id>>, via: Option<Str>, closed_at: Option<Ms>, closed_by: Option<Id> }
    Activity { id: Id, issue_id: Id, user_id: Option<Id>, kind: Str, data: Map<String, Value>, at: Ms }
    FileMeta {
        id: Id, issue_id: Option<Id>, name: Str, mime: Str, size: i64, kind: FileKind, width: Option<f64>, height: Option<f64>, duration: Option<f64>, hash: Option<Str>,
        thumb_id: Option<Id>, created_by: Id, created_at: Ms, ready: bool, deleted_at: Option<Ms>, original_size: Option<f64>,
    }
    Link { id: Id, issue_id: Id, url: Str, title: Str, description: Str, site: Str, has_image: bool, source: Str, state: Option<Str>, created_by: Option<Id>, created_at: Ms }
    Description { id: Id, doc: Option<Str>, version: i64, user_id: Option<Id>, at: Ms }
    ViewConfig { layout: Layout, group_by: GroupBy, sort_by: SortBy, filters: Vec<Filter>, show_done: ShowDone, show_sub: bool, show_empty: bool }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub field: FilterField,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub not: bool,
    pub values: Vec<String>,
}
impl Filter {
    pub fn is(field: FilterField, value: impl ToString) -> Filter { Filter { field, not: false, values: vec![value.to_string()] } }
}
impl Default for ViewConfig {
    fn default() -> Self {
        ViewConfig { layout: Layout::Board, group_by: GroupBy::Status, sort_by: SortBy::Manual, filters: vec![], show_done: ShowDone::Recent, show_sub: true, show_empty: true }
    }
}
impl Cycle {
    pub fn title(&self) -> String { if self.name.is_empty() { format!("Cycle {}", self.number) } else { self.name.to_string() } }
}

/// One changed row, as the server sends it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Change {
    pub m: String,
    pub id: Id,
    pub v: Option<Value>,
}

pub const PALETTE: [&str; 12] =
    ["#ff6b35", "#e5484d", "#d6409f", "#9d5bd2", "#6a6ff0", "#2f8be6", "#12a5b0", "#1d9a6c", "#7a9a1f", "#d99b0c", "#a8683a", "#6f7d7b"];
pub const ESTIMATES: [i64; 6] = [1, 2, 3, 5, 8, 13];
pub const REACTIONS: [&str; 8] = ["👍", "❤️", "😂", "🎉", "🔥", "👀", "😮", "🫡"];
pub const CHUNK: usize = 1_572_864;
pub const MAX_FILE: u64 = 60 * 1024 * 1024;
pub const MAX_TITLE: usize = 300;
pub const MIN_PASSWORD: usize = 10;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ids() {
        let (a, b) = (Id::new(), Id::new());
        assert_ne!(a, b);
        assert_eq!(a.as_str().len(), 22);
        assert_eq!(Id::parse(a.as_str()), Some(a));
        assert_eq!(serde_json::from_str::<Id>(&serde_json::to_string(&a).unwrap()).unwrap(), a);
        for bad in ["", "a", "ABCDEFGHIJKL", "has space..", "0123456789012345678901234"] {
            assert_eq!(Id::parse(bad), None, "{bad}");
        }
        assert_eq!(Id::WS.as_str(), "ws");
        assert!(serde_json::from_str::<Id>("\"../../etc\"").is_err());
    }
}
