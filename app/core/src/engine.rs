//! Keeps this computer and the server the same. It lives with the window: `handle` takes what the threads report, and
//! everything else returns at once. All waiting happens elsewhere.

use std::{path::PathBuf, sync::Arc, time::Duration};

use async_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    act::Step, date, disk, io::{self, Answer, ApiError, Http, Reply}, lang::t, model::*,
    store::{Cache, Op, Patch, Pending, Store, Want}, ws::{News, Socket},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Net { Online, Connecting, Offline, /** The group's free daily limit is used up. */ Quota }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase { /** No session: show the way in. */ Out, /** Signed in, waiting for the first data. */ Loading, Ready }
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct At { pub id: Id, pub edit: bool }
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Person { pub u: Id, pub issues: Vec<At> }
/// Who sits in a call, and what they have on: m muted, d hears nothing, s shows the screen, c camera, h hand up.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Sits { pub u: Id, pub leg: String, #[serde(default)] pub f: String }
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Calling { pub room: Id, pub at: i64, pub by: Id, pub who: Vec<Sits> }
#[derive(Clone, Serialize, Deserialize)]
struct Saved { url: String, me: Id, key: Vec<u8> }
#[derive(Clone, Serialize, Deserialize)]
struct OutboxOwner { url: String, me: Id }
/// Someone else saved the same description first.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict { pub issue: Id, pub mine: String, pub version: i64, pub user: Option<Id> }

/// What the window should do or say.
#[derive(Debug)]
pub enum Notice {
    Say { text: String, bad: bool, undo: bool },
    /// Others changed something.
    Remote(Vec<Change>, Option<Id>),
    Conflict(Conflict),
    /// The text of a page as the server has it now, with the id of my write when this is what became of it.
    Text { page: Id, version: i64, text: String, mine: Option<Id> },
    /// A write of mine was refused, or its answer went missing.
    Unwritten { page: Id, write: Id, lost: bool },
    /// Where somebody points on the canvas I am on.
    Points { page: Id, user: Id, x: f32, y: f32 },
    /// A message of mine was refused. Its words must not be lost.
    Unsaid { room: Id, text: String },
    /// A page of a room is here, or could not be read.
    Talk { room: Id, want: Want, ok: bool },
    /// Somebody sat down in a call, got up, or changed what they have on.
    Calls,
    /// Another machine in my call wants to be found.
    Signal { from: String, d: String },
    /// Packets of my call that the server handed on, since the networks keep the machines apart.
    Passed(Vec<u8>),
    /// Somebody won't come to a call.
    Nay { room: Id, user: Id },
    /// I sit in a call somewhere else now, or was not let in: why.
    Unseated { room: Option<Id>, why: String },
    SignedOut,
    Restored,
    /// The list of my spaces is not what it was.
    Spaces,
    /// The server runs a newer build, so there may be a newer app.
    NewBuild,
}
pub enum Event {
    Live(u64, News),
    Retry(u64),
    Checked(u64, Answer),
    Full(u64, Answer),
    Sent(u64, Id, Answer),
    Details(u64, Id, Answer),
    Page(u64, Id, Want, Answer),
    SendAgain(u64),
    Save(u64),
}

pub struct Engine {
    pub store: Store,
    pub phase: Phase,
    pub net: Net,
    pub people: Vec<Person>,
    pub calls: Vec<Calling>,
    /// Whether the server hands on packets of calls: not known, or an older server; and not once the day's share is used up.
    pub pass: Option<bool>,
    /// My own place in a call: room, leg, what I have on, and when and by whom it was begun as far as I know.
    seat: Option<(Id, String, String, Option<(i64, Id)>)>,
    /// Issues being read from the server right now.
    pub loading: Vec<Id>,
    /// Parts of rooms being read.
    pub paging: Vec<(Id, Want)>,
    http: Option<Http>,
    dir: PathBuf,
    writer: disk::Writer,
    tx: Sender<Event>,
    socket: Option<Socket>,
    /// Goes up at every sign-in and sign-out, so late answers for an earlier account are dropped.
    turn: u64,
    /// The same for connections.
    line: u64,
    tries: u32,
    sending: bool,
    resend: bool,
    resyncing: bool,
    saving: bool,
    build: Option<String>,
    place: (Option<Id>, bool),
    waiters: Vec<(Id, Sender<Result<(), ApiError>>)>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// No connection attempts, for tests and the sample group.
    pub alone: bool,
}

impl Engine {
    /// Opens with what is on disk, without waiting for the network.
    pub fn open(dir: PathBuf) -> (Engine, Receiver<Event>) {
        let (tx, rx) = async_channel::unbounded();
        let mut e = Engine {
            store: Store::default(), phase: Phase::Out, net: Net::Connecting, people: vec![], calls: vec![], pass: None, seat: None, loading: vec![], paging: vec![], http: None, dir, writer: disk::Writer::new(), tx, socket: None, turn: 0, line: 0, tries: 0, sending: false, resend: false, resyncing: false,
            saving: false, build: None, place: (None, false), waiters: vec![], undo: vec![], redo: vec![], alone: false,
        };
        let owner = disk::load::<OutboxOwner>(&e.dir.join("outbox-owner.json"));
        if let Some(s) = disk::load::<Saved>(&e.dir.join("session.json")) && let Some(key) = disk::unseal(&s.key).and_then(|k| String::from_utf8(k).ok()) {
            e.http = Some(Http::new(&s.url, Some(key)));
            let pending: Vec<Pending> = if owner.as_ref().is_none_or(|o| o.me == s.me && o.url == s.url) { disk::load(&e.dir.join("outbox.json")).unwrap_or_default() } else { vec![] };
            match disk::load::<Cache>(&e.dir.join("cache.json")) {
                Some(c) if c.v == crate::store::CACHE_VERSION && c.me == s.me => { e.store = Store::from_cache(c, pending); e.phase = Phase::Ready; }
                _ => { e.store.me = Some(s.me); e.store.pending = pending; e.phase = Phase::Loading; }
            }
        } else if let Some(o) = owner {
            // Expired/revoked session: the outbox belongs to its original account even after a restart.
            // Never show or send it before that exact account signs in again.
            e.http = Some(Http::new(&o.url, None));
            e.store.me = Some(o.me);
            e.store.pending = disk::load(&e.dir.join("outbox.json")).unwrap_or_default();
        }
        (e, rx)
    }
    pub fn start(&mut self) { if self.http.is_some() && !self.alone { self.connect(); self.flush(); } }
    pub fn http(&self) -> Option<&Http> { self.http.as_ref() }
    pub fn dir(&self) -> &PathBuf { &self.dir }
    pub fn url(&self) -> &str { self.http.as_ref().map_or("", |h| &h.url) }

    // ---- signing in and out
    /// `answer` is what login, join, setup, reset or recover returned.
    pub fn signed_in(&mut self, url: &str, answer: &Value) -> Result<(), ApiError> {
        let (Some(token), Some(me)) = (answer["token"].as_str(), answer["me"].as_str().and_then(Id::parse)) else { return Err(ApiError::new(502, "server")) };
        let same = self.store.me == Some(me) && self.url() == url;
        if !same { self.forget(); }
        self.http = Some(Http::new(url, Some(token.into())));
        self.turn += 1;
        if let Some(key) = disk::seal(token.as_bytes()) { self.writer.save(self.dir.join("session.json"), &Saved { url: url.into(), me, key }); }
        self.store.me = Some(me);
        self.phase = if self.store.cursor > 0 { Phase::Ready } else { Phase::Loading };
        self.start();
        Ok(())
    }
    /// Leaves this computer clean. Changes that were never sent are gone, so the window asks first.
    pub fn sign_out(&mut self) {
        if let Some(h) = self.http.clone() && !self.alone { io::run(move || h.post("logout", &json!({}))); }
        self.forget();
    }
    /// For tests without a server: an address, and what came over the line.
    #[doc(hidden)]
    pub fn reach(&mut self, url: &str) { self.http = Some(Http::new(url, None)); }
    #[doc(hidden)]
    pub fn told(&self, s: String) -> Event { Event::Live(self.line, News::Text(s)) }
    /// Signs out and takes the whole folder away, for a space that is no longer mine.
    pub fn abandon(&mut self) { self.forget(); self.writer.remove(self.dir.clone()); }
    fn forget(&mut self) {
        self.turn += 1;
        self.line += 1;
        (self.socket, self.http, self.sending, self.resend, self.resyncing, self.build, self.tries) = (None, None, false, false, false, None, 0);
        self.store = self.store.emptied();
        (self.phase, self.net) = (Phase::Out, Net::Connecting);
        self.people.clear(); self.calls.clear(); self.seat = None; self.loading.clear(); self.paging.clear(); self.undo.clear(); self.redo.clear();
        for (_, w) in self.waiters.drain(..) { let _ = w.try_send(Err(ApiError::new(401, "signed_out"))); }
        for f in ["session.json", "cache.json", "outbox.json", "outbox-owner.json", "drafts.json", "links.json", "files"] { self.writer.remove(self.dir.join(f)); }
    }
    /// The server no longer knows this session. Unsent changes stay on disk for the same person's next sign-in.
    fn locked_out(&mut self) -> Vec<Notice> {
        if self.phase == Phase::Out { return vec![]; }
        self.turn += 1; self.line += 1;
        (self.socket, self.sending, self.resend, self.resyncing) = (None, false, false, false);
        if let Some(h) = &mut self.http { h.token = None; }
        self.phase = Phase::Out;
        self.people.clear(); self.calls.clear(); self.seat = None; self.loading.clear(); self.paging.clear();
        self.save_outbox();
        self.writer.remove(self.dir.join("session.json"));
        self.save_now();
        vec![Notice::SignedOut]
    }

    // ---- receiving
    fn later(&self, ms: u64, e: Event) {
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || { std::thread::sleep(Duration::from_millis(ms)); let _ = tx.try_send(e); });
    }
    fn job(&self, make: impl FnOnce(Answer) -> Event + Send + 'static, call: impl FnOnce(&Http) -> Answer + Send + 'static) {
        let (Some(h), tx) = (self.http.clone(), self.tx.clone()) else { return };
        io::run(move || { let _ = tx.try_send(make(call(&h))); });
    }
    fn connect(&mut self) {
        if self.alone || self.socket.is_some() || self.phase == Phase::Out { return; }
        let Some(h) = &self.http else { return };
        self.line += 1;
        let (line, tx) = (self.line, self.tx.clone());
        self.socket = Socket::open(&h.url, h.token.as_deref().unwrap_or(""), move |n| { let _ = tx.try_send(Event::Live(line, n)); }).ok();
    }
    /// The computer woke up, or the network came back: try at once.
    pub fn wake(&mut self) {
        if self.phase == Phase::Out || self.alone { return; }
        self.tries = 0;
        if self.net != Net::Online { self.socket = None; self.connect(); } else if let Some(s) = &self.socket { s.send("ping".into()); }
        self.flush();
    }
    fn backoff(&self, most: u64) -> u64 { let x = (600u64 << self.tries.min(8)).min(most); x * 7 / 10 + date::now() as u64 % (x * 6 / 10).max(1) }
    fn hello(&self) { if let Some(s) = &self.socket { s.send(json!({"t": "hello", "seq": self.store.cursor}).to_string()); let (i, edit) = self.place; s.send(json!({"t": "at", "issue": i, "edit": edit}).to_string()); self.say_seat(); } }
    fn say_seat(&self) {
        let (Some(s), Some((room, leg, f, was))) = (&self.socket, &self.seat) else { return };
        let mut m = json!({"t": "call", "room": room, "leg": leg, "f": f});
        if let Some((at, by)) = was { m["at"] = json!(at); m["by"] = json!(by); }
        s.send(m.to_string());
    }
    /// Sits down in the call of this room, or tells what I have on now. After a break in the connection this is said again.
    pub fn sit(&mut self, room: Id, leg: &str, f: &str) {
        let was = self.seat.take().filter(|s| s.0 == room).and_then(|s| s.3);
        self.seat = Some((room, leg.into(), f.into(), was));
        if self.net == Net::Online { self.say_seat(); }
    }
    pub fn rise(&mut self) { if self.seat.take().is_some() && let Some(s) = &self.socket { s.send(json!({"t": "call", "room": null}).to_string()); } }
    pub fn signal(&self, to: &str, d: &str) { if let Some(s) = &self.socket { s.send(json!({"t": "sig", "to": to, "d": d}).to_string()); } }
    /// Packets for members of my call that can't be reached directly.
    pub fn pass(&self, b: Vec<u8>) { if self.pass == Some(true) && self.net == Net::Online && let Some(s) = &self.socket { s.send_fast(b); } }
    pub fn refuse(&self, room: Id) { if let Some(s) = &self.socket { s.send(json!({"t": "nay", "room": room}).to_string()); } }
    /// Tells the others what I'm looking at.
    pub fn at(&mut self, issue: Option<Id>, edit: bool) {
        if self.place == (issue, edit) { return; }
        self.place = (issue, edit);
        if self.net == Net::Online && let Some(s) = &self.socket { s.send(json!({"t": "at", "issue": issue, "edit": edit}).to_string()); }
    }
    fn resync(&mut self) { if self.resyncing { return; } self.resyncing = true; let turn = self.turn; self.job(move |a| Event::Full(turn, a), |h| h.get("bootstrap")); }
    fn bad_sync(&mut self) { self.net = Net::Connecting; self.resync(); }
    fn changes(v: &Value) -> Option<(i64, Vec<Change>)> {
        let seq = v.get("seq")?.as_i64().filter(|n| *n >= 0)?;
        let raw = v.get("changes")?.as_array()?;
        if raw.iter().any(|c| c.get("v").is_none()) { return None; }
        let changes: Vec<Change> = serde_json::from_value(v["changes"].clone()).ok()?;
        Store::valid_changes(&changes).then_some((seq, changes))
    }
    fn online(&mut self) { self.tries = 0; if self.net != Net::Online { self.net = Net::Online; self.store.fresh.clear(); if let Some(i) = self.place.0 { self.load(i, true); self.look_in(i); } } for (r, n) in self.store.marks() { self.tell_read(r, n); } self.flush(); }

    pub fn handle(&mut self, e: Event) -> Vec<Notice> {
        let (turn, line) = (self.turn, self.line);
        match e {
            Event::Live(l, n) if l == line => self.live(n),
            Event::Retry(l) if l == line => { self.connect(); vec![] }
            Event::Checked(l, a) if l == line => match a {
                Ok(v) if v["me"].is_null() => self.locked_out(),
                Ok(_) => { if self.net == Net::Quota { self.net = Net::Connecting; } self.connect(); vec![] }
                // The whole group was deleted.
                Err(e) if e.status == 404 && e.code == "gone" => self.locked_out(),
                Err(e) => { self.net = if e.code == "quota" { Net::Quota } else { Net::Offline }; self.tries += 1; self.check_later(); vec![] }
            },
            Event::Full(u, a) if u == turn => {
                self.resyncing = false;
                match a {
                    Ok(v) => {
                        let me = v["me"].as_str().and_then(Id::parse);
                        if let (Some(me), Some(full), Some(seq)) = (me, v["full"].as_object(), v["seq"].as_i64().filter(|n| *n >= 0)) && Store::valid_full(full) {
                            self.store.reset(Some(me), seq, full); self.phase = Phase::Ready; self.loading.clear(); self.paging.clear(); self.online(); self.save();
                            // Changes received while bootstrap was in flight are obtained from the new cursor.
                            self.hello(); if self.socket.is_none() { self.connect(); }
                            if let Some(i) = self.place.0 { self.load(i, true); }
                        } else {
                            self.net = Net::Connecting; self.socket = None; self.line += 1; self.tries += 1; self.check_later();
                            return vec![Notice::Say { text: t("The server sent an invalid sync response. Kept your local changes.", "Máy chủ gửi dữ liệu đồng bộ không hợp lệ. Các thay đổi trên máy vẫn được giữ.").into(), bad: true, undo: false }];
                        }
                        vec![]
                    }
                    Err(e) if e.status == 401 || e.status == 404 && e.code == "gone" => self.locked_out(),
                    Err(e) => { if e.code == "quota" { self.net = Net::Quota; } else if e.offline() { self.net = Net::Offline; } self.socket = None; self.line += 1; self.tries += 1; self.check_later(); vec![] }
                }
            },
            Event::Sent(u, id, a) if u == turn => self.sent(id, a),
            Event::Details(u, id, a) if u == turn => {
                self.loading.retain(|x| *x != id);
                match a {
                    Ok(v) => { let Some((seq, ch)) = Self::changes(&v) else { self.bad_sync(); return vec![] }; self.store.load_details(id, seq, &ch); self.save(); let mut out = vec![]; self.texts(&ch, None, &mut out); out }
                    Err(e) if e.status == 401 => self.locked_out(),
                    Err(_) => { self.store.rev += 1; vec![] }
                }
            }
            Event::Page(u, id, want, a) if u == turn => {
                self.paging.retain(|x| *x != (id, want));
                match a {
                    Ok(v) => { let Some((seq, ch)) = Self::changes(&v) else { self.bad_sync(); return vec![Notice::Talk { room: id, want, ok: false }] }; self.store.load_page(id, want, seq, &ch, v["start"].as_bool().unwrap_or(false), v["end"].as_bool().unwrap_or(false)); self.save(); vec![Notice::Talk { room: id, want, ok: true }] }
                    Err(e) if e.status == 401 => self.locked_out(),
                    Err(_) => { self.store.rev += 1; vec![Notice::Talk { room: id, want, ok: false }] }
                }
            }
            Event::SendAgain(u) if u == turn => { self.resend = false; self.flush(); vec![] }
            Event::Save(u) if u == turn => { self.save_now(); vec![] }
            _ => vec![],
        }
    }
    /// A refused connection gives no reason, so ask: signed out, over the daily limit, or just offline?
    fn check_later(&mut self) { let (line, ms) = (self.line, self.backoff(if self.net == Net::Quota { 300_000 } else { 30_000 })); self.job(move |a| Event::Checked(line, a), move |h| { std::thread::sleep(Duration::from_millis(ms)); h.get("state") }); }
    fn live(&mut self, n: News) -> Vec<Notice> {
        match n {
            News::Open => { self.hello(); vec![] }
            News::Closed(code) => {
                self.socket = None; self.line += 1; self.people.clear();
                // Those I talk with are still there, only the server isn't.
                if self.seat.is_none() { self.calls.clear(); }
                if self.net != Net::Quota { self.net = Net::Connecting; }
                // 4001: the server ended this session, so ask at once.
                if code == 4001 || self.tries > 0 { if code == 4001 { self.tries = 0; } self.tries += 1; self.check_later(); } else { self.tries += 1; let l = self.line; self.later(self.backoff(30_000), Event::Retry(l)); }
                vec![]
            }
            News::Bytes(b) => vec![Notice::Passed(b)],
            News::Text(s) => {
                let Ok(m) = serde_json::from_str::<Value>(&s) else { return vec![] };
                let mut out = vec![];
                if let Some(b) = m["build"].as_str() {
                    // Also the first time, since the app may be older than what is there.
                    if self.build.as_deref() != Some(b) { out.push(Notice::NewBuild); }
                    self.build = Some(b.into());
                }
                match m["t"].as_str() {
                    Some("delta") => {
                        if self.resyncing { return out; }
                        let Some((seq, ch)) = Self::changes(&m) else { self.bad_sync(); return out };
                        let hello = m["hello"].as_bool().unwrap_or(false);
                        // The very first connection has nothing to add to.
                        if hello && self.phase == Phase::Loading { self.resync(); return out; }
                        self.store.apply(seq, &ch);
                        self.store.cursor = self.store.cursor.max(seq);
                        if hello { self.online(); }
                        let actor = m["actor"].as_str().and_then(Id::parse);
                        let mid = m["mid"].as_str().and_then(Id::parse);
                        self.texts(&ch, mid.filter(|x| self.store.pending.iter().any(|p| p.id == *x)), &mut out);
                        if !hello && (actor.is_none() || actor != self.store.me) { out.push(Notice::Remote(ch, actor)); }
                        self.save();
                    }
                    Some("presence") => self.people = serde_json::from_value(m["people"].clone()).unwrap_or_default(),
                    Some("calls") => {
                        self.pass = m["pass"].as_bool();
                        self.calls = serde_json::from_value(m["calls"].clone()).unwrap_or_default();
                        if let Some(s) = &mut self.seat && let Some(c) = self.calls.iter().find(|c| c.room == s.0) { s.3 = Some((c.at, c.by)); }
                        out.push(Notice::Calls);
                    }
                    Some("sig") => if let (Some(from), Some(d)) = (m["from"].as_str(), m["d"].as_str()) { out.push(Notice::Signal { from: from.into(), d: d.into() }); },
                    Some("nay") => if let (Some(room), Some(user)) = (m["room"].as_str().and_then(Id::parse), m["u"].as_str().and_then(Id::parse)) { out.push(Notice::Nay { room, user }); },
                    Some("moved") => { self.seat = None; out.push(Notice::Unseated { room: None, why: "moved".into() }); }
                    Some("no") => { let room = m["room"].as_str().and_then(Id::parse); if self.seat.as_ref().is_some_and(|s| Some(s.0) == room) { self.seat = None; out.push(Notice::Unseated { room, why: m["why"].as_str().unwrap_or("").into() }); } }
                    Some("read") => if let (Some(user), Some(room), Some(n)) = (m["u"].as_str().and_then(Id::parse), m["room"].as_str().and_then(Id::parse), m["n"].as_i64()) { self.store.read_by(room, user, n); },
                    Some("cur") => if let (Some(user), Some(page), Some(x), Some(y)) = (m["u"].as_str().and_then(Id::parse), m["page"].as_str().and_then(Id::parse), m["x"].as_f64(), m["y"].as_f64()) { out.push(Notice::Points { page, user, x: x as f32, y: y as f32 }); },
                    Some("spaces") => out.push(Notice::Spaces),
                    Some("resync") => { if m["restored"].as_bool().unwrap_or(false) { out.push(Notice::Restored); } self.resync(); }
                    _ => {}
                }
                out
            }
        }
    }
    fn texts(&self, ch: &[Change], mine: Option<Id>, out: &mut Vec<Notice>) {
        for c in ch { if c.m == "description" && self.store.base.pages.contains_key(&c.id) && let Some(v) = &c.v { out.push(Notice::Text { page: c.id, version: v["version"].as_i64().unwrap_or(0), text: v["doc"].as_str().unwrap_or("").into(), mine }); } }
    }
    /// Tells the others on this canvas where I point.
    pub fn point(&self, x: f32, y: f32) { if self.net == Net::Online && let Some(s) = &self.socket { s.send(json!({"t": "cur", "x": x.round(), "y": y.round()}).to_string()); } }
    /// Writes a page's text. A write that has not left yet is replaced: then the answer is its id, which `Draft::from` was told of.
    pub fn write_page(&mut self, id: Id, over: Option<Id>, base: i64, was: &str, doc: &str) -> Id {
        let v = |s: &str| if s.trim().is_empty() { Value::Null } else { json!(s.trim_end()) };
        let ops = vec![Op { op: "page.write".into(), args: json!({"id": id, "doc": v(doc), "base": base, "was": v(was)}) }];
        let shown = if self.store.base.descriptions.contains_key(&id) { Patch::set("description", id, json!({"doc": v(doc)})) } else { Patch::put("description", id, json!({"id": id, "doc": v(doc), "version": 0, "userId": self.store.me, "at": date::now()})) };
        match over { Some(p) => { self.store.replace_pending(p, ops, vec![shown]); self.save_outbox(); p } None => self.mutate(ops, vec![shown]) }
    }
    /// My write of this page that waits its turn, if there is one that has not left.
    pub fn waiting_write(&self, id: Id) -> Option<Id> { self.store.pending.iter().enumerate().skip(usize::from(self.sending)).rev().find(|(_, p)| p.ops.first().is_some_and(|o| o.op == "page.write" && o.args["id"] == json!(id))).map(|(_, p)| p.id) }
    /// Writes of this page that have no answer yet, the oldest first: id, what it started from, what I made of it.
    pub fn writes(&self, id: Id) -> Vec<(Id, String, String)> { self.store.pending.iter().filter_map(|p| p.ops.first().filter(|o| o.op == "page.write" && o.args["id"] == json!(id)).map(|o| (p.id, o.args["was"].as_str().unwrap_or("").into(), o.args["doc"].as_str().unwrap_or("").into()))).collect() }

    /// Comments, files and history of one issue. Afterwards they stay up to date by themselves.
    pub fn load(&mut self, id: Id, again: bool) {
        if self.alone || self.http.is_none() || self.loading.contains(&id) || !again && self.store.fresh.contains(&id) || self.store.issues.get(&id).is_none_or(|i| i.number == 0) && !self.store.base.pages.contains_key(&id) { return; }
        self.loading.push(id);
        let turn = self.turn;
        let kind = if self.store.base.pages.contains_key(&id) { "page" } else { "issue" };
        self.job(move |a| Event::Details(turn, id, a), move |h| h.get(&format!("{kind}/{id}")));
    }

    // ---- chat
    /// Reads a part of a room. Later messages come by themselves once its end is here.
    pub fn page(&mut self, room: Id, want: Want) {
        if self.alone || self.http.is_none() || self.paging.contains(&(room, want)) || !self.store.base.rooms.contains_key(&room) { return; }
        self.paging.push((room, want));
        let turn = self.turn;
        let q = match want { Want::Latest => String::new(), Want::Before(n) => format!("?before={n}"), Want::After(n) => format!("?after={n}"), Want::Around(n) => format!("?at={n}") };
        self.job(move |a| Event::Page(turn, room, want, a), move |h| h.get(&format!("room/{room}{q}")));
    }
    /// The end of a room, unless it is here.
    pub fn look_in(&mut self, room: Id) { if self.store.log(room).is_none() { self.page(room, Want::Latest); } }
    /// I have seen everything in this room up to this message.
    pub fn read_to(&mut self, room: Id, n: i64) { if self.store.mark(room, n) { self.tell_read(room, n); } }
    fn tell_read(&self, room: Id, n: i64) { if self.net == Net::Online && let Some(s) = &self.socket { s.send(json!({"t": "read", "room": room, "n": n}).to_string()); } }

    // ---- sending
    /// Shows the change now and sends it as soon as possible, also after a restart.
    pub fn mutate(&mut self, ops: Vec<Op>, patches: Vec<Patch>) -> Id {
        let id = Id::new();
        self.store.push(Pending { id, ops, patches, at: date::now(), tries: 0, paused: false });
        self.save_outbox();
        self.flush();
        id
    }
    /// For forms that must know whether it worked. Without a connection it fails instead of waiting.
    pub fn mutate_now(&mut self, ops: Vec<Op>, patches: Vec<Patch>) -> Reply<Result<(), ApiError>> {
        let (tx, rx) = async_channel::bounded(1);
        if self.outbox_paused() { let _ = tx.try_send(Err(ApiError::new(503, "outbox_paused"))); return rx; }
        let id = self.mutate(ops, patches); self.waiters.push((id, tx)); rx
    }
    pub fn step_now(&mut self, s: Step) -> Reply<Result<(), ApiError>> { self.mutate_now(s.ops, s.patches) }
    /// Does it, and remembers the way back.
    pub fn step(&mut self, s: Step) {
        for (o, p) in split(&s.ops, &s.patches) { self.mutate(o, p); }
        if s.back.is_some() { self.undo.push(s); self.redo.clear(); if self.undo.len() > 200 { self.undo.remove(0); } }
    }
    pub fn undo(&mut self) -> Option<String> {
        let s = self.undo.pop()?;
        let (ops, patches) = s.back.clone()?;
        for (o, p) in split(&ops, &patches) { self.mutate(o, p); }
        let label = s.label.clone();
        self.redo.push(s);
        Some(label)
    }
    pub fn redo(&mut self) -> Option<String> { let s = self.redo.pop()?; for (o, p) in split(&s.ops, &s.patches) { self.mutate(o, p); } let l = s.label.clone(); self.undo.push(s); Some(l) }
    pub fn unsent(&self) -> usize { self.store.pending.len() }
    pub fn outbox_paused(&self) -> bool { self.store.pending.first().is_some_and(|p| p.paused) }
    /// Resume the same idempotent operation, never a duplicate with a new ID.
    pub fn retry_outbox(&mut self) {
        if let Some(p) = self.store.pending.first_mut() { p.paused = false; p.tries = 0; }
        self.resend = false; self.save_outbox(); self.wake();
    }

    fn flush(&mut self) {
        if self.sending || self.resend || self.alone || self.phase == Phase::Out || self.http.is_none() { return; }
        let Some(p) = self.store.pending.first().filter(|p| !p.paused) else { return };
        self.sending = true;
        let (turn, id, body) = (self.turn, p.id, json!({"id": p.id, "ops": p.ops}));
        self.job(move |a| Event::Sent(turn, id, a), move |h| h.post("m", &body));
    }
    fn settle(&mut self, id: Id, r: Result<(), ApiError>) -> bool { let Some(k) = self.waiters.iter().position(|w| w.0 == id) else { return false }; let _ = self.waiters.remove(k).1.try_send(r); true }
    fn sent(&mut self, id: Id, a: Answer) -> Vec<Notice> {
        self.sending = false;
        let mut out = vec![];
        if self.store.pending.first().is_none_or(|p| p.id != id) { self.flush(); return out; }
        // HTTP 200 is not an acknowledgement unless the complete response is readable.
        let a = a.and_then(|v| Self::changes(&v).map(|(seq, ch)| (v, seq, ch)).ok_or_else(|| ApiError::new(502, "server")));
        match a {
            Ok((v, seq, ch)) => {
                self.store.apply(seq, &ch);
                // The answer to the first try was lost: ask for what it changed before letting go of my copy.
                let again = v["repeat"].as_bool().unwrap_or(false);
                if again { self.hello(); }
                if let Some(page) = self.store.drop_pending(id).as_ref().and_then(write_of) {
                    self.texts(&ch, Some(id), &mut out);
                    if again { out.push(Notice::Unwritten { page, write: id, lost: true }); }
                    // Nothing was different from what is there already.
                    else if out.is_empty() { let d = self.store.base.descriptions.get(&page); out.push(Notice::Text { page, version: d.map_or(0, |d| d.version), text: d.and_then(|d| d.doc.as_deref()).unwrap_or("").into(), mine: Some(id) }); }
                }
                // A page I just made has its text from now on.
                if let Some(i) = self.place.0 { self.load(i, false); }
                if self.net == Net::Quota { self.net = Net::Connecting; }
                self.settle(id, Ok(()));
                // It got through, so the live connection can come back now and not only at its next try.
                if self.net != Net::Online && self.socket.is_none() { self.tries = 0; self.connect(); }
                self.save();
            }
            Err(e) if e.status == 401 => return self.locked_out(),
            Err(e) if e.passing() => {
                if e.code == "quota" { self.net = Net::Quota; } else if e.offline() && self.net == Net::Online { self.net = Net::Offline; }
                let tries = self.store.pending.first_mut().map_or(0, |p| { p.tries = p.tries.saturating_add(1); p.tries });
                let waited = self.waiters.iter().any(|w| w.0 == id);
                // Keep ordered optimistic mutations and their original IDs. The server may have applied an operation whose reply was lost.
                if e.code == "server" && tries >= 6 || waited && e.offline() {
                    if let Some(p) = self.store.pending.first_mut() { p.paused = true; }
                    for (_, w) in self.waiters.drain(..) { let _ = w.try_send(Err(ApiError::new(503, "outbox_queued"))); }
                    out.push(Notice::Say { text: t("Sending paused. Changes are kept; retry from the sync banner.", "Đã tạm dừng gửi. Các thay đổi vẫn được giữ; thử lại từ thanh đồng bộ.").into(), bad: true, undo: false });
                } else {
                    self.resend = true; let turn = self.turn; if !self.alone { self.later((1000u64 << tries.min(6)).min(60_000), Event::SendAgain(turn)); }
                }
            }
            Err(e) => {
                let p = self.store.drop_pending(id);
                if let Some(page) = p.as_ref().and_then(write_of) { out.push(Notice::Unwritten { page, write: id, lost: false }); }
                if let Some(o) = p.as_ref().and_then(|p| p.ops.iter().find(|o| o.op == "message.send")) && let Some(room) = o.args["roomId"].as_str().and_then(Id::parse) { out.push(Notice::Unsaid { room, text: o.args["body"].as_str().unwrap_or("").into() }); }
                let text = p.as_ref().and_then(|p| p.ops.iter().find(|o| o.op == "issue.describe"));
                if e.code == "conflict" && let Some(o) = text && let Some(issue) = o.args["id"].as_str().and_then(Id::parse) {
                    out.push(Notice::Conflict(Conflict { issue, mine: o.args["doc"].as_str().unwrap_or("").into(), version: e.extra.get("version").and_then(Value::as_i64).unwrap_or(0), user: e.extra.get("userId").and_then(Value::as_str).and_then(Id::parse) }));
                    self.load(issue, true);
                } else if !self.settle(id, Err(e.clone())) { out.push(Notice::Say { text: e.text(), bad: true, undo: false }); }
            }
        }
        self.save_outbox();
        self.flush();
        out
    }

    // ---- keeping a copy
    fn save_outbox(&self) {
        if self.alone { return; }
        let p = self.dir.join("outbox.json");
        let owner = self.dir.join("outbox-owner.json");
        if self.store.pending.is_empty() { self.writer.remove(p); self.writer.remove(owner); }
        else {
            if let (Some(me), Some(h)) = (self.store.me, self.http.as_ref()) { self.writer.save(owner, &OutboxOwner { url: h.url.clone(), me }); }
            self.writer.save(p, &self.store.pending);
        }
    }
    fn save(&mut self) { if !self.saving && !self.alone { self.saving = true; self.later(1500, Event::Save(self.turn)); } }
    /// The rows are shared, not copied, so handing them to the writer takes no time.
    pub fn save_now(&mut self) { self.saving = false; if !self.alone && self.store.cursor > 0 && let Some(c) = self.store.cache() { self.writer.later(self.dir.join("cache.json"), move || serde_json::to_vec(&c).ok()); } }
    /// Before the app closes: waits until everything is on disk.
    pub fn close(&mut self) { if self.phase != Phase::Out { self.save_now(); } self.socket = None; self.writer.finish(); }

    /// Any other call. The answer comes back through the channel.
    pub fn call(&self, f: impl FnOnce(&Http) -> Answer + Send + 'static) -> Reply<Answer> { match self.http.clone() { Some(h) if !self.alone => io::run(move || f(&h)), _ => { let (tx, rx) = async_channel::bounded(1); let _ = tx.try_send(Err(ApiError::new(0, "network"))); rx } } }
    /// Puts a file the server just confirmed where screens can see it.
    pub fn learn_file(&mut self, v: &Value) -> Option<Arc<FileMeta>> {
        let f: FileMeta = Deserialize::deserialize(v).ok()?;
        let f = Arc::new(f);
        self.store.base.files.insert(f.id, f.clone());
        self.store.view.files.insert(f.id, f.clone());
        self.store.rev += 1;
        Some(f)
    }
    pub fn say(text: impl Into<String>) -> Notice { Notice::Say { text: text.into(), bad: false, undo: false } }
    pub fn offline_words(&self) -> Option<&'static str> { match self.net { Net::Online => None, Net::Connecting => Some(t("Connecting…", "Đang kết nối…")), Net::Offline => Some(t("Offline. Your changes are kept and sent later.", "Mất mạng. Thay đổi được giữ lại và gửi sau.")), Net::Quota => Some(t("The free daily limit is used up. It resets at 7:00 in Vietnam.", "Hết lượt miễn phí hôm nay. Sẽ có lại lúc 7:00 sáng.")) } }
}
fn write_of(p: &Pending) -> Option<Id> { p.ops.first().filter(|o| o.op == "page.write").and_then(|o| o.args["id"].as_str()).and_then(Id::parse) }
/// Pieces of at most 400, each with the patches of its own operations when they match one to one.
fn split(ops: &[Op], patches: &[Patch]) -> Vec<(Vec<Op>, Vec<Patch>)> {
    if ops.len() <= 400 || ops.len() != patches.len() { return vec![(ops.to_vec(), patches.to_vec())]; }
    ops.chunks(400).zip(patches.chunks(400)).map(|(o, p)| (o.to_vec(), p.to_vec())).collect()
}
/// For sending things that are not operations.
pub fn no_body() -> Value { Value::Object(Map::new()) }

#[cfg(test)]
mod audit_tests {
    use super::*;
    #[test]
    fn locked_out_changes_survive_restart_for_same_account_only() {
        let dir = std::env::temp_dir().join(format!("raftmates-outbox-audit-{}", Id::new()));
        let me=Id::new(); let url="https://test.invalid"; let (mut e, _)=Engine::open(dir.clone());
        e.phase=Phase::Out; e.http=Some(Http::new(url,Some("synthetic".into()))); e.store.me=Some(me);
        let id=e.mutate(vec![Op{op:"message.send".into(),args:json!({"body":"kept"})}],vec![]);
        e.phase=Phase::Ready; e.locked_out();e.close();drop(e);
        let (mut e,_)=Engine::open(dir.clone()); e.alone=true;
        assert_eq!(e.phase, Phase::Out); assert_eq!(e.store.pending[0].id,id);
        e.signed_in(url,&json!({"me":me,"token":"synthetic"})).unwrap();
        assert_eq!(e.store.pending[0].id,id);
        e.signed_in(url,&json!({"me":Id::new(),"token":"different"})).unwrap();
        assert!(e.store.pending.is_empty());e.close();let _=std::fs::remove_dir_all(dir);
    }
    #[test]
    fn malformed_sync_and_rejected_reply_never_consume_local_work() {
        let (mut e, _) = Engine::open(std::env::temp_dir().join(format!("raftmates-sync-audit-{}", Id::new())));
        e.alone = true; e.phase = Phase::Ready; e.store.cursor = 42;
        let id = e.mutate(vec![Op { op: "message.send".into(), args: json!({"roomId": Id::new(), "body":"unsent text"}) }], vec![]);
        let ev = e.told(json!({"t":"delta","seq":99,"changes":[{"m":"issue","id":Id::new(),"v":{"id":"not an id"}}]}).to_string());
        e.handle(ev);
        assert_eq!(e.store.cursor, 42);
        assert!(e.resyncing);
        e.sent(id, Ok(json!({"seq": 99, "changes": "malformed"})));
        assert_eq!(e.store.pending[0].id, id);
        for _ in 0..5 { e.sent(id, Err(ApiError::new(500, "server"))); }
        assert!(e.outbox_paused());
        assert_eq!(e.store.pending[0].ops[0].args["body"], "unsent text");
        let saved = serde_json::to_vec(&e.store.pending).unwrap();
        let pending: Vec<Pending> = serde_json::from_slice(&saved).unwrap();
        assert!(pending[0].paused);
        e.retry_outbox();
        assert!(!e.outbox_paused());
        assert_eq!(e.store.pending[0].id, id);
        e.sent(id, Ok(json!({"seq":99,"changes":[]})));
        assert!(e.store.pending.is_empty());
    }
}
