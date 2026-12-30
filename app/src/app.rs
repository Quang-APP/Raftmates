//! The state behind the window: where I am, what is open over it, and how keys and news are handled.

use std::{collections::{BTreeMap, HashSet}, path::PathBuf, rc::Rc, time::{Duration, Instant}};

use raftmates_core::{act::{self, Step}, engine::{Engine, Event, Net, Notice, Phase}, io, query, *};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{auth::Door, create::Draft, dialogs::Dialog, field::*, issue::Page, issues::ListState, media::Media, menu::Menu, raft::{Fx, Raft}, settings::Settings, sound::{self, When}, theme::*, ui::*};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Route { Home, Inbox, All, View(Id), Trash, Cycles, Cycle(Id), Projects, Project(Id), Issue(Id), Docs, Page(Id), Chat, Room(Id), Settings(Tab) }
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Tab { Me, App, Voice, People, Labels, Emoji, Steps, Templates, Group, Agents, Tools, Storage, Backup }

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Prefs {
    pub en: bool,
    /// 0 follows the system, 1 light, 2 dark.
    pub theme: u8,
    /// The colours, and the sea behind the raft: see theme.rs.
    pub look: u8,
    pub scene: u8,
    pub calm: bool,
    pub quiet: bool,
    /// No sounds at all, how loud they are (0 the middle, 1 soft, 2 loud), and which one for what: see sound.rs.
    pub mute: bool,
    pub volume: u8,
    pub sounds: BTreeMap<String, String>,
    pub slim: bool,
    /// The app opens at once, without the raft sailing in.
    pub no_splash: bool,
    /// Pages as wide as the window, but for a margin.
    pub wide: bool,
    pub server: String,
    pub size: Option<(f32, f32, f32, f32, bool)>,
    pub lists: BTreeMap<String, ViewConfig>,
    pub shut: HashSet<String>,
    /// The tab each project was left on.
    pub tabs: BTreeMap<Id, crate::projects::Tab>,
    /// What of an issue's activity is shown: 0 all, 1 comments, 2 changes. And whether the newest stands on top.
    pub story: u8,
    pub story_new: bool,
    /// Talks I folded (true) or opened (false) myself.
    pub talks: BTreeMap<Id, bool>,
    /// When I last looked at an issue, so that what came since can be marked.
    pub visits: BTreeMap<Id, i64>,
    pub recent: Vec<Id>,
    pub draft: Option<Value>,
    pub texts: BTreeMap<String, String>,
    pub again: bool,
    pub tried_scheme: bool,
    /// The emoji used last, and the skin colour chosen for hands and people: 0 is yellow.
    pub emoji: Vec<String>,
    pub tone: u8,
    /// The buttons for bold and the like stand under the field of a chat.
    pub pens: bool,
    /// Links: 0 with large cards, 1 with small ones, 2 with none.
    pub links: u8,
    /// How the next things on a canvas will look.
    pub draw: crate::board::Style,
    pub voice: crate::calls::Voice,
    /// The space in front last time. Nothing: the first one.
    pub space: String,
}
impl Prefs {
    /// Preserve device preferences in recovery, never a duplicate of account data or drafts.
    pub fn recovery(&self) -> Self {
        let mut p = self.clone();
        (p.lists, p.shut, p.tabs, p.talks, p.visits, p.recent, p.draft, p.texts, p.emoji) = Default::default();
        p.voice.heard.clear();
        p.server.clear();
        p.space.clear();
        p.tried_scheme = false;
        p
    }
    /// Takes over what is the same in every space. What belongs to one stays.
    pub fn share(&mut self, from: &Prefs) {
        let mut n = from.clone();
        macro_rules! own { ($($f:ident),+) => { $(n.$f = std::mem::take(&mut self.$f);)+ } }
        own!(lists, shut, tabs, talks, visits, recent, draft, texts, emoji);
        *self = n;
    }
}
/// Which space a `Be` stands for, and whether it is the one in the window.
pub struct Mooring { pub space: String, pub home: bool, pub front: bool }
/// A place I was at, as I left it: the tab, how far I had scrolled, what was selected.
struct Stop { route: Route, tab: crate::projects::Tab, scroll: ScrollHandle, list: ListState }
pub struct Toast { pub id: u64, pub text: String, pub bad: bool, pub undo: bool, pub born: Instant, pub open: Option<Id>, /// The comment it is about.
    pub at: Option<Id>, /// The space it comes from, when that is not this one.
    pub space: Option<String> }

pub struct Be {
    pub e: Engine,
    /// Which space this is: its id, whether my account is there, and whether it is the one in the window.
    pub space: String,
    pub home: bool,
    pub front: bool,
    pub own: Option<EntityId>,
    pub prefs: Prefs,
    pub focus: FocusHandle,
    pub route: Route,
    back: Vec<Stop>,
    ahead: Vec<Stop>,
    pub menus: Vec<Menu>,
    pub picker: Option<crate::emoji::Picker>,
    pub cards: link::Cards,
    pub dialog: Option<Dialog>,
    pub draft: Option<Draft>,
    pub toasts: Vec<Toast>,
    pub list: ListState,
    pub page: Option<Page>,
    /// The document on the screen.
    pub paper: Option<crate::doc::Paper>,
    /// The room on the screen.
    pub talk: Option<crate::chat::Talk>,
    pub door: Option<Door>,
    pub settings: Settings,
    pub media: Media,
    pub inbox_all: bool,
    pub kept: HashSet<Id>,
    pub scroll: ScrollHandle,
    pub side_scroll: ScrollHandle,
    pub raft: Entity<Raft>,
    pub fx: Entity<Fx>,
    pub calls: crate::calls::Calls,
    /// What the mouse pulls along: a slider.
    pub pull: Option<crate::stage::Pull>,
    /// The first of two keys, like `g`.
    pub lead: Option<(String, Instant)>,
    pub down_since: Option<Instant>,
    pub newer: Option<crate::system::Newer>,
    pub got: Option<PathBuf>,
    /// A link waiting for the first data.
    pub wait: Option<io::Way>,
    pub text_cursor: Option<Entity<Field>>,
    toast_n: u64,
    pub drop_over: bool,
    pub closing: bool,
    /// The first scene is over, see splash.rs. `replay` asks for it once more.
    pub landed: bool,
    pub replay: bool,
    pub ghost: Option<crate::issues::Drop>,
    pub tab: crate::projects::Tab,
    pub notes_new: HashSet<Id>,
}

impl Be {
    pub fn new(e: Engine, rx: async_channel::Receiver<Event>, prefs: Prefs, seat: Mooring, window: &mut Window, cx: &mut Context<Be>) -> Be {
        let (raft, fx) = (cx.new(|_| Raft::default()), cx.new(|_| Fx::default()));
        cx.spawn_in(window, async move |be, cx| while let Ok(ev) = rx.recv().await {
            // Everything that is already there in one go, so a busy moment is drawn once.
            let mut evs = vec![ev];
            while let Ok(e) = rx.try_recv() { evs.push(e); }
            if be.update_in(cx, |be, w, cx| { if !be.front { crate::spaces::catch_up(be); } be.behind(w, cx, |be, w, cx| for e in evs { be.event(e, w, cx); }) }).is_err() { break; }
        }).detach();
        let cards = link::Cards::load(e.dir());
        let mut be = Be {
            e, space: seat.space, home: seat.home, front: seat.front, own: Some(cx.entity_id()), prefs, focus: cx.focus_handle(), route: Route::Home, back: vec![], ahead: vec![], menus: vec![], picker: None, cards, dialog: None, draft: None, toasts: vec![], list: ListState::default(), page: None, paper: None, talk: None, door: None, settings: Settings::default(), media: Media::default(), inbox_all: false,
            kept: HashSet::new(), scroll: ScrollHandle::new(), side_scroll: ScrollHandle::new(), raft, fx, calls: crate::calls::Calls::new(cx), pull: None, lead: None, down_since: None, newer: None, got: None, wait: None, text_cursor: None, toast_n: 0, drop_over: false, closing: false, landed: true, replay: false, ghost: None, tab: crate::projects::Tab::Overview, notes_new: HashSet::new(),
        };
        be.e.start();
        if be.front { window.focus(&be.focus, cx); }
        if be.e.phase == Phase::Out { be.behind(window, cx, |be, w, cx| be.to_door(w, cx)); }
        be
    }
    pub fn s(&self) -> &raftmates_core::store::Store { &self.e.store }
    pub fn me(&self) -> Option<Id> { self.e.store.me }
    pub fn can(&self) -> bool { self.e.store.can_edit() }
    pub fn admin(&self) -> bool { self.e.store.is_admin() }
    pub fn save_prefs(&self) { crate::spaces::keep(self); }
    /// The id of the group on its server.
    pub fn sid(&self) -> &str { if self.home { io::split(self.e.url()).1 } else { &self.space } }
    /// The name of the group.
    pub fn title(&self) -> String { self.s().ws().map_or("Raftmates".into(), |w| w.name.to_string()) }
    /// How many talks and notes wait for me.
    pub fn unread(&self) -> usize { let me = self.me(); chat::waiting(self.s()) + self.s().notes.values().filter(|n| n.kind != NoteKind::Chat && n.read_at.is_none() && Some(n.user_id) == me).count() }

    // ---- being one of several
    /// Whether I am looking at this.
    pub fn seen(&self, w: &Window) -> bool { self.front && w.is_window_active() }
    /// Does something without taking the keys away from the space in front.
    pub fn behind<R>(&mut self, w: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Be, &mut Window, &mut Context<Be>) -> R) -> R {
        if self.front { return f(self, w, cx); }
        let was = w.focused(cx);
        let r = f(self, w, cx);
        if !self.front && w.focused(cx) != was { match was { Some(h) => w.focus(&h, cx), None => w.blur(cx) } }
        r
    }
    fn to_door(&mut self, w: &mut Window, cx: &mut Context<Self>) { let u = self.prefs.server.clone(); self.door = Some(if self.home { Door::sign_in(&u, w, cx) } else { Door::away(self.title(), cx) }); }
    /// The old password is wanted here.
    pub fn bolt(&mut self, w: &mut Window, cx: &mut Context<Self>) { let n = self.title(); self.behind(w, cx, |be, w, cx| be.door = Some(Door::locked(n, w, cx))); }
    /// Another space takes the window.
    pub fn step_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        crate::shell::disarm_grip();
        crate::calls::stop_trial(self);
        crate::calls::shrink(self, w, cx);
        self.menus.clear(); self.picker = None; self.pull = None; self.lead = None; self.drop_over = false;
        crate::chat::front(self, false, w, cx);
        self.e.at(None, false);
        self.save_prefs();
        self.front = false;
        cx.notify();
    }
    pub fn step_up(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        crate::spaces::catch_up(self);
        self.front = true;
        self.prefs.space = if self.home { String::new() } else { self.space.clone() };
        self.save_prefs();
        if let Route::Issue(i) | Route::Page(i) | Route::Room(i) = self.route { self.e.at(Some(i), false); }
        if self.e.net != Net::Online { self.e.wake(); }
        if self.e.phase == Phase::Out {
            if self.home { if self.door.is_none() { self.to_door(w, cx); } } else if crate::spaces::is_locked(self, cx) { self.bolt(w, cx); } else { self.to_door(w, cx); let id = self.space.clone(); w.defer(cx, move |w, cx| crate::spaces::reopen(&id, None, w, cx)); }
        } else { let f = if self.dialog.is_some() || self.draft.is_some() { self.focus.clone() } else { self.rests(cx) }; w.focus(&f, cx); }
        if w.is_window_active() { crate::chat::front(self, true, w, cx); }
        self.tell_raft(cx);
        stir(12);
        cx.notify();
    }

    // ---- news
    fn event(&mut self, ev: Event, window: &mut Window, cx: &mut Context<Self>) {
        let (was, net) = ((self.e.phase, self.e.people.clone()), self.e.net);
        for n in self.e.handle(ev) {
            match n {
                Notice::Say { text, bad, undo } => self.toast(text, bad, undo, cx),
                Notice::Remote(ch, actor) => self.remote(&ch, actor, window, cx),
                Notice::Conflict(c) => crate::issue::conflict(self, c, window, cx),
                Notice::SignedOut => if self.home { self.say(t("You have been signed out. Please sign in again.", "Bạn đã bị đăng xuất. Hãy đăng nhập lại."), cx); }
                Notice::Restored => { self.say(t("The group was put back to a backup.", "Nhóm vừa được khôi phục từ bản sao lưu."), cx); }
                Notice::Text { .. } | Notice::Unwritten { .. } => crate::doc::hear(self, &n, cx),
                Notice::Points { page, user, x, y } => crate::board::hear(self, page, user, x, y, cx),
                Notice::Unsaid { room, text } => crate::chat::unsaid(self, room, text, cx),
                Notice::Talk { room, want, ok } => crate::chat::hear(self, room, want, ok, window, cx),
                Notice::Calls => crate::calls::changed(self, window, cx),
                Notice::Signal { from, d } => if let Some(n) = &self.calls.now { n.line.signal(from, d); },
                Notice::Passed(d) => if let Some(n) = &self.calls.now { n.line.passed(d); },
                Notice::Nay { room, user } => crate::calls::refused(self, room, user, cx),
                Notice::Unseated { room, why } => crate::calls::unseated(self, room, &why, cx),
                Notice::Spaces => if self.home { window.defer(cx, crate::spaces::refresh); },
                Notice::NewBuild => self.look_for_newer(cx),
            }
        }
        self.settle(was.0, window, cx);
        if was.1 != self.e.people { self.tell_raft(cx); }
        crate::chat::stir(self, window, cx);
        if self.home && net != Net::Online && self.e.net == Net::Online { window.defer(cx, crate::spaces::refresh); }
        match self.e.net { Net::Online => self.down_since = None, _ if self.down_since.is_none() => { self.down_since = Some(Instant::now()); cx.spawn(async move |be, cx| { cx.background_executor().timer(Duration::from_millis(6100)).await; let _ = be.update(cx, |_, cx| cx.notify()); }).detach(); } _ => {} }
        cx.notify();
    }
    /// A line of the live connection, as the server would send it.
    #[cfg(test)]
    pub fn hear_line(&mut self, s: String, w: &mut Window, cx: &mut Context<Self>) { let e = self.e.told(s); self.behind(w, cx, |be, w, cx| be.event(e, w, cx)); }
    /// After signing in or out.
    pub fn settle(&mut self, was: Phase, window: &mut Window, cx: &mut Context<Self>) {
        match (was, self.e.phase) {
            (a, Phase::Out) if a != Phase::Out => { self.media.cancel_all(); crate::media::forget(); crate::calls::leave(self, true, cx); crate::calls::quiet_ring(self); self.cards.clear(); self.close_all(window, cx); (self.route, self.page, self.paper, self.talk) = (Route::Home, None, None, None); self.back.clear(); self.ahead.clear(); self.to_door(window, cx); self.tell_raft(cx); if !self.home { let id = self.space.clone(); window.defer(cx, move |w, cx| crate::spaces::reopen(&id, None, w, cx)); } }
            (a, Phase::Ready) if a != Phase::Ready => { self.door = None; self.tell_raft(cx); }
            _ => {}
        }
        if self.e.phase == Phase::Ready && self.wait.as_ref().is_some_and(|w| self.e.net != Net::Connecting || self.has(w)) && let Some(w) = self.wait.take() { self.follow(w, window, cx); }
        // Something I was looking at may be gone.
        let gone = match self.route { Route::Issue(i) => !self.s().issues.contains_key(&i), Route::Project(i) => !self.s().projects.contains_key(&i), Route::View(i) => !self.s().views.contains_key(&i), Route::Cycle(i) => !self.s().cycles.contains_key(&i), Route::Page(i) => !self.s().pages.contains_key(&i), Route::Room(i) => !self.s().rooms.contains_key(&i), _ => false };
        if self.e.phase == Phase::Ready && gone { self.say(t("That is no longer here.", "Mục đó không còn nữa."), cx); self.go_back(window, cx); if matches!(self.route, Route::Issue(_) | Route::Project(_) | Route::View(_) | Route::Cycle(_) | Route::Page(_) | Route::Room(_)) { self.go(Route::Home, window, cx); } }
    }
    fn remote(&mut self, ch: &[Change], actor: Option<Id>, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.me();
        crate::chat::news(self, ch, window, cx);
        for c in ch {
            let Some(v) = &c.v else { continue };
            // Someone finished something: a small jump of the raft, no matter where I am.
            if c.m == "issue" && let Some(i) = self.s().issues.get(&c.id) && i.completed_at.is_some_and(|x| date::now() - x < 15_000) && actor.is_some() { self.raft.update(cx, |r, cx| r.hop(cx)); }
            if c.m == "notification" && v["userId"].as_str().and_then(Id::parse) == me && v["readAt"].is_null() && self.notes_new.insert(c.id) && let Some(n) = self.s().notes.get(&c.id).cloned() {
                // The message itself was heard already.
                if n.kind == NoteKind::Chat { continue; }
                let here = self.seen(window);
                if here && [Route::Issue(n.issue_id), Route::Page(n.issue_id)].contains(&self.route) { let s = act::read_notes(&[n.id], true); self.e.step(s); continue; }
                let who = n.actor_id.and_then(|u| self.s().users.get(&u)).map(|u| u.name.to_string());
                let text = crate::home::note_text(&n);
                let title = self.s().issues.get(&n.issue_id).map(|i| i.title.to_string()).or_else(|| self.s().pages.get(&n.issue_id).map(|p| act::page_name(&p.title))).unwrap_or_default();
                let head = who.map_or(text.clone(), |w| format!("{w} {text}"));
                self.sound(if matches!(n.kind, NoteKind::Assigned | NoteKind::Mention | NoteKind::Due) { When::Mine } else { When::News });
                if here || window.is_window_active() { self.toast_open(format!("{head}: {}", text::truncate(&title, 60)), n.issue_id, cx); let at = crate::home::note_at(&n); if let Some(x) = self.toasts.last_mut() { x.at = at; } }
                else if !self.prefs.quiet { self.tell_system(n.issue_id, head, title, window, cx); }
            }
        }
    }
    /// A word of the system, for when this window is not in front.
    pub fn tell_system(&self, about: Id, title: String, body: String, window: &mut Window, cx: &mut Context<Self>) { cx.show_system_notification(SystemNotification { tag: about.to_string().into(), title: if crate::spaces::many(cx) { format!("{} · {title}", self.title()) } else { title }.into(), body: body.into(), actions: vec![] }); window.request_attention(); }
    pub fn tell_raft(&mut self, cx: &mut Context<Self>) {
        let me = self.me();
        let on: Vec<_> = self.e.people.iter().filter_map(|p| { let u = self.s().users.get(&p.u)?.clone(); let at = p.issues.first(); let i = at.and_then(|a| self.s().issues.get(&a.id)); let key = i.map(|i| self.e.store.issue_key(i)).or_else(|| at.and_then(|a| self.s().pages.get(&a.id)).map(|p| text::truncate(&act::page_name(&p.title), 40))).or_else(|| at.and_then(|a| self.s().rooms.get(&a.id)).filter(|r| r.kind == RoomKind::Room).map(|r| text::truncate(&r.name, 40))); let edit = at.is_some_and(|a| a.edit);
            let name = if Some(u.id) == me { t("You", "Bạn").to_string() } else { u.name.to_string() };
            let tip = match key { Some(k) if edit => t(format!("{name}, writing in {k}"), format!("{name} đang viết ở {k}")), Some(k) => t(format!("{name}, looking at {k}"), format!("{name} đang xem {k}")), None => name };
            Some((u, tip, edit)) }).collect();
        self.raft.update(cx, |r, cx| r.aboard(on, cx));
    }

    // ---- saying things
    pub fn say(&mut self, s: impl Into<String>, cx: &mut Context<Self>) { self.toast(s.into(), false, false, cx); }
    pub fn bad(&mut self, s: impl Into<String>, cx: &mut Context<Self>) { self.toast(s.into(), true, false, cx); }
    pub fn toast(&mut self, text: String, bad: bool, undo: bool, cx: &mut Context<Self>) { self.push_toast(Toast { id: 0, text, bad, undo, born: Instant::now(), open: None, at: None, space: None }, cx); }
    pub fn toast_open(&mut self, text: String, open: Id, cx: &mut Context<Self>) { self.push_toast(Toast { id: 0, text, bad: false, undo: false, born: Instant::now(), open: Some(open), at: None, space: None }, cx); }
    pub fn push_toast(&mut self, mut x: Toast, cx: &mut Context<Self>) {
        if !self.front { return crate::spaces::pass_on(self, x, cx); }
        self.toasts.retain(|y| y.text != x.text && !(x.undo && y.undo) && !(x.open.is_some() && y.open == x.open));
        self.toast_n += 1;
        x.id = self.toast_n;
        let (id, ms) = (x.id, if x.bad { 9000 } else if x.undo || x.open.is_some() { 7000 } else { 4000 });
        self.toasts.push(x);
        if self.toasts.len() > 4 { self.toasts.remove(0); }
        cx.spawn(async move |be, cx| { cx.background_executor().timer(Duration::from_millis(ms)).await; let _ = be.update(cx, |be, cx| { be.toasts.retain(|x| x.id != id); cx.notify(); }); }).detach();
        cx.notify();
    }
    /// Does something and offers the way back.
    pub fn act(&mut self, s: Step, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can() && !s.ops.iter().all(|o| ["notification", "favorite", "message.", "poll.", "seat."].iter().any(|k| o.op.starts_with(k))) { return self.bad(t("You can look, but not change things. Ask an admin for a member seat.", "Bạn chỉ có quyền xem. Hãy nhờ quản trị đổi vai trò nếu cần."), cx); }
        if s.finished { self.cheer(false, window, cx); }
        let (label, back) = (s.label.clone(), s.back.is_some());
        self.e.step(s);
        if back && !label.is_empty() { self.toast(label, false, true, cx); }
        self.after_change(window, cx);
        cx.notify();
    }
    /// A change too small to talk about.
    pub fn quiet(&mut self, s: Step, window: &mut Window, cx: &mut Context<Self>) { let l = s.label.clone(); self.act(Step { label: String::new(), ..s }, window, cx); let _ = l; }
    fn after_change(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    pub fn sound(&self, w: When) { if !self.prefs.mute { sound::tell(w.of(self.prefs.sounds.get(w.key())), self.prefs.volume); } }
    pub fn cheer(&mut self, big: bool, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.mouse_position();
        self.sound(When::Done);
        self.raft.update(cx, |r, cx| r.hop(cx));
        if !calm() { self.fx.update(cx, |f, cx| f.burst(at, big, cx)); }
    }
    /// For forms: tells whether it worked, and what to do then.
    pub fn send(&mut self, s: Step, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Be, Result<(), io::ApiError>, &mut Window, &mut Context<Be>) + 'static) {
        let rx = self.e.step_now(s);
        cx.spawn_in(window, async move |be, cx| { let r = rx.recv().await.unwrap_or(Err(io::ApiError::new(0, "network"))); let _ = be.update_in(cx, |be, w, cx| { be.behind(w, cx, |be, w, cx| then(be, r, w, cx)); cx.notify(); }); }).detach();
        cx.notify();
    }
    pub fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>, call: impl FnOnce(&io::Http) -> io::Answer + Send + 'static, then: impl FnOnce(&mut Be, io::Answer, &mut Window, &mut Context<Be>) + 'static) {
        let rx = self.e.call(call);
        cx.spawn_in(window, async move |be, cx| { let r = rx.recv().await.unwrap_or(Err(io::ApiError::new(0, "network"))); let _ = be.update_in(cx, |be, w, cx| { be.behind(w, cx, |be, w, cx| then(be, r, w, cx)); cx.notify(); }); }).detach();
    }
    /// On a canvas, what is undone can be seen, so nothing is said.
    fn drawing(&self) -> bool { self.paper.as_ref().is_some_and(|p| p.easel.is_some()) }
    pub fn undo(&mut self, cx: &mut Context<Self>) { crate::board::hold(self, cx); match self.e.undo() { Some(l) => { let l = if l.is_empty() { t("Undone", "Đã hoàn tác").into() } else { t(format!("Undone: {l}"), format!("Đã hoàn tác: {l}")) }; self.toasts.retain(|x| !x.undo); if !self.drawing() || !l.ends_with(t("Undone", "Đã hoàn tác")) { self.say(l, cx); } } None => self.say(t("Nothing to undo", "Không có gì để hoàn tác"), cx) } }
    pub fn redo(&mut self, cx: &mut Context<Self>) { if let Some(l) = self.e.redo() && !(l.is_empty() && self.drawing()) { self.say(if l.is_empty() { t("Done again", "Đã làm lại").into() } else { t(format!("Done again: {l}"), format!("Đã làm lại: {l}")) }, cx); } }
    pub fn copy(&mut self, s: String, words: &str, cx: &mut Context<Self>) { cx.write_to_clipboard(ClipboardItem::new_string(s)); self.say(words, cx); }
    pub fn link_to(&self, i: &Issue) -> String { format!("{}/issue/{}", self.e.url(), self.e.store.issue_key(i)) }

    // ---- going places
    pub fn go(&mut self, r: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.menus.clear();
        self.picker = None;
        if r == self.route { cx.notify(); return; }
        let old = self.leave(&r, window, cx);
        self.back.push(old);
        if self.back.len() > 60 { self.back.remove(0); }
        self.ahead.clear();
        self.arrive(window, cx);
    }
    fn leave(&mut self, to: &Route, window: &mut Window, cx: &mut Context<Self>) -> Stop {
        crate::shell::disarm_grip();
        if let Some(p) = self.page.take() { p.leave(self, window, cx); }
        if let Some(p) = self.paper.take() { p.leave(self, window, cx); }
        if let Some(p) = self.talk.take() { p.leave(self, window, cx); }
        self.kept.clear();
        Stop { route: std::mem::replace(&mut self.route, to.clone()), tab: self.tab, scroll: std::mem::take(&mut self.scroll), list: std::mem::take(&mut self.list) }
    }
    fn arrive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll = ScrollHandle::new();
        self.list = ListState::default();
        self.ghost = None;
        clear_spots();
        forget_places();
        window.focus(&self.focus, cx);
        match self.route {
            Route::Issue(id) => {
                self.page = Some(Page::new(self, id, window, cx));
                self.e.load(id, false);
                self.e.at(Some(id), false);
                self.prefs.recent.retain(|x| *x != id); self.prefs.recent.insert(0, id); self.prefs.recent.truncate(12);
                let ids: Vec<Id> = self.s().notes.values().filter(|n| n.issue_id == id && n.read_at.is_none() && Some(n.user_id) == self.me()).map(|n| n.id).collect();
                if !ids.is_empty() { let s = act::read_notes(&ids, true); self.e.step(s); }
            }
            Route::Page(id) => {
                self.paper = Some(crate::doc::Paper::new(self, id, window, cx));
                self.e.load(id, false);
                self.e.at(Some(id), false);
                self.prefs.recent.retain(|x| *x != id); self.prefs.recent.insert(0, id); self.prefs.recent.truncate(12);
                let ids: Vec<Id> = self.s().notes.values().filter(|n| n.issue_id == id && n.read_at.is_none() && Some(n.user_id) == self.me()).map(|n| n.id).collect();
                if !ids.is_empty() { let s = act::read_notes(&ids, true); self.e.step(s); }
            }
            Route::Room(id) => {
                self.toasts.retain(|x| x.open != Some(id));
                let t = crate::chat::Talk::new(self, id, window, cx);
                self.talk = Some(t);
                let f = self.rests(cx);
                self.e.look_in(id);
                self.e.at(Some(id), false);
                window.focus(&f, cx);
                crate::chat::stir(self, window, cx);
            }
            _ => self.e.at(None, false),
        }
        if let Route::Settings(tab) = self.route { crate::settings::open(self, tab, window, cx); }
        self.tab = match self.route { Route::Project(id) => self.prefs.tabs.get(&id).copied().unwrap_or_default(), _ => Default::default() };
        cx.notify();
    }
    /// Going back finds a place as it was left. A text starts at its top again only when it was opened anew.
    fn resume(&mut self, x: Stop) {
        if matches!(self.route, Route::Room(_) | Route::Settings(_)) { return; }
        self.tab = x.tab;
        if self.page.is_none() && self.paper.is_none() { self.scroll = x.scroll; } else { self.scroll.set_offset(x.scroll.offset()); }
        self.list = x.list;
        self.list.sel.clear();
        self.list.moving.clear();
    }
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) { if let Some(x) = self.back.pop() { let old = self.leave(&x.route, window, cx); self.ahead.push(old); self.arrive(window, cx); self.resume(x); } }
    pub fn go_ahead(&mut self, window: &mut Window, cx: &mut Context<Self>) { if let Some(x) = self.ahead.pop() { let old = self.leave(&x.route, window, cx); self.back.push(old); self.arrive(window, cx); self.resume(x); } }
    pub fn can_go(&self) -> (bool, bool) { (!self.back.is_empty(), !self.ahead.is_empty()) }
    pub fn open_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let n = key.rsplit('-').next().and_then(|n| n.parse::<i64>().ok());
        match n.and_then(|n| self.e.store.by_number(n)).map(|i| i.id) { Some(i) => self.go(Route::Issue(i), window, cx), None => self.bad(t(format!("{key} is not here."), format!("Không thấy {key}.")), cx) }
    }
    /// Whether what a link asks for is here already. It may be newer than what was kept from last time.
    fn has(&self, w: &io::Way) -> bool { match w {
        io::Way::Issue(k) => k.rsplit_once('-').and_then(|x| x.1.parse().ok()).is_some_and(|n| self.e.store.by_number(n).is_some()),
        io::Way::Page(k) => Id::parse(k).is_some_and(|i| self.s().pages.contains_key(&i)),
        io::Way::Room(k, _) => Id::parse(k).is_some_and(|i| self.s().rooms.contains_key(&i)),
        _ => true,
    } }
    pub fn follow(&mut self, w: io::Way, window: &mut Window, cx: &mut Context<Self>) { match w {
        io::Way::Issue(k) => self.open_key(&k, window, cx),
        io::Way::Page(k) => match Id::parse(&k).filter(|i| self.s().pages.contains_key(i)) { Some(i) => self.go(Route::Page(i), window, cx), None => self.bad(t("That document is no longer here.", "Trang đó không còn nữa."), cx) },
        io::Way::Room(k, n) => match Id::parse(&k).filter(|i| self.s().rooms.contains_key(i)) { Some(i) => { self.go(Route::Room(i), window, cx); if let Some(n) = n { crate::chat::jump_to(self, n, cx); } } None => self.bad(t("That room is no longer here.", "Nhóm chat đó không còn nữa."), cx) },
        _ => {}
    } }
    /// Where a thing with this id is shown: an issue, a document, or a room.
    pub fn place_of(&self, id: Id) -> Route { if self.s().pages.contains_key(&id) { Route::Page(id) } else if self.s().rooms.contains_key(&id) { Route::Room(id) } else { Route::Issue(id) } }
    /// A `raftmates://` or `https://` link from outside.
    pub fn outside(&mut self, link: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.activate_window();
        let Some((url, way)) = io::read_link(link) else { return };
        // Accounts are a matter of home.
        if !self.home && self.e.phase == Phase::Out { let l = link.to_string(); return window.defer(cx, move |w, cx| crate::spaces::at_home(w, cx, |b, w, cx| b.outside(&l, w, cx))); }
        match way {
            io::Way::Issue(_) | io::Way::Page(_) | io::Way::Room(..) | io::Way::Home if self.e.phase == Phase::Ready && self.e.url() == url => if self.e.net != Net::Connecting || self.has(&way) { self.follow(way, window, cx) } else { self.wait = Some(way) },
            io::Way::Issue(_) | io::Way::Page(_) | io::Way::Room(..) | io::Way::Home if crate::spaces::follow(&url, way.clone(), window, cx) => {}
            io::Way::Join(k) if self.e.phase != Phase::Out && crate::spaces::ours(&url, cx) => crate::spaces::invited(url, k, window, cx),
            io::Way::Issue(_) | io::Way::Page(_) | io::Way::Room(..) | io::Way::Home => { if self.e.phase == Phase::Out { self.wait = Some(way); self.door = Some(Door::sign_in(&url, window, cx)); } else if self.e.phase == Phase::Loading { self.wait = Some(way); } else { self.bad(t("That link belongs to another group.", "Link đó của một nhóm khác."), cx); } }
            _ if self.e.phase == Phase::Out => { self.door = Some(Door::from_link(url, way, window, cx)); }
            _ => self.bad(t("Sign out first to use this link.", "Hãy đăng xuất trước khi dùng link này."), cx),
        }
        cx.notify();
    }

    // ---- what lies over the page
    /// Where the keys go when nothing else has them: in a room to the message being written.
    pub fn rests(&self, cx: &App) -> FocusHandle { self.talk.as_ref().filter(|t| crate::chat::may_write(self, t.room) && self.calls.now.as_ref().is_none_or(|n| n.room != t.room || n.view == crate::calls::View::Half)).map_or(self.focus.clone(), |t| t.say.read(cx).focus.clone()) }
    pub fn close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.menus.clear(); self.picker = None; self.dialog = None; self.draft = None; window.focus(&self.focus, cx); cx.notify(); }
    pub fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.menus.first() else { return };
        let was = m.was.clone();
        self.menus.clear();
        window.focus(&was.unwrap_or(self.rests(cx)), cx);
        cx.notify();
    }
    pub fn show(&mut self, d: Dialog, cx: &mut Context<Self>) { self.menus.clear(); self.dialog = Some(d); cx.notify(); }
    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.dialog = None; let f = self.draft.as_ref().map_or(self.rests(cx), |d| d.title.read(cx).focus.clone()); window.focus(&f, cx); cx.notify(); }

    // ---- fields
    pub fn field(&mut self, kind: Kind, hint: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Entity<Field> { let h = hint.into(); cx.new(|cx| Field::new(kind, h, window, cx)) }
    /// A field for long text, with people, issues and emoji at hand.
    pub fn editor(&mut self, hint: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Entity<Field> {
        let f = self.field(Kind::Markdown, hint, window, cx);
        let p = self.provider(cx);
        f.update(cx, |f, _| f.provider = Some(p));
        f
    }
    pub fn provider(&self, cx: &Context<Self>) -> Provider {
        let be = cx.weak_entity();
        Rc::new(move |sign, q, cx| be.upgrade().map_or(vec![], |b| b.read(cx).hints(sign, q)))
    }
    fn hints(&self, sign: char, q: &str) -> Vec<Hint> {
        let (s, f) = (self.s(), text::fold(q));
        match sign {
            '@' => query::people(s, false).into_iter().filter_map(|u| { let k = text::score(&text::fold(&format!("{} {}", u.name, u.handle)), &f)?; Some((k, u)) }).collect::<Vec<_>>().sorted(8).into_iter().map(|u| { let v = u.clone(); Hint { label: u.name.to_string(), side: format!("@{}", u.handle), insert: md::user_token(&u.name, u.id) + " ", icon: Rc::new(move || avatar(Some(&v), 20.).into_any_element()) } }).collect(),
            '#' => { let mut v: Vec<Hint> = crate::menu::find_issues(self, q, if q.is_empty() { 5 } else { 6 }).into_iter().map(|i| { let (k, st) = (self.e.store.issue_key(&i), s.statuses.get(&i.status_id).cloned()); let part = st.as_ref().map_or(0., |x| step_part(s, x)); Hint { label: i.title.to_string(), side: k.clone(), insert: md::issue_token(&k, i.id) + " ", icon: Rc::new(move || st.as_ref().map_or_else(|| div().into_any_element(), |x| status_glyph(x.kind, hex(&x.color), part, 14.))) } }).collect();
                v.extend(crate::doc::find_pages(self, q, 4).into_iter().filter(|p| self.route != Route::Page(p.id)).map(|p| { let n = act::page_name(&p.title); let icon = p.clone(); Hint { label: n.clone(), side: t("Document", "Tài liệu").into(), insert: md::page_token(&n, p.id) + " ", icon: Rc::new(move || crate::doc::sign(&icon, 16.)) } }));
                v }
            ':' => crate::emoji::hints(s, &f, self.prefs.tone),
            _ => blocks().into_iter().filter(|b| text::score(&text::fold(&format!("{} {}", b.1, b.2)), &f).is_some()).map(|b| Hint { label: b.1.into(), side: b.2.into(), insert: b.3.into(), icon: Rc::new(move || div().text_color(th().ink2).child(ic(b.0, 16.)).into_any_element()) }).collect(),
        }
    }

    // ---- keys
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let in_field = typing();
        let k = &ev.keystroke;
        let m = k.modifiers;
        let mut name = String::new();
        if m.control { name += "ctrl-"; }
        if m.alt { name += "alt-"; }
        if m.shift && (k.key.len() > 1 || k.key.chars().all(|c| c.is_ascii_lowercase()) || m.control) { name += "shift-"; }
        name += match k.key.as_str() { "/" if m.shift && !m.control => "?", x => x };
        if name == "shift-?" { name = "?".into(); }
        if self.e.phase == Phase::Out { if name == "ctrl-q" { self.quit(window, cx); cx.stop_propagation(); } return; }
        if self.picker.is_some() { if name == "escape" { crate::emoji::shut(self, window, cx); cx.stop_propagation(); } return; }
        if !self.menus.is_empty() { if crate::menu::key(self, &name, window, cx) { cx.stop_propagation(); } return; }
        if self.dialog.is_some() { if crate::dialogs::key(self, &name, window, cx) { cx.stop_propagation(); } return; }
        crate::calls::spoken_key(self, &name, true);
        crate::spaces::each_other(self, cx, |o, _| crate::calls::spoken_key(o, &name, true));
        if crate::calls::key(self, &name, window, cx) || crate::spaces::key(self, &name, window, cx) { return cx.stop_propagation(); }
        // These work everywhere, also while typing.
        let done = match name.as_str() {
            "ctrl-k" => { crate::menu::palette(self, window, cx); true }
            "alt-left" => { self.go_back(window, cx); true }
            "alt-right" => { self.go_ahead(window, cx); true }
            "ctrl-," => { self.go(Route::Settings(Tab::Me), window, cx); true }
            n if n.len() == 5 && n.starts_with("alt-") && (b'1'..=b'9').contains(&n.as_bytes()[4]) => crate::spaces::nth(usize::from(n.as_bytes()[4] - b'1'), window, cx),
            "ctrl-q" => { self.quit(window, cx); true }
            _ => false,
        };
        if done { return cx.stop_propagation(); }
        if self.draft.is_some() { if crate::create::key(self, &name, window, cx) { cx.stop_propagation(); } return; }
        if crate::chat::far_key(self, &name, window, cx) { return cx.stop_propagation(); }
        if in_field { return; }
        if let Some((l, at)) = self.lead.take() && at.elapsed() < Duration::from_millis(1400) { name = format!("{l} {name}"); }
        if name == "g" { self.lead = Some((name, Instant::now())); return cx.stop_propagation(); }
        let cur = query::current_cycle(self.s(), &date::today()).map(|c| c.id);
        let done = match name.as_str() {
            "c" => { crate::create::open(self, json!({}), window, cx); true }
            "/" => { crate::menu::palette(self, window, cx); true }
            "?" | "ctrl-/" => { self.show(Dialog::Keys, cx); window.focus(&self.focus, cx); true }
            "ctrl-z" => { self.undo(cx); true }
            "ctrl-shift-z" | "ctrl-y" => { self.redo(cx); true }
            "[" => { self.prefs.slim = !self.prefs.slim; self.save_prefs(); cx.notify(); true }
            "]" => { self.widen(cx); true }
            "g m" | "g h" => { self.go(Route::Home, window, cx); true }
            "g i" => { self.go(Route::Inbox, window, cx); true }
            "g a" => { self.go(Route::All, window, cx); true }
            "g p" => { self.go(Route::Projects, window, cx); true }
            "g s" => { self.go(Route::Settings(Tab::Me), window, cx); true }
            "g c" => { self.go(cur.map_or(Route::Cycles, Route::Cycle), window, cx); true }
            "g d" => { self.go(Route::Docs, window, cx); true }
            "g r" => { self.go(Route::Chat, window, cx); true }
            "g t" => { self.go(Route::Trash, window, cx); true }
            _ => match self.route { Route::Issue(_) => crate::issue::key(self, &name, window, cx), Route::Inbox => crate::home::inbox_key(self, &name, window, cx), Route::Page(_) if self.paper.as_ref().is_some_and(|p| p.easel.is_some()) => crate::board::key(self, &name, window, cx), Route::Docs | Route::Page(_) => crate::doc::key(self, &name, window, cx), Route::Settings(_) => false, Route::Chat | Route::Room(_) => crate::chat::key(self, &name, window, cx), _ => crate::issues::key(self, &name, window, cx) },
        };
        if done { cx.stop_propagation(); }
    }

    // ---- leaving
    pub fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut busy = self.media.busy();
        crate::spaces::each_other(self, cx, |o, _| busy |= o.media.busy());
        if busy && !self.closing { return crate::dialogs::confirm(self, t("Files are still being sent", "File vẫn đang được gửi"), t("If you close now, the files that are not finished are lost.", "Nếu đóng bây giờ, các file chưa gửi xong sẽ mất."), t("Close anyway", "Vẫn đóng"), window, cx, |be, w, cx| { be.closing = true; be.quit(w, cx); }); }
        self.put_away(window, cx);
        cx.quit();
    }
    pub fn put_away(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.front { crate::spaces::each_other(self, cx, |o, cx| o.put_away(window, cx)); }
        if let Some(p) = self.page.take() { p.leave(self, window, cx); }
        if let Some(p) = self.paper.take() { p.leave(self, window, cx); }
        if let Some(p) = self.talk.take() { p.leave(self, window, cx); }
        crate::create::keep(self, cx);
        // The goodbye needs a moment to get out.
        if self.calls.now.is_some() { crate::calls::leave(self, true, cx); std::thread::sleep(Duration::from_millis(60)); }
        let b = window.window_bounds();
        let r = b.get_bounds();
        self.prefs.size = Some((r.origin.x.into(), r.origin.y.into(), r.size.width.into(), r.size.height.into(), matches!(b, WindowBounds::Maximized(_))));
        self.save_prefs();
        self.e.close();
    }
    pub fn look_for_newer(&mut self, cx: &mut Context<Self>) {
        let rx = self.e.call(|h| h.plain("download/latest.json"));
        cx.spawn(async move |be, cx| { if let Ok(Ok(v)) = rx.recv().await { let _ = be.update(cx, |be, cx| { be.newer = crate::system::newer(&v); cx.notify(); }); } }).detach();
    }
}
trait Sorted<T> { fn sorted(self, n: usize) -> Vec<T>; }
impl<T> Sorted<T> for Vec<(i32, T)> { fn sorted(mut self, n: usize) -> Vec<T> { self.sort_by_key(|x| -x.0); self.into_iter().take(n).map(|x| x.1).collect() } }

impl Focusable for Be { fn focus_handle(&self, _: &App) -> FocusHandle { self.focus.clone() } }
impl Render for Be {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        next_frame();
        if std::mem::take(&mut self.calls.unfold) && window.is_fullscreen() { window.toggle_fullscreen(); }
        crate::emoji::learn(self.s());
        let c = th();
        let body = match self.e.phase {
            Phase::Out => self.door(window, cx).into_any_element(),
            Phase::Loading => self.waiting(cx).into_any_element(),
            Phase::Ready => self.shell(window, cx).into_any_element(),
        };
        crate::media::pump(self, window, cx);
        crate::links::pump(self, cx);
        div().id("be").key_context("Be").track_focus(&self.focus).size_full().relative().flex().bg(c.bg).text_color(c.ink).font_family(SANS).text_size(px(13.5)).line_height(px(20.))
            .capture_key_down(|_, _, _| { typing(); })
            .capture_any_mouse_down(crate::shell::grip_capture)
            .capture_any_mouse_up(crate::shell::grip_release)
            .on_mouse_move(crate::shell::grip_move)
            .on_key_down(cx.listener(Self::key)).on_key_up(cx.listener(|be, e: &KeyUpEvent, _, cx| { crate::calls::spoken_key(be, &e.keystroke.key, false); crate::spaces::each_other(be, cx, |o, _| crate::calls::spoken_key(o, &e.keystroke.key, false)); crate::board::lifted(be, e, cx) }))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|be, _, w, cx| be.go_back(w, cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|be, _, w, cx| be.go_ahead(w, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|be, _, w, cx| { let f = be.rests(cx); if be.menus.is_empty() && be.dialog.is_none() && be.draft.is_none() { w.focus(&f, cx); } }))
            .child(body)
            .when(self.e.phase == Phase::Ready, |d| d.children(self.draft_layer(window, cx)).children(self.dialog_layer(window, cx)).children(self.menu_layer(window, cx)).children(self.call_layer(window, cx)).children(self.picker_layer(window, cx)))
            .when(self.pull.is_some(), |d| d.on_mouse_move(cx.listener(crate::stage::pulled)).on_mouse_up(MouseButton::Left, cx.listener(|be, _, _, cx| { be.pull = None; be.save_prefs(); cx.notify(); })))
            .child(self.toast_layer(cx))
    }
}
/// Water, faces and signs move while the app is in use.
fn awake(w: &Window) { if w.is_window_active() && !calm() { stir(12); w.wake_art(); } }
/// The window itself: the app, the raft at the foot of the sidebar, and splashes over everything.
pub struct Shell { pub be: Entity<Be>, pub splash: Option<crate::splash::Splash>, pub fleet: crate::spaces::Fleet }
impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (ready, slim, raft, fx, rain) = { let b = self.be.read(cx); (b.e.phase == Phase::Ready, b.prefs.slim || b.filled(), b.raft.clone(), b.fx.clone(), b.calls.rain.clone()) };
        let full = || { let mut s = StyleRefinement::default(); s.size.width = Some(relative(1.).into()); s.size.height = Some(relative(1.).into()); s };
        let frame = matches!(window.window_decorations(), Decorations::Client { .. });
        let splash = crate::splash::step(self, window, cx);
        self.name(window);
        div().size_full().relative().bg(th().bg).on_mouse_move(|_, w, _| awake(w))
            .capture_key_down(cx.listener(|s, _, w, cx| { awake(w); if let Some(x) = &mut s.splash { x.skip(); cx.stop_propagation(); cx.notify(); } }))
            .child(AnyView::from(self.be.clone()).cached(full()))
            .when(ready && !slim, |d| d.child(div().absolute().left_0().bottom_0().w(px(SIDE)).h(px(crate::raft::TALL)).child(AnyView::from(raft).cached(full()))))
            .child(div().absolute().inset_0().child(AnyView::from(fx).cached(full()))).when(ready, |d| d.child(div().absolute().inset_0().child(AnyView::from(rain).cached(full()))))
            .children(splash)
            .when(frame && cfg!(target_os = "linux"), |d| d.children(crate::shell::edges(window)))
    }
}
