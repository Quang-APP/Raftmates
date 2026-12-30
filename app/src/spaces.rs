//! The spaces of whoever sits here. Each is a group of its own, with its own people and its own folder on this computer, and
//! each has a `Be` of its own, so what belongs to one never reaches another. The window shows one of them; the others keep
//! listening. The first one is home: the account is there, and from there the others are opened without a second password.

use std::{cell::RefCell, path::{Path, PathBuf}, time::{Duration, Instant}};

use raftmates_core::{engine::{Engine, Event, Phase}, io::{self, ApiError, Http, MAIN, Way}, model::PALETTE, *};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{app::*, auth::Door, dialogs::{Dialog, Form, confirm, wrong}, field::Kind, icons::Icon, menu::{Item, Sign, head, icon_item, item}, theme::*, ui::*};

pub struct Berth {
    pub id: String,
    pub name: String,
    pub key: String,
    /// The account got a new password from somebody else, so this one asks for the old.
    pub locked: bool,
    pub be: Option<Entity<Be>>,
    /// How many talks and notes wait there.
    pub unread: usize,
    seen: u64,
    asking: bool,
    /// When a new session was asked for lately, so a server that takes none back is not asked without end.
    asked: Vec<Instant>,
    _look: Option<Subscription>,
}
#[derive(Default)]
pub struct Fleet { /** Home comes first. */ pub l: Vec<Berth>, pub at: usize, root: PathBuf, /** The address of home. */ url: String, /** Whose spaces these are. */ of: String, asking: bool, /** Goes up with every space that comes or goes here, so an answer from before is not believed. */ turn: u64, titled: usize, shown: usize }
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Known { id: String, name: String, key: String, locked: bool }
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved { of: String, l: Vec<Known> }

thread_local! {
    static SHELL: RefCell<Option<WeakEntity<Shell>>> = const { RefCell::new(None) };
    /// The settings all of them share, as home keeps them, and what was written last.
    static PREFS: RefCell<(PathBuf, Prefs, Vec<u8>)> = RefCell::default();
    static PREFS_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
pub fn shell() -> Option<Entity<Shell>> { SHELL.with(|s| s.borrow().as_ref()?.upgrade()) }
fn dir_of(root: &Path, id: &str) -> PathBuf { root.join("s").join(id) }

// ---- settings
/// Called before anything else, with what home has on disk.
pub fn begin(root: &Path, p: &Prefs) { PREFS.with(|x| *x.borrow_mut() = (root.into(), p.clone(), vec![])); PREFS_FAILED.set(false); }
pub fn prefs_failed() -> bool { PREFS_FAILED.get() }
/// What a space keeps for itself comes from its own folder, the rest is the same everywhere.
pub fn prefs_of(root: &Path, id: &str) -> Prefs { let mut p: Prefs = disk::load_preferences(&dir_of(root, id).join("prefs.json")); PREFS.with(|x| p.share(&x.borrow().1)); p }
pub fn keep(be: &Be) {
    PREFS.with(|x| {
        let (root, p, last) = &mut *x.borrow_mut();
        let mut failed = false;
        if be.home { let mut n = be.prefs.clone(); if !be.front { n.share(p); } *p = n; } else {
            if be.front { p.share(&be.prefs); }
            if be.e.dir().is_dir() {
                if let Err(e) = serde_json::to_vec(&be.prefs).map_err(std::io::Error::from).and_then(|d| disk::save_preferences(&be.e.dir().join("prefs.json"), &d, None)) {
                    eprintln!("Raftmates: space preferences could not be saved: {e}"); failed = true;
                }
            }
        }
        let result = (|| -> std::io::Result<()> {
            let d = serde_json::to_vec(p)?;
            if d != *last || PREFS_FAILED.get() {
                let recovery = serde_json::to_vec(&p.recovery())?;
                disk::save_preferences(&root.join("prefs.json"), &d, Some(&recovery))?;
                *last = d;
            }
            Ok(())
        })();
        if let Err(e) = result { eprintln!("Raftmates: preferences could not be saved: {e}"); failed = true; }
        if be.front || failed { PREFS_FAILED.set(failed); }
    });
}
/// The settings of the others may have changed since this one was in front.
pub fn catch_up(be: &mut Be) { PREFS.with(|x| be.prefs.share(&x.borrow().1)); }

// ---- the window's side
impl Shell {
    pub fn new(be: Entity<Be>, root: PathBuf, splash: Option<crate::splash::Splash>, w: &mut Window, cx: &mut Context<Shell>) -> Shell {
        SHELL.with(|s| *s.borrow_mut() = Some(cx.weak_entity()));
        let saved: Saved = disk::load(&root.join("spaces.json")).unwrap_or_default();
        let berth = |k: Known| Berth { id: k.id, name: k.name, key: k.key, locked: k.locked, be: None, unread: 0, seen: u64::MAX, asking: false, asked: vec![], _look: None };
        let mut l = vec![berth(Known { id: PREFS.with(|p| io::split(&p.borrow().1.server).1.into()), ..Default::default() })];
        l.extend(saved.l.into_iter().filter(|k| k.id == MAIN || io::is_space(&k.id)).map(berth));
        let (home, id) = { let b = be.read(cx); (b.home, b.space.clone()) };
        let at = if home { 0 } else { l.iter().position(|b| b.id == id).unwrap_or(0) };
        let mut s = Shell { be: be.clone(), splash, fleet: Fleet { l, at, root, url: PREFS.with(|p| p.borrow().1.server.clone()), of: saved.of, asking: false, turn: 0, titled: usize::MAX, shown: usize::MAX } };
        s.watch(at, be, cx);
        if s.fleet.l.len() > 1 {
            // The others come once the first is on the screen. Reading their data happens elsewhere.
            cx.spawn_in(w, async move |shell, cx| {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let mut i = 0;
                while let Ok(Some((id, dir))) = shell.read_with(cx, |s, _| { while s.fleet.l.get(i)?.be.is_some() { i += 1; } let b = &s.fleet.l[i]; Some((b.id.clone(), s.fleet.dir(i))) }) {
                    let (e, rx) = cx.background_executor().spawn(async move { Engine::open(dir) }).await;
                    let _ = shell.update_in(cx, |s, w, cx| if let Some(n) = s.fleet.l.iter().position(|b| b.id == id && b.be.is_none()) { s.seat(n, e, rx, w, cx); });
                    i += 1;
                }
            }).detach();
        }
        s
    }
    /// Gives a space its `Be`.
    fn seat(&mut self, i: usize, #[cfg_attr(not(test), allow(unused_mut))] mut e: Engine, rx: async_channel::Receiver<Event>, w: &mut Window, cx: &mut Context<Shell>) -> Entity<Be> {
        #[cfg(test)]
        { e.alone = true; }
        let id = self.fleet.l[i].id.clone();
        let prefs = if i == 0 { PREFS.with(|x| x.borrow().1.clone()) } else { prefs_of(&self.fleet.root, &id) };
        let be = cx.new(|cx| Be::new(e, rx, prefs, Mooring { space: id, home: i == 0, front: false }, w, cx));
        self.watch(i, be.clone(), cx);
        be
    }
    fn watch(&mut self, i: usize, be: Entity<Be>, cx: &mut Context<Shell>) {
        self.fleet.l[i]._look = Some(cx.observe(&be, |s: &mut Shell, be, cx| s.look(&be, cx)));
        self.fleet.l[i].be = Some(be.clone());
        self.look(&be, cx);
    }
    /// Something happened in one of them: what the list and the title say about it is brought up to date.
    fn look(&mut self, be: &Entity<Be>, cx: &mut Context<Shell>) {
        let Some(i) = self.fleet.l.iter().position(|b| b.be.as_ref() == Some(be)) else { return };
        let b = be.read(cx);
        let busy = b.calls.now.is_some() || b.calls.ring.is_some();
        let (rev, ready) = (b.e.store.rev, b.e.phase == Phase::Ready);
        if i == 0 && !b.e.url().is_empty() && b.e.url() != self.fleet.url { self.fleet.url = b.e.url().into(); self.fleet.l[0].id = io::split(b.e.url()).1.into(); }
        let b2 = &self.fleet.l[i];
        let mut new = busy && i != self.fleet.at;
        if b2.seen != rev || !ready && b2.unread > 0 {
            let (n, names) = if ready { (b.unread(), b.s().ws().map(|w| (w.name.to_string(), w.key.to_string()))) } else { (0, None) };
            let named = names.filter(|x| x.0 != b2.name || x.1 != b2.key);
            new |= n != b2.unread || named.is_some();
            let b2 = &mut self.fleet.l[i];
            (b2.seen, b2.unread) = (rev, n);
            if let Some((n, k)) = named { (b2.name, b2.key) = (n, k); if i > 0 { self.fleet.save(); } }
        }
        if new && i != self.fleet.at { self.be.update(cx, |_, cx| cx.notify()); }
        let n = self.fleet.l.iter().map(|b| b.unread).sum();
        if self.fleet.titled != n { self.fleet.titled = n; cx.notify(); }
    }
    /// How many wait for me stands in the name of the window, so it can be seen in the taskbar.
    pub fn name(&mut self, w: &mut Window) { let n = self.fleet.titled; if n == self.fleet.shown { return; } self.fleet.shown = n; w.set_window_title(&if n > 0 && n < usize::MAX { format!("({n}) Raftmates") } else { "Raftmates".into() }); }
}
impl Fleet {
    fn dir(&self, i: usize) -> PathBuf { if i == 0 { self.root.clone() } else { dir_of(&self.root, &self.l[i].id) } }
    fn save(&self) { crate::system::save(&self.root.join("spaces.json"), &Saved { of: self.of.clone(), l: self.l[1..].iter().map(|b| Known { id: b.id.clone(), name: b.name.clone(), key: b.key.clone(), locked: b.locked }).collect() }); }
}
/// The space to begin with: the one that was in front last time, unless it can't be opened by itself.
pub fn first(root: &Path, p: &Prefs) -> Option<PathBuf> { io::is_space(&p.space).then(|| dir_of(root, &p.space)).or_else(|| (p.space == MAIN).then(|| dir_of(root, MAIN))).filter(|d| d.join("session.json").is_file()) }

// ---- asked by a space about the others. Its own `Be` is in use then, so only the others are looked into.
fn others(be: &Be, cx: &App) -> Vec<Entity<Be>> { shell().map_or(vec![], |s| s.read(cx).fleet.l.iter().filter_map(|b| b.be.clone()).filter(|e| Some(e.entity_id()) != be.own).collect()) }
pub fn many(cx: &App) -> bool { shell().is_some_and(|s| s.read(cx).fleet.l.len() > 1) }
/// Something waits in another space.
pub fn news(be: &Be, cx: &App) -> bool { shell().is_some_and(|s| s.read(cx).fleet.l.iter().any(|b| b.unread > 0 && b.be.as_ref().map(Entity::entity_id) != be.own)) }
fn home_http(be: &Be, cx: &App) -> Option<Http> { if be.home { return be.e.http().cloned(); } shell()?.read(cx).fleet.l[0].be.as_ref()?.read(cx).e.http().cloned() }
/// Kept beside the list, since home itself may be the one that asks.
fn home_url(cx: &App) -> Option<String> { shell().map(|s| s.read(cx).fleet.url.clone()).filter(|u| !u.is_empty()) }
/// The other space where I am in a call, or am being called.
pub fn busy(be: &Be, cx: &App) -> Option<Entity<Be>> { others(be, cx).into_iter().find(|o| { let o = o.read(cx); o.calls.now.is_some() || o.calls.ring.is_some() }) }
pub fn calling(be: &Be, cx: &App) -> bool { others(be, cx).iter().any(|o| o.read(cx).calls.now.is_some()) }
/// One call at a time, whichever space it is in.
pub fn hang_up(be: &Be, cx: &mut App) { for o in others(be, cx) { o.update(cx, |o, cx| crate::calls::leave(o, true, cx)); } }
pub fn each_other(be: &Be, cx: &mut App, mut f: impl FnMut(&mut Be, &mut Context<Be>)) { for o in others(be, cx) { o.update(cx, &mut f); } }
pub fn all(cx: &mut App, mut f: impl FnMut(&mut Be, &mut Context<Be>)) { let Some(s) = shell() else { return }; let l: Vec<_> = s.read(cx).fleet.l.iter().filter_map(|b| b.be.clone()).collect(); for b in l { b.update(cx, &mut f); } }
/// Something pressed in what stands here from another space leads there.
pub fn come(be: &Be, w: &mut Window, cx: &mut Context<Be>) { if !be.front { let id = be.space.clone(); w.defer(cx, move |w, cx| { switch(&id, w, cx); }); } }
/// A word from a space behind is said in the one in front.
pub fn pass_on(be: &Be, mut x: Toast, cx: &mut Context<Be>) {
    if x.undo { return; }
    x.text = format!("{} · {}", be.title(), x.text);
    x.space = Some(be.space.clone());
    cx.defer(|cx| if let Some(s) = shell() { let b = s.read(cx).be.clone(); b.update(cx, |b, cx| b.push_toast(x, cx)); });
}
/// Keys for a call that goes on elsewhere.
pub fn key(be: &Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    let Some(o) = busy(be, cx).filter(|o| crate::calls::takes(o.read(cx), name)) else { return false };
    let name = name.to_string();
    // Answering may end a call here, so this one must be done first.
    w.defer(cx, move |w, cx| { o.update(cx, |o, cx| crate::calls::key(o, &name, w, cx)); });
    true
}

// ---- going from one to the other
/// Nothing in the window may be in use when this is called: see `Window::defer`.
pub fn switch(id: &str, w: &mut Window, cx: &mut App) -> Option<Entity<Be>> {
    let s = shell()?;
    let i = s.read(cx).fleet.l.iter().position(|b| b.id == id)?;
    let to = here(&s, i, w, cx);
    let from = s.update(cx, |s, cx| { let old = std::mem::replace(&mut s.be, to.clone()); s.fleet.at = i; cx.notify(); old });
    if from == to { return Some(to); }
    from.update(cx, |b, cx| b.step_back(w, cx));
    crate::set_be(to.downgrade());
    clear_spots();
    forget_places();
    to.update(cx, |b, cx| b.step_up(w, cx));
    Some(to)
}
/// Its `Be`, made now if it is not there yet.
fn here(s: &Entity<Shell>, i: usize, w: &mut Window, cx: &mut App) -> Entity<Be> {
    if let Some(b) = &s.read(cx).fleet.l[i].be { return b.clone(); }
    let (e, rx) = Engine::open(s.read(cx).fleet.dir(i));
    s.update(cx, |s, cx| s.seat(i, e, rx, w, cx))
}
/// Back to the first, from a place where nothing else can be done.
pub fn home(w: &mut Window, cx: &mut App) { w.defer(cx, |w, cx| at_home(w, cx, |_, _, _| ())); }
/// Goes home and does something there.
pub fn at_home(w: &mut Window, cx: &mut App, f: impl FnOnce(&mut Be, &mut Window, &mut Context<Be>)) { if let Some(b) = shell().map(|s| s.read(cx).fleet.l[0].id.clone()).and_then(|id| switch(&id, w, cx)) { b.update(cx, |b, cx| f(b, w, cx)); } }
/// To what there is only one of: my account, and the keys for agents.
pub fn home_to(tab: Tab, w: &mut Window, cx: &mut Context<Be>) { w.defer(cx, move |w, cx| at_home(w, cx, |b, w, cx| b.go(Route::Settings(tab), w, cx))); }
/// To the first, second, … in the list.
pub fn nth(n: usize, w: &mut Window, cx: &mut Context<Be>) -> bool { if !many(cx) { return false; } let Some(id) = shell().and_then(|s| s.read(cx).fleet.l.get(n).map(|b| b.id.clone())) else { return false }; w.defer(cx, move |w, cx| { switch(&id, w, cx); }); true }
/// To what a small message from another space is about.
pub fn open_there(id: String, about: Id, at: Option<Id>, w: &mut Window, cx: &mut Context<Be>) {
    w.defer(cx, move |w, cx| if let Some(b) = switch(&id, w, cx) { b.update(cx, |b, cx| if b.e.phase == Phase::Ready { let r = b.place_of(about); b.go(r, w, cx); if let Some(c) = at { crate::issue::aim(b, c, cx); } }); });
}
/// To where a link leads, if it is one of mine.
pub fn follow(url: &str, way: Way, w: &mut Window, cx: &mut Context<Be>) -> bool {
    if home_url(cx).is_none_or(|h| io::split(&h).0 != io::split(url).0) { return false; }
    let id = io::split(url).1.to_string();
    if !shell().is_some_and(|s| s.read(cx).fleet.l.iter().any(|b| b.id == id)) { return false; }
    w.defer(cx, move |w, cx| if let Some(b) = switch(&id, w, cx) { b.update(cx, |b, cx| { b.wait = Some(way); let p = b.e.phase; b.settle(p, w, cx); cx.notify(); }); });
    true
}

// ---- what the server says about them
/// Asks home for the list. A space I was let into elsewhere comes along, and one I am no longer in goes.
pub fn refresh(w: &mut Window, cx: &mut App) {
    let Some(s) = shell() else { return };
    let Some(h) = s.read(cx).fleet.l[0].be.as_ref().map(|b| b.read(cx)).filter(|b| b.e.phase != Phase::Out && !b.e.alone).and_then(|b| b.e.http().cloned()) else { return };
    if s.update(cx, |s, _| std::mem::replace(&mut s.fleet.asking, true)) { return; }
    let turn = s.read(cx).fleet.turn;
    let rx = io::run(move || h.get("spaces"));
    w.spawn(cx, async move |cx| { let r = rx.recv().await.unwrap_or(Err(ApiError::new(0, "network"))); let _ = cx.update(|w, cx| { let Some(s) = shell() else { return }; s.update(cx, |s, _| s.fleet.asking = false); if s.read(cx).fleet.turn != turn { return refresh(w, cx); } if let Ok(v) = r { told(&v, w, cx); } }); }).detach();
}
pub fn told(v: &Value, w: &mut Window, cx: &mut App) {
    let (Some(s), Some(l)) = (shell(), v["spaces"].as_array()) else { return };
    let text = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    let gone: Vec<String> = s.read(cx).fleet.l[1..].iter().filter(|b| !l.iter().any(|x| x["id"] == b.id.as_str())).map(|b| b.id.clone()).collect();
    for id in gone { remove(&id, true, w, cx); }
    let mut open = vec![];
    s.update(cx, |s, cx| {
        let f = &mut s.fleet;
        for x in l {
            let (id, locked) = (text(x, "id"), x["locked"].as_bool().unwrap_or(false));
            if id != MAIN && !io::is_space(&id) || id == f.l[0].id { continue; }
            let i = f.l.iter().skip(1).position(|b| b.id == id).map_or_else(|| { f.l.push(Berth { id: id.clone(), name: String::new(), key: String::new(), locked, be: None, unread: 0, seen: u64::MAX, asking: false, asked: vec![], _look: None }); f.l.len() - 1 }, |i| i + 1);
            if !locked { (f.l[i].name, f.l[i].key) = (text(x, "name"), text(x, "key")); }
            f.l[i].locked = locked;
            let shut = match &f.l[i].be { Some(b) => b.read(cx).e.phase == Phase::Out, None => !f.dir(i).join("session.json").is_file() };
            if shut && !locked { open.push(id); }
        }
        if f.of.is_empty() && let Some(b) = &f.l[0].be { f.of = whose(b.read(cx)); }
        if f.l.len() > 1 { f.save(); }
        cx.notify();
    });
    for id in open { reopen(&id, None, w, cx); }
    front(cx, |_, cx| cx.notify());
}
fn front(cx: &mut App, f: impl FnOnce(&mut Be, &mut Context<Be>)) { if let Some(s) = shell() { let b = s.read(cx).be.clone(); b.update(cx, f); } }
/// A new session for a space, on the strength of the one at home.
pub fn reopen(id: &str, password: Option<String>, w: &mut Window, cx: &mut App) {
    let Some(s) = shell() else { return };
    let Some(i) = s.read(cx).fleet.l.iter().skip(1).position(|b| b.id == id).map(|i| i + 1) else { return };
    let http = s.read(cx).fleet.l[0].be.as_ref().map(|b| b.read(cx)).filter(|b| b.e.phase != Phase::Out && !b.e.alone).and_then(|b| b.e.http().cloned());
    let Some(h) = http else { return at_door(id, |d| d.busy = false, cx) };
    let tired = s.update(cx, |s, _| { let l = &mut s.fleet.l[i].asked; l.retain(|x| x.elapsed().as_secs() < 60); l.push(Instant::now()); l.len() > 5 });
    if tired { return at_door(id, |d| { d.busy = false; d.error = Some(lang::error("slow_down", "")); }, cx); }
    if s.update(cx, |s, _| std::mem::replace(&mut s.fleet.l[i].asking, true)) { return; }
    let (id, i2) = (id.to_string(), id.to_string());
    let rx = io::run(move || h.post("spaces/open", &match password { Some(p) => json!({"id": i2, "password": p}), None => json!({"id": i2}) }));
    w.spawn(cx, async move |cx| {
        let r = rx.recv().await.unwrap_or(Err(ApiError::new(0, "network")));
        let _ = cx.update(|w, cx| {
            if let Some(s) = shell() { s.update(cx, |s, _| if let Some(b) = s.fleet.l.iter_mut().find(|b| b.id == id) { b.asking = false; }); }
            match r {
                Ok(v) => { set_locked(&id, false, cx); settle_in(&id, "", "", &v, w, cx); }
                Err(e) if e.code == "gone" || e.code == "not_in" => { let gone = e.code == "gone"; remove_as(&id, move |n| if gone { t(format!("{n} was deleted."), format!("{n} đã bị xóa.")) } else { t(format!("You are no longer in {n}."), format!("Bạn không còn ở trong {n} nữa.")) }, w, cx) }
                Err(e) if e.code == "locked" => { set_locked(&id, true, cx); if let Some(b) = seat_of(&id, cx) { b.update(cx, |b, cx| { b.bolt(w, cx); cx.notify(); }); } }
                Err(e) => at_door(&id, |d| { d.busy = false; d.error = Some(e.text()); }, cx),
            }
        });
    }).detach();
}
fn seat_of(id: &str, cx: &App) -> Option<Entity<Be>> { shell()?.read(cx).fleet.l.iter().find(|b| b.id == id)?.be.clone() }
fn at_door(id: &str, f: impl FnOnce(&mut Door), cx: &mut App) { if let Some(b) = seat_of(id, cx) { b.update(cx, |b, cx| { if let Some(d) = &mut b.door { f(d); } cx.notify(); }); } }
fn set_locked(id: &str, on: bool, cx: &mut App) { if let Some(s) = shell() { s.update(cx, |s, _| if let Some(b) = s.fleet.l.iter_mut().find(|b| b.id == id) && b.locked != on { b.locked = on; s.fleet.save(); }); } }
pub fn is_locked(be: &Be, cx: &App) -> bool { shell().is_some_and(|s| s.read(cx).fleet.l.iter().any(|b| b.id == be.space && b.locked)) }
/// Signs in to a space with what the server gave, and makes room for it if it is new here.
pub fn settle_in(id: &str, name: &str, key: &str, v: &Value, w: &mut Window, cx: &mut App) -> Option<Entity<Be>> {
    let (s, url) = (shell()?, io::beside(&home_url(cx)?, id));
    let i = s.update(cx, |s, _| {
        let f = &mut s.fleet;
        f.turn += 1;
        let i = f.l.iter().position(|b| b.id == id).unwrap_or_else(|| { f.l.push(Berth { id: id.into(), name: name.into(), key: key.into(), locked: false, be: None, unread: 0, seen: u64::MAX, asking: false, asked: vec![], _look: None }); f.l.len() - 1 });
        f.save();
        i
    });
    if i == 0 { return None; }
    let b = here(&s, i, w, cx);
    b.update(cx, |b, cx| {
        let was = b.e.phase;
        b.behind(w, cx, |b, w, cx| { match b.e.signed_in(&url, v) { Ok(()) => { b.door = None; b.settle(was, w, cx); if b.front { let f = b.rests(cx); w.focus(&f, cx); } } Err(e) => if let Some(d) = &mut b.door { d.busy = false; d.error = Some(e.text()); } } });
        cx.notify();
    });
    Some(b)
}
/// Takes a space off this computer, with everything of it that was kept here.
pub fn remove(id: &str, say: bool, w: &mut Window, cx: &mut App) { remove_as(id, move |n| if say { t(format!("You are no longer in {n}."), format!("Bạn không còn ở trong {n} nữa.")) } else { String::new() }, w, cx); }
fn remove_as(id: &str, words: impl Fn(&str) -> String, w: &mut Window, cx: &mut App) {
    let Some(s) = shell() else { return };
    let Some(i) = s.read(cx).fleet.l.iter().skip(1).position(|b| b.id == id).map(|i| i + 1) else { return };
    if s.read(cx).fleet.at == i { let home = s.read(cx).fleet.l[0].id.clone(); switch(&home, w, cx); }
    let dir = s.read(cx).fleet.dir(i);
    let b = s.update(cx, |s, cx| { let b = s.fleet.l.remove(i); s.fleet.turn += 1; if s.fleet.at > i { s.fleet.at -= 1; } s.fleet.save(); cx.notify(); b });
    match b.be { Some(be) => be.update(cx, |be, cx| { crate::calls::leave(be, true, cx); be.e.abandon(); }), None => { std::thread::spawn(move || std::fs::remove_dir_all(dir)); } }
    let words = if b.name.is_empty() { String::new() } else { words(&b.name) };
    front(cx, |f, cx| { if !words.is_empty() { f.say(words, cx); } cx.notify(); });
}
/// Out of everything, asked for in a space that is not home.
pub fn sign_out(w: &mut Window, cx: &mut App) { at_home(w, cx, crate::settings::out); }
/// After signing out at home nothing of the others stays here either.
pub fn clear(w: &mut Window, cx: &mut App) {
    let Some(s) = shell() else { return };
    let (home, l) = { let f = &s.read(cx).fleet; (f.l[0].id.clone(), f.l[1..].iter().map(|b| b.id.clone()).collect::<Vec<_>>()) };
    switch(&home, w, cx);
    for id in l { remove(&id, false, w, cx); }
    s.update(cx, |s, _| { s.fleet.of.clear(); let _ = std::fs::remove_file(s.fleet.root.join("spaces.json")); });
}
fn whose(home: &Be) -> String { home.me().map_or(String::new(), |me| format!("{me}@{}", home.e.url())) }
/// Somebody signed in at home. The spaces kept here stay only if they are this person's.
pub fn came_home(w: &mut Window, cx: &mut App) {
    let Some(s) = shell() else { return };
    let Some(b) = s.read(cx).fleet.l[0].be.clone() else { return };
    let who = whose(b.read(cx));
    s.update(cx, |s, cx| s.look(&b, cx));
    if s.read(cx).fleet.of != who {
        if !s.read(cx).fleet.of.is_empty() { clear(w, cx); }
        s.update(cx, |s, _| { s.fleet.of = who; if s.fleet.l.len() > 1 { s.fleet.save(); } });
    }
    refresh(w, cx);
}

// ---- making, joining, leaving
/// Asks home's server something, for a form or a question that stands in this space.
fn ask_home(be: &mut Be, w: &mut Window, cx: &mut Context<Be>, call: impl FnOnce(&Http) -> io::Answer + Send + 'static, then: impl FnOnce(&mut Be, io::Answer, &mut Window, &mut Context<Be>) + 'static) {
    let h = home_http(be, cx).filter(|h| h.token.is_some());
    let rx = io::run(move || match h { Some(h) => call(&h), None => Err(ApiError::new(401, "signed_out")) });
    cx.spawn_in(w, async move |be, cx| { let r = rx.recv().await.unwrap_or(Err(ApiError::new(0, "network"))); let _ = be.update_in(cx, |be, w, cx| { then(be, r, w, cx); cx.notify(); }); }).detach();
}
fn why(e: &ApiError) -> String { if e.code == "not_found" { t("The group's server is still on an older version. Update it, then try again.", "Máy chủ của nhóm còn là bản cũ. Cập nhật máy chủ rồi thử lại nhé.").into() } else { e.text() } }
/// `Board games` becomes `BG`, and `Game` becomes `GAM`.
pub fn key_of(name: &str) -> String {
    let f = text::fold(name);
    let l: Vec<String> = f.split(|c: char| !c.is_ascii_alphanumeric()).filter(|x| !x.is_empty()).map(str::to_ascii_uppercase).collect();
    let k: String = if l.len() > 1 { l.iter().filter_map(|x| x.chars().next()).take(4).collect() } else { l.first().map_or(String::new(), |x| x.chars().take(3).collect()) };
    let k: String = k.trim_start_matches(|c: char| c.is_ascii_digit()).into();
    if k.is_empty() { "RM".into() } else { k }
}
pub fn create(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let f = Form::new(t("New space", "Tạo không gian mới"), t("Create it", "Tạo"), |be, m, w, cx| {
        let (name, key) = (m["name"].as_str().unwrap_or("").to_string(), m["key"].as_str().unwrap_or("").to_uppercase());
        if name.is_empty() { return wrong(be, t("Give it a name", "Đặt tên đã nhé"), cx); }
        let key = if key.is_empty() { key_of(&name) } else { key };
        if let Some(Dialog::Form(f)) = &mut be.dialog { f.busy = true; }
        let (n2, k2, tz, lang) = (name.clone(), key.clone(), date::zone_name(), if be.prefs.en { "en" } else { "vi" });
        ask_home(be, w, cx, move |h| h.post("spaces", &json!({"name": n2, "key": k2, "lang": lang, "tz": tz})), move |be, r, w, cx| match r {
            Ok(v) => { be.close_dialog(w, cx); arrive(v, name, key, true, w, cx); }
            Err(e) => wrong(be, why(&e), cx),
        });
    }).note(t("A group of its own, apart from the others: its own issues, documents, chat and files. Only you are in it until you invite somebody.", "Một nhóm riêng, tách hẳn các nhóm khác: issue, tài liệu, chat và file riêng. Chỉ có mình bạn ở trong đó cho tới khi bạn mời ai."))
        .text(be, "name", t("Name", "Tên"), "", Kind::Line, "", w, cx).text(be, "key", t("Issue code", "Mã issue"), "", Kind::Line, t("Left empty, it comes from the name: “Board games” gives BG-1, BG-2 and so on", "Để trống thì lấy theo tên: “Dự án riêng” sẽ có DAR-1, DAR-2…"), w, cx);
    f.open(be, w, cx);
}
/// A space that was just made or joined opens.
fn arrive(v: Value, name: String, key: String, new: bool, w: &mut Window, cx: &mut Context<Be>) {
    w.defer(cx, move |w, cx| {
        let Some(id) = v["id"].as_str().map(str::to_string).filter(|i| i == MAIN || io::is_space(i)) else { return };
        if settle_in(&id, &name, &key, &v, w, cx).is_none() { return; }
        let Some(b) = switch(&id, w, cx) else { return };
        b.update(cx, |b, cx| if new { b.go(Route::Settings(Tab::People), w, cx); b.say(t(format!("{name} is ready. Invite people here when you like."), format!("{name} đã sẵn sàng. Khi nào muốn thì mời người vào ở đây.")), cx); });
    });
}
/// Goes in by a link. `asked` once I said yes.
pub fn join(be: &mut Be, url: String, token: String, w: &mut Window, cx: &mut Context<Be>) {
    let id = io::split(&url).1.to_string();
    if let Some(Dialog::Form(f)) = &mut be.dialog { f.busy = true; }
    ask_home(be, w, cx, move |h| h.post("spaces/join", &json!({"id": id, "token": token})), move |be, r, w, cx| match r {
        Ok(v) => { if be.dialog.is_some() { be.close_dialog(w, cx); } arrive(v, String::new(), String::new(), false, w, cx); }
        Err(e) => if matches!(be.dialog, Some(Dialog::Form(_))) { wrong(be, why(&e), cx) } else { be.bad(why(&e), cx) },
    });
}
/// Whether a link leads to a group on my own server, where one press is enough.
pub fn ours(url: &str, cx: &App) -> bool { home_url(cx).is_some_and(|h| io::split(&h).0 == io::split(url).0) }
/// Whether a link leads to one of the spaces here.
pub fn mine(url: &str, cx: &App) -> bool { ours(url, cx) && shell().is_some_and(|s| s.read(cx).fleet.l.iter().any(|b| b.id == io::split(url).1)) }
/// Somebody sent me a link while I am signed in: says where it leads and asks once.
pub fn invited( url: String, token: String, w: &mut Window, cx: &mut Context<Be>) {
    let (u2, k2) = (url.clone(), token.clone());
    let rx = io::run(move || Http::new(&u2, None).post("token/check", &json!({"token": k2, "kind": "invite"})));
    cx.spawn_in(w, async move |b, cx| {
        let r = rx.recv().await.unwrap_or(Err(ApiError::new(0, "network")));
        let _ = b.update_in(cx, |be, w, cx| match r {
            Ok(v) => {
                let (name, by) = (v["workspace"].as_str().unwrap_or("").to_string(), v["by"].as_str().unwrap_or("").to_string());
                let words = if by.is_empty() { String::new() } else { t(format!("{by} invites you. "), format!("{by} mời bạn. ")) } + t("It stands beside your other spaces, and you can leave it at any time.", "Không gian này nằm cạnh các không gian khác của bạn, và bạn rời đi lúc nào cũng được.");
                Form::new(t(format!("Join {name}?"), format!("Vào {name}?")), t("Join", "Vào"), move |be, _, w, cx| join(be, url.clone(), token.clone(), w, cx)).note(words).open(be, w, cx);
            }
            Err(e) => be.bad(if e.offline() { e.text() } else { lang::error("bad_link", "") }, cx),
        });
    }).detach();
}
fn by_link(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let f = Form::new(t("Join by a link", "Vào bằng link mời"), t("Join", "Vào"), |be, m, w, cx| match io::read_link(m["link"].as_str().unwrap_or("")) {
        Some((url, Way::Join(k))) if home_url(cx).is_some_and(|h| io::split(&h).0 == io::split(&url).0) => join(be, url, k, w, cx),
        Some((_, Way::Join(_))) => wrong(be, t("That link belongs to another server. Sign out first to use it.", "Link đó của một máy chủ khác. Hãy đăng xuất trước khi dùng."), cx),
        _ => wrong(be, t("That is not an invite link", "Đây không phải link mời"), cx),
    }).text(be, "link", t("Invite link", "Link mời"), "", Kind::Line, "", w, cx);
    f.open(be, w, cx);
}
pub fn leave(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let name = be.title();
    confirm(be, &t(format!("Leave {name}?"), format!("Rời {name}?")), t("It goes from your computers. What you wrote stays there for the others. To come back you need a new invite link.", "Không gian này sẽ biến mất khỏi các máy của bạn. Những gì bạn đã viết vẫn còn cho mọi người. Muốn quay lại thì cần link mời mới."), t("Leave", "Rời đi"), w, cx, |be, w, cx| be.ask(w, cx, |h| h.post("leave", &json!({})), |be, r, w, cx| match r {
        Ok(_) => { let id = be.space.clone(); w.defer(cx, move |w, cx| remove_as(&id, |n| t(format!("You left {n}."), format!("Bạn đã rời {n}.")), w, cx)); }
        Err(e) if e.code == "last_owner" => be.bad(t("You are its only owner. Make somebody else an owner first, or delete the space in Settings > Group and cycles.", "Bạn là chủ duy nhất. Hãy cho người khác làm chủ trước, hoặc xóa không gian ở Cài đặt > Nhóm và cycle."), cx),
        Err(e) => be.bad(e.text(), cx),
    }));
}
pub fn delete(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let name = be.title();
    let f = Form::new(t(format!("Delete {name}?"), format!("Xóa {name}?")), t("Delete it for good", "Xóa hẳn"), |be, m, w, cx| {
        let name = m["name"].as_str().unwrap_or("").to_string();
        if name != be.title() { return wrong(be, lang::error("wrong_name", ""), cx); }
        if let Some(Dialog::Form(f)) = &mut be.dialog { f.busy = true; }
        be.ask(w, cx, move |h| h.post("close", &json!({"name": name})), |be, r, w, cx| match r {
            Ok(_) => { be.close_dialog(w, cx); if be.home { crate::settings::out(be, w, cx); } else { let id = be.space.clone(); w.defer(cx, move |w, cx| remove_as(&id, |n| t(format!("{n} was deleted."), format!("Đã xóa {n}.")), w, cx)); } }
            Err(e) => wrong(be, e.text(), cx),
        });
    }).note(t("Everything in it goes for everybody: issues, documents, chat, files and backups. Nobody can bring it back. Your other groups are not touched.", "Mọi thứ trong đó sẽ mất với tất cả mọi người: issue, tài liệu, chat, file và bản sao lưu. Không ai lấy lại được. Các nhóm khác của bạn không bị ảnh hưởng."))
        .text(be, "name", t("Type its name to be sure", "Gõ lại tên để chắc chắn"), "", Kind::Line, &name, w, cx);
    f.open(be, w, cx);
}

// ---- how they look
/// The first letter of the name on the space's own colour. The first group carries the app's mark.
pub fn sign(id: &str, name: &str, s: f32) -> AnyElement {
    if id == MAIN || name.is_empty() { return crate::sea::logo(s).into_any_element(); }
    let first = unicode_segmentation::UnicodeSegmentation::graphemes(name, true).next().unwrap_or("?");
    let n = id.bytes().fold(7u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into())) as usize;
    let plain = first.chars().all(char::is_alphanumeric);
    row().flex_none().justify_center().size(px(s)).rounded(px(s * 0.27)).bg(hex(PALETTE[n % PALETTE.len()])).text_color(white()).font_weight(FontWeight::BOLD).text_size(px(s * if plain { 0.52 } else { 0.6 })).line_height(px(s)).child(first.to_uppercase()).into_any_element()
}
const KEYS: [&str; 9] = ["Alt 1", "Alt 2", "Alt 3", "Alt 4", "Alt 5", "Alt 6", "Alt 7", "Alt 8", "Alt 9"];
/// The spaces, for a menu that hangs over this one.
pub fn items(be: &Be, cx: &App) -> Vec<Item> {
    let mut v = vec![];
    if let Some(s) = shell() && s.read(cx).fleet.l.len() > 1 {
        let f = &s.read(cx).fleet;
        v.push(head(t("Spaces", "Không gian")));
        for (i, b) in f.l.iter().enumerate() {
            let id = b.id.clone();
            let name = if i == f.at { be.title() } else if b.name.is_empty() { b.be.as_ref().filter(|x| Some(x.entity_id()) != be.own).map_or(String::new(), |x| x.read(cx).title()) } else { b.name.clone() };
            let name = if name.is_empty() { if b.locked { t("A locked space", "Không gian đang khóa").into() } else { "Raftmates".into() } } else { name };
            let mut x = item(Sign::Space(id.clone().into(), name.clone().into()), name, move |_, w, cx| { let id = id.clone(); w.defer(cx, move |w, cx| { switch(&id, w, cx); }); }).on(i == f.at);
            if i != f.at && b.unread > 0 { x = x.side(t(format!("{} new", b.unread), format!("{} mới", b.unread))); }
            if let Some(k) = KEYS.get(i) { x = x.key(k); }
            v.push(x);
        }
        v.push(head(""));
    }
    v
}
pub fn makers() -> Vec<Item> { vec![icon_item(Icon::PLUS, t("New space", "Tạo không gian mới"), create), icon_item(Icon::LINK_SIMPLE, t("Join by a link", "Vào bằng link mời"), by_link)] }
