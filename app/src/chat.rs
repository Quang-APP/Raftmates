//! Chat on the screen: the list of rooms, and one room with its messages, polls and side panels. What there is to show, and what each step does, is worked out in core/chat.rs.

use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc, time::{Duration, Instant}};

use raftmates_core::{act, chat::{self, Ask, Line, Said}, io, md::{self, Block, Target}, query, store::Want, *};
use gpui::{ListState, prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, dialogs::{Dialog, Form, ICONS, Of, confirm, save, wrong}, field::*, icons::Icon, issue::{by_agent, keep_text, pens}, issues::id2, media::{self, Fit}, menu::{self, Item, Sign, Spot, head, icon_item, item}, raft::Scene, shell::*, theme::*, ui::*, view::Prose};

/// So many lines before the top of the screen, older ones are asked for.
const EARLY: usize = 24;
/// Writing is over when no key was pressed for this long.
const PAUSE: Duration = Duration::from_millis(4000);

pub struct Hit { id: Id, n: i64, u: Option<Id>, at: Ms, text: String }
pub struct Sent { id: Id, n: i64, u: Option<Id>, at: Ms, files: Vec<Id> }
/// What stands beside the messages.
pub enum Side { Pins, Files(Option<Vec<Sent>>), Find { field: Entity<Field>, asked: String, hits: Option<Vec<Hit>>, _sub: Subscription }, Answers(Id), About }
/// The room on the screen.
pub struct Talk {
    pub room: Id,
    pub say: Entity<Field>,
    pub reply: Option<Id>,
    /// The message being changed, and what stood in the field before.
    pub edit: Option<(Id, String)>,
    pub side: Option<Side>,
    pub list: ListState,
    pub lines: Rc<Vec<Line>>,
    /// The state of the data that `lines` shows.
    made: u64,
    seen: Rc<HashMap<Id, Vec<Arc<User>>>>,
    answered: Rc<HashMap<Id, usize>>,
    /// How far I had read when I came in, or looked away.
    from: Option<i64>,
    /// The number of a message to show as soon as it is here.
    goal: Option<i64>,
    lit: Option<(Id, u64)>,
    turn: u64,
    /// I marked it as unread: looking at it changes nothing until I come back.
    still: bool,
    typed: Option<Instant>,
    /// No older ones are asked for by themselves until then: the last try failed.
    rest: Option<Instant>,
    scroll: ScrollHandle,
    foot: ScrollHandle,
    _subs: Vec<Subscription>,
}
fn key_of(l: &Line) -> (u8, Option<Id>, Option<Day>) { match l { Line::Start => (0, None, None), Line::More => (1, None, None), Line::Day(d) => (2, None, Some(d.clone())), Line::New => (3, None, None), Line::Said { m, .. } => (4, Some(m.id), None), Line::Gone(_, i) => (5, Some(*i), None), Line::Later => (6, None, None) } }

impl Talk {
    pub fn new(be: &mut Be, room: Id, window: &mut Window, cx: &mut Context<Be>) -> Talk {
        let r = be.s().rooms.get(&room).cloned();
        let hint = r.as_ref().map_or(String::new(), |r| if chat::is_notes(be.s(), r) { t("Write yourself a note", "Ghi gì đó cho mình").into() } else { let n = chat::title(be.s(), r); t(format!("Message {n}"), format!("Nhắn vào {n}")) });
        let say = be.editor(hint, window, cx);
        let (kept, foot, base) = (be.prefs.texts.get(&draft_key(room)).cloned().unwrap_or_default(), ScrollHandle::new(), be.provider(cx));
        let all = r.is_some_and(|r| r.kind == RoomKind::Room);
        say.update(cx, |f, cx| {
            (f.lines, f.size, f.lead, f.max, f.reveal) = (false, 14., 22., MAX_MESSAGE, Some(foot.clone()));
            f.provider = Some(Rc::new(move |sign, q, cx| {
                let mut v = base(sign, q, cx);
                if sign == '@' && all && text::score("moi nguoi tat ca everyone here all", &text::fold(q)).is_some() { v.push(Hint { label: t("Everyone", "Mọi người").into(), side: t("the whole room", "cả nhóm chat").into(), insert: md::user_token(t("everyone", "mọi người"), Id::EVERYONE) + " ", icon: Rc::new(|| div().text_color(th().hot_text).child(ic(Icon::USERS_THREE, 18.)).into_any_element()) }); }
                v
            }));
            f.set(kept, cx);
        });
        let subs = vec![cx.subscribe_in(&say, window, move |be, f, e, w, cx| match e {
            FieldEvent::Change => typing_now(be, w, cx),
            FieldEvent::Submit => send(be, w, cx),
            FieldEvent::Escape => escape(be, w, cx),
            FieldEvent::Up => if f.read(cx).is_empty() { edit_last(be, w, cx); },
            FieldEvent::Paste(c) => { let l = media::from_clipboard(c); be.send_to_room(l, room, f.clone(), w, cx); }
            FieldEvent::Open(to) => be.follow_target(to.clone(), w, cx),
            FieldEvent::Blur => quiet(be),
            _ => {}
        })];
        let list = ListState::new(0, ListAlignment::Bottom, px(700.));
        list.set_follow_mode(FollowMode::Tail);
        // The list can't be asked anything while it tells of its own moves.
        list.set_scroll_handler(cx.listener(|_, _: &ListScrollEvent, w, cx| { cx.defer_in(w, |be, w, cx| { fetch(be); stir(be, w, cx); cx.notify(); }); }));
        let from = (be.s().unread(room) > 0).then(|| be.s().my_mark(room));
        Talk { room, say, reply: None, edit: None, side: None, list, lines: Rc::default(), made: 0, seen: Rc::default(), answered: Rc::default(), from, goal: None, lit: None, turn: 0, still: false, typed: None, rest: None, scroll: ScrollHandle::new(), foot, _subs: subs }
    }
    pub fn leave(self, be: &mut Be, _: &mut Window, cx: &mut Context<Be>) {
        let s = match &self.edit { Some(e) => e.1.clone(), None => self.say.read(cx).text().to_string() };
        keep_text(be, draft_key(self.room), s);
        be.e.at(None, false);
        be.e.store.trim(self.room);
        be.save_prefs();
    }
    fn log(&self, be: &Be) -> Option<store::Log> { be.s().log(self.room) }
    fn place(&self, id: Id) -> Option<usize> { self.lines.iter().position(|l| l.id() == Some(id)) }
    /// The last line that can be seen, as it was drawn last.
    fn low(&self) -> usize {
        let (n, floor) = (self.lines.len(), self.list.viewport_bounds().bottom());
        let mut i = self.list.logical_scroll_top().item_ix;
        if i >= n { return n; }
        while i < n && self.list.bounds_for_item(i).is_some_and(|b| b.top() + px(20.) < floor) { i += 1; }
        i
    }
}
pub fn draft_key(room: Id) -> String { format!("r.{room}") }

// ---- keeping up with the data
/// Works out the lines anew after a change, and tells the list what became of the old ones, so nothing jumps.
fn lay(be: &mut Be) {
    let rev = be.s().rev;
    let Some(t) = be.talk.as_mut().filter(|t| t.made != rev) else { return };
    let s = &be.e.store;
    let first_time = t.lines.is_empty();
    // Where the new part begins is only known when its first message is here.
    let from = t.from.filter(|f| s.log(t.room).is_some_and(|l| l.lo <= f + 1));
    let (old, new) = (t.lines.clone(), if s.log(t.room).is_some() { chat::lines(s, t.room, from) } else { chat::messages(s, t.room).into_iter().map(|m| Line::Said { m, head: true }).collect() });
    let (a, b): (Vec<_>, Vec<_>) = (old.iter().map(key_of).collect(), new.iter().map(key_of).collect());
    let top = a.iter().zip(&b).take_while(|x| x.0 == x.1).count();
    let end = a[top..].iter().rev().zip(b[top..].iter().rev()).take_while(|x| x.0 == x.1).count();
    let (gone, come) = (top..a.len() - end, b.len() - end - top);
    let at = t.list.logical_scroll_top().item_ix;
    if !gone.is_empty() || come > 0 { t.list.splice(gone, come); }
    // Older ones came while I looked at the very top: what I was reading stays before my eyes.
    if !t.list.is_following_tail() && let Some(i) = old.iter().position(|l| l.id().is_some()) && at < i && let Some(j) = new.iter().position(|l| l.id() == old[i].id()) && j > i { t.list.scroll_to(ListOffset { item_ix: j, offset_in_item: px(0.) }); }
    for i in 0..top { if old[i] != new[i] { t.list.remeasure_items(i..i + 1); } }
    for k in 1..=end { if old[a.len() - k] != new[b.len() - k] { t.list.remeasure_items(b.len() - k..b.len() - k + 1); } }
    if let Some(r) = s.rooms.get(&t.room) { t.seen = Rc::new(chat::seen(s, r, &new)); }
    t.answered = Rc::new(chat::answered(&new));
    if first_time && t.goal.is_none() && let Some(i) = new.iter().position(|l| matches!(l, Line::New)) && new.len() - i > 4 { t.list.scroll_to(ListOffset { item_ix: i, offset_in_item: px(0.) }); }
    (t.lines, t.made) = (Rc::new(new), rev);
    if let Some(id) = t.goal.and_then(|g| numbered(&t.lines, g)) { t.goal = None; light(t, id); }
}
/// Asks for what lies before or after the part that is here, when I come near it.
fn fetch(be: &mut Be) {
    lay(be);
    let Some(t) = &be.talk else { return };
    let Some(log) = t.log(be) else { let r = t.room; if t.rest.is_none_or(|x| x < Instant::now()) { be.e.look_in(r); } return };
    if t.rest.is_some_and(|x| x > Instant::now()) || log.hi < log.lo { return; }
    let (room, top, low, n) = (t.room, t.list.logical_scroll_top().item_ix, t.low(), t.lines.len());
    if !log.start && (top < EARLY || n < EARLY) { be.e.page(room, Want::Before(log.lo)); }
    if !log.end && low + EARLY / 2 >= n { be.e.page(room, Want::After(log.hi)); }
}
/// Tells the others how far I have read: as far as the screen shows, while I look at it.
pub fn read(be: &mut Be, w: &Window, cx: &mut Context<Be>) {
    let Some(t) = &be.talk else { return };
    if t.still || !w.is_window_active() || be.dialog.is_some() || t.lines.is_empty() { return; }
    let (room, low) = (t.room, t.low());
    let n = if low >= t.lines.len() && t.log(be).is_some_and(|l| l.end) { be.s().rooms.get(&room).map_or(0, |r| r.n) } else { t.lines[..low.min(t.lines.len())].iter().rev().find_map(|l| match l { Line::Said { m, .. } if m.n > 0 => Some(m.n), _ => None }).unwrap_or(0) };
    if n == 0 { return; }
    be.e.read_to(room, n);
    let calls: Vec<Id> = chat::calls(be.s(), room).into_iter().filter(|i| be.s().notes.get(i).is_some_and(|x| x.data.get("n").and_then(Value::as_i64).is_none_or(|k| k <= n))).collect();
    if !calls.is_empty() { be.e.step(act::read_notes(&calls, true)); cx.notify(); }
}
/// After every change of the data, and when the window comes to the front or goes to the back.
pub fn stir(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    if be.talk.is_none() { return; }
    cx.on_next_frame(w, |be, w, cx| { fetch(be); read(be, w, cx); });
}
pub fn front(be: &mut Be, on: bool, w: &mut Window, cx: &mut Context<Be>) {
    if let Some(t) = &mut be.talk {
        if on { stir(be, w, cx); } else { let n = be.e.store.my_mark(t.room); if be.e.store.unread(t.room) == 0 { t.from = Some(n); t.made = 0; } quiet(be); }
    }
}
/// A page of a room came, or did not.
pub fn hear(be: &mut Be, room: Id, want: Want, ok: bool, w: &mut Window, cx: &mut Context<Be>) {
    let Some(tk) = be.talk.as_mut().filter(|t| t.room == room) else { return };
    tk.rest = (!ok).then(|| Instant::now() + Duration::from_secs(8));
    if !ok && want != Want::Latest && tk.goal.take().is_some() { be.bad(t("That message can't be loaded right now", "Chưa tải được tin nhắn đó"), cx); }
    else if ok && want == Want::Latest && tk.goal.is_none() && tk.from.is_none() { tk.list.set_follow_mode(FollowMode::Tail); }
    if !ok { cx.spawn_in(w, async move |be, cx| { cx.background_executor().timer(Duration::from_millis(8100)).await; let _ = be.update_in(cx, |be, _, cx| { fetch(be); cx.notify(); }); }).detach(); }
    stir(be, w, cx);
    cx.notify();
}
/// The server refused a message: its words go back to where they were written.
pub fn unsaid(be: &mut Be, room: Id, words: String, cx: &mut Context<Be>) {
    match be.talk.as_ref().filter(|t| t.room == room && t.edit.is_none()).map(|t| t.say.clone()) {
        Some(f) => f.update(cx, |f, cx| { let now = f.text().to_string(); f.set(if now.trim().is_empty() { words } else { format!("{words}\n{now}") }, cx); }),
        None => { let k = draft_key(room); let now = be.prefs.texts.get(&k).cloned().unwrap_or_default(); keep_text(be, k, if now.trim().is_empty() { words } else { format!("{words}\n{now}") }); be.save_prefs(); }
    }
}
/// Others said something. Whoever is not looking at it hears of it.
pub fn news(be: &mut Be, ch: &[Change], w: &mut Window, cx: &mut Context<Be>) {
    for c in ch.iter().filter(|c| c.m == "message") {
        let Some(m) = c.v.as_ref().and_then(|v| serde_json::from_value::<Message>(v.clone()).ok()) else { continue };
        // Only one that was just said, not one that was changed.
        if m.edited_at.is_some() || m.deleted_at.is_some() || !ch.iter().any(|x| x.m == "room" && x.id == m.room_id && x.v.as_ref().is_some_and(|v| v["n"].as_i64() == Some(m.n) && v["last"]["id"].as_str().and_then(Id::parse) == Some(m.id))) || date::now() - m.created_at > 120_000 { continue; }
        let Some(r) = be.s().rooms.get(&m.room_id).cloned() else { continue };
        let active = w.is_window_active();
        let looking = active && be.talk.as_ref().is_some_and(|t| t.room == r.id && t.low() + 1 >= t.lines.len());
        if looking || !chat::rings(be.s(), &r, &m) { continue; }
        let s = be.s();
        let who = m.user_id.and_then(|u| s.users.get(&u)).map_or(String::new(), |u| u.name.to_string());
        let (words, place) = (chat::peek(s, &chat::glimpse(&m), false), if r.kind == RoomKind::Dm { who.clone() } else { format!("{who} · {}", chat::title(s, &r)) });
        be.sound(crate::sound::When::Chat);
        if active { be.toast_open(format!("{place}: {}", text::truncate(&words, 70)), r.id, cx); }
        else if !be.prefs.quiet { be.tell_system(r.id, place, words, w, cx); }
    }
}

// ---- writing
fn typing_now(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(t) = &mut be.talk else { return };
    let (room, s) = (t.room, t.say.read(cx).text().to_string());
    if t.edit.is_none() { keep_text(be, draft_key(room), s.clone()); }
    if s.trim().is_empty() { quiet(be); }
    else if let Some(t) = &mut be.talk {
        let first = t.typed.is_none();
        t.typed = Some(Instant::now());
        be.e.at(Some(room), true);
        if first { cx.spawn_in(w, async move |be, cx| loop { cx.background_executor().timer(Duration::from_millis(1000)).await; let go = be.update_in(cx, |be, _, _| { if be.talk.as_ref().and_then(|t| t.typed).is_some_and(|x| x.elapsed() < PAUSE) { return true; } quiet(be); false }); if !go.unwrap_or(false) { break; } }).detach(); }
    }
    cx.notify();
}
/// I stopped writing.
fn quiet(be: &mut Be) { if let Some(t) = &mut be.talk && t.typed.take().is_some() { let r = t.room; be.e.at(Some(r), false); } }
fn focus(be: &Be, w: &mut Window, cx: &mut Context<Be>) { let h = be.rests(cx); w.focus(&h, cx); }
/// Whether there is a field to write in: not in a room that was put away.
pub fn may_write(be: &Be, room: Id) -> bool { be.s().rooms.get(&room).is_some_and(|r| r.archived_at.is_none()) }
pub fn send(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(tk) = &be.talk else { return };
    let (room, f, words) = (tk.room, tk.say.clone(), tk.say.read(cx).text().trim().to_string());
    if be.media.jobs.iter().any(|j| j.room == Some(room) && !matches!(j.stage, media::Stage::Bad(_))) { return be.say(t("A file is still on its way. Wait a moment.", "File đang tải lên, chờ một chút nhé."), cx); }
    if let Some((id, was)) = tk.edit.clone() {
        let Some(m) = be.s().messages.get(&id).cloned() else { return stop_edit(be, w, cx) };
        if words.is_empty() && m.poll.is_none() { return drop_message(be, id, w, cx); }
        if words != *m.body { let s = chat::edit(be.s(), &m, &words); be.quiet(s, w, cx); }
        if let Some(t) = &mut be.talk { t.edit = None; }
        f.update(cx, |f, cx| f.set(was, cx));
        quiet(be);
        return cx.notify();
    }
    if words.is_empty() { return; }
    let (_, step) = chat::send(be.s(), room, Said { body: &words, reply: tk.reply, ..Said::default() });
    be.quiet(step, w, cx);
    f.update(cx, |f, cx| f.set("", cx));
    be.prefs.texts.remove(&draft_key(room));
    if let Some(t) = &mut be.talk { (t.reply, t.from, t.still, t.made) = (None, None, false, 0); }
    quiet(be);
    to_end(be, cx);
}
/// The latest messages, wherever I am.
pub fn to_end(be: &mut Be, cx: &mut Context<Be>) {
    let Some(t) = &mut be.talk else { return };
    let room = t.room;
    (t.goal, t.from) = (None, t.from.filter(|_| t.list.is_following_tail()));
    t.made = 0;
    t.list.set_follow_mode(FollowMode::Tail);
    if be.s().log(room).is_some_and(|l| !l.end) { be.e.page(room, Want::Latest); }
    cx.notify();
    // A message that still waits by then shows a clock.
    cx.spawn(async move |be, cx| { cx.background_executor().timer(Duration::from_millis(1600)).await; let _ = be.update(cx, |_, cx| cx.notify()); }).detach();
}
/// Shows one message, also when it has to be fetched first.
pub fn jump(be: &mut Be, id: Id, n: i64, cx: &mut Context<Be>) {
    lay(be);
    let Some(t) = &mut be.talk else { return };
    let room = t.room;
    if t.place(id).is_some() { light(t, id); }
    else if n > 0 { t.goal = Some(n); be.e.page(room, Want::Around(n)); }
    cx.notify();
}
pub fn jump_to(be: &mut Be, n: i64, cx: &mut Context<Be>) { lay(be); let id = be.talk.as_ref().and_then(|t| numbered(&t.lines, n)); jump(be, id.unwrap_or(Id::EVERYONE), n, cx); }
/// The message with this number. When it was deleted, the place where it stood.
fn numbered(l: &[Line], n: i64) -> Option<Id> { l.iter().rev().find(|l| matches!(l, Line::Said { m, .. } if m.n > 0 && m.n <= n)).and_then(Line::id).filter(|_| l.iter().any(|l| matches!(l, Line::Said { m, .. } if m.n >= n || m.n == 0)) || l.iter().any(|l| matches!(l, Line::Said { m, .. } if m.n == n))) }
fn light(t: &mut Talk, id: Id) {
    let Some(i) = t.place(id) else { return };
    let seen = t.list.bounds_for_item(i).is_some_and(|b| b.top() > t.list.viewport_bounds().top() + px(8.) && b.bottom() < t.list.viewport_bounds().bottom());
    if !seen { t.list.scroll_to(ListOffset { item_ix: i.saturating_sub(2), offset_in_item: px(0.) }); }
    t.turn += 1;
    t.lit = Some((id, t.turn));
}
pub fn reply_to(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    if be.talk.as_ref().is_some_and(|t| t.edit.is_some()) { stop_edit(be, w, cx); }
    if let Some(t) = &mut be.talk { t.reply = Some(id); }
    focus(be, w, cx);
    cx.notify();
}
pub fn start_edit(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let Some(m) = be.s().messages.get(&id).cloned() else { return };
    let Some(t) = &mut be.talk else { return };
    let was = t.edit.take().map_or_else(|| t.say.read(cx).text().to_string(), |e| e.1);
    (t.edit, t.reply) = (Some((id, was)), None);
    t.say.clone().update(cx, |f, cx| { f.set(&*m.body, cx); f.to_end(cx); });
    focus(be, w, cx);
    cx.notify();
}
fn stop_edit(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(t) = &mut be.talk else { return };
    if let Some((_, was)) = t.edit.take() { t.say.clone().update(cx, |f, cx| f.set(was, cx)); }
    focus(be, w, cx);
    cx.notify();
}
/// The last one that I wrote here.
fn edit_last(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let me = be.me();
    let id = be.talk.as_ref().filter(|t| t.edit.is_none()).and_then(|t| t.lines.iter().rev().find_map(|l| match l { Line::Said { m, .. } if m.user_id == me && m.via.is_none() && m.n > 0 && m.poll.is_none() && m.fwd.is_none() => Some(m.id), _ => None }));
    if let Some(i) = id { start_edit(be, i, w, cx); }
}
/// One thing at a time: the change, the answer, the panel, and then the field itself.
fn escape(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(t) = &mut be.talk else { return };
    if t.edit.is_some() { return stop_edit(be, w, cx); }
    if t.reply.take().is_none() && t.side.take().is_none() { let f = be.focus.clone(); w.focus(&f, cx); }
    cx.notify();
}
fn drop_message(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    confirm(be, t("Delete this message?", "Xóa tin nhắn này?"), t("It goes for everyone, with its files. This can't be undone.", "Tin và file đi kèm sẽ mất với cả nhóm. Không hoàn tác được."), t("Delete", "Xóa"), w, cx, move |be, w, cx| { if let Some(m) = be.s().messages.get(&id).cloned() { let s = chat::delete(&m); be.quiet(s, w, cx); } if be.talk.as_ref().is_some_and(|t| t.edit.as_ref().is_some_and(|e| e.0 == id)) { stop_edit(be, w, cx); } });
}
fn flip(be: &mut Be, id: Id, e: &str, w: &mut Window, cx: &mut Context<Be>) { if let Some(m) = be.s().messages.get(&id).cloned() { let s = chat::react(be.s(), &m, e); be.quiet(s, w, cx); } }
fn react_to(be: &mut Be, at: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) { crate::emoji::open(be, at, true, w, cx, move |be, p, w, cx| { let k = p.key(); crate::emoji::used(be, k.clone()); flip(be, id, &k, w, cx); }); }
fn pin(be: &mut Be, id: Id, on: bool, w: &mut Window, cx: &mut Context<Be>) {
    let Some(m) = be.s().messages.get(&id).cloned() else { return };
    if on && be.s().rooms.get(&m.room_id).is_some_and(|r| r.pins.len() >= 50) { return be.bad(t("There are 50 pinned messages already", "Đã có 50 tin được ghim rồi"), cx); }
    let s = chat::pin(be.s(), &m, on);
    be.quiet(s, w, cx);
}

// ---- menus
fn line_item() -> Item { let mut i = head(""); i.head = false; i }
fn message_menu(be: &mut Be, spot: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let at = spot.clone();
    menu::open(be, spot, None, Rc::new(move |be, _| {
        let s = be.s();
        let (Some(m), Some(r)) = (s.messages.get(&id).cloned(), s.messages.get(&id).and_then(|m| s.rooms.get(&m.room_id)).cloned()) else { return vec![] };
        let (mine, open, sent) = (m.user_id == be.me(), r.archived_at.is_none(), m.n > 0);
        let mut v = vec![];
        if sent { let at = at.clone(); v.push(icon_item(Icon::SMILEY, t("React", "Thả cảm xúc"), move |be, w, cx| react_to(be, at.clone(), id, w, cx))); }
        if sent && open { v.push(icon_item(Icon::ARROW_BEND_UP_LEFT, t("Reply", "Trả lời"), move |be, w, cx| reply_to(be, id, w, cx))); }
        if sent { v.push(icon_item(Icon::ARROW_BEND_UP_RIGHT, t("Forward", "Chuyển tiếp"), { let at = at.clone(); move |be, w, cx| forward(be, at.clone(), id, w, cx) }).more()); }
        if mine && m.fwd.is_none() && open { v.push(icon_item(Icon::PENCIL_SIMPLE, t("Edit", "Sửa"), move |be, w, cx| start_edit(be, id, w, cx)).key("↑")); }
        if sent { let on = r.pins.iter().any(|p| p.id == id); v.push(icon_item(if on { Icon::PUSH_PIN_FILL } else { Icon::PUSH_PIN }, if on { t("Unpin", "Bỏ ghim") } else { t("Pin", "Ghim") }, move |be, w, cx| pin(be, id, !on, w, cx))); }
        v.extend(crate::links::unhide(be, &format!("m{id}")));
        v.push(line_item());
        let (body, plain) = (m.body.to_string(), md::plain(&m.body));
        if !body.is_empty() { v.push(icon_item(Icon::COPY, t("Copy text", "Chép nội dung"), move |be, _, cx| be.copy(if plain.is_empty() { body.clone() } else { plain.clone() }, t("Copied", "Đã chép"), cx))); }
        if sent {
            let link = format!("{}/chat/{}/{}", be.e.url(), r.id, m.n);
            v.push(icon_item(Icon::LINK_SIMPLE, t("Copy link", "Chép link"), move |be, _, cx| be.copy(link.clone(), t("Link copied", "Đã chép link"), cx)));
            if be.can() {
                v.push(icon_item(Icon::PLUS, t("New issue from this", "Tạo issue từ tin này"), move |be, w, cx| to_issue(be, id, w, cx)));
                v.push(icon_item(Icon::CHATS_CIRCLE, t("New room from this", "Tạo nhóm chat từ tin này"), move |be, w, cx| { let name = be.s().messages.get(&id).map_or(String::new(), |m| text::truncate(&chat::glimpse(m).text, 40)); room_form(be, None, &name, None, Some(id), w, cx); }));
            }
            if !chat::is_notes(s, &r) { let at = at.clone(); v.push(icon_item(Icon::CHECKS, t("Who has seen it", "Ai đã xem"), move |be, w, cx| who_saw(be, at.clone(), id, w, cx)).more()); }
            if !mine { v.push(icon_item(Icon::CHAT_CIRCLE_DOTS, t("Unread from here", "Chưa đọc từ đây"), move |be, w, cx| unread_from(be, id, w, cx))); }
        }
        if let Some(p) = m.poll.as_ref().filter(|_| mine || be.admin()) { let shut = chat::over(p, date::now()); v.push(icon_item(if shut { Icon::LOCK_OPEN } else { Icon::LOCK_SIMPLE }, if shut { t("Open the poll again", "Mở lại bình chọn") } else { t("Close the poll", "Đóng bình chọn") }, move |be, w, cx| close_poll(be, id, !shut, w, cx))); }
        if mine || be.admin() { v.push(icon_item(Icon::TRASH, t("Delete", "Xóa"), move |be, w, cx| drop_message(be, id, w, cx)).bad()); }
        v
    }), w, cx);
}
fn close_poll(be: &mut Be, id: Id, shut: bool, w: &mut Window, cx: &mut Context<Be>) { if let Some(s) = be.s().messages.get(&id).and_then(|m| chat::close_poll(m, shut)) { be.quiet(s, w, cx); } }
fn who_saw(be: &mut Be, at: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, at, None, Rc::new(move |be, _| {
        let s = be.s();
        let Some((m, r)) = s.messages.get(&id).and_then(|m| Some((m, s.rooms.get(&m.room_id)?))) else { return vec![] };
        let (yes, no) = chat::readers(s, r, m);
        let mut v = vec![];
        for (name, l) in [(t("Seen by", "Đã xem"), yes), (t("Not yet", "Chưa xem"), no)] { if !l.is_empty() { v.push(head(format!("{name} ({})", l.len()))); v.extend(l.into_iter().map(|u| { let i = u.id; item(Sign::Person(Some(u.clone())), u.name.to_string(), move |be, w, cx| direct(be, i, w, cx)) })); } }
        v
    }), w, cx);
}
fn who_voted(be: &mut Be, at: Spot, id: Id, choice: Str, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, at, None, Rc::new(move |be, _| {
        let s = be.s();
        let Some(p) = s.messages.get(&id).and_then(|m| m.poll.as_ref()) else { return vec![] };
        let mut v = vec![head(p.opts.iter().find(|o| o.id == choice).map_or(String::new(), |o| text::truncate(&o.text, 40)))];
        v.extend(p.votes.get(&*choice).into_iter().flatten().filter_map(|u| s.users.get(u)).map(|u| { let i = u.id; item(Sign::Person(Some(u.clone())), u.name.to_string(), move |be, w, cx| direct(be, i, w, cx)) }));
        v
    }), w, cx);
}
/// Picks a room by name.
fn choose_room(be: &mut Be, at: Spot, hint: &'static str, not: Option<Id>, pick: impl Fn(&mut Be, Id, &mut Window, &mut Context<Be>) + 'static, w: &mut Window, cx: &mut Context<Be>) {
    let pick = Rc::new(pick);
    menu::open(be, at, Some(hint), Rc::new(move |be, q| {
        let (s, f) = (be.s(), text::fold(q));
        chat::rooms(s, false).into_iter().filter(|r| Some(r.id) != not && (q.is_empty() || text::score(&text::fold(&chat::title(s, r)), &f).is_some())).map(|r| { let (p, i) = (pick.clone(), r.id); item(sign(be, &r), chat::title(s, &r), move |be, w, cx| p(be, i, w, cx)) }).collect()
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.wide = 290.; }
}
fn forward(be: &mut Be, at: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    choose_room(be, at, t("Forward to…", "Chuyển tới…"), None, move |be, to, w, cx| {
        let Some(m) = be.s().messages.get(&id).cloned() else { return };
        pass_on(be, &m, to, w, cx);
        if be.route == Route::Room(to) { to_end(be, cx); } else { let n = be.s().rooms.get(&to).map_or(String::new(), |r| chat::title(be.s(), r)); be.toast_open(t(format!("Forwarded to {n}"), format!("Đã chuyển tới {n}")), to, cx); }
    }, w, cx);
}
fn pass_on(be: &mut Be, m: &Message, to: Id, w: &mut Window, cx: &mut Context<Be>) {
    // A poll stays where it is: only its question goes along.
    let words = match &m.poll { Some(p) => format!("{}\n\n**{}**\n{}", m.body, p.q, p.opts.iter().map(|o| format!("- {}", o.text)).collect::<Vec<_>>().join("\n")).trim().to_string(), None => m.body.to_string() };
    let (_, s) = chat::send(be.s(), to, Said { body: &words, fwd: m.fwd.or(m.user_id), ..Said::default() });
    be.quiet(s, w, cx);
}
fn to_issue(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let s = be.s();
    let Some((m, r)) = s.messages.get(&id).and_then(|m| Some((m.clone(), s.rooms.get(&m.room_id)?.clone()))) else { return };
    let who = m.user_id.and_then(|u| s.users.get(&u)).map_or(String::new(), |u| u.name.to_string());
    let (title, link) = (text::truncate(chat::glimpse(&m).text.lines().next().unwrap_or(""), 120), format!("{}/chat/{}/{}", be.e.url(), r.id, m.n));
    let words = m.body.lines().map(|l| if l.starts_with("![") { l.to_string() } else { format!("> {l}") }).collect::<Vec<_>>().join("\n");
    let body = t(format!("{words}\n\n[{who} in {}]({link})", md::escape_name(&chat::title(s, &r))), format!("{words}\n\n[{who} trong {}]({link})", md::escape_name(&chat::title(s, &r))));
    crate::create::open(be, json!({"projectId": r.project_id}), w, cx);
    if let Some(d) = &be.draft { let (a, b) = (d.title.clone(), d.body.clone()); a.update(cx, |f, cx| { f.set(title, cx); f.select_all(cx); }); b.update(cx, |f, cx| f.set(body, cx)); }
}
fn unread_from(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let Some(m) = be.s().messages.get(&id).cloned() else { return };
    be.e.store.unmark(m.room_id);
    if let Some(s) = chat::seat(be.s(), m.room_id, json!({"read": m.n - 1})) { be.quiet(s, w, cx); }
    if let Some(t) = &mut be.talk { (t.still, t.from, t.made) = (true, Some(m.n - 1), 0); }
    be.say(t("Marked as unread", "Đã đánh dấu chưa đọc"), cx);
}
pub fn mark_read(be: &mut Be, room: Id, cx: &mut Context<Be>) {
    let n = be.s().rooms.get(&room).map_or(0, |r| r.n);
    be.e.read_to(room, n);
    let l = chat::calls(be.s(), room);
    if !l.is_empty() { be.e.step(act::read_notes(&l, true)); }
    cx.notify();
}
/// What can be done with a room.
pub fn room_menu(be: &mut Be, spot: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let at = spot.clone();
    menu::open(be, spot, None, Rc::new(move |be, _| {
        let s = be.s();
        let Some(r) = s.rooms.get(&id).cloned() else { return vec![] };
        let (star, level, boss) = (s.seat(id).is_some_and(|x| x.star), chat::level(s, id), r.created_by == be.me() || be.admin());
        let mut v = vec![icon_item(if star { Icon::STAR_FILL } else { Icon::STAR }, if star { t("Remove from the top", "Bỏ khỏi đầu danh sách") } else { t("Keep at the top", "Giữ ở đầu danh sách") }, move |be, w, cx| if let Some(s) = chat::seat(be.s(), id, json!({"star": !star})) { be.quiet(s, w, cx); })];
        if s.unread(id) > 0 { v.push(icon_item(Icon::CHECKS, t("Mark as read", "Đánh dấu đã đọc"), move |be, _, cx| mark_read(be, id, cx))); }
        let link = format!("{}/chat/{id}", be.e.url());
        if r.kind == RoomKind::Room { v.push(icon_item(Icon::LINK_SIMPLE, t("Copy link", "Chép link"), move |be, _, cx| be.copy(link.clone(), t("Link copied", "Đã chép link"), cx))); }
        if be.route == Route::Room(id) { v.push(icon_item(Icon::EXPORT, t("Copy what is loaded", "Chép đoạn đang mở"), move |be, _, cx| { let x = chat::export(be.s(), id); be.copy(x, t("Copied", "Đã chép"), cx); })); }
        if !chat::is_notes(s, &r) {
            v.push(head(t("Tell me about", "Báo cho mình")));
            for (l, name) in LEVELS() { v.push(icon_item(level_icon(l), name, move |be, w, cx| set_level(be, id, l, w, cx)).on(l == level)); }
        }
        if r.kind == RoomKind::Room && be.can() {
            v.push(line_item());
            v.push(icon_item(Icon::PENCIL_SIMPLE, t("Edit the room", "Sửa nhóm chat"), move |be, w, cx| if let Some(r) = be.s().rooms.get(&id).cloned() { room_form(be, Some(r), "", None, None, w, cx); }));
            if r.member_ids.is_some() { let at = at.clone(); v.push(icon_item(Icon::USER_PLUS, t("Bring someone in", "Thêm người vào"), move |be, w, cx| bring(be, at.clone(), id, w, cx)).more()); }
            let off = r.archived_at.is_some();
            v.push(icon_item(Icon::ARCHIVE, if off { t("Open it again", "Mở lại") } else { t("Put away", "Cất đi") }, move |be, w, cx| { be.quiet(chat::update_room(id, json!({"archived": !off})), w, cx); if !off { be.say(t("Put away. It stays under Chat, at the end.", "Đã cất. Nhóm vẫn nằm ở cuối trang Chat."), cx); } }));
            if r.member_ids.is_some() { v.push(icon_item(Icon::SIGN_OUT, t("Leave", "Rời nhóm chat"), move |be, w, cx| leave(be, id, w, cx)).bad()); }
            if boss { v.push(icon_item(Icon::TRASH, t("Delete the room", "Xóa nhóm chat"), move |be, w, cx| drop_room(be, id, w, cx)).bad()); }
        }
        v
    }), w, cx);
}
#[allow(non_snake_case)]
fn LEVELS() -> [(Level, &'static str); 3] { [(Level::All, t("Every message", "Mọi tin nhắn")), (Level::Mentions, t("Only what calls me", "Chỉ khi nhắc tới mình")), (Level::None, t("Nothing", "Không báo gì"))] }
fn level_icon(l: Level) -> Icon { match l { Level::All => Icon::BELL, Level::Mentions => Icon::AT, Level::None => Icon::BELL_SLASH } }
fn set_level(be: &mut Be, id: Id, l: Level, w: &mut Window, cx: &mut Context<Be>) { if let Some(s) = chat::seat(be.s(), id, json!({"level": l})) { be.quiet(s, w, cx); } }
fn bring(be: &mut Be, at: Spot, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, at, Some(t("Who?", "Ai nào?")), Rc::new(move |be, q| {
        let Some(l) = be.s().rooms.get(&id).and_then(|r| r.member_ids.clone()) else { return vec![] };
        query::people(be.s(), false).into_iter().filter(|u| !l.contains(&u.id) && (q.is_empty() || text::score(&text::fold(&u.name), &text::fold(q)).is_some())).map(|u| { let (mut l, i) = (l.clone(), u.id); l.push(i); item(Sign::Person(Some(u.clone())), u.name.to_string(), move |be, w, cx| be.quiet(chat::update_room(id, json!({"memberIds": l})), w, cx)) }).collect()
    }), w, cx);
}
fn leave(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    confirm(be, t("Leave this room?", "Rời nhóm chat này?"), t("Someone inside has to bring you back in.", "Muốn vào lại thì phải có người trong nhóm thêm bạn."), t("Leave", "Rời đi"), w, cx, move |be, w, cx| { if let Some(s) = be.s().rooms.get(&id).cloned().and_then(|r| chat::leave(be.s(), &r)) { if be.route == Route::Room(id) { be.go(Route::Chat, w, cx); } be.quiet(s, w, cx); } });
}
fn drop_room(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let name = be.s().rooms.get(&id).map_or(String::new(), |r| chat::title(be.s(), r));
    confirm(be, t("Delete this room?", "Xóa nhóm chat này?"), t(format!("{name} goes for everyone, with all its messages and files. This can't be undone. To only hide it, put it away."), format!("{name} cùng mọi tin nhắn và file sẽ mất với cả nhóm. Không hoàn tác được. Nếu chỉ muốn ẩn, hãy chọn Cất đi.")), t("Delete", "Xóa hẳn"), w, cx, move |be, w, cx| { if be.route == Route::Room(id) { be.go(Route::Chat, w, cx); } be.quiet(chat::delete_room(id), w, cx); });
}
/// The chat with one person, or my own notes.
pub fn direct(be: &mut Be, with: Id, w: &mut Window, cx: &mut Context<Be>) {
    let Some((id, step)) = chat::direct(be.s(), with) else { return };
    if let Some(s) = step { if !be.can() { return be.bad(t("Someone else has to start the chat: you have a viewer seat.", "Bạn đang ở quyền chỉ xem, hãy để người kia nhắn trước."), cx); } be.quiet(s, w, cx); }
    be.go(Route::Room(id), w, cx);
}
pub fn new_menu(be: &mut Be, at: Spot, w: &mut Window, cx: &mut Context<Be>) {
    menu::open(be, at, Some(t("Whom do you want to write to?", "Bạn muốn nhắn ai?")), Rc::new(|be, q| {
        let mut v = vec![];
        if be.can() { let name = q.to_string(); v.push(icon_item(Icon::CHATS_CIRCLE, if q.is_empty() { t("New room…", "Tạo nhóm chat…").to_string() } else { t(format!("New room “{q}”"), format!("Tạo nhóm “{q}”")) }, move |be, w, cx| room_form(be, None, &name, None, None, w, cx))); }
        v.extend(query::people(be.s(), false).into_iter().filter(|u| q.is_empty() || text::score(&text::fold(&format!("{} {}", u.name, u.handle)), &text::fold(q)).is_some()).map(|u| { let i = u.id; let me = Some(i) == be.me(); item(Sign::Person(Some(u.clone())), if me { t("My notes", "Ghi chú của mình").into() } else { u.name.to_string() }, move |be, w, cx| direct(be, i, w, cx)) }));
        v
    }), w, cx);
    if let Some(m) = be.menus.last_mut() { m.wide = 270.; }
}
/// The room of a project: straight into the only one, a choice between several, and a new one when there is none.
pub fn of_project(be: &mut Be, project: Id, w: &mut Window, cx: &mut Context<Be>) {
    let l: Vec<_> = chat::rooms(be.s(), false).into_iter().filter(|r| r.project_id == Some(project)).collect();
    let make = move |be: &mut Be, w: &mut Window, cx: &mut Context<Be>| { let name = be.s().projects.get(&project).map_or(String::new(), |p| p.name.to_string()); room_form(be, None, &name, Some(project), None, w, cx); };
    match &*l {
        [] if be.can() => make(be, w, cx),
        [] => be.say(t("This project has no chat yet", "Project này chưa có nhóm chat"), cx),
        [r] => be.go(Route::Room(r.id), w, cx),
        _ => menu::open(be, Spot::Named("p-chat".into()), None, Rc::new(move |be, _| {
            let mut v: Vec<Item> = l.iter().map(|r| { let i = r.id; item(sign(be, r), chat::title(be.s(), r), move |be, w, cx| be.go(Route::Room(i), w, cx)) }).collect();
            if be.can() { v.push(line_item()); v.push(icon_item(Icon::PLUS, t("New room", "Tạo nhóm chat"), make)); }
            v
        }), w, cx),
    }
}
/// The form for a new room, or for one that is there. `first` is a message to begin with.
pub fn room_form(be: &mut Be, r: Option<Arc<Room>>, name: &str, project: Option<Id>, first: Option<Id>, w: &mut Window, cx: &mut Context<Be>) {
    let id = r.as_ref().map(|r| r.id);
    let mut ps = vec![(String::new(), t("None", "Không").to_string())];
    ps.extend(query::projects(be.s()).into_iter().filter(|p| p.archived_at.is_none()).map(|p| (p.id.to_string(), p.name.to_string())));
    let now = r.as_ref().and_then(|r| r.project_id).or(project).filter(|p| ps.iter().any(|x| x.0 == p.to_string())).map_or(String::new(), |p| p.to_string());
    let may = r.as_ref().is_none_or(|r| r.created_by == be.me() || be.admin());
    let mut f = Form::new(if id.is_some() { t("Edit the room", "Sửa nhóm chat") } else { t("New room", "Tạo nhóm chat") }, if id.is_some() { t("Save", "Lưu") } else { t("Create", "Tạo") }, move |be, m, w, cx| {
        let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        if s("name").is_empty() { return wrong(be, t("Give it a name", "Đặt tên đã nhé"), cx); }
        let (project, only) = (Id::parse(&s("project")), m.get("only").and_then(|v| serde_json::from_value::<Option<Vec<Id>>>(v.clone()).ok()).flatten());
        match id {
            Some(id) => { let mut v = json!({"name": s("name"), "icon": s("icon"), "topic": s("topic"), "projectId": project}); if m.contains_key("only") { v["memberIds"] = json!(only); } save(be, chat::update_room(id, v), w, cx, |_, _, _| {}); }
            None => { let (id, step) = chat::new_room(be.s(), &s("name"), &s("icon"), &s("topic"), project, only); save(be, step, w, cx, move |be, w, cx| { if let Some(m) = first.and_then(|f| be.s().messages.get(&f)).cloned() { pass_on(be, &m, id, w, cx); } be.go(Route::Room(id), w, cx); }); }
        }
    }).text(be, "name", t("Name", "Tên"), r.as_ref().map_or(name, |r| &r.name), Kind::Line, "", w, cx)
        .with("icon", t("Picture", "Biểu tượng"), Of::Emoji(r.as_ref().map(|r| r.icon.to_string()).filter(|i| !i.is_empty()).unwrap_or("💬".into()), ROOM_ICONS))
        .text(be, "topic", t("What it is for", "Nói về chuyện gì"), r.as_ref().map_or("", |r| &r.topic), Kind::Line, "", w, cx);
    if may { f = f.with("only", t("Who is in it", "Ai trong nhóm"), Of::People(r.as_ref().and_then(|r| r.member_ids.as_ref()).map(|l| l.to_vec()))); }
    if ps.len() > 1 { f = f.with("project", "Project", Of::Pick(now, ps)); }
    f.open(be, w, cx);
    let _ = ICONS;
}
const ROOM_ICONS: &[&str] = &["💬", "🎉", "💡", "🎮", "🤪", "🍜", "📣", "🐛", "🎨", "🎵", "🏝️", "🔥", "☕", "📚", "🚀", "❤️"];

// ---- a new poll
pub struct Asking { room: Id, q: Entity<Field>, opts: Vec<Entity<Field>>, multi: bool, anon: bool, add: bool, /** So long from now on. */ ends: Option<Ms>, error: Option<String>, subs: Vec<Subscription> }
pub fn new_poll(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(room) = be.talk.as_ref().map(|t| t.room) else { return };
    let q = be.field(Kind::Line, t("What shall we have for lunch?", "Trưa nay ăn gì?"), w, cx);
    let mut subs = vec![cx.subscribe_in(&q, w, |be, _, e, w, cx| match e {
        FieldEvent::Submit | FieldEvent::Down => if let Some(Dialog::Poll(a)) = &be.dialog { let h = a.opts[0].read(cx).focus.clone(); w.focus(&h, cx); },
        FieldEvent::Escape => be.close_dialog(w, cx), FieldEvent::Change => { if let Some(Dialog::Poll(a)) = &mut be.dialog { a.error = None; } cx.notify(); } _ => {}
    })];
    let opts: Vec<_> = (0..2).map(|_| choice_field(be, &mut subs, w, cx)).collect();
    let h = q.read(cx).focus.clone();
    be.show(Dialog::Poll(Asking { room, q, opts, multi: false, anon: false, add: true, ends: None, error: None, subs }), cx);
    w.focus(&h, cx);
}
fn choice_field(be: &mut Be, subs: &mut Vec<Subscription>, w: &mut Window, cx: &mut Context<Be>) -> Entity<Field> {
    let f = be.field(Kind::Line, t("A choice", "Một lựa chọn"), w, cx);
    f.update(cx, |f, _| f.max = 120);
    subs.push(cx.subscribe_in(&f, w, |be, f, e, w, cx| {
        let Some(Dialog::Poll(a)) = &be.dialog else { return };
        let n = a.opts.iter().position(|x| x == f).unwrap_or(0);
        let to = |i: usize, w: &mut Window, cx: &mut Context<Be>, a: &Asking| if let Some(x) = a.opts.get(i) { let h = x.read(cx).focus.clone(); w.focus(&h, cx); };
        match e {
            FieldEvent::Submit => if f.read(cx).strong || n + 1 >= a.opts.len() { send_poll(be, w, cx) } else { to(n + 1, w, cx, a) },
            FieldEvent::Down => to(n + 1, w, cx, a),
            FieldEvent::Up => if n > 0 { to(n - 1, w, cx, a) } else { let h = a.q.read(cx).focus.clone(); w.focus(&h, cx); },
            FieldEvent::Escape => be.close_dialog(w, cx),
            // There is always an empty line for one more.
            FieldEvent::Change => { let more = a.opts.len() < chat::OPTIONS && a.opts.last().is_some_and(|x| !x.read(cx).is_empty()); if more { let mut subs = vec![]; let f = choice_field(be, &mut subs, w, cx); if let Some(Dialog::Poll(a)) = &mut be.dialog { a.opts.push(f); a.subs.extend(subs); } } if let Some(Dialog::Poll(a)) = &mut be.dialog { a.error = None; } cx.notify(); }
            _ => {}
        }
    }));
    f
}
pub fn send_poll(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(Dialog::Poll(a)) = &mut be.dialog else { return };
    let ask = Ask { q: a.q.read(cx).trimmed().into(), opts: a.opts.iter().map(|o| o.read(cx).text().to_string()).collect(), multi: a.multi, anon: a.anon, add: a.add, ends: a.ends.map(|e| date::now() + e) };
    if !ask.ready() { a.error = Some(if ask.q.is_empty() { t("Ask something first", "Viết câu hỏi đã nhé") } else { t("Give at least two different choices", "Cần ít nhất hai lựa chọn khác nhau") }.into()); return cx.notify(); }
    let room = a.room;
    let reply = be.talk.as_ref().and_then(|t| t.reply);
    let (_, s) = chat::send(be.s(), room, Said { body: "", reply, poll: Some(ask), ..Said::default() });
    be.close_dialog(w, cx);
    be.quiet(s, w, cx);
    if let Some(t) = &mut be.talk { (t.reply, t.from, t.made) = (None, None, 0); }
    focus(be, w, cx);
    to_end(be, cx);
}
fn add_choice(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    Form::new(t("Add a choice", "Thêm lựa chọn"), t("Add", "Thêm"), move |be, m, w, cx| {
        let s = m["text"].as_str().unwrap_or("").to_string();
        match be.s().messages.get(&id).cloned().and_then(|m| chat::add_choice(be.s(), &m, &s)) { Some(s) => { be.close_dialog(w, cx); be.quiet(s, w, cx); focus(be, w, cx); } None => wrong(be, if s.is_empty() { t("Write the choice first", "Viết lựa chọn đã nhé") } else { t("This choice is there already", "Đã có lựa chọn này rồi") }, cx) }
    }).text(be, "text", t("Choice", "Lựa chọn"), "", Kind::Line, "", w, cx).open(be, w, cx);
}
impl Be {
    pub fn asking(&self, a: &Asking, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let label = |s: &'static str| div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(c.ink2).child(s);
        let mut l = col().gap(px(7.)).child(label(t("Choices", "Các lựa chọn")));
        let n = a.opts.len();
        for (i, f) in a.opts.iter().enumerate() {
            l = l.child(row().gap(px(6.)).child(boxed(f, window, cx).flex_1()).when(n > 2 && !f.read(cx).is_empty(), |d| d.child(icon_btn(("opt-x", i), Icon::X, t("Remove", "Bỏ"), "").on_click(cx.listener(move |be, _, _, cx| { if let Some(Dialog::Poll(a)) = &mut be.dialog { a.opts.remove(i); } cx.notify(); })))));
        }
        type S = fn(&mut Asking);
        let sw = |id: &'static str, name: &'static str, on: bool, f: S, cx: &mut Context<Self>| row().gap(px(10.)).child(div().flex_1().child(name)).child(toggle(id, on).on_click(cx.listener(move |be, _, _, cx| { if let Some(Dialog::Poll(a)) = &mut be.dialog { f(a); } cx.notify(); })));
        let h = date::HOUR;
        let times = segment("ends").children([(None, t("No end", "Không hạn")), (Some(h), t("1 h", "1 giờ")), (Some(24 * h), t("1 day", "1 ngày")), (Some(72 * h), t("3 days", "3 ngày")), (Some(168 * h), t("1 week", "1 tuần"))].into_iter().enumerate().map(|(i, (e, l))| segment_item(("ends", i), a.ends == e).px(px(9.)).child(l).on_click(cx.listener(move |be, _, _, cx| { if let Some(Dialog::Poll(a)) = &mut be.dialog { a.ends = e; } cx.notify(); }))));
        col().px(px(20.)).pt(px(4.)).gap(px(14.)).child(col().gap(px(5.)).child(label(t("Question", "Câu hỏi"))).child(boxed(&a.q, window, cx))).child(l)
            .child(sw("multi", t("More than one can be chosen", "Được chọn nhiều"), a.multi, |a| a.multi = !a.multi, cx)).child(sw("anon", t("Nobody sees who chose what", "Ẩn người bình chọn"), a.anon, |a| a.anon = !a.anon, cx)).child(sw("add", t("Others can add choices", "Người khác được thêm lựa chọn"), a.add, |a| a.add = !a.add, cx))
            .child(row().gap(px(10.)).child(div().flex_1().child(t("Ends in", "Kết thúc sau"))).child(times))
            .when_some(a.error.clone(), |d, e| d.child(row().gap(px(8.)).px(px(11.)).py(px(8.)).rounded(px(8.)).bg(c.bad_soft).text_color(c.bad).child(ic(Icon::WARNING_CIRCLE, 16.)).child(e)))
    }
}

// ---- small signs
pub fn sign(be: &Be, r: &Room) -> Sign {
    if chat::is_notes(be.s(), r) { return Sign::Icon(Icon::NOTE, th().ink2); }
    if r.kind == RoomKind::Dm { return Sign::Person(chat::other(be.s(), r)); }
    if r.icon.is_empty() { Sign::Icon(Icon::CHAT_CIRCLE, th().ink2) } else { Sign::Emoji(r.icon.clone()) }
}
fn here(be: &Be, u: Id) -> bool { be.e.people.iter().any(|p| p.u == u) }
/// Someone's face, with a green dot while they are here.
fn face(be: &Be, u: Option<&User>, size: f32, around: Hsla) -> Div {
    let on = u.is_some_and(|u| here(be, u.id));
    let d = (size * 0.32).clamp(7., 11.);
    div().relative().flex_none().child(avatar(u, size)).when(on, |x| x.child(div().absolute().right(px(-1.5)).bottom(px(-1.5)).size(px(d + 3.)).rounded_full().bg(around).p(px(1.5)).child(div().size_full().rounded_full().bg(rgb(0x4fd09a)))))
}
fn mark(be: &Be, r: &Room, size: f32, around: Hsla) -> AnyElement { match sign(be, r) { Sign::Person(u) => face(be, u.as_deref(), size, around).into_any_element(), s => { let s = match s { Sign::Icon(i, _) if around == th().side => Sign::Icon(i, th().side_dim), s => s }; row().flex_none().justify_center().size(px(size)).child(s.show(size * 0.84)).into_any_element() } } }
/// How much is new: red when somebody calls me, or when it was said to me alone.
fn badge(be: &Be, r: &Room, side: bool) -> Option<Div> {
    let (c, s) = (th(), be.s());
    let (n, calls, level) = (s.unread(r.id), !chat::calls(s, r.id).is_empty(), chat::level(s, r.id));
    if r.archived_at.is_some() || n == 0 && !calls { return None; }
    let hot = calls || r.kind == RoomKind::Dm && level != Level::None;
    if !hot && level != Level::All { return Some(dot(if side { c.side_dim } else { c.ink3 }.opacity(0.7), 6.)); }
    let (bg, ink) = if hot { (c.hot, c.on_hot) } else if side { (c.side3, c.side_ink) } else { (c.water_soft, c.water) };
    Some(row().flex_none().justify_center().gap(px(1.)).min_w(px(19.)).h(px(18.)).px(px(5.)).rounded_full().bg(bg).text_color(ink).font_weight(FontWeight::BOLD).text_size(px(11.)).when(calls && r.kind != RoomKind::Dm, |d| d.child("@")).child(if n > 99 { "99+".into() } else { n.max(1).to_string() }))
}
/// The rooms that stand in the sidebar: my chosen ones, those with news, and the ones used last.
pub fn shown(be: &Be) -> Vec<Arc<Room>> {
    let s = be.s();
    let mut left = 7;
    chat::rooms(s, false).into_iter().filter(|r| { let must = s.seat(r.id).is_some_and(|x| x.star) || be.route == Route::Room(r.id) || crate::calls::of_room(be, r.id).is_some() || s.unread(r.id) > 0 && chat::level(s, r.id) == Level::All || !chat::calls(s, r.id).is_empty(); if must { return true; } left -= 1; left >= 0 }).collect()
}
impl Be {
    pub fn side_rooms(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let s = self.s();
        let (on, n) = (self.route == Route::Chat, chat::waiting(s));
        let mut l = col().gap(px(1.)).child(row().id("n-chat").group("chats").relative().flex_none().gap(px(10.)).h(px(31.)).pl(px(9.)).pr(px(5.)).rounded(px(8.)).cursor_pointer().text_color(if on { white() } else { c.side_ink.opacity(0.88) }).when(on, |d| d.bg(c.side3).font_weight(FontWeight::SEMIBOLD)).when(!on, |d| d.hover(move |s| s.bg(c.side2)))
            .child(ic(Icon::CHATS_CIRCLE, 17.)).child(line("Chat").flex_1())
            .child(row().id("chat-new").relative().flex_none().justify_center().size(px(23.)).rounded(px(6.)).opacity(0.).group_hover("chats", |s| s.opacity(1.)).hover(move |s| s.bg(c.side3)).child(spot("chat-new")).child(ic(Icon::PLUS, 13.)).tooltip(tip(t("New chat", "Chat mới"), "")).on_click(cx.listener(|be, _, w, cx| { cx.stop_propagation(); new_menu(be, Spot::Named("chat-new".into()), w, cx); })))
            .when(n > 0, |d| d.child(row().flex_none().justify_center().min_w(px(19.)).h(px(18.)).mr(px(4.)).px(px(5.)).rounded_full().bg(c.side3).text_color(c.side_ink).font_weight(FontWeight::BOLD).text_size(px(11.)).child(n.to_string())))
            .tooltip(tip("Chat", "G R")).on_click(cx.listener(|be, _, w, cx| be.go(Route::Chat, w, cx))));
        for r in shown(self) {
            let (id, on) = (r.id, self.route == Route::Room(r.id));
            let name = chat::title(s, &r);
            let (new, mute) = (s.unread(id) > 0 && chat::level(s, id) == Level::All, chat::level(s, id) == Level::None);
            let draft = !on && self.prefs.texts.contains_key(&draft_key(id));
            let busy = !chat::writing(s, &self.e.people, id).is_empty();
            l = l.child(row().id(id2("room", id)).relative().flex_none().gap(px(9.)).h(px(31.)).pl(px(22.)).pr(px(9.)).rounded(px(8.)).cursor_pointer().text_color(if on || new { white() } else { c.side_ink.opacity(if mute { 0.55 } else { 0.88 }) }).when(on, |d| d.bg(c.side3)).when(on || new, |d| d.font_weight(FontWeight::SEMIBOLD)).when(!on, |d| d.hover(move |s| s.bg(c.side2))).child(spot(format!("room-{id}")))
                .child(mark(self, &r, 19., c.side)).child(line(name).flex_1()).when(busy, |d| d.child(div().flex_none().text_color(c.side_dim).child(ic(Icon::PENCIL_LINE, 13.)))).when(draft && !busy, |d| d.child(div().flex_none().text_color(c.side_dim).child(ic(Icon::PENCIL_SIMPLE, 12.))))
                .children(badge(self, &r, true)).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Room(id), w, cx))).on_mouse_down(MouseButton::Right, cx.listener(move |be, e: &MouseDownEvent, w, cx| { cx.stop_propagation(); room_menu(be, Spot::At(e.position), id, w, cx); }))).children(self.side_call(id, cx));
        }
        l
    }

    // ---- all rooms
    pub fn chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let s = self.s();
        let (l, old, now) = (chat::rooms(s, false), chat::rooms(s, true), date::now());
        self.list.order = l.iter().chain(&old).map(|r| r.id).collect();
        let tools = row().gap(px(8.)).when(self.can(), |d| d.child(btn("room-new", Look::Main).h(px(28.)).child(ic(Icon::PLUS_BOLD, 12.)).child(t("New room", "Tạo nhóm chat")).on_click(cx.listener(|be, _, w, cx| room_form(be, None, "", None, None, w, cx)))));
        let top = self.top("Chat", tools, window, cx);
        let s = self.s();
        // Everyone in the group, one press away.
        let people = row().flex_wrap().gap(px(6.)).pt(px(16.)).pb(px(14.)).children(query::people(s, false).into_iter().map(|u| { let (id, me) = (u.id, Some(u.id) == s.me); col().id(id2("dm", id)).items_center().gap(px(6.)).w(px(84.)).py(px(9.)).px(px(4.)).rounded(px(12.)).cursor_pointer().hover(move |s| s.bg(c.bg2))
            .child(if me { row().justify_center().size(px(42.)).rounded_full().bg(c.water_soft).text_color(c.water).child(ic(Icon::NOTE, 20.)) } else { face(self, Some(&u), 42., c.bg) }).child(line(if me { t("My notes", "Ghi chú").to_string() } else { u.name.split_whitespace().next_back().unwrap_or("").to_string() }).max_w_full().text_size(px(12.)).text_color(c.ink2)).tooltip(tip(if me { t("Only you see these", "Chỉ mình bạn thấy").to_string() } else { u.name.to_string() }, "")).on_click(cx.listener(move |be, _, w, cx| direct(be, id, w, cx))) }));
        let mut p = self.page_col(860.).pb(px(40.)).child(people);
        let one = |r: &Arc<Room>, cx: &mut Context<Self>| {
            let id = r.id;
            let new = s.unread(id) > 0;
            let busy = chat::writing(s, &self.e.people, id);
            let words = if let Some(u) = busy.first() { t(format!("{} is writing…", u.name), format!("{} đang viết…", u.name)) } else if let Some(d) = self.prefs.texts.get(&draft_key(id)) { t(format!("Draft: {}", md::plain(d)), format!("Nháp: {}", md::plain(d))) } else { r.last.as_ref().map_or_else(|| if r.topic.is_empty() { t("Nothing said yet", "Chưa có tin nào").into() } else { r.topic.to_string() }, |g| chat::peek(s, g, r.kind == RoomKind::Room || g.u == s.me)) };
            let (level, star) = (chat::level(s, id), s.seat(id).is_some_and(|x| x.star));
            let at: SharedString = format!("rm-{id}").into();
            let at2 = at.clone();
            row().id(id2("r", id)).group("room").relative().gap(px(12.)).px(px(12.)).py(px(9.)).rounded(px(11.)).cursor_pointer().when(self.list.at == Some(id), |d| d.bg(c.bg3)).when(self.list.at != Some(id), |d| d.hover(move |s| s.bg(c.bg2))).child(spot(format!("i-{id}")))
                .child(if r.kind == RoomKind::Dm && !chat::is_notes(s, r) { mark(self, r, 38., c.bg) } else { row().flex_none().justify_center().size(px(38.)).rounded(px(11.)).bg(c.bg3).text_color(c.ink2).child(mark(self, r, 24., c.bg3)).into_any_element() })
                .child(col().flex_1().min_w_0().gap(px(1.)).child(row().gap(px(6.)).min_w_0().child(line(chat::title(s, r)).font_weight(if new { FontWeight::BOLD } else { FontWeight::SEMIBOLD })).when(r.member_ids.is_some() && r.kind == RoomKind::Room, |d| d.child(div().flex_none().text_color(c.ink3).child(ic(Icon::LOCK_SIMPLE, 12.)))).when(star, |d| d.child(div().flex_none().text_color(c.gold).child(ic(Icon::STAR_FILL, 12.)))).when(level != Level::All, |d| d.child(div().flex_none().text_color(c.ink3).child(ic(level_icon(level), 12.)))))
                    .child(crate::emoji::said(s, &words, 16.).text_size(px(13.)).text_color(if busy.is_empty() { if new { c.ink2 } else { c.ink3 } } else { c.water })))
                .child(col().flex_none().items_end().gap(px(4.)).child(div().text_size(px(12.)).text_color(c.ink3).child(date::ago(r.last_at, now))).children(badge(self, r, false)))
                .child(div().opacity(0.).group_hover("room", |s| s.opacity(1.)).child(icon_btn(at.clone(), Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").child(spot(at)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); room_menu(be, Spot::Named(at2.clone()), id, w, cx); }))))
                .on_click(cx.listener(move |be, _, w, cx| be.go(Route::Room(id), w, cx))).on_mouse_down(MouseButton::Right, cx.listener(move |be, e: &MouseDownEvent, w, cx| room_menu(be, Spot::At(e.position), id, w, cx)))
        };
        if l.iter().all(|r| r.kind == RoomKind::Dm) && self.can() {
            p = p.child(col().items_center().gap(px(8.)).py(px(18.)).child(crate::raft::scene(Scene::Bottle)).child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(17.)).child(t("Give the talk a place", "Tạo chỗ để tám chuyện"))).child(div().max_w(px(400.)).text_center().text_color(c.ink2).child(t("One room for each subject: ideas, nonsense, names for the game.", "Mỗi chuyện một nhóm: ý tưởng, xàm xí, đặt tên game.")))
                .child(row().pt(px(4.)).gap(px(7.)).children([("💡", "Ideas", "Ý tưởng"), ("🤪", "Nonsense", "Xàm xí"), ("🎮", "Names for the game", "Đặt tên game")].map(|(i, en, vi)| { let n = t(en, vi); btn(n, Look::Plain).child(emoji(i, 16.)).child(n).on_click(cx.listener(move |be, _, w, cx| { let (id, s) = chat::new_room(be.s(), n, i, "", None, None); be.quiet(s, w, cx); be.go(Route::Room(id), w, cx); })) }))));
        }
        for r in &l { p = p.child(one(r, cx)); }
        if !old.is_empty() { p = p.child(div().px(px(12.)).pt(px(22.)).pb(px(6.)).child(small_title(t("Put away", "Đã cất")))); for r in &old { p = p.child(div().opacity(0.72).child(one(r, cx))); } }
        col().size_full().child(top).child(scroller("chat", &self.scroll, p))
    }

    // ---- one room
    pub fn room(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) -> Div {
        lay(self);
        fetch(self);
        let c = th();
        let (Some(r), true) = (self.s().rooms.get(&id).cloned(), self.talk.is_some()) else { return div() };
        // My call stands above the talk, or in place of it.
        let stage = if self.calls.now.as_ref().is_some_and(|n| n.room == id) { self.stage(window, cx) } else { None };
        let view = self.calls.now.as_ref().map_or(crate::calls::View::Half, |n| n.view);
        if stage.is_some() && view != crate::calls::View::Half {
            let top = (view == crate::calls::View::Whole).then(|| self.room_top(&r, window, cx));
            return col().size_full().children(top).child(div().flex_1().min_h_0().children(stage));
        }
        let top = self.room_top(&r, window, cx);
        let t0 = self.talk.as_ref().unwrap();
        let (list, following, empty, log) = (t0.list.clone(), t0.list.is_following_tail(), t0.lines.is_empty(), t0.log(self));
        let new = self.s().unread(id);
        let away = !following && !empty && (t0.low() + 2 < t0.lines.len() || log.is_some_and(|l| !l.end));
        let first = t0.from.filter(|_| log.is_some_and(|l| l.lo > t0.from.unwrap_or(0) + 1));
        let body = if empty && log.is_none() { row().size_full().justify_center().text_color(c.ink3).child(if self.e.net == raftmates_core::engine::Net::Online || self.e.alone { t("One moment…", "Chờ một chút…") } else { t("These messages come as soon as there is a connection.", "Tin nhắn sẽ hiện khi có mạng.") }).into_any_element() } else { gpui::list(list.clone(), cx.processor(|be, i: usize, w, cx| be.talk_line(i, w, cx))).size_full().into_any_element() };
        let bar = { let (a, b, d) = (list.clone(), list.clone(), list); bar_of(move || f32::from(a.max_offset_for_scrollbar().y), move || -f32::from(b.scroll_px_offset_for_scrollbar().y), move |y| d.set_offset_from_scrollbar(point(px(0.), px(-y)))) };
        let area = div().flex_1().min_h_0().relative().child(body).child(bar)
            .when_some(first, |d, n| d.child(row().absolute().top(px(10.)).left_0().right_0().justify_center().child(row().id("first-new").gap(px(7.)).h(px(30.)).pl(px(12.)).pr(px(12.)).rounded_full().bg(c.hot).text_color(c.on_hot).shadow_lg().cursor_pointer().font_weight(FontWeight::SEMIBOLD).text_size(px(12.5)).child(ic(Icon::ARROW_UP, 13.)).child(t(format!("{} new messages", r.n - n), format!("{} tin chưa đọc", r.n - n))).on_click(cx.listener(move |be, _, _, cx| { jump_to(be, n + 1, cx); })))))
            .when(away, |d| d.child(row().absolute().bottom(px(12.)).right(px(22.)).child(row().id("to-end").justify_center().gap(px(7.)).h(px(34.)).min_w(px(34.)).when(new > 0, |d| d.px(px(13.))).rounded_full().border_1().border_color(c.line2).bg(c.card).text_color(if new > 0 { c.hot_text } else { c.ink2 }).shadow_lg().cursor_pointer().hover(move |s| s.bg(c.bg2)).font_weight(FontWeight::SEMIBOLD).text_size(px(12.5)).when(new > 0, |d| d.child(t(format!("{new} new"), format!("{new} tin mới")))).child(ic(Icon::ARROW_DOWN, 15.)).tooltip(tip(t("To the latest", "Tới tin mới nhất"), "End")).on_click(cx.listener(|be, _, _, cx| to_end(be, cx))).with_animation("to-end-in", anim(FAST), |d, x| d.opacity(out(x))))));
        let main = col().flex_1().min_w_0().h_full().child(area).child(self.writers(&r, window, cx)).child(self.composer_of(&r, window, cx))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(c.water_soft)).on_drop(cx.listener(move |be, p: &ExternalPaths, w, cx| if let Some(f) = be.talk.as_ref().filter(|t| may_write(be, t.room)).map(|t| t.say.clone()) { be.send_to_room(p.paths().iter().cloned().map(media::From::Path).collect(), id, f, w, cx); focus(be, w, cx); }));
        let side = self.talk.as_ref().is_some_and(|t| t.side.is_some()).then(|| self.side_panel(&r, window, cx));
        let high = f32::from(window.viewport_size().height);
        col().size_full().child(top).children(stage.map(|s| div().flex_none().h(px((high * 0.52).max(270.).min(high - 230.))).child(s))).children(self.call_bar(id, cx)).child(row().flex_1().min_h_0().items_stretch().child(main).children(side))
    }
    fn room_top(&mut self, r: &Arc<Room>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let s = self.s();
        let id = r.id;
        let (notes, dm) = (chat::is_notes(s, r), r.kind == RoomKind::Dm);
        let icon = if !dm && self.can() { crate::emoji::icon_of("room", id, if r.icon.is_empty() { "💬" } else { &r.icon }, 19., 28., true, cx) } else { mark(self, r, 22., c.bg) };
        let sub = if notes { t("Only you see this", "Chỉ mình bạn thấy").to_string() } else if dm { let u = chat::other(s, r); if u.as_ref().is_some_and(|u| here(self, u.id)) { t("Here now", "Đang mở app").into() } else { String::new() } } else { r.topic.to_string() };
        let title = row().gap(px(8.)).min_w_0().child(icon).child(div().flex_none().max_w(px(280.)).truncate().child(chat::title(s, r))).when(r.member_ids.is_some() && !dm, |d| d.child(div().id("locked").flex_none().text_color(c.ink3).child(ic(Icon::LOCK_SIMPLE, 13.)).tooltip(tip(t("Only its members see it", "Chỉ người trong nhóm này thấy"), "")))).child(line(sub).text_size(px(12.5)).font_weight(FontWeight::NORMAL).text_color(c.ink3));
        let on = |f: fn(&Side) -> bool| self.talk.as_ref().and_then(|t| t.side.as_ref()).is_some_and(f);
        let look = |d: Stateful<Div>, on: bool| d.when(on, |d| d.bg(c.water_soft).text_color(c.water));
        let level = chat::level(s, id);
        let pins = r.pins.len();
        let who: Vec<_> = if dm { vec![] } else { chat::members(s, r).into_iter().filter(|u| here(self, u.id) && Some(u.id) != s.me).collect() };
        let tools = row().gap(px(2.)).when(!who.is_empty(), |d| d.child(div().id("here").pr(px(6.)).cursor_pointer().child(faces(&who, 20., 5)).tooltip(tip(t(format!("Here now: {}", names(&who)), format!("Đang mở app: {}", names(&who))), "")).on_click(cx.listener(|be, _, w, cx| panel(be, Side::About, w, cx)))))
            .children(self.call_button(r, cx))
            .child(look(icon_btn("t-find", Icon::MAGNIFYING_GLASS, t("Search here", "Tìm trong đoạn chat"), "Ctrl F"), on(|s| matches!(s, Side::Find { .. }))).on_click(cx.listener(|be, _, w, cx| find(be, w, cx))))
            .child(look(icon_btn("t-pins", Icon::PUSH_PIN, t("Pinned", "Tin đã ghim"), "").when(pins > 0, |d| d.w_auto().px(px(7.)).gap(px(4.)).child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).child(pins.to_string()))), on(|s| matches!(s, Side::Pins))).on_click(cx.listener(|be, _, w, cx| panel(be, Side::Pins, w, cx))))
            .child(look(icon_btn("t-files", Icon::IMAGE, t("Pictures and files", "Ảnh và file"), ""), on(|s| matches!(s, Side::Files(_)))).on_click(cx.listener(|be, _, w, cx| panel(be, Side::Files(None), w, cx))))
            .when(!notes, |d| d.child(look(icon_btn("t-about", Icon::USERS, t("People and settings", "Thành viên và cài đặt"), ""), on(|s| matches!(s, Side::About))).on_click(cx.listener(|be, _, w, cx| panel(be, Side::About, w, cx)))).when(level != Level::All, |d| d.child(icon_btn("t-level", level_icon(level), LEVELS().iter().find(|l| l.0 == level).map_or("", |l| l.1), "").child(spot("t-level")).on_click(cx.listener(move |be, _, w, cx| room_menu(be, Spot::Named("t-level".into()), id, w, cx))))))
            .child(icon_btn("t-more", Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").child(spot("t-more")).on_click(cx.listener(move |be, _, w, cx| room_menu(be, Spot::Named("t-more".into()), id, w, cx))));
        self.top(title, tools, window, cx)
    }
    /// Who is writing right now.
    fn writers(&self, r: &Room, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let l = chat::writing(self.s(), &self.e.people, r.id);
        let d = row().flex_none().h(px(20.)).px(px(24.)).gap(px(7.)).text_size(px(12.)).text_color(c.ink3);
        if l.is_empty() { return d; }
        let first = |u: &User| u.name.split_whitespace().next_back().unwrap_or(&u.name).to_string();
        let words = match &l[..] { [a] => t(format!("{} is writing", first(a)), format!("{} đang viết", first(a))), [a, b] => t(format!("{} and {} are writing", first(a), first(b)), format!("{} và {} đang viết", first(a), first(b))), _ => t(format!("{} people are writing", l.len()), format!("{} người đang viết", l.len())) };
        d.child(faces(&l, 15., 3)).child(dots(window, cx)).child(words)
    }
    fn composer_of(&self, r: &Arc<Room>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(tk) = &self.talk else { return div() };
        let id = r.id;
        let d = col().flex_none().px(px(18.)).pb(px(14.));
        if r.archived_at.is_some() { return d.child(row().justify_center().gap(px(10.)).h(px(44.)).rounded(px(12.)).bg(c.bg2).text_color(c.ink2).child(ic(Icon::ARCHIVE, 15.)).child(t("This room was put away. It can still be read.", "Nhóm chat này đã cất đi, vẫn đọc lại được.")).when(self.can(), |d| d.child(btn("bring-back", Look::Plain).h(px(28.)).child(t("Open it again", "Mở lại")).on_click(cx.listener(move |be, _, w, cx| be.quiet(chat::update_room(id, json!({"archived": false})), w, cx)))))); }
        let f = tk.say.clone();
        let (on, src) = (f.read(cx).focus.is_focused(window), f.read(cx).text().to_string());
        let h = f.read(cx).focus.clone();
        let s = self.s();
        let over = |icon: Icon, name: String, words: String, cx: &mut Context<Self>| row().gap(px(9.)).mx(px(8.)).mt(px(8.)).pl(px(10.)).pr(px(4.)).h(px(38.)).rounded(px(9.)).bg(c.bg2).child(div().text_color(c.water).child(ic(icon, 15.))).child(col().flex_1().min_w_0().line_height(px(16.)).text_size(px(12.)).child(line(name).font_weight(FontWeight::SEMIBOLD).text_color(c.water)).child(crate::emoji::said(s, &words, 16.).text_color(c.ink2))).child(icon_btn("over-x", Icon::X, t("Cancel", "Thôi"), "Esc").size(px(26.)).on_click(cx.listener(|be, _, w, cx| { if be.talk.as_ref().is_some_and(|t| t.edit.is_some()) { stop_edit(be, w, cx); } else if let Some(t) = &mut be.talk { t.reply = None; cx.notify(); } })));
        let head = if let Some((e, _)) = &tk.edit { s.messages.get(e).map(|m| over(Icon::PENCIL_SIMPLE, t("Editing", "Đang sửa").into(), chat::peek(s, &chat::glimpse(m), false), cx)) } else { tk.reply.and_then(|r| s.messages.get(&r)).map(|m| { let who = m.user_id.and_then(|u| s.users.get(&u)).map_or("?".into(), |u| u.name.to_string()); over(Icon::ARROW_BEND_UP_LEFT, t(format!("Reply to {who}"), format!("Trả lời {who}")), chat::peek(s, &chat::glimpse(m), false), cx) }) };
        // What goes along, as small pictures.
        let files = md::files(&src);
        let tray = (!files.is_empty()).then(|| row().flex_wrap().gap(px(8.)).px(px(12.)).pt(px(10.)).children(files.iter().map(|i| { let i = *i; div().relative().group("tray").child(self.file_view(i, "", &files, Fit::Tile, cx)).child(div().absolute().top(px(4.)).right(px(4.)).child(row().id(id2("tx", i)).justify_center().size(px(22.)).rounded_full().bg(rgba(0x06100fff).opacity(0.7)).text_color(white()).cursor_pointer().child(ic(Icon::X, 11.)).tooltip(tip(t("Leave it out", "Bỏ file này"), "")).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); if let Some(f) = be.talk.as_ref().map(|t| t.say.clone()) { f.update(cx, |f, cx| { let s = without(f.text(), i); f.set(s, cx); }); } cx.notify(); })))) })));
        let has = !src.trim().is_empty();
        let (f2, f3) = (f.clone(), f.clone());
        let small = |b: Stateful<Div>| b.size(px(30.)).tab_stop(false);
        let bar = row().px(px(6.)).pb(px(6.)).gap(px(1.)).text_color(c.ink3)
            .when(self.can(), |d| d.child(small(icon_btn("say-file", Icon::PAPERCLIP, t("Attach files", "Đính kèm file"), "")).on_click(cx.listener(move |_, _, w, cx| { let f = f2.clone(); crate::system::choose(cx, w, true, move |be: &mut Be, l, w, cx| { be.send_to_room(l.into_iter().map(media::From::Path).collect(), id, f, w, cx); focus(be, w, cx); }); }))))
            .when(tk.edit.is_none(), |d| d.child(small(icon_btn("say-poll", Icon::CHART_BAR_HORIZONTAL, t("Poll", "Bình chọn"), "")).on_click(cx.listener(|be, _, w, cx| new_poll(be, w, cx)))))
            .child(small(icon_btn("say-pens", Icon::TEXT_T, t("Formatting", "Định dạng chữ"), "")).when(self.prefs.pens, |d| d.bg(c.bg3)).on_mouse_down(MouseButton::Left, |_, w, cx| { w.prevent_default(); cx.stop_propagation(); }).on_click(cx.listener(|be, _, _, cx| { be.prefs.pens = !be.prefs.pens; be.save_prefs(); cx.notify(); })))
            .when(self.prefs.pens, |d| d.child(div().w(px(1.)).h(px(16.)).mx(px(4.)).bg(c.line2)).child(pens(&f, "say"))).child(div().flex_1())
            .child(small(icon_btn("say-emoji", Icon::SMILEY, "Emoji", ":")).child(spot("say-emoji")).on_click(cx.listener(move |be, _, w, cx| crate::emoji::into_text(be, "say-emoji".into(), f3.clone(), w, cx))))
            .child(row().id("say-send").justify_center().size(px(30.)).rounded(px(9.)).when(has, |d| d.bg(c.hot).text_color(c.on_hot).cursor_pointer().hover(move |s| s.bg(c.hot2))).child(ic(if tk.edit.is_some() { Icon::CHECK_BOLD } else { Icon::PAPER_PLANE_TILT_FILL }, 14.)).tooltip(tip(if tk.edit.is_some() { t("Save", "Lưu") } else { t("Send", "Gửi") }, "↵")).on_click(cx.listener(|be, _, w, cx| { send(be, w, cx); focus(be, w, cx); })));
        d.when_some(self.jobs_of_room(id, cx), |d, j| d.child(div().pb(px(7.)).child(j)))
            .child(col().w_full().rounded(px(13.)).border_1().border_color(if on { c.water } else { c.line2 }).bg(c.card).cursor_text().on_mouse_down(MouseButton::Left, move |_, w, cx| { w.focus(&h, cx); cx.stop_propagation(); }).children(head).children(tray)
                .child(div().id("say").max_h(px(210.)).overflow_y_scroll().track_scroll(&tk.foot).px(px(13.)).pt(px(10.)).pb(px(5.)).child(f)).child(bar))
    }

    // ---- one line of the talk
    fn talk_line(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = th();
        let Some((l, last)) = self.talk.as_ref().and_then(|t| Some((t.lines.get(i)?.clone(), i + 1 == t.lines.len()))) else { return div().into_any_element() };
        let pad = |d: Div| d.when(last, |d| d.pb(px(10.)));
        let wait = |words: &'static str| row().w_full().justify_center().h(px(44.)).text_size(px(12.5)).text_color(c.ink3).child(words);
        match l {
            Line::Said { m, head } => pad(div().w_full().child(self.said(&m, head, i == 0, w, cx))).into_any_element(),
            Line::Day(d) => row().w_full().gap(px(12.)).px(px(22.)).pt(px(16.)).pb(px(6.)).child(div().flex_1().h(px(1.)).bg(c.line)).child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(c.ink3).child(date::near(&d, &date::today()))).child(div().flex_1().h(px(1.)).bg(c.line)).into_any_element(),
            Line::New => row().w_full().gap(px(10.)).px(px(22.)).pt(px(10.)).pb(px(4.)).child(div().flex_1().h(px(1.)).bg(c.hot)).child(div().text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(c.hot_text).child(t("New", "Mới"))).into_any_element(),
            Line::Gone(n, _) => pad(row().w_full().pl(px(66.)).h(px(28.)).gap(px(6.)).text_size(px(12.5)).italic().text_color(c.ink3).child(ic(Icon::PROHIBIT, 13.)).child(if n == 1 { t("Message deleted", "Tin nhắn đã bị xóa").to_string() } else { t(format!("{n} messages deleted"), format!("{n} tin nhắn đã bị xóa")) })).into_any_element(),
            Line::More if self.talk.as_ref().is_some_and(|t| t.rest.is_some_and(|x| x > Instant::now())) => row().w_full().justify_center().h(px(44.)).child(btn("older", Look::Quiet).h(px(28.)).child(t("Older messages didn't load. Try again", "Chưa tải được tin cũ. Thử lại")).on_click(cx.listener(|be, _, _, cx| { if let Some(t) = &mut be.talk { t.rest = None; } fetch(be); cx.notify(); }))).into_any_element(),
            Line::More => wait(t("Older messages…", "Đang tải tin cũ hơn…")).into_any_element(),
            Line::Later => wait(t("Newer messages…", "Đang tải tin mới hơn…")).into_any_element(),
            Line::Start => self.room_start(last, cx).into_any_element(),
        }
    }
    /// What stands before the first message.
    fn room_start(&self, only: bool, cx: &mut Context<Self>) -> Div {
        let c = th();
        let s = self.s();
        let Some(r) = self.talk.as_ref().and_then(|t| s.rooms.get(&t.room)) else { return div() };
        let maker = r.created_by.and_then(|u| s.users.get(&u)).map_or(String::new(), |u| u.name.to_string());
        let words = if chat::is_notes(s, r) { t("Links, lists, things to remember. Nobody else sees them.", "Link, danh sách, việc cần nhớ. Không ai khác thấy được.").to_string() } else if r.kind == RoomKind::Dm { t("Only the two of you see what is said here.", "Chỉ hai bạn thấy những gì viết ở đây.").into() } else if !r.topic.is_empty() { r.topic.to_string() } else { t(format!("{maker} made this room. This is where it begins."), format!("{maker} tạo nhóm chat này. Mọi chuyện bắt đầu từ đây.")) };
        let say = |x: &'static str, cx: &mut Context<Self>| btn(x, Look::Plain).child(x).on_click(cx.listener(move |be, _, w, cx| { if let Some(f) = be.talk.as_ref().map(|t| t.say.clone()) { f.update(cx, |f, cx| { f.set(x, cx); }); } send(be, w, cx); }));
        col().px(px(24.)).pt(px(30.)).pb(px(10.)).gap(px(6.)).child(div().self_start().child(mark(self, r, 46., c.bg))).child(div().pt(px(6.)).font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(20.)).line_height(px(28.)).child(chat::title(s, r))).child(div().max_w(px(520.)).text_color(c.ink2).child(words))
            .when(only && r.archived_at.is_none(), |d| d.child(row().pt(px(8.)).gap(px(7.)).when(!chat::is_notes(s, r), |d| d.child(say(t("Hello 👋", "Chào cả nhà 👋"), cx))).child(btn("start-poll", Look::Plain).child(ic(Icon::CHART_BAR_HORIZONTAL, 14.)).child(t("Start a poll", "Tạo bình chọn")).on_click(cx.listener(|be, _, w, cx| new_poll(be, w, cx))))))
    }
    fn said(&self, m: &Arc<Message>, head: bool, first: bool, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (c, s, id) = (th(), self.s(), m.id);
        let Some(tk) = &self.talk else { return div().into_any_element() };
        let u = m.user_id.and_then(|u| s.users.get(&u));
        let calls = chat::calls_me(s, m) && m.user_id != s.me;
        let sent = m.n > 0;
        let who = m.user_id;
        let time = || div().id(id2("mt", id)).text_size(px(11.5)).text_color(c.ink3).child(date::clock(m.created_at)).tooltip(tip(date::moment(m.created_at), ""));
        let state = || row().gap(px(6.)).when(m.edited_at.is_some(), |d| d.child(div().id(id2("me", id)).text_size(px(11.5)).text_color(c.ink3).child(t("edited", "đã sửa")).tooltip(tip(date::moment(m.edited_at.unwrap_or(0)), "")))).when(!sent && date::now() - m.created_at > 1500, |d| d.child(div().id(id2("mw", id)).text_color(c.ink3).child(ic(Icon::CLOCK, 12.)).tooltip(tip(t("Waiting to be sent", "Đang chờ gửi"), ""))));
        let gutter = if head { div().flex_none().w(px(36.)).pt(px(2.)).child(div().id(id2("mu", id)).cursor_pointer().child(avatar(u.map(|u| &**u), 34.)).on_click(cx.listener(move |be, _, w, cx| if let Some(u) = who { direct(be, u, w, cx); }))) } else { div().flex_none().w(px(36.)).pt(px(3.)).text_center().opacity(0.).group_hover("msg", |s| s.opacity(1.)).child(time()) };
        let mut b = col().flex_1().min_w_0().gap(px(3.));
        if head { b = b.child(row().h(px(20.)).gap(px(7.)).child(div().font_weight(FontWeight::SEMIBOLD).child(u.map_or(t("Someone who left", "Người đã rời nhóm").to_string(), |u| u.name.to_string()))).children(m.via.as_deref().map(by_agent)).child(time()).child(state())); }
        if let Some(q) = &m.quote {
            let (qi, qn) = (q.id, q.n);
            let qu = q.u.and_then(|u| s.users.get(&u));
            b = b.child(row().id(id2("mq", id)).max_w_full().self_start().gap(px(7.)).pl(px(9.)).pr(px(10.)).h(px(26.)).rounded(px(7.)).border_l_2().border_color(qu.map_or(c.line2, |u| hex(&u.color))).bg(c.bg2).text_size(px(12.5)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(avatar(qu.map(|u| &**u), 16.)).child(crate::emoji::said(s, &chat::peek(s, q, true), 16.).text_color(c.ink2)).on_click(cx.listener(move |be, _, _, cx| jump(be, qi, qn, cx))));
        } else if m.reply_to.is_some() { b = b.child(div().text_size(px(12.5)).italic().text_color(c.ink3).child(t("Answers a message that was deleted", "Trả lời một tin đã bị xóa"))); }
        if let Some(f) = m.fwd { let n = s.users.get(&f).map_or("?".into(), |u| u.name.to_string()); b = b.child(row().gap(px(5.)).text_size(px(12.)).text_color(c.ink3).child(ic(Icon::ARROW_BEND_UP_RIGHT, 12.)).child(t(format!("Forwarded, by {n}"), format!("Chuyển tiếp, của {n}")))); }
        if let Some(l) = &m.call { b = b.child(self.call_line(m, l, cx)); }
        else if !m.body.is_empty() {
            let mine = m.user_id == s.me;
            let tick: Option<crate::view::Tick> = mine.then(|| Rc::new(move |be: &mut Be, line: usize, w: &mut Window, cx: &mut Context<Be>| if let Some(m) = be.s().messages.get(&id).cloned() && let Some(n) = md::toggle_task(&m.body, line) { let s = chat::edit(be.s(), &m, &n); be.quiet(s, w, cx); }) as crate::view::Tick);
            b = b.child(div().max_w(px(820.)).child(self.prose(&m.body, Prose { name: format!("m{id}"), size: 14., tick, find: None }, cx)));
            b = b.children(self.cards(&md::links(&m.body), &format!("m{id}"), cx)).children(self.issue_cards(&m.body, cx));
        }
        if let Some(p) = &m.poll { b = b.child(self.poll(m, p, cx)); }
        if !m.reactions.is_empty() { b = b.child(self.reactions(format!("m{id}"), &m.reactions, true, cx, move |be, e, w, cx| flip(be, id, e, w, cx)).pt(px(3.))); }
        if !head { b = b.children((m.edited_at.is_some() || !sent).then(state)); }
        let answers = tk.answered.get(&id).copied().unwrap_or(0);
        if answers > 1 { b = b.child(row().id(id2("ma", id)).self_start().gap(px(6.)).h(px(24.)).px(px(8.)).ml(px(-8.)).rounded(px(7.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(c.water).cursor_pointer().hover(move |s| s.bg(c.water_soft)).child(ic(Icon::CHAT_CIRCLE_DOTS, 14.)).child(plural(answers, "answer", "answers", "trả lời")).on_click(cx.listener(move |be, _, w, cx| panel(be, Side::Answers(id), w, cx)))); }
        if let Some(l) = tk.seen.get(&id) { let words = t(format!("Seen by {}", names(l)), format!("Đã xem: {}", names(l))); b = b.child(row().justify_end().h(px(17.)).child(div().id(id2("ms", id)).child(faces(l, 14., 8)).tooltip(tip(words, "")))); }
        let open = s.rooms.get(&m.room_id).is_some_and(|r| r.archived_at.is_none());
        let (more, smile): (SharedString, SharedString) = (format!("mm-{id}").into(), format!("mr-{id}").into());
        let (m2, r2) = (more.clone(), smile.clone());
        let bar = row().absolute().top(px(if first { 2. } else { -13. })).right(px(20.)).p(px(2.)).rounded(px(9.)).border_1().border_color(c.line2).bg(c.card).shadow_md().opacity(0.).group_hover("msg", |s| s.opacity(1.))
            .children(crate::emoji::recent(self).into_iter().filter(|k| crate::emoji::read_key(k).is_none_or(|i| s.emojis.contains_key(&i))).take(3).map(|k| { let k2 = k.clone(); row().id(SharedString::from(format!("q-{id}-{k}"))).justify_center().size(px(26.)).rounded(px(7.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(crate::emoji::glyph(&k, 17.)).on_click(cx.listener(move |be, _, w, cx| flip(be, id, &k2, w, cx))) }))
            .child(icon_btn(smile.clone(), Icon::SMILEY, t("React", "Thả cảm xúc"), "").size(px(26.)).child(spot(smile)).on_click(cx.listener(move |be, _, w, cx| react_to(be, Spot::Named(r2.clone()), id, w, cx))))
            .when(open, |d| d.child(icon_btn(id2("ml", id), Icon::ARROW_BEND_UP_LEFT, t("Reply", "Trả lời"), "").size(px(26.)).on_click(cx.listener(move |be, _, w, cx| reply_to(be, id, w, cx)))))
            .child(icon_btn(more.clone(), Icon::DOTS_THREE_BOLD, t("More", "Thêm"), "").size(px(26.)).child(spot(more)).on_click(cx.listener(move |be, _, w, cx| message_menu(be, Spot::Named(m2.clone()), id, w, cx))));
        let editing = tk.edit.as_ref().is_some_and(|e| e.0 == id);
        let d = row().id(id2("msg", id)).group("msg").relative().items_start().w_full().gap(px(11.)).pl(px(19.)).pr(px(22.)).pt(px(if head { 9. } else { 1.5 })).pb(px(1.5)).when(calls, |d| d.bg(c.hot_soft.opacity(0.55)).border_l_2().border_color(c.hot).pl(px(17.))).when(editing, |d| d.bg(c.water_soft)).when(!calls && !editing, |d| d.hover(move |s| s.bg(c.bg2)))
            .on_mouse_down(MouseButton::Right, cx.listener(move |be, e: &MouseDownEvent, w, cx| { cx.stop_propagation(); message_menu(be, Spot::At(e.position), id, w, cx); }))
            .on_click(cx.listener(move |be, e: &ClickEvent, w, cx| if e.click_count() == 2 && open { reply_to(be, id, w, cx); }))
            .child(gutter).child(b).when(sent, |d| d.child(bar));
        let _ = w;
        if let Some((_, turn)) = tk.lit.filter(|l| l.0 == id) { return div().relative().child(d).child(div().absolute().inset_0().with_animation(("lit", turn), Animation::new(Duration::from_millis(1900)), move |d, x| d.bg(c.gold.opacity(0.34 * (1. - x))))).into_any_element(); }
        // One that was just said comes in softly.
        if date::now() - m.created_at < 1200 && !calm() { return d.with_animation(id2("in", id), anim(SLOW), |d, x| d.opacity(0.15 + 0.85 * out(x))).into_any_element(); }
        d.into_any_element()
    }
    /// The issues a message names, as cards that show how they stand now.
    fn issue_cards(&self, body: &str, cx: &mut Context<Self>) -> Option<Div> {
        let s = self.s();
        let mut l: Vec<Id> = vec![];
        fn walk(b: &Block, l: &mut Vec<Id>) { match b { Block::Para(p) => for x in p { if let Some(Target::Issue(i)) = &x.to && !l.contains(i) { l.push(*i); } }, Block::Quote(v) => for b in v { walk(b, l); }, _ => {} } }
        if body.contains("](issue:") { for b in md::parse(body, Some(s.key())) { walk(&b, &mut l); } }
        let l: Vec<_> = l.into_iter().filter_map(|i| s.issues.get(&i)).take(3).cloned().collect();
        if l.is_empty() { return None; }
        Some(col().gap(px(5.)).pt(px(3.)).children(l.iter().map(|i| self.issue_row(i, format!("ic-{}-{}", i.id, body.len()), cx))))
    }
    fn poll(&self, m: &Message, p: &Poll, cx: &mut Context<Self>) -> Div {
        let (c, s, id) = (th(), self.s(), m.id);
        let now = date::now();
        let (over, mine, n) = (chat::over(p, now), chat::picks(s, p), chat::voters(p));
        let most = p.opts.iter().map(|o| p.votes.get(&*o.id).map_or(0, Vec::len)).max().unwrap_or(0);
        let mut d = col().w(px(440.)).max_w_full().mt(px(2.)).px(px(15.)).py(px(13.)).gap(px(8.)).rounded(px(13.)).border_1().border_color(c.line).bg(c.card)
            .child(row().items_start().gap(px(9.)).child(div().pt(px(2.)).text_color(c.water).child(ic(Icon::CHART_BAR_HORIZONTAL, 17.))).child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).text_size(px(14.5)).child(p.q.to_string())));
        for o in &p.opts {
            let l = p.votes.get(&*o.id).cloned().unwrap_or_default();
            let (k, on, best) = (l.len(), mine.contains(&o.id), over && most > 0 && l.len() == most);
            let part = if n > 0 { k as f32 / n as f32 } else { 0. };
            let us: Vec<_> = l.iter().filter_map(|u| s.users.get(u)).cloned().collect();
            let (choice, at) = (o.id.clone(), SharedString::from(format!("po-{id}-{}", o.id)));
            let (seen, at2) = (o.id.clone(), SharedString::from(format!("pv-{id}-{}", o.id)));
            let at3 = at2.clone();
            d = d.child(row().id(at.clone()).relative().min_h(px(36.)).py(px(5.)).px(px(11.)).gap(px(9.)).rounded(px(9.)).overflow_hidden().border_1().border_color(if on { c.water } else { c.line }).when(!over, |d| d.cursor_pointer().hover(move |s| s.border_color(if on { c.water } else { c.line2 })))
                .child(div().absolute().left_0().top_0().bottom_0().bg(if best { c.hot_soft } else if on { c.water_soft } else { c.bg3 }).with_spring(ElementId::from((ElementId::Name(at), "bar")), SpringAnimation::new(SpringConfig::new(170., 24., 1.)).to(part), |d, x| d.w(relative(x.clamp(0., 1.)))))
                .when(!over, |d| d.child(row().relative().flex_none().justify_center().size(px(17.)).when(p.multi, |d| d.rounded(px(5.))).when(!p.multi, |d| d.rounded_full()).border_1().border_color(if on { c.water } else { c.line2 }).bg(if on { c.water } else { c.card }).text_color(if c.dark { c.bg } else { white() }).when(on, |d| d.child(ic(Icon::CHECK_BOLD, 10.)))))
                .when(best, |d| d.child(div().relative().flex_none().text_color(c.gold).child(ic(Icon::CROWN, 16.))))
                .child(div().relative().flex_1().min_w_0().when(on || best, |d| d.font_weight(FontWeight::MEDIUM)).child(o.text.to_string()))
                .when(!us.is_empty(), |d| d.child(div().id(at2.clone()).relative().child(spot(at2)).cursor_pointer().child(faces(&us, 17., 4)).tooltip(tip(names(&us), "")).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); who_voted(be, Spot::Named(at3.clone()), id, seen.clone(), w, cx); }))))
                .child(div().relative().flex_none().min_w(px(20.)).text_right().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(if best { c.hot_text } else { c.ink2 }).child(k.to_string()))
                .when(!over && m.n > 0, |d| d.on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); if let Some(s) = be.s().messages.get(&id).and_then(|m| chat::vote(be.s(), m, &choice)) { be.quiet(s, w, cx); } }))));
        }
        let boss = m.user_id == s.me || self.admin();
        let mut facts = vec![plural(n, "person voted", "people voted", "người đã chọn")];
        if p.multi { facts.push(t("several choices", "chọn nhiều").into()); }
        if p.anon { facts.push(t("secret", "ẩn danh").into()); }
        if over { facts.push(t("over", "đã đóng").into()); } else if let Some(e) = p.ends { facts.push(chat::left(e - now)); }
        let small = |k: &'static str, l: &'static str| row().id(id2(k, id)).flex_none().h(px(24.)).px(px(7.)).rounded(px(6.)).text_color(c.water).font_weight(FontWeight::MEDIUM).cursor_pointer().hover(move |s| s.bg(c.water_soft)).child(l);
        d.child(row().gap(px(4.)).text_size(px(12.)).text_color(c.ink3).child(line(facts.join(" · ")).flex_1()).when(!over && (p.add || m.user_id == s.me) && p.opts.len() < chat::OPTIONS && m.n > 0, |d| d.child(small("pa", t("Add a choice", "Thêm lựa chọn")).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); add_choice(be, id, w, cx); }))))
            .when(boss && !over && m.n > 0, |d| d.child(small("pc", t("Close", "Đóng")).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); close_poll(be, id, true, w, cx); })))))
    }

    // ---- what stands beside
    fn side_panel(&self, r: &Arc<Room>, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = th();
        let s = self.s();
        let Some((tk, side)) = self.talk.as_ref().and_then(|t| Some((t, t.side.as_ref()?))) else { return div().id("side-none") };
        let none = |s: &'static str| div().px(px(16.)).py(px(10.)).text_color(c.ink3).child(s);
        let name_of = |u: Option<Id>| u.and_then(|u| s.users.get(&u)).cloned();
        // A message in short: who, when, what. A press leads to it.
        let short = |key: String, id: Id, n: i64, u: Option<Id>, at: Ms, words: AnyElement, cx: &mut Context<Self>| { let u = name_of(u); row().id(SharedString::from(key)).group("short").relative().items_start().gap(px(9.)).mx(px(8.)).px(px(9.)).py(px(8.)).rounded(px(9.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(avatar(u.as_deref(), 24.)).child(col().flex_1().min_w_0().child(row().gap(px(6.)).child(line(u.map_or("?".into(), |u| u.name.to_string())).font_weight(FontWeight::SEMIBOLD).text_size(px(12.5))).child(div().flex_none().text_size(px(11.5)).text_color(c.ink3).child(if date::day_of(at) == date::today() { date::clock(at) } else { date::show(&date::day_of(at)) }))).child(words)).on_click(cx.listener(move |be, _, _, cx| jump(be, id, n, cx))) };
        let words = |x: String| div().text_size(px(13.)).line_height(px(19.)).text_color(c.ink2).line_clamp(4).child(x).into_any_element();
        let (title, body): (String, Div) = match side {
            Side::Pins => (t("Pinned", "Tin đã ghim").into(), if r.pins.is_empty() { none(t("Pin what the others should find again: addresses, decisions, links.", "Ghim những gì mọi người cần tìm lại: địa chỉ, quyết định, link.")) } else { col().children(r.pins.iter().rev().map(|p| { let id = p.id; short(format!("pin{id}"), p.id, p.n, p.u, p.at, words(chat::peek(s, p, false)), cx).child(div().absolute().top(px(4.)).right(px(4.)).opacity(0.).group_hover("short", |s| s.opacity(1.)).child(icon_btn(id2("pin-x", id), Icon::X, t("Unpin", "Bỏ ghim"), "").size(px(24.)).bg(c.card).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); unpin(be, id, w, cx); })))) })) }),
            Side::Files(l) => (t("Pictures and files", "Ảnh và file").into(), match l {
                None => none(t("One moment…", "Chờ một chút…")),
                Some(l) if l.is_empty() => none(t("Nothing was sent here yet.", "Chưa ai gửi gì ở đây.")),
                Some(l) => {
                    let known = |i: &Id| s.files.get(i).filter(|f| f.deleted_at.is_none()).cloned();
                    let pics: Vec<Id> = l.iter().flat_map(|x| &x.files).filter(|i| known(i).is_some_and(|f| matches!(f.kind, FileKind::Image | FileKind::Video))).copied().collect();
                    let mut d = col().gap(px(4.)).child(row().items_start().flex_wrap().gap(px(6.)).px(px(16.)).pb(px(8.)).children(pics.iter().map(|i| self.file_view(*i, "", &pics, Fit::Small, cx))));
                    for x in l { let fs: Vec<_> = x.files.iter().filter(|i| known(i).is_some_and(|f| !matches!(f.kind, FileKind::Image | FileKind::Video))).copied().collect(); if fs.is_empty() { continue; } let body = col().pt(px(4.)).gap(px(5.)).children(fs.iter().map(|i| self.file_view(*i, "", &[], Fit::Tile, cx))).into_any_element(); d = d.child(short(format!("sent{}", x.id), x.id, x.n, x.u, x.at, body, cx)); }
                    d
                }
            }),
            Side::Find { field, hits, asked, .. } => {
                let mut d = col().child(div().px(px(16.)).pb(px(8.)).child(boxed(field, window, cx)));
                d = match hits { None if asked.chars().count() < 2 => d.child(none(t("Words of any message in this room.", "Gõ một chữ bất kỳ trong đoạn chat này."))), None => d.child(none(t("Searching…", "Đang tìm…"))), Some(l) if l.is_empty() => d.child(none(t("Nothing found", "Không tìm thấy"))), Some(l) => d.children(l.iter().map(|h| short(format!("hit{}", h.id), h.id, h.n, h.u, h.at, self.marked(&md::plain(&h.text), asked), cx))) };
                (t("Search", "Tìm kiếm").into(), d)
            }
            Side::Answers(root) => {
                let l = chat::answers(s, r.id, *root);
                let root = *root;
                (t("Answers", "Trả lời").into(), col().children(l.iter().map(|m| { let mut b = col().gap(px(5.)).child(div().text_size(px(13.)).child(self.prose(&m.body, Prose { name: format!("sa{}", m.id), size: 13., tick: None, find: None }, cx))); if let Some(p) = &m.poll { b = b.child(div().font_weight(FontWeight::MEDIUM).child(p.q.to_string())); } let d = short(format!("ans{}", m.id), m.id, m.n, m.user_id, m.created_at, b.into_any_element(), cx); if m.id == root { d.mb(px(6.)).pb(px(12.)).border_b_1().border_color(c.line) } else { d } }))
                    .when(r.archived_at.is_none(), |d| d.child(div().px(px(16.)).pt(px(8.)).child(btn("answer-too", Look::Plain).child(ic(Icon::ARROW_BEND_UP_LEFT, 13.)).child(t("Answer too", "Trả lời thêm")).on_click(cx.listener(move |be, _, w, cx| reply_to(be, root, w, cx)))))))
            }
            Side::About => (if r.kind == RoomKind::Dm { t("About", "Thông tin") } else { t("People and settings", "Thành viên và cài đặt") }.into(), self.about(r, cx)),
        };
        col().id("talk-side").flex_none().w(px(332.)).h_full().border_l_1().border_color(c.line).bg(c.bg)
            .child(row().flex_none().h(px(46.)).pl(px(17.)).pr(px(9.)).child(div().flex_1().font_weight(FontWeight::SEMIBOLD).child(title)).child(icon_btn("side-x", Icon::X, t("Close", "Đóng"), "Esc").on_click(cx.listener(|be, _, w, cx| { if let Some(t) = &mut be.talk { t.side = None; } focus(be, w, cx); cx.notify(); }))))
            .child(scroller("talk-side-in", &tk.scroll, div().pb(px(20.)).child(body)))
    }
    /// A found line, with the words that were looked for standing out.
    fn marked(&self, s: &str, q: &str) -> AnyElement {
        let c = th();
        let words: Vec<String> = text::fold(q).split_whitespace().map(str::to_string).collect();
        let mut looks = vec![];
        for (i, _) in s.char_indices().filter(|(i, _)| *i == 0 || !s[..*i].chars().next_back().is_some_and(char::is_alphanumeric)) {
            let end = s[i..].find(|c: char| !c.is_alphanumeric()).map_or(s.len(), |e| i + e);
            if end > i && words.iter().any(|w| text::fold(&s[i..end]).starts_with(w.as_str())) { looks.push((i..end, HighlightStyle { background_color: Some(c.gold.opacity(0.35)), color: Some(c.ink), font_weight: Some(FontWeight::MEDIUM), ..HighlightStyle::default() })); }
        }
        div().text_size(px(13.)).line_height(px(19.)).text_color(c.ink2).child(StyledText::new(s.to_string()).with_highlights(looks)).into_any_element()
    }
    fn about(&self, r: &Arc<Room>, cx: &mut Context<Self>) -> Div {
        let (c, s, id) = (th(), self.s(), r.id);
        let level = chat::level(s, id);
        let boss = r.created_by == s.me || self.admin();
        let mut d = col().gap(px(2.));
        if !r.topic.is_empty() { d = d.child(div().px(px(17.)).pb(px(10.)).text_color(c.ink2).child(r.topic.to_string())); }
        if let Some(p) = r.project_id.and_then(|p| s.projects.get(&p)) { let i = p.id; d = d.child(row().id("about-project").mx(px(8.)).px(px(9.)).h(px(34.)).gap(px(9.)).rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(crate::emoji::glyph(&p.icon, 18.)).child(line(p.name.to_string()).flex_1()).child(div().text_color(c.ink3).child(ic(Icon::ARROW_UP_RIGHT, 13.))).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Project(i), w, cx)))); }
        d = d.child(div().px(px(17.)).pt(px(8.)).pb(px(4.)).child(small_title(t("Tell me about", "Báo cho mình"))));
        for (n, (l, name)) in LEVELS().into_iter().enumerate() { let on = l == level; d = d.child(row().id(("level", n)).mx(px(8.)).px(px(9.)).h(px(33.)).gap(px(9.)).rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(div().text_color(if on { c.water } else { c.ink3 }).child(ic(level_icon(l), 16.))).child(div().flex_1().child(name)).when(on, |d| d.child(div().text_color(c.water).child(ic(Icon::CHECK_BOLD, 13.)))).on_click(cx.listener(move |be, _, w, cx| set_level(be, id, l, w, cx)))); }
        let l = chat::members(s, r);
        let closed = r.member_ids.is_some() && r.kind == RoomKind::Room;
        d = d.child(row().px(px(17.)).pt(px(16.)).pb(px(4.)).child(div().flex_1().child(small_title(t(format!("People ({})", l.len()), format!("Thành viên ({})", l.len()))))).when(closed && self.can(), |d| d.child(icon_btn("bring", Icon::USER_PLUS, t("Bring someone in", "Thêm người vào"), "").size(px(26.)).child(spot("bring")).on_click(cx.listener(move |be, _, w, cx| bring(be, Spot::Named("bring".into()), id, w, cx))))));
        for u in l {
            let (i, me) = (u.id, Some(u.id) == s.me);
            let read = if me { s.my_mark(id) } else { s.seats.get(&mix(id, i)).map_or(0, |x| x.read) };
            let words = if here(self, i) { t("here now", "đang mở app").to_string() } else if r.n > 0 && read >= r.n { t("has read everything", "đã đọc hết").into() } else { String::new() };
            let rest: Option<Vec<Id>> = r.member_ids.as_ref().map(|l| l.iter().copied().filter(|x| *x != i).collect());
            d = d.child(row().id(id2("ab", i)).group("who").mx(px(8.)).px(px(9.)).h(px(42.)).gap(px(10.)).rounded(px(9.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(face(self, Some(&u), 28., c.bg)).child(col().flex_1().min_w_0().line_height(px(17.)).child(line(if me { t(format!("{} (you)", u.name), format!("{} (bạn)", u.name)) } else { u.name.to_string() })).when(!words.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(c.ink3).child(words))))
                .when(closed && boss && !me, |d| d.child(div().opacity(0.).group_hover("who", |s| s.opacity(1.)).child(icon_btn(id2("out", i), Icon::X, t("Take out of the room", "Đưa ra khỏi nhóm"), "").size(px(24.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.quiet(chat::update_room(id, json!({"memberIds": rest})), w, cx); })))))
                .on_click(cx.listener(move |be, _, w, cx| direct(be, i, w, cx))));
        }
        let maker = r.created_by.and_then(|u| s.users.get(&u)).map_or("?".into(), |u| u.name.to_string());
        if r.kind == RoomKind::Room { d = d.child(div().px(px(17.)).pt(px(14.)).text_size(px(12.)).text_color(c.ink3).child(t(format!("Made by {maker}, {}. {}", date::show(&date::day_of(r.created_at)), plural(r.n as usize, "message", "messages", "")), format!("{maker} tạo ngày {}. {} tin nhắn.", date::show(&date::day_of(r.created_at)), r.n)))); }
        d
    }
}
fn names(l: &[Arc<User>]) -> String { l.iter().map(|u| u.name.to_string()).collect::<Vec<_>>().join(", ") }
/// A text without one of its files.
fn without(s: &str, id: Id) -> String { let end = format!("](file:{id})"); match s.find(&end).and_then(|i| Some((s[..i].rfind("![")?, i + end.len()))) { Some((a, b)) => format!("{}{}", s[..a].trim_end_matches('\n'), if s[b..].trim().is_empty() { "" } else { &s[b..] }), None => s.into() } }
fn unpin(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    if be.s().messages.contains_key(&id) { return pin(be, id, false, w, cx); }
    // The message itself is not here, so the step is made from what the pin says.
    let Some(r) = be.talk.as_ref().and_then(|t| be.s().rooms.get(&t.room)).cloned() else { return };
    let l: Vec<_> = r.pins.iter().filter(|p| p.id != id).cloned().collect();
    be.quiet(act::Step { patches: vec![store::Patch::set("room", r.id, json!({"pins": l}))], ..act::plain("message.pin", json!({"id": id, "on": false})) }, w, cx);
}
/// Three dots that rise in turn. They step a few times a second, so somebody else's typing costs next to nothing here.
fn dots(window: &mut Window, cx: &mut Context<Be>) -> Div {
    thread_local! { static GOING: Cell<bool> = const { Cell::new(false) }; }
    let c = th();
    if !calm() && window.is_window_active() && !GOING.with(|g| g.replace(true)) { cx.spawn(async move |be, cx| { cx.background_executor().timer(Duration::from_millis(90)).await; GOING.with(|g| g.set(false)); let _ = be.update(cx, |_, cx| cx.notify()); }).detach(); }
    let now = (date::now() % 1100) as f32 / 1100.;
    row().gap(px(3.)).h(px(12.)).children((0..3).map(|i| { let x = (now - i as f32 * 0.16).rem_euclid(1.); let up = if x < 0.4 { (x / 0.4 * std::f32::consts::PI).sin() } else { 0. }; div().relative().size(px(4.)).rounded_full().bg(c.water.opacity(0.45 + 0.55 * up)).top(px(-3. * up)) }))
}
/// Opens a panel, or closes the one of this kind.
pub fn panel(be: &mut Be, side: Side, w: &mut Window, cx: &mut Context<Be>) {
    let Some(t) = &mut be.talk else { return };
    let same = t.side.as_ref().is_some_and(|s| std::mem::discriminant(s) == std::mem::discriminant(&side)) && !matches!(side, Side::Answers(_));
    let (room, files) = (t.room, matches!(side, Side::Files(_)));
    t.scroll = ScrollHandle::new();
    t.side = (!same).then_some(side);
    if files && !same {
        be.ask(w, cx, move |h| h.get(&format!("room/{room}/files")), move |be, r, _, _| {
            let l: Vec<Value> = r.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
            let mut out = vec![];
            for x in &l { let fs: Vec<FileMeta> = serde_json::from_value(x["files"].clone()).unwrap_or_default(); be.e.store.learn(&fs); if let (Some(id), Some(n)) = (x["id"].as_str().and_then(Id::parse), x["n"].as_i64()) { out.push(Sent { id, n, u: x["u"].as_str().and_then(Id::parse), at: x["at"].as_i64().unwrap_or(0), files: fs.iter().map(|f| f.id).collect() }); } }
            if let Some(Side::Files(l)) = be.talk.as_mut().filter(|t| t.room == room).and_then(|t| t.side.as_mut()) { *l = Some(out); }
        });
    }
    cx.notify();
}
/// The search of this room.
pub fn find(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    if be.talk.as_ref().is_some_and(|t| matches!(t.side, Some(Side::Find { .. }))) { if let Some(t) = &mut be.talk { t.side = None; } focus(be, w, cx); return cx.notify(); }
    let f = be.field(Kind::Line, t("Search in this room", "Tìm trong đoạn chat này"), w, cx);
    let sub = cx.subscribe_in(&f, w, |be, f, e, w, cx| match e {
        FieldEvent::Change => {
            let q = f.read(cx).trimmed().to_string();
            let Some(tk) = &mut be.talk else { return };
            let room = tk.room;
            if let Some(Side::Find { asked, hits, .. }) = &mut tk.side { *asked = q.clone(); if q.chars().count() < 2 { *hits = None; return cx.notify(); } }
            cx.spawn_in(w, async move |be, cx| {
                cx.background_executor().timer(Duration::from_millis(230)).await;
                let _ = be.update_in(cx, |be, w, cx| {
                    let same = move |be: &Be, q: &str| matches!(be.talk.as_ref().filter(|t| t.room == room).and_then(|t| t.side.as_ref()), Some(Side::Find { asked, .. }) if asked == q);
                    if !same(be, &q) { return; }
                    let path = format!("search?q={}&room={room}", io::encode(&q));
                    be.ask(w, cx, move |h| h.get(&path), move |be, r, _, cx| {
                        if !same(be, &q) { return; }
                        let l = match r { Ok(v) => found(&v).into_iter().map(|x| Hit { id: x.1, n: x.2, u: x.3, at: x.4, text: x.5 }).collect(), Err(e) => { be.bad(e.text(), cx); vec![] } };
                        if let Some(Side::Find { hits, .. }) = be.talk.as_mut().and_then(|t| t.side.as_mut()) { *hits = Some(l); }
                    });
                });
            }).detach();
        }
        FieldEvent::Escape => { if let Some(t) = &mut be.talk { t.side = None; } focus(be, w, cx); cx.notify(); }
        FieldEvent::Submit => { let h = match be.talk.as_ref().and_then(|t| t.side.as_ref()) { Some(Side::Find { hits: Some(l), .. }) => l.first().map(|h| (h.id, h.n)), _ => None }; if let Some((i, n)) = h { jump(be, i, n, cx); } }
        _ => {}
    });
    let h = f.read(cx).focus.clone();
    if let Some(t) = &mut be.talk { t.scroll = ScrollHandle::new(); t.side = Some(Side::Find { field: f, asked: String::new(), hits: None, _sub: sub }); }
    w.focus(&h, cx);
    cx.notify();
}
/// Messages in an answer of the search: room, message, number, who, when, words.
pub fn found(v: &Value) -> Vec<(Id, Id, i64, Option<Id>, Ms, String)> { v.as_array().map(|a| a.iter().filter_map(|h| Some((Id::parse(h["roomId"].as_str()?)?, Id::parse(h["messageId"].as_str()?)?, h["n"].as_i64()?, h["userId"].as_str().and_then(Id::parse), h["at"].as_i64().unwrap_or(0), h["snippet"].as_str().unwrap_or("").to_string()))).collect()).unwrap_or_default() }

// ---- keys
/// Keys that work in a room also while something is typed.
pub fn far_key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    if !matches!(be.route, Route::Room(_) | Route::Chat) { return false; }
    match name {
        "alt-up" | "alt-down" | "alt-shift-up" | "alt-shift-down" => {
            // With shift, only rooms with news.
            let l: Vec<Id> = chat::rooms(be.s(), false).into_iter().map(|r| r.id).filter(|i| !name.contains("shift") || be.s().unread(*i) > 0 || be.route == Route::Room(*i)).collect();
            if l.is_empty() { return true; }
            let at = l.iter().position(|i| be.route == Route::Room(*i));
            let n = l.len();
            let to = match at { Some(a) if name.ends_with("down") => (a + 1) % n, Some(a) => (a + n - 1) % n, None => 0 };
            be.go(Route::Room(l[to]), w, cx);
        }
        "ctrl-f" if be.talk.is_some() => find(be, w, cx),
        "pageup" | "pagedown" if be.talk.is_some() => { if let Some(t) = &be.talk { let h = t.list.viewport_bounds().size.height * 0.85; t.list.scroll_by(if name == "pageup" { -h } else { h }); } stir(be, w, cx); cx.notify(); }
        _ => return false,
    }
    true
}
pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    if be.route == Route::Chat {
        return match name { "enter" | "o" => { if let Some(i) = be.list.at { be.go(Route::Room(i), w, cx); } true } "n" => { if be.can() { room_form(be, None, "", None, None, w, cx); } true } "down" | "j" | "up" | "k" | "home" | "end" | "escape" => crate::issues::key(be, name, w, cx), _ => false };
    }
    match name {
        "enter" | "m" | "r" | "i" => focus(be, w, cx),
        "end" => to_end(be, cx),
        "down" | "j" | "up" | "k" => { if let Some(t) = &be.talk { t.list.scroll_by(px(if matches!(name, "down" | "j") { 60. } else { -60. })); } stir(be, w, cx); cx.notify(); }
        "escape" => if be.talk.as_mut().is_some_and(|t| t.side.take().is_some()) { cx.notify(); } else { be.go(Route::Chat, w, cx); },
        "p" => new_poll(be, w, cx),
        _ => return false,
    }
    true
}
