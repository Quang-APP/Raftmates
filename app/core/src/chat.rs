//! Rooms and messages: what a person can do there, and how it is laid out. The wire and the storage are in store.rs and engine.rs.

use std::{collections::HashMap, sync::Arc};

use serde_json::{Value, json};

use crate::{act::{Step, plain}, date, engine::Person, lang::{size, t}, md, model::*, query, store::{Patch, Store}, text};

/// Messages of one person within this time stand under one name.
const TOGETHER: Ms = 5 * 60_000;
const PEEK: usize = 140;
pub const OPTIONS: usize = 20;

// ---- rooms
/// Those that are in use, my own choice of favourites first, then where something was said last.
pub fn rooms(s: &Store, archived: bool) -> Vec<Arc<Room>> {
    let mut v: Vec<_> = s.rooms.values().filter(|r| r.archived_at.is_some() == archived).cloned().collect();
    v.sort_by_key(|r| (!s.seat(r.id).is_some_and(|x| x.star), std::cmp::Reverse(r.last_at), r.id));
    v
}
/// The person on the other side of a direct chat. Nobody, when it is my own notes.
pub fn other(s: &Store, r: &Room) -> Option<Arc<User>> { if r.kind != RoomKind::Dm { return None; } r.member_ids.iter().flatten().find(|u| Some(**u) != s.me).and_then(|u| s.users.get(u)).cloned() }
pub fn is_notes(s: &Store, r: &Room) -> bool { r.kind == RoomKind::Dm && r.member_ids.iter().flatten().all(|u| Some(*u) == s.me) }
pub fn title(s: &Store, r: &Room) -> String {
    if r.kind == RoomKind::Room { return r.name.to_string(); }
    if is_notes(s, r) { return t("My notes", "Ghi chú của mình").into(); }
    other(s, r).map_or_else(|| t("Someone who left", "Người đã rời nhóm").into(), |u| u.name.to_string())
}
pub fn members(s: &Store, r: &Room) -> Vec<Arc<User>> { query::people(s, false).into_iter().filter(|u| r.member_ids.as_ref().is_none_or(|l| l.contains(&u.id))).collect() }
/// How loud a room is for me.
pub fn level(s: &Store, room: Id) -> Level { s.seat(room).map_or(Level::All, |x| x.level) }
/// Notices that call me into this room and that I have not seen.
pub fn calls(s: &Store, room: Id) -> Vec<Id> { s.notes.values().filter(|n| n.issue_id == room && n.kind == NoteKind::Chat && n.read_at.is_none() && Some(n.user_id) == s.me).map(|n| n.id).collect() }
/// Rooms with something new in them that I want to hear of.
pub fn waiting(s: &Store) -> usize { s.rooms.values().filter(|r| r.archived_at.is_none() && match level(s, r.id) { Level::All => s.unread(r.id) > 0, _ => !calls(s, r.id).is_empty() }).count() }
/// Whether what was just said there is worth a sound.
pub fn rings(s: &Store, r: &Room, m: &Message) -> bool {
    let me = s.me;
    if m.user_id == me && m.via.is_none() || r.archived_at.is_some() { return false; }
    match level(s, r.id) { Level::All => true, Level::None => false, Level::Mentions => r.kind == RoomKind::Dm || calls_me(s, m) }
}
pub fn calls_me(s: &Store, m: &Message) -> bool { m.quote.as_ref().is_some_and(|q| q.u.is_some() && q.u == s.me) || mentions(&m.body).iter().any(|u| *u == Id::EVERYONE || Some(*u) == s.me) }
pub fn mentions(body: &str) -> Vec<Id> { body.match_indices("@[").filter_map(|(i, _)| match md::token(&body[i..]) { Some((md::Target::User(u), ..)) => Some(u), _ => None }).collect() }
/// People who are writing in this room right now, but for me.
pub fn writing(s: &Store, people: &[Person], room: Id) -> Vec<Arc<User>> { people.iter().filter(|p| Some(p.u) != s.me && p.issues.iter().any(|a| a.id == room && a.edit)).filter_map(|p| s.users.get(&p.u).cloned()).collect() }

/// One line about a message: who said what.
pub fn peek(s: &Store, g: &Glimpse, who: bool) -> String {
    let words = match g.k {
        Some(GlimpseKind::Poll) => t(format!("Poll: {}", g.text), format!("Bình chọn: {}", g.text)),
        Some(GlimpseKind::File) => match g.text.parse::<u32>() { Ok(n) => t(format!("{n} files"), format!("{n} file")), Err(_) => t(format!("File: {}", g.text), format!("File: {}", g.text)) },
        None if g.text.is_empty() => t("Message deleted", "Tin nhắn đã bị xóa").into(),
        None => g.text.to_string(),
    };
    let name = if !who { None } else if g.u.is_some() && g.u == s.me { Some(t("You", "Bạn").to_string()) } else { g.u.and_then(|u| s.users.get(&u)).map(|u| u.name.split_whitespace().next_back().unwrap_or(&u.name).to_string()) };
    match name { Some(n) => format!("{n}: {words}"), None => words }
}
pub fn glimpse(m: &Message) -> Glimpse {
    let words = md::plain(&m.body);
    let only = !m.files.is_empty() && m.poll.is_none() && { let mut b = m.body.to_string(); for f in md::files(&m.body) { if let Some(i) = b.find(&format!("](file:{f})")) && let Some(a) = b[..i].rfind("![") { b.replace_range(a..i + 8 + f.as_str().len(), ""); } } b.trim().is_empty() };
    let text = match &m.poll { Some(p) => p.q.to_string(), None if only && m.files.len() > 1 => m.files.len().to_string(), None => words };
    Glimpse { id: m.id, n: m.n, u: m.user_id, text: text.chars().take(PEEK).collect::<String>().into(), at: m.created_at, k: if m.poll.is_some() { Some(GlimpseKind::Poll) } else if only { Some(GlimpseKind::File) } else { None }, by: None }
}

// ---- how a room is laid out
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// Before the first message ever: what this room is.
    Start,
    /// Older ones are not here yet.
    More,
    Day(Day),
    /// From here on it is new to me.
    New,
    /// `head`: the first of a few by the same person, with their name.
    Said { m: Arc<Message>, head: bool },
    /// So many in a row were taken back.
    Gone(usize, Id),
    /// Later ones are not here yet.
    Later,
}
impl Line {
    pub fn id(&self) -> Option<Id> { match self { Line::Said { m, .. } => Some(m.id), Line::Gone(_, id) => Some(*id), _ => None } }
}
/// The messages of a room that are here, in order, those on their way last.
pub fn messages(s: &Store, room: Id) -> Vec<Arc<Message>> {
    let mut v: Vec<_> = s.messages.values().filter(|m| m.room_id == room).cloned().collect();
    v.sort_by_key(|m| (m.n == 0, m.n, m.created_at, m.id));
    v
}
/// `from` is how far I had read when I came in.
pub fn lines(s: &Store, room: Id, from: Option<i64>) -> Vec<Line> {
    let l = messages(s, room);
    let log = s.log(room);
    let mut out = vec![match log { Some(x) if x.start => Line::Start, _ => Line::More }];
    let (mut day, mut last, mut new): (Option<Day>, Option<Arc<Message>>, bool) = (None, None, false);
    for m in l {
        let d = date::day_of(m.created_at);
        if day.as_ref() != Some(&d) { out.push(Line::Day(d.clone())); day = Some(d); last = None; }
        if !new && m.deleted_at.is_none() && from.is_some_and(|f| m.n > f || m.n == 0 && Some(m.user_id) != Some(s.me)) && !(m.user_id == s.me && m.via.is_none()) { new = true; out.push(Line::New); last = None; }
        if m.deleted_at.is_some() { if let Some(Line::Gone(n, id)) = out.last_mut() { *n += 1; *id = m.id; } else { out.push(Line::Gone(1, m.id)); } last = None; continue; }
        let with = last.as_ref().is_some_and(|x| x.user_id == m.user_id && x.via == m.via && m.created_at - x.created_at < TOGETHER && x.poll.is_none()) && m.quote.is_none() && m.fwd.is_none() && m.poll.is_none();
        out.push(Line::Said { m: m.clone(), head: !with });
        last = Some(m);
    }
    if log.is_some_and(|x| !x.end) { out.push(Line::Later); }
    out
}
/// Who has read as far as which message: each person at the last one they saw. The writer of that message needs no mark to have seen it.
pub fn seen(s: &Store, r: &Room, lines: &[Line]) -> HashMap<Id, Vec<Arc<User>>> {
    let mut out: HashMap<Id, Vec<Arc<User>>> = HashMap::new();
    for u in members(s, r) {
        if Some(u.id) == s.me { continue; }
        let read = s.seats.get(&mix(r.id, u.id)).map_or(0, |x| x.read);
        if let Some(m) = lines.iter().rev().find_map(|l| match l { Line::Said { m, .. } if m.n > 0 && (m.n <= read || m.user_id == Some(u.id)) => Some(m), _ => None }) && m.user_id != Some(u.id) { out.entry(m.id).or_default().push(u); }
    }
    out
}
/// Everyone who has seen this message, but for me and whoever wrote it.
pub fn readers(s: &Store, r: &Room, m: &Message) -> (Vec<Arc<User>>, Vec<Arc<User>>) { members(s, r).into_iter().filter(|u| Some(u.id) != s.me && Some(u.id) != m.user_id).partition(|u| m.n > 0 && s.seats.get(&mix(r.id, u.id)).is_some_and(|x| x.read >= m.n)) }
/// A message and all that was answered to it, and to that.
pub fn answers(s: &Store, room: Id, root: Id) -> Vec<Arc<Message>> {
    let mut ids = std::collections::HashSet::from([root]);
    messages(s, room).into_iter().filter(|m| m.id == root || m.deleted_at.is_none() && m.reply_to.is_some_and(|r| ids.contains(&r)) && ids.insert(m.id)).collect()
}
/// How many answers each message has, directly.
pub fn answered(l: &[Line]) -> HashMap<Id, usize> { let mut out = HashMap::new(); for x in l { if let Line::Said { m, .. } = x && let Some(r) = m.reply_to { *out.entry(r).or_insert(0) += 1; } } out }

// ---- polls
pub fn over(p: &Poll, now: Ms) -> bool { p.closed.is_some() || p.ends.is_some_and(|e| e <= now) }
pub fn picks(s: &Store, p: &Poll) -> Vec<Str> { p.opts.iter().filter(|o| s.me.is_some_and(|m| p.votes.get(&*o.id).is_some_and(|l| l.contains(&m)))).map(|o| o.id.clone()).collect() }
/// How many people voted.
pub fn voters(p: &Poll) -> usize { p.votes.values().flatten().collect::<std::collections::HashSet<_>>().len() }
/// `2 giờ nữa` until a poll is over.
pub fn left(ms: Ms) -> String {
    let m = (ms + 59_999) / 60_000;
    if m < 60 { t(format!("{m} min left"), format!("còn {m} phút")) } else if m < 48 * 60 { let h = (m + 30) / 60; t(format!("{h} h left"), format!("còn {h} giờ")) } else { let d = (m + 720) / 1440; t(format!("{d} days left"), format!("còn {d} ngày")) }
}

// ---- what can be done
fn one(name: &str, args: Value, patches: Vec<Patch>) -> Step { Step { patches, ..plain(name, args) } }
pub fn new_room(s: &Store, name: &str, icon: &str, topic: &str, project: Option<Id>, only: Option<Vec<Id>>) -> (Id, Step) {
    let (id, now) = (Id::new(), date::now());
    let only = only.map(|mut l| { l.retain(|u| Some(*u) != s.me); s.me.into_iter().chain(l).collect::<Vec<_>>() });
    let args = json!({"id": id, "name": name.trim(), "icon": icon, "topic": topic.trim(), "projectId": project, "memberIds": only});
    let mut put = args.clone();
    for (k, v) in [("kind", json!("room")), ("createdBy", json!(s.me)), ("createdAt", json!(now)), ("archivedAt", Value::Null), ("n", json!(0)), ("lastAt", json!(now)), ("last", Value::Null), ("pins", json!([]))] { put[k] = v; }
    (id, one("room.create", args, vec![Patch::put("room", id, put)]))
}
/// The chat with one person, or my notes when that is me. The step makes it, when nobody has yet.
pub fn direct(s: &Store, with: Id) -> Option<(Id, Option<Step>)> {
    let me = s.me?;
    let id = mix(me, with);
    if s.rooms.contains_key(&id) { return Some((id, None)); }
    let (l, now) = (if with == me { vec![me] } else { vec![me, with] }, date::now());
    let put = json!({"id": id, "kind": "dm", "name": "", "icon": "", "topic": "", "projectId": null, "memberIds": l, "createdBy": me, "createdAt": now, "archivedAt": null, "n": 0, "lastAt": now, "last": null, "pins": []});
    Some((id, Some(one("room.create", json!({"id": id, "kind": "dm", "memberIds": l}), vec![Patch::put("room", id, put)]))))
}
pub fn update_room(id: Id, v: Value) -> Step {
    let mut args = v.clone();
    args["id"] = json!(id);
    let mut shown = v;
    if let Some(a) = shown.as_object_mut().and_then(|o| o.remove("archived")) { shown["archivedAt"] = if a == json!(true) { json!(date::now()) } else { Value::Null }; }
    one("room.update", args, vec![Patch::set("room", id, shown)])
}
pub fn leave(s: &Store, r: &Room) -> Option<Step> { let l: Vec<Id> = r.member_ids.as_ref()?.iter().copied().filter(|u| Some(*u) != s.me).collect(); Some(one("room.update", json!({"id": r.id, "memberIds": l}), vec![Patch::del("room", r.id)])) }
pub fn delete_room(id: Id) -> Step { one("room.delete", json!({"id": id}), vec![Patch::del("room", id)]) }
/// My own settings of a room: `level`, `star` or `read`.
pub fn seat(s: &Store, room: Id, v: Value) -> Option<Step> {
    let me = s.me?;
    let id = mix(room, me);
    let mut args = v.clone();
    args["roomId"] = json!(room);
    let patch = if s.seats.contains_key(&id) { Patch::set("seat", id, v) } else { let mut put = json!({"id": id, "roomId": room, "userId": me, "read": 0, "level": "all", "star": false}); for (k, x) in v.as_object()? { put[k] = x.clone(); } Patch::put("seat", id, put) };
    Some(one("seat.set", args, vec![patch]))
}

#[derive(Clone, Debug, Default)]
pub struct Said<'a> { pub body: &'a str, pub reply: Option<Id>, pub fwd: Option<Id>, pub poll: Option<Ask> }
/// A new poll. The choices are given as they were typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask { pub q: String, pub opts: Vec<String>, pub multi: bool, pub anon: bool, pub add: bool, pub ends: Option<Ms> }
impl Ask {
    /// The choices that count: no empty ones, none twice.
    pub fn choices(&self) -> Vec<String> { let mut seen = std::collections::HashSet::new(); self.opts.iter().map(|o| o.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|o| !o.is_empty() && seen.insert(text::fold(o))).collect() }
    pub fn ready(&self) -> bool { !self.q.trim().is_empty() && self.choices().len() >= 2 }
}
pub fn send(s: &Store, room: Id, what: Said) -> (Id, Step) {
    let (id, body) = (Id::new(), what.body.trim_end());
    // Two sent in the same moment keep their order until the server numbers them.
    let now = s.messages.values().filter(|m| m.n == 0 && m.room_id == room).map(|m| m.created_at + 1).max().unwrap_or(0).max(date::now());
    let quote = what.reply.and_then(|r| s.messages.get(&r)).filter(|m| m.deleted_at.is_none()).map(|m| glimpse(m));
    let files: Vec<FileMeta> = md::files(body).iter().filter_map(|f| s.files.get(f)).map(|f| (**f).clone()).collect();
    let mut args = json!({"id": id, "roomId": room, "body": body, "replyTo": what.reply, "fwd": what.fwd});
    let mut poll = Value::Null;
    if let Some(p) = &what.poll {
        let opts: Vec<Value> = p.choices().iter().enumerate().map(|(i, o)| json!({"id": format!("o{i}"), "text": o})).collect();
        args["poll"] = json!({"q": p.q.trim(), "opts": opts, "multi": p.multi, "anon": p.anon, "add": p.add, "ends": p.ends});
        poll = args["poll"].clone();
        poll["closed"] = Value::Null;
        poll["votes"] = json!({});
    }
    let put = json!({"id": id, "roomId": room, "n": 0, "userId": s.me, "body": body, "replyTo": what.reply, "quote": quote, "files": files, "poll": poll, "fwd": what.fwd, "createdAt": now, "editedAt": null, "deletedAt": null, "reactions": {}, "via": null});
    (id, one("message.send", args, vec![Patch::put("message", id, put)]))
}
pub fn edit(s: &Store, m: &Message, body: &str) -> Step {
    let b = body.trim_end();
    let files: Vec<FileMeta> = md::files(b).iter().filter_map(|f| s.files.get(f)).map(|f| (**f).clone()).collect();
    one("message.edit", json!({"id": m.id, "body": b}), vec![Patch::set("message", m.id, json!({"body": b, "files": files, "editedAt": date::now()}))])
}
pub fn delete(m: &Message) -> Step { one("message.delete", json!({"id": m.id}), vec![Patch::set("message", m.id, json!({"body": "", "deletedAt": date::now(), "reactions": {}, "files": [], "poll": null, "quote": null, "replyTo": null, "fwd": null}))]) }
pub fn react(s: &Store, m: &Message, emoji: &str) -> Step { crate::act::flip(s, "message", m.id, &m.reactions, emoji) }
pub fn pin(s: &Store, m: &Message, on: bool) -> Step {
    let mut l: Vec<Glimpse> = s.rooms.get(&m.room_id).map_or(vec![], |r| r.pins.iter().filter(|p| p.id != m.id).cloned().collect());
    if on { l.push(Glimpse { by: s.me, ..glimpse(m) }); }
    one("message.pin", json!({"id": m.id, "on": on}), vec![Patch::set("room", m.room_id, json!({"pins": l}))])
}
/// Chooses this, or takes it back. Where only one counts, it takes the place of the other.
pub fn vote(s: &Store, m: &Message, choice: &str) -> Option<Step> {
    let (p, me) = (m.poll.as_ref()?, s.me?);
    let mut l = picks(s, p);
    if let Some(i) = l.iter().position(|x| &**x == choice) { l.remove(i); } else { if !p.multi { l.clear(); } l.push(choice.into()); }
    let mut votes = p.votes.clone();
    for v in votes.values_mut() { v.retain(|u| *u != me); }
    for k in &l { votes.entry(k.to_string()).or_default().push(me); }
    votes.retain(|_, v| !v.is_empty());
    Some(one("poll.vote", json!({"id": m.id, "picks": l}), vec![Patch::set("message", m.id, json!({"poll": Poll { votes, ..p.clone() }}))]))
}
pub fn add_choice(s: &Store, m: &Message, words: &str) -> Option<Step> {
    let (p, words) = (m.poll.as_ref()?, words.trim());
    if words.is_empty() || p.opts.len() >= OPTIONS || p.opts.iter().any(|o| text::fold(&o.text) == text::fold(words)) { return None; }
    let id: String = Id::new().as_str()[14..].into();
    let mut opts = p.opts.clone();
    opts.push(Choice { id: id.as_str().into(), text: words.into(), by: s.me.filter(|_| !p.anon) });
    Some(one("poll.add", json!({"id": m.id, "option": {"id": id, "text": words}}), vec![Patch::set("message", m.id, json!({"poll": Poll { opts, ..p.clone() }}))]))
}
pub fn close_poll(m: &Message, closed: bool) -> Option<Step> { let p = m.poll.as_ref()?; let now = date::now(); Some(one("poll.close", json!({"id": m.id, "closed": closed}), vec![Patch::set("message", m.id, json!({"poll": Poll { closed: closed.then_some(now), ends: if closed || p.ends.is_some_and(|e| e > now) { p.ends } else { None }, ..p.clone() }}))])) }

/// The whole of a room as Markdown, to keep somewhere else.
pub fn export(s: &Store, room: Id) -> String {
    let mut out = s.rooms.get(&room).map_or(String::new(), |r| format!("# {}\n", title(s, r)));
    for l in lines(s, room, None) {
        match l {
            Line::Day(d) => out += &format!("\n## {d}\n\n"),
            Line::Said { m, .. } => {
                let who = m.user_id.and_then(|u| s.users.get(&u)).map_or("?".into(), |u| u.name.to_string());
                let mut words = md::plain(&m.body);
                if let Some(p) = &m.poll { words = format!("{words} [{}: {}]", p.q, p.opts.iter().map(|o| format!("{} {}", o.text, p.votes.get(&*o.id).map_or(0, Vec::len))).collect::<Vec<_>>().join(", ")).trim().to_string(); }
                out += &format!("- **{who}** {}: {words}\n", date::clock(m.created_at));
                for f in &m.files { out += &format!("  - {} ({})\n", f.name, size(f.size)); }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Want;
    const DAY: Ms = 86_400_000;
    fn user(name: &str) -> (Id, Value) { let id = Id::new(); (id, json!({"id": id, "handle": text::fold(name), "name": name, "role": "member", "color": "#112233", "avatarId": null, "active": true, "createdAt": 1})) }
    struct World { s: Store, me: Id, binh: Id, chi: Id, room: Id, at: Ms, n: i64 }
    impl World {
        fn new() -> World {
            let ((me, a), (binh, b), (chi, c), room) = (user("An"), user("Trần Bình"), user("Chi"), Id::new());
            let mut s = Store::default();
            let r = json!({"id": room, "kind": "room", "name": "Xàm xí", "icon": "🤪", "topic": "", "projectId": null, "memberIds": null, "createdBy": me, "createdAt": 1, "archivedAt": null, "n": 0, "lastAt": 1, "last": null, "pins": []});
            s.reset(Some(me), 1, json!({"user": [a, b, c], "room": [r]}).as_object().unwrap());
            World { s, me, binh, chi, room, at: 1_766_600_000_000, n: 0 }
        }
        fn msg(&self, n: i64, who: Id, body: &str, at: Ms) -> Change { let id = Id::new(); Change { m: "message".into(), id, v: Some(json!({"id": id, "roomId": self.room, "n": n, "userId": who, "body": body, "replyTo": null, "quote": null, "files": [], "poll": null, "fwd": null, "createdAt": at, "editedAt": null, "deletedAt": null, "reactions": {}, "via": null})) } }
        fn open(&mut self) { self.s.load_page(self.room, Want::Latest, 1, &[], true, true); }
        fn say(&mut self, who: Id, body: &str, wait: Ms) -> Id {
            self.at += wait; self.n += 1;
            let c = self.msg(self.n, who, body, self.at);
            let mut r = serde_json::to_value(&*self.s.rooms[&self.room]).unwrap(); r["n"] = json!(self.n); r["lastAt"] = json!(self.at);
            self.s.apply(10 + self.n, &[c.clone(), Change { m: "room".into(), id: self.room, v: Some(r) }]);
            c.id
        }
        fn shape(&self, from: Option<i64>) -> String { lines(&self.s, self.room, from).iter().map(|l| match l { Line::Start => "^", Line::More => "<", Line::Day(_) => "|", Line::New => "!", Line::Said { head: true, .. } => "H", Line::Said { .. } => "h", Line::Gone(..) => "x", Line::Later => ">" }).collect() }
    }
    #[test]
    fn lays_out_a_talk() {
        let mut w = World::new();
        assert_eq!(w.shape(None), "<");
        w.open();
        assert_eq!(w.shape(None), "^");
        let (a, b) = (w.me, w.binh);
        w.say(a, "một", 0); w.say(a, "hai", 1000); w.say(b, "ba", 1000); w.say(b, "bốn", TOGETHER); w.say(a, "sáng sau", DAY); w.say(b, "ừ", 10);
        assert_eq!(w.shape(None), "^|HhHH|HH");
        // What I say is never new to me.
        assert_eq!(w.shape(Some(3)), "^|HhH!H|HH");
        assert_eq!(w.shape(Some(4)), "^|HhHH|H!H");
        assert_eq!(w.shape(Some(6)), "^|HhHH|HH");
        // Two taken back in a row are one line, and what follows starts anew.
        for m in messages(&w.s, w.room)[1..3].to_vec() { let st = delete(&m); w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false }); }
        assert_eq!(w.shape(None), "^|HxH|HH");
        // One of mine on its way stands last.
        let (id, st) = send(&w.s, w.room, Said { body: "đang gửi ", ..Said::default() });
        w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false });
        assert_eq!(lines(&w.s, w.room, None).last().and_then(Line::id), Some(id));
        assert_eq!(&*w.s.messages[&id].body, "đang gửi");
    }
    #[test]
    fn keeps_whole_stretches_of_a_room() {
        let mut w = World::new();
        let page = |w: &World, r: std::ops::RangeInclusive<i64>| r.map(|n| w.msg(n, w.binh, "x", w.at + n)).collect::<Vec<_>>();
        let ns = |w: &World| { let l = messages(&w.s, w.room); (l.first().map_or(0, |m| m.n), l.last().map_or(0, |m| m.n), l.len()) };
        // Not open: what is said there is only counted.
        w.say(w.binh, "x", 0); assert_eq!((ns(&w).2, w.s.unread(w.room)), (0, 1));
        let p = page(&w, 91..=150); w.s.load_page(w.room, Want::Latest, 5, &p, false, true); assert_eq!(ns(&w), (91, 150, 60));
        let p = page(&w, 31..=90); w.s.load_page(w.room, Want::Before(91), 5, &p, false, false); assert_eq!(ns(&w), (31, 150, 120)); assert_eq!(w.s.log(w.room), Some(crate::store::Log { lo: 31, hi: 150, start: false, end: true }));
        // The next one comes by itself, even when one from somebody else is overtaken by mine.
        let c = w.msg(152, w.me, "x", w.at); w.s.apply(7, &[c]); let c = w.msg(151, w.binh, "x", w.at); w.s.apply(6, &[c]); assert_eq!(ns(&w), (31, 152, 122));
        // Far back: the end is let go, and what is said now is not mixed in.
        let p = page(&w, 1..=20); w.s.load_page(w.room, Want::Around(10), 8, &p, true, false); assert_eq!(ns(&w), (1, 20, 20)); assert_eq!(w.shape(None).chars().next_back(), Some('>'));
        let c = w.msg(153, w.binh, "x", w.at); w.s.apply(9, &[c]); assert_eq!(ns(&w), (1, 20, 20));
        // An answer that comes too late, for a place I have left, changes nothing.
        let p = page(&w, 40..=60); w.s.load_page(w.room, Want::Before(61), 9, &p, false, false); assert_eq!(ns(&w), (1, 20, 20));
        let p = page(&w, 21..=60); w.s.load_page(w.room, Want::After(20), 9, &p, false, false); assert_eq!(ns(&w), (1, 60, 60));
        w.s.trim(w.room); assert_eq!((ns(&w).2, w.s.log(w.room)), (0, None));
        let p = page(&w, 1..=300); w.s.load_page(w.room, Want::Latest, 9, &p, true, true); w.s.trim(w.room); assert_eq!(ns(&w), (101, 300, 200)); assert!(!w.s.log(w.room).unwrap().start);
        // On disk stays the last page, and it goes on from there.
        let bytes = serde_json::to_vec(&w.s.cache().unwrap()).unwrap();
        w.s = Store::from_cache(serde_json::from_slice(&bytes).unwrap(), vec![]); assert_eq!(ns(&w), (241, 300, 60));
        let c = w.msg(301, w.binh, "x", w.at); w.s.apply(12, &[c]); assert_eq!(ns(&w), (241, 301, 61));
        // A room that goes takes everything along.
        w.s.apply(13, &[Change { m: "room".into(), id: w.room, v: None }]); assert_eq!((w.s.messages.len(), w.s.seats.len(), w.s.log(w.room)), (0, 0, None));
    }
    #[test]
    fn knows_what_is_read() {
        let mut w = World::new(); w.open();
        let (me, b, c) = (w.me, w.binh, w.chi);
        let ids = [w.say(b, "một", 0), w.say(me, "hai", 1), w.say(b, "ba", 1)];
        assert_eq!((w.s.unread(w.room), waiting(&w.s)), (3, 1));
        assert!(w.s.mark(w.room, 2) && !w.s.mark(w.room, 2) && !w.s.mark(w.room, 1));
        assert_eq!((w.s.unread(w.room), w.s.marks()), (1, vec![(w.room, 2)]));
        w.s.read_by(w.room, me, 2); assert_eq!(w.s.marks(), vec![]);
        w.s.mark(w.room, 3); assert_eq!(waiting(&w.s), 0);
        // Bình wrote the last one, so there is nothing to say about Bình; Chi stopped at the second.
        w.s.read_by(w.room, c, 2); w.s.read_by(w.room, c, 1);
        let r = w.s.rooms[&w.room].clone(); let l = lines(&w.s, w.room, None);
        let at = seen(&w.s, &r, &l); assert_eq!((at.len(), at[&ids[1]].len(), at[&ids[1]][0].id), (1, 1, c));
        let m = w.s.messages[&ids[1]].clone(); let (yes, no) = readers(&w.s, &r, &m); assert_eq!((yes.len(), no.len()), (1, 1));
        // Put back to unread by me, although the mark was already set here.
        let st = seat(&w.s, w.room, json!({"read": 1})).unwrap(); w.s.unmark(w.room); w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false }); assert_eq!(w.s.unread(w.room), 2);
        let st = seat(&w.s, w.room, json!({"level": "none"})).unwrap(); w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false }); assert_eq!((w.s.unread(w.room), waiting(&w.s)), (2, 0));
    }
    #[test]
    fn rings_only_when_it_should() {
        let mut w = World::new(); w.open();
        let me = w.me;
        let id = w.say(w.binh, "ê", 0); let (r, m) = (w.s.rooms[&w.room].clone(), w.s.messages[&id].clone());
        assert!(rings(&w.s, &r, &m));
        let st = seat(&w.s, w.room, json!({"level": "mentions"})).unwrap(); w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false });
        assert!(!rings(&w.s, &r, &m));
        for body in [md::user_token("An", me), md::user_token("mọi người", Id::EVERYONE)] { let id = w.say(w.binh, &format!("{body} ơi"), 0); assert!(rings(&w.s, &r, &w.s.messages[&id])); }
        let id = w.say(me, "của mình", 0); assert!(!rings(&w.s, &r, &w.s.messages[&id]));
    }
    #[test]
    fn votes_and_chooses() {
        let mut w = World::new(); w.open();
        let ask = Ask { q: " Ăn gì? ".into(), opts: vec!["Bún  bò".into(), "".into(), "bun bo".into(), "Phở".into()], ..Ask::default() };
        assert!(ask.ready()); assert_eq!(ask.choices(), ["Bún bò", "Phở"]); assert!(!Ask { opts: vec!["a".into(), "A".into()], ..ask.clone() }.ready());
        let push = |w: &mut World, st: Step| w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false });
        let (id, st) = send(&w.s, w.room, Said { poll: Some(ask), ..Said::default() }); push(&mut w, st);
        let get = |w: &World| w.s.messages[&id].clone(); let mine = |w: &World| picks(&w.s, get(w).poll.as_ref().unwrap()).join(",");
        assert_eq!(&*get(&w).poll.as_ref().unwrap().q, "Ăn gì?");
        for (k, want) in [("o0", "o0"), ("o1", "o1"), ("o1", ""), ("o0", "o0")] { let st = vote(&w.s, &get(&w), k).unwrap(); push(&mut w, st); assert_eq!(mine(&w), want); }
        assert!(add_choice(&w.s, &get(&w), "PHO").is_none()); let st = add_choice(&w.s, &get(&w), " Cơm ").unwrap(); push(&mut w, st); assert_eq!(get(&w).poll.as_ref().unwrap().opts.len(), 3);
        let st = close_poll(&get(&w), true).unwrap(); push(&mut w, st); assert!(over(get(&w).poll.as_ref().unwrap(), 0)); assert_eq!(voters(get(&w).poll.as_ref().unwrap()), 1);
        let n = |ms| left(ms).chars().filter(char::is_ascii_digit).collect::<String>(); assert_eq!((n(30_000), n(3 * 3_600_000), n(50 * DAY)), ("1".into(), "3".into(), "50".into()));
        assert!(peek(&w.s, &glimpse(&get(&w)), true).ends_with(": Ăn gì?"));
    }
    #[test]
    fn answers_belong_together() {
        let mut w = World::new(); w.open();
        let a = w.say(w.binh, "**gốc** nè", 0);
        let reply = |w: &mut World, to: Id| { let (id, st) = send(&w.s, w.room, Said { body: "ừ", reply: Some(to), ..Said::default() }); w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false }); id };
        let b = reply(&mut w, a); w.say(w.chi, "chuyện khác", 0); let c = reply(&mut w, b);
        assert_eq!(answers(&w.s, w.room, a).iter().map(|m| m.id).collect::<Vec<_>>(), [a, b, c]);
        assert_eq!(&*w.s.messages[&b].quote.as_ref().unwrap().text, "gốc nè"); assert_eq!(answered(&lines(&w.s, w.room, None)), HashMap::from([(a, 1), (b, 1)]));
        assert!(export(&w.s, w.room).contains("- **Trần Bình** ") && export(&w.s, w.room).contains(": gốc nè"));
        assert_eq!(peek(&w.s, &glimpse(&w.s.messages[&a]), true), "Bình: gốc nè");
    }
    #[test]
    fn a_direct_chat_has_one_place() {
        let mut w = World::new();
        let (id, st) = direct(&w.s, w.binh).unwrap(); assert_eq!(id, mix(w.binh, w.me));
        let st = st.unwrap(); w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false });
        assert!(direct(&w.s, w.binh).unwrap().1.is_none()); assert_eq!(title(&w.s, &w.s.rooms[&id]), "Trần Bình"); assert_eq!(members(&w.s, &w.s.rooms[&id]).len(), 2);
        let (me, st) = direct(&w.s, w.me).unwrap(); let st = st.unwrap(); w.s.push(crate::store::Pending { id: Id::new(), ops: st.ops, patches: st.patches, at: 0, tries: 0, paused: false }); assert!(is_notes(&w.s, &w.s.rooms[&me]));
        assert_ne!(mix(id, w.binh), mix(mix(w.chi, w.binh), w.binh), "each has a seat of their own in each of two chats");
    }
}
