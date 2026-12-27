//! Talking to each other: who sits in which call, my own place in one, and what is heard and seen there. What the window shows
//! of it is in stage.rs. Voices and pictures are the matter of the crate `raftmates-call`.

use std::{cell::RefCell, collections::{BTreeMap, BTreeSet, HashMap, HashSet}, sync::Arc, time::{Duration, Instant}};

use raftmates_call::{call::{Call, Event, Options, Share}, device::{self, Device, Running}, engine::{Link, Setup}, keys, screen, wire::{Kind, token}};
use raftmates_core::{chat, engine::{Calling, Net, Sits}, *};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{app::*, cues::{self, Cue}, dialogs::Dialog, icons::Icon, menu::{self, Item, Spot, head, icon_item}, sound, theme::calm};

/// What I set for calls, kept on this computer.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Voice {
    #[serde(flatten)]
    pub o: Options,
    /// The key to speak, while speaking needs one.
    pub key: String,
    /// How loud I hear each person, and the sound of their screen.
    pub heard: BTreeMap<Id, (f32, f32)>,
    pub height: usize,
    pub fps: u32,
    pub smooth: bool,
    pub sound: bool,
    /// Without the fun sounds of others, and without the small signs.
    pub no_fun: bool,
    pub no_signs: bool,
}
impl Default for Voice {
    fn default() -> Voice { Voice { o: Options::default(), key: if hidden_keys() { "f8" } else { "ctrl-right" }.into(), heard: BTreeMap::new(), height: 1080, fps: 30, smooth: false, sound: true, no_fun: false, no_signs: false } }
}
/// Whether this system lets no program see keys pressed in others.
pub fn hidden_keys() -> bool { #[cfg(target_os = "linux")] return screen::on_wayland(); #[cfg(not(target_os = "linux"))] false }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View { /** Above the talk of its room. */ Half, /** In place of the talk. */ Whole, /** The whole screen. */ Full }
/// Somebody in my call.
#[derive(Clone, Debug)]
pub struct Mate { pub u: Id, pub leg: String, pub f: String, lost: Option<Instant> }
impl Mate { pub fn has(&self, k: char) -> bool { self.f.contains(k) } }
#[derive(Clone, PartialEq, Debug)]
pub enum Pop { Mate(String), Fun, React }

pub struct InCall {
    pub room: Id,
    pub leg: String,
    pub line: Arc<Call>,
    pub mute: bool,
    pub deaf: bool,
    /// Whether the microphone was off already when I stopped listening.
    was_mute: bool,
    pub hand: bool,
    /// Asked for, and shown.
    pub cam: (bool, bool),
    pub share: (Option<Share>, bool),
    pub mates: Vec<Mate>,
    left: HashSet<String>,
    pub links: HashMap<String, Link>,
    /// Milliseconds there and back, part lost, kb/s to them and from them.
    pub health: HashMap<String, (u32, f32, u32, u32)>,
    /// Whose screens I chose to see.
    pub open: BTreeSet<String>,
    pub big: Option<(String, Kind)>,
    pub view: View,
    pub speaking: BTreeSet<String>,
    spoke: HashMap<String, Instant>,
    /// Who looks at my screen.
    pub seen_by: BTreeSet<String>,
    /// Since when somebody is waited for.
    pub waits: HashMap<String, Instant>,
    pub no_mic: Option<String>,
    pub no_ear: Option<String>,
    /// How high each picture stands on the screen, so nobody sends more than can be seen.
    pub sizes: RefCell<HashMap<(String, Kind), u32>>,
    pub born: Instant,
    pub began: i64,
    pub touched: Instant,
    pub shapes: HashMap<(String, Kind), (usize, usize)>,
    called: Option<Instant>,
    beat: u32,
    fun_at: Option<Instant>,
    sent: Vec<Instant>,
    _key: Option<Running>,
    _tasks: Vec<Task<()>>,
}
impl InCall {
    pub fn mate(&self, leg: &str) -> Option<&Mate> { self.mates.iter().find(|m| m.leg == leg) }
    fn flags(&self) -> String { [(self.mute || self.deaf, 'm'), (self.deaf, 'd'), (self.share.1, 's'), (self.cam.1, 'c'), (self.hand, 'h')].iter().filter(|x| x.0).map(|x| x.1).collect() }
    /// Myself first in thought, but in the order in which all of us came.
    pub fn everyone(&self, me: Id) -> Vec<Mate> { let mut v = self.mates.clone(); if !v.iter().any(|m| m.leg == self.leg) { v.push(Mate { u: me, leg: self.leg.clone(), f: self.flags(), lost: None }); } v }
}
/// Somebody calls me alone.
pub struct Ring { pub room: Id, pub by: Id, pub since: Instant, _beat: Task<()> }
pub struct Calls { pub now: Option<InCall>, pub ring: Option<Ring>, /** The window still fills the screen, and shall not. */ pub unfold: bool, known: HashSet<(Id, i64)>, pub pop: Option<(Pop, SharedString)>, pub rain: Entity<Rain>, /** The microphone being tried out in the settings. */ pub trial: Option<Trial>, pub devices: Option<(Vec<Device>, Vec<Device>, Vec<Device>)> }
pub struct Trial { pub back: bool, pub it: Result<raftmates_call::call::Rehearsal, String>, pub level: (f32, bool), _beat: Task<()> }
impl Calls { pub fn new(cx: &mut App) -> Calls { Calls { now: None, ring: None, unfold: false, known: HashSet::new(), pop: None, rain: cx.new(|_| Rain::default()), trial: None, devices: None } } }

pub fn of_room(be: &Be, room: Id) -> Option<&Calling> { be.e.calls.iter().find(|c| c.room == room) }
/// The people of a call, each once, in the order they came.
pub fn people(be: &Be, c: &Calling) -> Vec<(Arc<User>, Sits)> { c.who.iter().filter_map(|w| Some((be.s().users.get(&w.u)?.clone(), w.clone()))).collect() }
pub fn may_call(be: &Be, r: &Room) -> bool { r.archived_at.is_none() && !chat::is_notes(be.s(), r) }
fn sign(be: &Be, c: Cue) { if !be.prefs.voice.no_signs && let Some(n) = &be.calls.now { n.line.effect(cues::cue(c), cues::level(c)); } }

// ---- coming and going
pub fn join(be: &mut Be, room: Id, w: &mut Window, cx: &mut Context<Be>) {
    quiet_ring(be);
    crate::spaces::come(be, w, cx);
    if be.calls.now.as_ref().is_some_and(|n| n.room == room) { return be.go(Route::Room(room), w, cx); }
    if be.e.net != Net::Online { return be.bad(t("A call needs a connection to the group.", "Cần có kết nối tới nhóm mới gọi được."), cx); }
    if !be.s().rooms.get(&room).is_some_and(|r| may_call(be, r)) { return; }
    leave(be, true, cx);
    crate::spaces::hang_up(be, cx);
    stop_trial(be);
    let leg = token(9);
    let (tx, rx) = async_channel::unbounded();
    let alone = cfg!(test);
    let line = Arc::new(Call::join(Setup { own: alone, stun: if alone { vec![] } else { raftmates_call::net::STUN.map(String::from).to_vec() }, ..Setup::new(leg.clone()) }, be.prefs.voice.o.clone(), Arc::new(move |e| { let _ = tx.try_send(e); })));
    let hears = cx.spawn_in(w, async move |be, cx| while let Ok(e) = rx.recv().await {
        let mut l = vec![e];
        while let Ok(e) = rx.try_recv() { l.push(e); }
        if be.update_in(cx, |be, w, cx| heard(be, l, w, cx)).is_err() { break; }
    });
    let beats = cx.spawn_in(w, async move |be, cx| loop { cx.background_executor().timer(Duration::from_millis(80)).await; if be.update_in(cx, beat).is_err() { break; } });
    line.pass(be.e.pass == Some(true));
    let first = of_room(be, room).is_none();
    be.calls.now = Some(InCall {
        room, leg, line, mute: false, deaf: false, was_mute: false, hand: false, cam: (false, false), share: (None, false), mates: vec![], left: HashSet::new(), links: HashMap::new(), health: HashMap::new(), open: BTreeSet::new(), big: None, view: View::Half,
        speaking: BTreeSet::new(), spoke: HashMap::new(), seen_by: BTreeSet::new(), waits: HashMap::new(), no_mic: None, no_ear: None, sizes: RefCell::default(), born: Instant::now(), began: date::now(), touched: Instant::now(), shapes: HashMap::new(),
        called: first.then(Instant::now), beat: 0, fun_at: None, sent: vec![], _key: None, _tasks: vec![hears, beats],
    });
    hold_key(be);
    tell(be);
    sign(be, Cue::Join);
    be.go(Route::Room(room), w, cx);
    cx.notify();
}
/// `hush` when another call follows at once.
pub fn leave(be: &mut Be, hush: bool, cx: &mut Context<Be>) {
    let Some(n) = be.calls.now.take() else { return };
    be.calls.pop = None;
    if n.view == View::Full { be.calls.unfold = true; }
    be.e.rise();
    drop(n);
    if !hush && !be.prefs.voice.no_signs { sound::once(cues::cue(Cue::Leave), cues::level(Cue::Leave)); }
    cx.notify();
}
/// What I have on goes to the server, which tells the others.
fn tell(be: &mut Be) { if let Some(n) = &be.calls.now { let (r, l, f) = (n.room, n.leg.clone(), n.flags()); be.e.sit(r, &l, &f); } }

/// Another space comes to the front: the call goes on, but no longer fills the screen.
pub fn shrink(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) { be.calls.pop = None; if be.calls.now.as_ref().is_some_and(|n| n.view == View::Full) { set_view(be, View::Whole, w, cx); } }

/// The server's list has changed.
pub fn changed(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    if let Some(n) = &be.calls.now { n.line.pass(be.e.pass == Some(true)); }
    follow(be, cx);
    let me = be.me();
    let fresh: Vec<Calling> = be.e.calls.iter().filter(|c| !be.calls.known.contains(&(c.room, c.at))).cloned().collect();
    be.calls.known = be.e.calls.iter().map(|c| (c.room, c.at)).collect();
    // Answered elsewhere, or given up.
    if be.calls.ring.as_ref().is_some_and(|r| of_room(be, r.room).is_none_or(|c| c.who.iter().any(|x| Some(x.u) == me))) { quiet_ring(be); }
    for c in fresh {
        let new = date::now() - c.at < 40_000 && Some(c.by) != me && !c.who.iter().any(|x| Some(x.u) == me);
        let (Some(r), Some(who), true) = (be.s().rooms.get(&c.room).cloned(), be.s().users.get(&c.by).map(|u| u.name.to_string()), new) else { continue };
        if chat::level(be.s(), r.id) != Level::All { continue; }
        let away = !w.is_window_active();
        let far = !be.front;
        if r.kind == RoomKind::Dm {
            if away && !be.prefs.quiet { be.tell_system(r.id, t(format!("{who} is calling you"), format!("{who} đang gọi bạn")), t("Press to answer", "Bấm để trả lời").into(), w, cx); }
            ring(be, r.id, c.by, w, cx);
        } else {
            let title = chat::title(be.s(), &r);
            let words = t(format!("{who} started a call in {title}"), format!("{who} mở cuộc gọi ở {title}"));
            be.sound(sound::When::Chat);
            if away && !be.prefs.quiet { be.tell_system(r.id, words.clone(), t("Press to have a look", "Bấm để xem").into(), w, cx); }
            if far || be.route != Route::Room(r.id) { be.toast_open(words, r.id, cx); }
        }
    }
    cx.notify();
}
fn ring(be: &mut Be, room: Id, by: Id, w: &mut Window, cx: &mut Context<Be>) {
    if be.calls.now.is_none() && !be.prefs.mute && !crate::spaces::calling(be, cx) { sound::ring(Some(cues::cue(Cue::Ring)), cues::level(Cue::Ring)); }
    let beat = cx.spawn_in(w, async move |be, cx| { cx.background_executor().timer(Duration::from_secs(32)).await; let _ = be.update(cx, |be, cx| { quiet_ring(be); cx.notify(); }); });
    crate::field::RINGS.store(true, std::sync::atomic::Ordering::Relaxed);
    be.calls.ring = Some(Ring { room, by, since: Instant::now(), _beat: beat });
}
pub fn quiet_ring(be: &mut Be) { if be.calls.ring.take().is_some() { sound::ring(None, 0.); crate::field::RINGS.store(false, std::sync::atomic::Ordering::Relaxed); } }
pub fn refuse(be: &mut Be, cx: &mut Context<Be>) { if let Some(r) = &be.calls.ring { be.e.refuse(r.room); } quiet_ring(be); cx.notify(); }
pub fn refused(be: &mut Be, room: Id, user: Id, cx: &mut Context<Be>) {
    if Some(user) == be.me() { quiet_ring(be); return cx.notify(); }
    if be.calls.now.as_ref().is_some_and(|n| n.room == room && n.mates.len() < 2) && let Some(u) = be.s().users.get(&user) { let n = u.name.clone(); if let Some(x) = &mut be.calls.now { x.called = None; } be.say(t(format!("{n} can't come right now"), format!("{n} đang bận, chưa nghe được")), cx); }
}
pub fn unseated(be: &mut Be, room: Option<Id>, why: &str, cx: &mut Context<Be>) {
    if be.calls.now.is_none() || room.is_some_and(|r| be.calls.now.as_ref().is_some_and(|n| n.room != r)) { return; }
    leave(be, false, cx);
    be.say(match why { "moved" => t("The call goes on at your other computer.", "Cuộc gọi đã chuyển sang máy khác của bạn."), "full" => t("This call is full: twelve people at most.", "Cuộc gọi đã đủ 12 người."), _ => t("You can't be in this call any more.", "Bạn không còn ở trong cuộc gọi này được nữa.") }, cx);
}

/// Brings the people of my call in line with what the server says. Somebody only the server lost stays: we still hear each other.
fn follow(be: &mut Be, cx: &mut Context<Be>) {
    let online = be.e.net == Net::Online;
    let Some(n) = &mut be.calls.now else { return };
    let list = be.e.calls.iter().find(|c| c.room == n.room);
    if let Some(c) = list { n.began = c.at; }
    let list: Vec<Sits> = list.map_or(vec![], |c| c.who.clone());
    if online && !list.iter().any(|s| s.leg == n.leg) && n.born.elapsed() < Duration::from_secs(5) && list.is_empty() { return; }
    let was: BTreeSet<String> = n.mates.iter().map(|m| m.leg.clone()).collect();
    let live: BTreeSet<String> = n.mates.iter().filter(|m| m.has('s')).map(|m| m.leg.clone()).collect();
    let hands: BTreeSet<String> = n.mates.iter().filter(|m| m.has('h')).map(|m| m.leg.clone()).collect();
    let mut out: Vec<Mate> = list.iter().filter(|s| !n.left.contains(&s.leg)).map(|s| Mate { u: s.u, leg: s.leg.clone(), f: if s.leg == n.leg { n.flags() } else { s.f.clone() }, lost: None }).collect();
    n.left.retain(|l| list.iter().any(|s| s.leg == *l));
    for m in &n.mates {
        if out.iter().any(|x| x.leg == m.leg) || m.leg == n.leg { continue; }
        let linked = matches!(n.links.get(&m.leg), Some(l) if l.on());
        let since = m.lost.unwrap_or_else(Instant::now);
        // The same person on another leg is that person come back.
        if linked && (!online || since.elapsed() < Duration::from_secs(25)) && !out.iter().any(|x| x.u == m.u) { out.push(Mate { lost: online.then_some(since), ..m.clone() }); }
    }
    let new = out != n.mates;
    n.mates = out;
    n.line.members(n.mates.iter().map(|m| m.leg.clone()).chain([n.leg.clone()]).collect::<BTreeSet<_>>().into_iter().collect());
    for m in &n.mates { let (v, tv) = be.prefs.voice.heard.get(&m.u).copied().unwrap_or((1., 1.)); if !was.contains(&m.leg) { n.line.volume(&m.leg, v, tv); } }
    let is = |k: &String| n.mates.iter().any(|m| m.leg == *k);
    n.open.retain(|l| n.mates.iter().any(|m| m.leg == *l && m.has('s')));
    if n.big.as_ref().is_some_and(|(l, k)| *l != n.leg && !n.mates.iter().any(|m| m.leg == *l && (*k == Kind::Camera || m.has('s')))) { n.big = None; }
    n.links.retain(|l, _| is(l)); n.health.retain(|l, _| is(l)); n.waits.retain(|l, _| is(l)); n.seen_by.retain(is);
    if n.mates.len() > 1 { n.called = None; }
    let others = |l: &BTreeSet<String>, m: &Mate| m.leg != n.leg && !l.contains(&m.leg);
    let early = n.born.elapsed() < Duration::from_millis(1500);
    let cue = if early { None } else if n.mates.iter().any(|m| others(&was, m)) { Some(Cue::Join) } else if was.iter().any(|l| *l != n.leg && !is(l)) { Some(Cue::Leave) } else if n.mates.iter().any(|m| m.has('s') && others(&live, m)) { Some(Cue::Live) }
        else if n.mates.iter().any(|m| m.has('h') && others(&hands, m)) { Some(Cue::Hand) } else if live.iter().any(|l| *l != n.leg && n.mates.iter().any(|m| m.leg == *l && !m.has('s'))) { Some(Cue::Over) } else { None };
    if let Some(c) = cue { sign(be, c); }
    if new { cx.notify(); }
}
impl PartialEq for Mate { fn eq(&self, o: &Mate) -> bool { (self.u, &self.leg, &self.f, self.lost.is_some()) == (o.u, &o.leg, &o.f, o.lost.is_some()) } }

// ---- what the line says
fn heard(be: &mut Be, l: Vec<Event>, w: &mut Window, cx: &mut Context<Be>) {
    let (mut draw, mut film) = (false, false);
    for e in l {
        let Some(n) = &mut be.calls.now else { return };
        match e {
            Event::Signal { to, d } => { be.e.signal(&to, &d); continue; }
            Event::Pass(d) => { be.e.pass(d); continue; }
            Event::Picture { leg, kind } => {
                let Some((_, p)) = n.line.picture(&leg, kind) else { continue };
                let k = (leg, kind);
                if n.shapes.get(&k) != Some(&(p.w, p.h)) { n.shapes.insert(k, (p.w, p.h)); draw = true; }
                film = true;
                continue;
            }
            Event::Health { leg, ms, loss, up, down } => { n.health.insert(leg, (ms, loss, up, down)); continue; }
            Event::Link { leg, link } => { if link.on() { n.waits.remove(&leg); } else { n.waits.entry(leg.clone()).or_insert_with(Instant::now); } n.links.insert(leg, link); }
            Event::Watched { leg, screen, .. } => { if screen { n.seen_by.insert(leg); } else { n.seen_by.remove(&leg); } }
            Event::Bye { leg } => { n.left.insert(leg); follow(be, cx); }
            Event::Strict => {}
            Event::App { leg, d } => told(be, &leg, &d, cx),
            Event::Mic { ok, why } => n.no_mic = (!ok).then_some(why),
            Event::Speaker { ok, why } => n.no_ear = (!ok).then_some(why),
            Event::Showing { kind, on, why } => showing(be, kind, on, &why, cx),
        }
        draw = true;
    }
    if draw { cx.notify(); } else if film { w.show_films(); }
}
fn showing(be: &mut Be, kind: Kind, on: bool, why: &str, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    let was = match kind { Kind::Screen => std::mem::replace(&mut n.share.1, on), Kind::Camera => std::mem::replace(&mut n.cam.1, on) };
    if !on {
        n.shapes.remove(&(n.leg.clone(), kind));
        match kind { Kind::Screen => { n.share.0 = None; n.seen_by.clear(); } Kind::Camera => n.cam.0 = false }
        if n.big == Some((n.leg.clone(), kind)) { n.big = None; }
    }
    if was != on {
        tell(be);
        follow(be, cx);
        if kind == Kind::Screen { sign(be, if on { Cue::Live } else { Cue::Over }); }
    }
    let say = match (kind, why) {
        (_, "" | "cancelled") => return,
        (Kind::Screen, "closed") => t("The shared window was closed, so sharing has stopped.", "Cửa sổ đang share đã đóng nên đã ngừng share.").to_string(),
        (Kind::Screen, _) => t(format!("The screen can't be shared: {why}"), format!("Không share được màn hình: {why}")),
        (Kind::Camera, _) => no_camera(why),
    };
    be.bad(say, cx);
}
fn no_camera(why: &str) -> String {
    match why {
        "privacy" => t("Windows keeps apps from the camera. Allow it in Settings > Privacy > Camera.", "Windows đang chặn app dùng camera. Bật lại ở Cài đặt > Quyền riêng tư > Camera.").into(),
        "busy" => t("Another program uses the camera right now.", "Camera đang được một chương trình khác dùng.").into(),
        "no camera" => t("No camera was found.", "Không tìm thấy camera nào.").into(),
        _ => t(format!("The camera doesn't work: {why}"), format!("Camera không chạy được: {why}")),
    }
}
pub fn no_mic(why: &str) -> String { if why == "privacy" { t("Windows keeps apps from the microphone. Allow it in Settings > Privacy > Microphone.", "Windows đang chặn app dùng micro. Bật lại ở Cài đặt > Quyền riêng tư > Micro.").into() } else { t("No microphone was found. You can still listen.", "Không thấy micro nào. Bạn vẫn nghe được mọi người.").into() } }

/// An emoji or a sound from somebody.
fn told(be: &mut Be, leg: &str, d: &Value, cx: &mut Context<Be>) {
    if let Some(e) = d["e"].as_str().filter(|e| e.len() < 64) { fly(be, leg, e, cx); }
    if let Some((k, (sign, _))) = d["s"].as_str().and_then(|k| Some((k, cues::fun_name(k)?))) {
        fly(be, leg, sign, cx);
        if !be.prefs.voice.no_fun && let (Some(n), Some(x)) = (&be.calls.now, cues::fun(k)) { n.line.effect(x, 0.5); }
    }
}
fn fly(be: &mut Be, leg: &str, e: &str, cx: &mut Context<Be>) {
    let at = crate::ui::spot_of(&format!("mate-{leg}")).or_else(|| crate::ui::spot_of("stage"));
    let name = be.calls.now.as_ref().and_then(|n| if n.leg == leg { be.me() } else { n.mate(leg).map(|m| m.u) }).and_then(|u| be.s().users.get(&u)).map(|u| u.name.to_string());
    if let Some(b) = at { be.calls.rain.update(cx, |r, cx| r.fall(e, name, b, cx)); }
}
pub fn react(be: &mut Be, e: &str, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    // As many as fingers can press, but no flood.
    n.sent.retain(|t| t.elapsed() < Duration::from_secs(1));
    if n.sent.len() >= 10 { return; }
    n.sent.push(Instant::now());
    n.line.say(json!({"e": e}));
    let leg = n.leg.clone();
    fly(be, &leg, e, cx);
}
pub fn play(be: &mut Be, key: &str, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    if n.fun_at.is_some_and(|t| t.elapsed() < Duration::from_millis(700)) { return; }
    n.fun_at = Some(Instant::now());
    n.line.say(json!({"s": key}));
    let leg = n.leg.clone();
    told(be, &leg, &json!({"s": key}), cx);
}

/// Twelve times a second: who speaks, what is looked at, who is really gone.
fn beat(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    look(be, w);
    let Some(n) = &mut be.calls.now else { return };
    n.beat += 1;
    let mut draw = false;
    for (l, x) in n.line.loud() { if x > 0.03 { n.spoke.insert(l, Instant::now()); } }
    let now: BTreeSet<String> = n.spoke.iter().filter(|s| s.1.elapsed() < Duration::from_millis(320)).map(|s| s.0.clone()).collect();
    if now != n.speaking { n.speaking = now; draw = true; }
    // The clock, and the numbers beside it.
    if n.beat.is_multiple_of(12) { draw = true; }
    if n.view == View::Full { let q = n.touched.elapsed(); draw |= (2800..2960).contains(&q.as_millis()); }
    let again = n.mates.iter().any(|m| m.lost.is_some());
    if let Some(s) = n.called {
        if s.elapsed() > Duration::from_secs(32) { n.called = None; }
        else if n.beat % 44 == 14 && n.mates.len() < 2 && be.s().rooms.get(&be.calls.now.as_ref().map_or(Id::WS, |n| n.room)).is_some_and(|r| r.kind == RoomKind::Dm) { sign(be, Cue::Calling); }
    }
    if again { follow(be, cx); }
    if draw { cx.notify(); }
}
/// Asks everybody for just those pictures that stand on the screen, no higher than they stand there.
fn look(be: &Be, w: &Window) {
    let Some(n) = &be.calls.now else { return };
    let here = be.front && be.route == Route::Room(n.room);
    let sizes = n.sizes.borrow();
    let small = |l: &str, k: Kind| { let h = sizes.get(&(l.to_string(), k)).copied().unwrap_or(360) as f32 * w.scale_factor(); [180u32, 270, 360, 540, 720, 1080].into_iter().find(|x| *x as f32 >= h * 0.9).unwrap_or(0) };
    for m in &n.mates {
        if m.leg == n.leg { continue; }
        let s = m.has('s') && n.open.contains(&m.leg) && (here || be.front && floating(be).is_some_and(|f| f == (m.leg.clone(), Kind::Screen)));
        let c = m.has('c') && here && sizes.contains_key(&(m.leg.clone(), Kind::Camera));
        let h = if s { small(&m.leg, Kind::Screen) } else { small(&m.leg, Kind::Camera) };
        n.line.watch(&m.leg, s, c, if s && c { h.max(small(&m.leg, Kind::Camera)) } else { h });
    }
}
/// The screen that goes along in a corner while I am elsewhere in the app.
pub fn floating(be: &Be) -> Option<(String, Kind)> {
    let n = be.calls.now.as_ref().filter(|n| be.route != Route::Room(n.room))?;
    n.big.clone().filter(|(l, k)| *k == Kind::Screen && n.open.contains(l)).or_else(|| n.open.iter().next().map(|l| (l.clone(), Kind::Screen)))
}

// ---- buttons
pub fn mute(be: &mut Be, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    if n.deaf { n.was_mute = false; return deafen(be, cx); }
    n.mute = !n.mute;
    n.line.mute(n.mute);
    let c = if n.mute { Cue::Mute } else { Cue::Unmute };
    sign(be, c); tell(be); follow(be, cx); cx.notify();
}
/// Whoever doesn't listen isn't heard either, as nobody could answer them.
pub fn deafen(be: &mut Be, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    n.deaf = !n.deaf;
    if n.deaf { n.was_mute = n.mute; n.mute = true; } else { n.mute = n.was_mute; }
    let (d, m) = (n.deaf, n.mute);
    if d { sign(be, Cue::Mute); }
    if let Some(n) = &be.calls.now { n.line.deafen(d); n.line.mute(m); }
    if !d { sign(be, Cue::Unmute); }
    tell(be); follow(be, cx); cx.notify();
}
pub fn hand(be: &mut Be, cx: &mut Context<Be>) { let Some(n) = &mut be.calls.now else { return }; n.hand = !n.hand; if n.hand { let l = n.leg.clone(); sign(be, Cue::Hand); fly(be, &l, "✋", cx); } tell(be); follow(be, cx); cx.notify(); }
pub fn camera(be: &mut Be, cx: &mut Context<Be>) { let Some(n) = &mut be.calls.now else { return }; n.cam.0 = !n.cam.0; let (l, on) = (n.line.clone(), n.cam.0); l.camera(on); cx.notify(); }
pub fn share(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    if n.share.0.is_some() { let l = n.line.clone(); return l.share(None); }
    pick_screen(be, w, cx);
}
/// Something else in place of what is shown now.
pub fn share_other(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) { if be.calls.now.is_some() { pick_screen(be, w, cx); } }
pub fn share_of(v: &Voice, source: &screen::Source) -> Share {
    // Whoever shows one program lets only that one be heard, not the music beside it.
    let program = source.pid.filter(|_| source.what == screen::What::Window).map(|pid| raftmates_call::device::Program { pid, name: source.app.clone() });
    Share { source: source.id.clone(), fps: v.fps, height: v.height, smooth: v.smooth, sound: v.sound, program }
}
pub fn start_share(be: &mut Be, source: &screen::Source, cx: &mut Context<Be>) {
    let s = share_of(&be.prefs.voice, source);
    let Some(n) = &mut be.calls.now else { return };
    n.share = (Some(s.clone()), false);
    n.line.share(Some(s));
    cx.notify();
}
/// Looks at somebody's screen, or stops.
pub fn open_screen(be: &mut Be, leg: &str, on: bool, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    if on { n.open.insert(leg.into()); n.big = Some((leg.into(), Kind::Screen)); } else { n.open.remove(leg); n.shapes.remove(&(leg.to_string(), Kind::Screen)); if n.big.as_ref().is_some_and(|b| b.0 == leg && b.1 == Kind::Screen) { n.big = None; } }
    cx.notify();
}
/// What opens over a call takes the keys, and hands them back when it closes.
pub fn pop(be: &mut Be, p: Pop, at: SharedString, w: &mut Window, cx: &mut Context<Be>) { be.calls.pop = Some((p, at)); w.focus(&be.focus.clone(), cx); cx.notify(); }
pub fn unpop(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) { be.calls.pop = None; let f = be.rests(cx); w.focus(&f, cx); cx.notify(); }
pub fn set_view(be: &mut Be, v: View, w: &mut Window, cx: &mut Context<Be>) {
    let Some(n) = &mut be.calls.now else { return };
    if (n.view == View::Full) != (v == View::Full) && w.is_fullscreen() != (v == View::Full) { w.toggle_fullscreen(); }
    n.view = v; n.touched = Instant::now();
    // The line to write in is away while the call fills the page, and keys must still find somebody.
    let f = be.rests(cx); w.focus(&f, cx);
    cx.notify();
}
pub fn volume(be: &mut Be, leg: &str, u: Id, voice: Option<f32>, tv: Option<f32>, cx: &mut Context<Be>) {
    let x = be.prefs.voice.heard.entry(u).or_insert((1., 1.));
    if let Some(v) = voice { x.0 = v; }
    if let Some(v) = tv { x.1 = v; }
    let x = *x;
    if x == (1., 1.) { be.prefs.voice.heard.remove(&u); }
    if let Some(n) = &be.calls.now { n.line.volume(leg, x.0, x.1); }
    cx.notify();
}
/// Takes over what was changed in the settings.
pub fn apply(be: &mut Be, cx: &mut Context<Be>) {
    let o = be.prefs.voice.o.clone();
    if let Some(n) = &be.calls.now { n.line.set(o.clone()); }
    if let Some(Trial { it: Ok(r), .. }) = &be.calls.trial { r.set(&o); }
    hold_key(be);
    be.save_prefs();
    cx.notify();
}
fn hold_key(be: &mut Be) {
    let (push, key) = (be.prefs.voice.o.mic.push, be.prefs.voice.key.clone());
    let Some(n) = &mut be.calls.now else { return };
    n._key = None;
    n.line.hold(false);
    if push && !cfg!(test) { let l = Arc::downgrade(&n.line); n._key = keys::watch(&key, move |on| if let Some(l) = l.upgrade() { l.hold(on); }); }
}
/// The key to speak, as this window hears it. The only way where the system hides the keys of other windows.
pub fn spoken_key(be: &Be, key: &str, down: bool) { if be.prefs.voice.o.mic.push && be.prefs.voice.key == key && let Some(n) = be.calls.now.as_ref().filter(|n| n._key.is_none()) { n.line.hold(down); } }
/// Keys that work wherever I am while I am in a call.
/// The keys that mean a call, whatever is on the screen.
pub fn takes(be: &Be, name: &str) -> bool { be.calls.ring.is_some() && ["ctrl-shift-enter", "ctrl-shift-backspace"].contains(&name) || be.calls.now.is_some() && ["ctrl-shift-m", "ctrl-shift-d", "ctrl-shift-s", "ctrl-shift-v", "ctrl-shift-h", "ctrl-shift-e", "f11"].contains(&name) }
pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    if be.calls.pop.is_some() && name == "escape" { unpop(be, w, cx); return true; }
    if be.calls.ring.is_some() { match name { "ctrl-shift-enter" => { let r = be.calls.ring.as_ref().map(|r| r.room); if let Some(r) = r { join(be, r, w, cx); } return true; } "ctrl-shift-backspace" => { refuse(be, cx); return true; } _ => {} } }
    let Some(n) = &be.calls.now else { return false };
    match name {
        "ctrl-shift-m" => mute(be, cx), "ctrl-shift-d" => deafen(be, cx), "ctrl-shift-s" => share(be, w, cx), "ctrl-shift-v" => camera(be, cx), "ctrl-shift-h" => hand(be, cx),
        "ctrl-shift-e" => leave(be, false, cx),
        "f11" => { crate::spaces::come(be, w, cx); let v = if n.view == View::Full { View::Whole } else { View::Full }; let r = n.room; be.go(Route::Room(r), w, cx); set_view(be, v, w, cx); }
        "escape" if n.view == View::Full => set_view(be, View::Whole, w, cx),
        _ => return false,
    }
    true
}

// ---- choosing what to share
pub struct Choice { pub src: screen::Source, pub pic: Option<Arc<RenderImage>>, pub badge: Option<Arc<RenderImage>> }
impl Choice {
    fn new(src: screen::Source) -> Choice {
        let badge = src.badge.as_ref().and_then(|b| Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(b.size as u32, b.size as u32, b.data.clone())?)]))));
        Choice { src, pic: None, badge }
    }
}
pub struct Sharing { pub list: Vec<Choice>, pub at: Option<String>, _task: Task<()> }
impl Sharing {
    /// What is open now. Everything keeps its place, so nothing jumps away under the pointer.
    fn put(&mut self, l: Vec<screen::Source>) {
        self.list.retain(|c| l.iter().any(|s| s.id == c.src.id));
        for s in l { match self.list.iter_mut().find(|c| c.src.id == s.id) { Some(c) => { if c.src.badge != s.badge { *c = Choice { pic: c.pic.take(), ..Choice::new(s) }; } else { c.src = s; } } None => self.list.push(Choice::new(s)) } }
        // Programs first: one of them is what is shown most, and it gives away less than the whole screen.
        self.list.sort_by_key(|c| c.src.what != screen::What::Window);
        if !self.list.iter().any(|c| Some(&c.src.id) == self.at.as_ref()) { self.at = self.list.first().map(|c| c.src.id.clone()); }
    }
    pub fn step(&mut self, by: isize) {
        let i = self.list.iter().position(|c| Some(&c.src.id) == self.at.as_ref()).unwrap_or(0) as isize;
        self.at = self.list.get((i + by).clamp(0, self.list.len().max(1) as isize - 1) as usize).map(|c| c.src.id.clone());
    }
    pub fn chosen(&self) -> Option<&screen::Source> { self.list.iter().map(|c| &c.src).find(|s| Some(&s.id) == self.at.as_ref()) }
    #[cfg(test)]
    pub fn of(l: Vec<screen::Source>) -> Sharing { let mut s = Sharing { list: vec![], at: None, _task: Task::ready(()) }; s.put(l); s }
}
fn pick_screen(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    crate::spaces::come(be, w, cx);
    enum Seen { List(Vec<screen::Source>), Pic(String, RenderImage) }
    let (tx, rx) = async_channel::unbounded();
    // Looks again while the list is open, for what was opened or closed meanwhile. A picture of each window takes a moment, so they come one after another.
    let _ = std::thread::Builder::new().name("glance".into()).spawn(move || loop {
        let l = screen::sources();
        let ids: Vec<String> = l.iter().filter(|s| !s.asks()).map(|s| s.id.clone()).collect();
        let still = ids.is_empty() && !l.is_empty();
        if tx.try_send(Seen::List(l)).is_err() { return; }
        for id in ids { if let Some((w, h, d)) = screen::glance(&id) && let Some(i) = small(w, h, d) && tx.try_send(Seen::Pic(id, i)).is_err() { return; } }
        if still { return; }
        std::thread::sleep(Duration::from_millis(1500));
    });
    let task = cx.spawn_in(w, async move |be, cx| while let Ok(x) = rx.recv().await {
        let done = be.update_in(cx, |be, w, cx| if let Some(Dialog::Share(s)) = &mut be.dialog {
            match x {
                Seen::List(l) => s.put(l),
                Seen::Pic(id, i) => if let Some(c) = s.list.iter_mut().find(|c| c.src.id == id) && let Some(old) = c.pic.replace(Arc::new(i)) { cx.drop_image(old, Some(w)); },
            }
            cx.notify();
        });
        if done.is_err() { break; }
    });
    be.show(Dialog::Share(Sharing { list: vec![], at: None, _task: task }), cx);
    let f = be.focus.clone(); w.focus(&f, cx);
}
/// A picture of a screen, small enough for a card.
fn small(w: usize, h: usize, d: Vec<u8>) -> Option<RenderImage> {
    let (tw, th) = raftmates_call::yuv::fit(w, h, 270);
    let mut out = vec![];
    if (tw, th) == (w, h) { out = d; } else { raftmates_call::yuv::shrink(&d, w * 4, w, h, tw, th, &mut out); }
    for p in out.chunks_exact_mut(4) { p[3] = 255; }
    // The pictures of the window library are blue first, too.
    Some(RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(tw as u32, th as u32, out)?)]))
}

// ---- microphones, loudspeakers, cameras
pub fn find_devices(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    if cfg!(test) { be.calls.devices = Some((vec![], vec![], vec![])); return; }
    let (tx, rx) = async_channel::bounded(1);
    let _ = std::thread::Builder::new().name("devices".into()).spawn(move || { let _ = tx.try_send((device::list(true), device::list(false), raftmates_call::camera::list())); });
    cx.spawn_in(w, async move |be, cx| if let Ok(l) = rx.recv().await { let _ = be.update(cx, |be, cx| { be.calls.devices = Some(l); cx.notify(); }); }).detach();
}
pub fn sound_menu(be: &mut Be, at: Spot, w: &mut Window, cx: &mut Context<Be>) {
    find_devices(be, w, cx);
    menu::open(be, at, None, std::rc::Rc::new(|be, _| {
        let o = &be.prefs.voice.o;
        let one = |i: Icon, id: &str, name: &str, on: bool, mic: bool| { let id = id.to_string(); icon_item(i, name, move |be, _, cx| { if mic { be.prefs.voice.o.input = id.clone(); } else { be.prefs.voice.o.output = id.clone(); } apply(be, cx); }).on(on) };
        let mut v: Vec<Item> = vec![];
        for (mic, title, i, now) in [(true, t("Microphone", "Micro"), Icon::MICROPHONE, &o.input), (false, t("Loudspeaker", "Loa"), Icon::SPEAKER_HIGH, &o.output)] {
            v.push(head(title));
            v.push(one(i, "", t("What the system uses", "Theo hệ thống"), now.is_empty(), mic));
            if let Some(d) = &be.calls.devices { for d in if mic { &d.0 } else { &d.1 } { v.push(one(i, &d.id, &d.name, *now == d.id, mic)); } }
        }
        v.push(Item { head: false, ..head("") });
        v.push(icon_item(Icon::GEAR_SIX, t("Voice settings", "Cài đặt gọi thoại"), |be, w, cx| be.go(Route::Settings(Tab::Voice), w, cx)));
        v
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.wide = 320.; }
}
pub fn camera_menu(be: &mut Be, at: Spot, w: &mut Window, cx: &mut Context<Be>) {
    find_devices(be, w, cx);
    menu::open(be, at, None, std::rc::Rc::new(|be, _| {
        let now = &be.prefs.voice.o.camera;
        let l = be.calls.devices.as_ref().map_or(&[][..], |d| &d.2);
        let mut v = vec![head("Camera")];
        for (n, d) in l.iter().enumerate() { let id = d.id.clone(); v.push(icon_item(Icon::VIDEO_CAMERA, &d.name, move |be, _, cx| { be.prefs.voice.o.camera = id.clone(); apply(be, cx); if let Some(n) = &be.calls.now && n.cam.0 { n.line.camera(true); } }).on(*now == d.id || now.is_empty() && n == 0)); }
        if l.is_empty() { v.push(icon_item(Icon::VIDEO_CAMERA_SLASH, t("No camera was found", "Không tìm thấy camera nào"), |_, _, _| {})); }
        v
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.wide = 280.; }
}
/// Tries the microphone in the settings, with my own voice coming back if I want.
pub fn trial(be: &mut Be, back: bool, w: &mut Window, cx: &mut Context<Be>) {
    stop_trial(be);
    let it = raftmates_call::call::Rehearsal::new(&be.prefs.voice.o, back);
    let beat = cx.spawn_in(w, async move |be, cx| loop {
        cx.background_executor().timer(Duration::from_millis(50)).await;
        if !be.update(cx, |be, cx| { let here = matches!(be.route, Route::Settings(Tab::Voice)); if !here { be.calls.trial = None; } if let Some(Trial { it: Ok(r), level, .. }) = &mut be.calls.trial { *level = r.level(); cx.notify(); } here }).unwrap_or(false) { break; }
    });
    be.calls.trial = Some(Trial { back, it, level: (0., false), _beat: beat });
    cx.notify();
}
pub fn stop_trial(be: &mut Be) { be.calls.trial = None; }

// ---- emoji that rise over everything
#[derive(Default)]
pub struct Rain { list: Vec<Fly> }
struct Fly { what: SharedString, name: Option<SharedString>, x: f32, y: f32, high: f32, seed: f32, born: Instant }
const FLIGHT: f32 = 2.6;
impl Rain {
    fn fall(&mut self, what: &str, name: Option<String>, from: Bounds<Pixels>, cx: &mut Context<Self>) {
        let n = self.list.len() as f32 + date::now() as f32 % 97.;
        let seed = (n * 0.618_034).fract();
        self.list.retain(|f| f.born.elapsed().as_secs_f32() < FLIGHT);
        if self.list.len() >= 48 { self.list.remove(0); }
        let wide = f32::from(from.size.width);
        self.list.push(Fly { what: what.to_string().into(), name: name.map(|n| n.split_whitespace().next_back().unwrap_or("").to_string().into()), x: f32::from(from.left()) + wide * (0.2 + 0.6 * seed), y: f32::from(from.bottom()) - 34., high: f32::from(from.size.height).clamp(150., 430.), seed, born: Instant::now() });
        cx.notify();
    }
    #[cfg(test)]
    pub fn count(&self) -> usize { self.list.len() }
}
impl Render for Rain {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.list.retain(|f| f.born.elapsed().as_secs_f32() < FLIGHT);
        if !self.list.is_empty() { w.request_animation_frame(); }
        div().size_full().relative().children(self.list.iter().map(|f| {
            let q = f.born.elapsed().as_secs_f32() / FLIGHT;
            let up = crate::theme::out(q * 0.92);
            let sway = if calm() { 0. } else { (q * 7. + f.seed * 6.3).sin() * 13. * (1. - q * 0.4) };
            let size = 40. * crate::theme::back((q * 7.).min(1.)).max(0.05) * (1. + 0.25 * f.seed);
            let clear = ((1. - q) * 3.2).min(1.);
            div().absolute().left(px(f.x + sway - 45.)).top(px(f.y - f.high * up - size)).w(px(90.)).flex().flex_col().items_center().opacity(clear).child(crate::emoji::glyph(&f.what, size))
                .when_some(f.name.clone(), |d, n| d.child(div().mt(px(3.)).px(px(7.)).rounded_full().bg(rgba(0x06100fff).opacity(0.72)).text_color(white()).text_size(px(10.5)).line_height(px(16.)).child(n)))
        }))
    }
}
