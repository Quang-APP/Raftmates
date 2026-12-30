//! Settings: me, this computer, and for those who may, the group.

use std::{collections::HashMap, path::PathBuf, rc::Rc, sync::{Arc, atomic::Ordering::Relaxed}, time::Duration};

use raftmates_core::Role;
use raftmates_core::{act, engine::Phase, import::{self, Rec, Unzip, Zip}, io::{self, Progress}, query, shrink, *};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, dialogs::{Dialog, Form, Of, confirm, save, wrong}, field::*, icons::Icon, issues::{id2, kind_name}, menu::{self, Item, Sign, Spot, icon_item, item}, projects::meter, sea::{self, View}, shell::*, sound::{self, SOUNDS, WHENS, When}, theme::*, ui::*};

#[derive(Default)]
pub struct Settings {
    fields: HashMap<String, Entity<Field>>, subs: Vec<Subscription>, account: Option<Value>, invites: Option<Vec<Value>>, tools: Option<Value>, pub agents: Option<Vec<Value>>, pub fresh: Option<(String, String)>, storage: Option<Value>, backups: Option<Vec<Value>>,
    /// What runs right now, and how far it is.
    busy: Option<&'static str>, part: Arc<Progress>, error: Option<String>, scroll: ScrollHandle,
}
/// The CSV file that is about to come over: who is who.
pub struct Import { pub busy: bool, list: Rc<Vec<Rec>>, who: Vec<(String, Option<Id>)>, part: f32, error: Option<String> }

pub fn role_name(r: Role) -> &'static str { match r { Role::Owner => t("Owner", "Chủ nhóm"), Role::Admin => t("Admin", "Quản trị"), Role::Member => t("Member", "Thành viên"), Role::Viewer => t("Viewer", "Chỉ xem") } }
fn tabs(be: &Be) -> Vec<(Tab, Icon, &'static str)> {
    let (admin, edit) = (be.admin(), be.can());
    let mut v = vec![(Tab::Me, Icon::USER_CIRCLE, t("Me", "Tài khoản")), (Tab::App, Icon::DESKTOP, t("This app", "App trên máy này")), (Tab::Voice, Icon::HEADPHONES, t("Voice and camera", "Gọi thoại và camera")), (Tab::People, Icon::USERS_THREE, t("People", "Mọi người")), (Tab::Emoji, Icon::SMILEY_STICKER, "Emoji")];
    if edit { v.extend([(Tab::Labels, Icon::TAG, t("Labels", "Nhãn")), (Tab::Templates, Icon::FILE_TEXT, t("Templates", "Mẫu issue"))]); }
    v.push((Tab::Agents, Icon::ROBOT, "AI agent"));
    if admin { v.extend([(Tab::Steps, Icon::CIRCLE_HALF, t("Statuses", "Trạng thái")), (Tab::Group, Icon::BOAT, t("Group and cycles", "Nhóm và cycle")), (Tab::Tools, Icon::GITHUB_LOGO, "GitHub, Discord")]); }
    v.push((Tab::Storage, Icon::HARD_DRIVES, t("Storage", "Dung lượng")));
    if edit { v.push((Tab::Backup, Icon::DATABASE, t("Backups and files", "Sao lưu, nhập, xuất"))); }
    v
}
/// Prepares a page: its fields, and what only the server knows.
pub fn open(be: &mut Be, tab: Tab, w: &mut Window, cx: &mut Context<Be>) {
    let keep = std::mem::take(&mut be.settings);
    be.settings = Settings { busy: keep.busy, part: keep.part, ..Settings::default() };
    match tab {
        Tab::Voice => crate::calls::find_devices(be, w, cx),
        Tab::Me => {
            let n = be.s().my().map_or(String::new(), |u| u.name.to_string());
            line_field(be, "name", &n, 60, w, cx, |be, v, w, cx| { let n = v.trim().to_string(); if n.is_empty() { return; } if be.s().my().is_some_and(|u| *u.name != *n) { me_set(be, json!({"name": n}), w, cx); be.say(t("Saved", "Đã lưu"), cx); } });
            for k in ["now", "next"] { let f = be.field(Kind::Secret, "", w, cx); be.settings.subs.push(cx.subscribe_in(&f, w, |be, _, e, w, cx| match e { FieldEvent::Submit => password(be, w, cx), FieldEvent::Change => { be.settings.error = None; cx.notify(); } _ => {} })); be.settings.fields.insert(k.into(), f); }
            load(be, "account", w, cx, |s, v| s.account = Some(v));
        }
        Tab::People if be.admin() => load(be, "invites", w, cx, |s, v| s.invites = v.as_array().cloned()),
        Tab::Group => {
            let (n, k) = be.s().ws().map_or_else(Default::default, |x| (x.name.to_string(), x.key.to_string()));
            line_field(be, "ws", &n, 60, w, cx, |be, v, w, cx| { let n = v.trim().to_string(); if !n.is_empty() && be.s().ws().is_some_and(|x| *x.name != *n) { ws_set(be, json!({"name": n}), w, cx); be.say(t("Saved", "Đã lưu"), cx); } });
            line_field(be, "key", &k, 6, w, cx, |be, v, w, cx| { let k: String = v.to_uppercase().chars().filter(char::is_ascii_alphanumeric).collect(); if !k.starts_with(|c: char| c.is_ascii_uppercase()) { be.settings.error = Some(t("The code starts with a letter, such as BE", "Mã phải bắt đầu bằng chữ, ví dụ BE").into()); return cx.notify(); } if be.s().ws().is_some_and(|x| *x.key != *k) { ws_set(be, json!({"key": k}), w, cx); be.say(t("Saved", "Đã lưu"), cx); } });
        }
        Tab::Tools => {
            line_field(be, "discord", "", 300, w, cx, |_, _, _, _| {});
            load(be, "integrations", w, cx, |s, v| s.tools = Some(v));
        }
        Tab::Agents => load(be, "agents", w, cx, |s, v| s.agents = v.as_array().cloned()),
        Tab::Storage => load(be, "storage", w, cx, |s, v| s.storage = Some(v)),
        Tab::Backup if be.admin() => load(be, "backups", w, cx, |s, v| s.backups = v.as_array().cloned()),
        _ => {}
    }
}
/// A field that saves when it is left or Enter is pressed.
fn line_field(be: &mut Be, key: &'static str, v: &str, max: usize, w: &mut Window, cx: &mut Context<Be>, keep: impl Fn(&mut Be, String, &mut Window, &mut Context<Be>) + 'static) {
    let f = be.field(Kind::Line, "", w, cx);
    f.update(cx, |f, cx| { f.max = max; f.set(v, cx); });
    be.settings.subs.push(cx.subscribe_in(&f, w, move |be, f, e, w, cx| match e { FieldEvent::Submit | FieldEvent::Blur => { let v = f.read(cx).text().to_string(); keep(be, v, w, cx); } FieldEvent::Change => { be.settings.error = None; cx.notify(); } _ => {} }));
    be.settings.fields.insert(key.into(), f);
}
fn load(be: &mut Be, path: &'static str, w: &mut Window, cx: &mut Context<Be>, put: fn(&mut Settings, Value)) {
    be.ask(w, cx, move |h| h.get(path), move |be, r, _, cx| match r {
        Ok(v) => { put(&mut be.settings, v); if path == "integrations" && let Some(f) = be.settings.fields.get("discord").cloned() { let u = be.settings.tools.as_ref().and_then(|t| t["discord"].as_str()).unwrap_or("").to_string(); f.update(cx, |f, cx| f.set(&u, cx)); } }
        Err(e) => be.settings.error = Some(e.text()),
    });
}
fn me_set(be: &mut Be, v: Value, w: &mut Window, cx: &mut Context<Be>) { let Some(id) = be.me() else { return }; let s = act::Step { ops: vec![store::op("user.updateMe", v.clone())], patches: vec![store::Patch::set("user", id, v)], ..Default::default() }; be.e.step(s); let _ = w; cx.notify(); }
fn ws_set(be: &mut Be, v: Value, w: &mut Window, cx: &mut Context<Be>) { let s = act::Step { ops: vec![store::op("workspace.update", v.clone())], patches: vec![store::Patch::set("workspace", Id::WS, v)], ..Default::default() }; be.quiet(s, w, cx); }
fn password(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let g = |k: &str| be.settings.fields.get(k).map_or(String::new(), |f| f.read(cx).text().to_string());
    let (a, b) = (g("now"), g("next"));
    if be.settings.busy.is_some() { return; }
    if b.chars().count() < MIN_PASSWORD { be.settings.error = Some(t(format!("The new password needs at least {MIN_PASSWORD} characters"), format!("Mật khẩu mới cần ít nhất {MIN_PASSWORD} ký tự"))); return cx.notify(); }
    be.settings.busy = Some("password");
    be.ask(w, cx, move |h| h.post("password", &json!({"current": a, "next": b})), |be, r, w, cx| {
        be.settings.busy = None;
        match r { Ok(_) => { open(be, Tab::Me, w, cx); be.say(t("Password changed. Your other computers were signed out.", "Đã đổi mật khẩu. Các máy khác đã bị đăng xuất."), cx); } Err(e) => be.settings.error = Some(e.text()) }
    });
    cx.notify();
}
fn face(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    crate::system::choose(cx, w, false, |be, l, w, cx| {
        let Some(p) = l.into_iter().next() else { return };
        be.settings.busy = Some("face");
        let id = Id::new();
        be.ask(w, cx, move |h| {
            let bad = || io::ApiError { message: t("This picture can't be used", "Không dùng được ảnh này").into(), ..io::ApiError::new(400, "bad_file") };
            if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX_FILE) { return Err(bad()); }
            let d = std::fs::read(&p).ok().and_then(|d| shrink::face(&d)).ok_or_else(bad)?;
            h.upload(id, &d, json!({"name": "face.webp", "kind": "avatar"}).as_object().cloned().unwrap_or_default(), &Progress::default(), "")
        }, move |be, r, w, cx| { be.settings.busy = None; match r { Ok(_) => me_set(be, json!({"avatarId": id}), w, cx), Err(e) => be.bad(e.text(), cx) } });
    });
    let _ = be;
}
pub fn set_theme(be: &mut Be, n: u8, w: &mut Window, cx: &mut Context<Be>) { be.prefs.theme = n; CHOICE.store(n, Relaxed); set_dark(w.appearance()); be.save_prefs(); cx.refresh_windows(); }
pub fn set_look(be: &mut Be, n: u8, cx: &mut Context<Be>) { be.prefs.look = n; LOOK.store(n, Relaxed); be.save_prefs(); stir(12); cx.refresh_windows(); }
pub fn set_scene(be: &mut Be, n: u8, cx: &mut Context<Be>) { be.prefs.scene = n; SCENE.store(n, Relaxed); be.save_prefs(); stir(12); cx.refresh_windows(); }
pub fn set_still(be: &mut Be, on: bool, cx: &mut Context<Be>) { be.prefs.calm = on; set_calm(on); if on { art::rest(); } else { stir(12); } cx.set_reduce_motion(on); be.save_prefs(); cx.refresh_windows(); }
pub fn set_english(be: &mut Be, on: bool, w: &mut Window, cx: &mut Context<Be>) {
    be.prefs.en = on; lang::set_lang(if on { Lang::En } else { Lang::Vi }); be.save_prefs();
    if be.e.phase == Phase::Out { be.door = Some(crate::auth::Door::sign_in(&be.prefs.server.clone(), w, cx)); } else { be.tell_raft(cx); }
    if let Route::Settings(tab) = be.route { open(be, tab, w, cx); }
    cx.refresh_windows();
}
pub fn sign_out(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let mut n = be.e.unsent();
    crate::spaces::each_other(be, cx, |o, _| n += o.e.unsent());
    let words = if n > 0 { t(format!("{} not sent yet and will be lost. Everything the group has stays.", plural(n, "change is", "changes are", "")), format!("Còn {n} thay đổi chưa gửi và sẽ mất. Dữ liệu của nhóm vẫn còn nguyên.")) } else { t("What the group has stays on the server. It leaves this computer.", "Dữ liệu của nhóm vẫn ở trên máy chủ, chỉ xóa khỏi máy này.").into() };
    confirm(be, t("Sign out?", "Đăng xuất?"), words, t("Sign out", "Đăng xuất"), w, cx, |be, w, cx| {
        if be.home { out(be, w, cx); } else { w.defer(cx, crate::spaces::sign_out); }
    });
}
pub fn out(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let was = be.e.phase;
    be.media.cancel_all();
    be.e.sign_out();
    crate::media::forget();
    (be.prefs.lists, be.prefs.recent, be.prefs.draft, be.prefs.texts, be.prefs.shut) = Default::default();
    be.save_prefs();
    be.settle(was, w, cx);
    w.defer(cx, crate::spaces::clear);
    cx.notify();
}

/// A part of a page: title, a line about it, what stands at the right, and the rest.
pub fn part(title: impl Into<SharedString>, words: impl Into<SharedString>, end: Option<AnyElement>) -> Div {
    let (c, words) = (th(), words.into());
    col().pb(px(30.)).gap(px(12.)).child(row().items_start().gap(px(14.)).child(col().flex_1().min_w_0().gap(px(2.)).child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(16.)).line_height(px(24.)).child(title.into())).when(!words.is_empty(), |d| d.child(div().text_color(c.ink2).child(words)))).children(end))
}
pub fn sheet_of() -> Div { let c = th(); col().rounded(px(12.)).border_1().border_color(c.line).overflow_hidden() }
pub fn cut(n: usize) -> Div { let c = th(); row().min_h(px(48.)).px(px(14.)).py(px(8.)).gap(px(12.)).when(n > 0, |d| d.border_t_1().border_color(c.line)) }
pub fn pair(a: impl Into<SharedString>, b: impl Into<SharedString>) -> Div { let (c, b) = (th(), b.into()); col().flex_1().min_w_0().child(div().font_weight(FontWeight::MEDIUM).child(a.into())).when(!b.is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(c.ink3).child(b))) }

impl Be {
    pub fn settings_page(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let all = tabs(self);
        let tab = if all.iter().any(|x| x.0 == tab) { tab } else { Tab::Me };
        let name = all.iter().find(|x| x.0 == tab).map_or("", |x| x.2);
        let top = self.top(t("Settings", "Cài đặt"), div(), window, cx);
        let nav = col().flex_none().w(px(208.)).p(px(12.)).gap(px(1.)).border_r_1().border_color(c.line).children(all.into_iter().map(|(k, i, n)| {
            let on = k == tab;
            row().id(n).gap(px(10.)).h(px(33.)).px(px(10.)).rounded(px(8.)).cursor_pointer().text_color(if on { c.ink } else { c.ink2 }).when(on, |d| d.bg(c.bg3).font_weight(FontWeight::SEMIBOLD)).when(!on, |d| d.hover(move |s| s.bg(c.bg2))).child(ic(i, 16.)).child(line(n)).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Settings(k), w, cx)))
        }));
        let body = match tab {
            Tab::Me => self.set_me(window, cx), Tab::App => self.set_app(cx), Tab::Voice => self.set_voice(window, cx), Tab::People => self.set_people(cx), Tab::Labels => self.set_labels(cx), Tab::Emoji => part("Emoji", "", None).child(self.emoji_page(cx)), Tab::Steps => self.set_steps(cx),
            Tab::Templates => self.set_templates(cx), Tab::Group => self.set_group(window, cx), Tab::Agents => self.set_agents(cx), Tab::Tools => self.set_tools(window, cx), Tab::Storage => self.set_storage(cx), Tab::Backup => self.set_backup(cx),
        };
        let _ = name;
        let h = self.settings.scroll.clone();
        col().size_full().child(top).child(row().items_stretch().flex_1().min_h_0().child(nav).child(scroller("settings", &h, col().w_full().max_w(px(if self.prefs.wide { 1240. } else { 740. })).px(px(30.)).pt(px(24.)).pb(px(50.)).child(body))))
    }
    fn wait(&self) -> Div { let c = th(); match &self.settings.error { Some(e) => div().text_color(c.bad).child(e.clone()), None => div().py(px(12.)).text_color(c.ink3).child(t("One moment…", "Chờ một chút…")) } }
    fn oops(&self) -> Option<Div> { self.settings.error.clone().map(|e| div().text_color(th().bad).child(e)) }
    fn labelled(&self, key: &str, label: &'static str, hint: String, window: &Window, cx: &App) -> Option<Div> { let c = th(); let f = self.settings.fields.get(key)?; Some(col().flex_1().min_w_0().gap(px(5.)).child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(c.ink2).child(label)).child(boxed(f, window, cx)).when(!hint.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(c.ink3).child(hint)))) }

    fn set_me(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(u) = self.s().my().cloned() else { return div() };
        let busy = self.settings.busy;
        let colors = row().flex_wrap().gap(px(7.)).children(PALETTE.iter().map(|k| { let on = *u.color == **k; row().id(*k).justify_center().size(px(24.)).rounded_full().bg(hex(k)).cursor_pointer().text_color(white()).when(on, |d| d.child(ic(Icon::CHECK_BOLD, 11.))).hover(|s| s.opacity(0.85)).on_click(cx.listener(move |be, _, w, cx| me_set(be, json!({"color": k}), w, cx))) }));
        let me = part(t("How others see you", "Mọi người thấy bạn thế nào"), "", None).child(row().items_start().gap(px(18.)).child(avatar(Some(&u), 76.)).child(col().flex_1().gap(px(12.)).children(self.labelled("name", t("Name", "Tên"), format!("@{} · {}", u.handle, role_name(u.role)), window, cx))
            .child(row().gap(px(8.)).child(btn("face", Look::Plain).child(ic(Icon::IMAGE, 14.)).child(if busy == Some("face") { t("Sending…", "Đang gửi…") } else { t("Choose a picture", "Chọn ảnh") }).on_click(cx.listener(|be, _, w, cx| if be.settings.busy.is_none() { face(be, w, cx) }))).when(u.avatar_id.is_some(), |d| d.child(btn("no-face", Look::Quiet).child(t("Remove", "Bỏ ảnh")).on_click(cx.listener(|be, _, w, cx| me_set(be, json!({"avatarId": null}), w, cx))))))
            .child(colors)));
        // The account is at home; here is only how the people of this space see me.
        if !self.home { return div().child(me).child(part(t("Your account", "Tài khoản"), t("One password opens all your spaces. It is kept in the first one, together with the list of your computers.", "Một mật khẩu dùng chung cho mọi không gian. Mật khẩu và danh sách máy đang đăng nhập nằm ở không gian đầu tiên."), Some(btn("home-me", Look::Plain).child(t("Open it there", "Mở ở đó")).on_click(cx.listener(|_, _, w, cx| crate::spaces::home_to(Tab::Me, w, cx))).into_any_element()))); }
        let pw = part(t("Password", "Mật khẩu"), t("Changing it signs out your other computers.", "Đổi mật khẩu sẽ đăng xuất các máy khác của bạn."), None).child(row().items_start().gap(px(12.)).children(self.labelled("now", t("Current password", "Mật khẩu hiện tại"), String::new(), window, cx)).children(self.labelled("next", t("New password", "Mật khẩu mới"), t(format!("At least {MIN_PASSWORD} characters. Four random words work well."), format!("Ít nhất {MIN_PASSWORD} ký tự. Ghép bốn từ bất kỳ là vừa dễ nhớ vừa chắc.")), window, cx)))
            .children(self.oops()).child(row().child(btn("pw", Look::Plain).when(busy == Some("password"), |d| d.opacity(0.5)).child(t("Change the password", "Đổi mật khẩu")).on_click(cx.listener(|be, _, w, cx| password(be, w, cx)))));
        let now = date::now();
        let list = match self.settings.account.as_ref().and_then(|a| a["sessions"].as_array()) {
            None => self.wait(),
            Some(l) => sheet_of().children(l.iter().enumerate().map(|(n, s)| {
                let (id, here) = (s["id"].as_str().unwrap_or("").to_string(), s["current"] == json!(true));
                let os = s["ua"].as_str().unwrap_or("");
                let name = if os.contains("windows") { "Windows" } else if os.contains("linux") { "Linux" } else { t("Another computer", "Máy khác") };
                cut(n).child(div().text_color(c.ink3).child(ic(Icon::MONITOR, 19.))).child(pair(name, if here { t("This computer", "Máy này").into() } else { t(format!("Used {}", date::ago(s["seenAt"].as_i64().unwrap_or(0), now)), format!("Dùng {}", date::ago(s["seenAt"].as_i64().unwrap_or(0), now))) }))
                    .when(!here, |d| d.child(btn(id_of("so", &id), Look::Quiet).child(t("Sign out", "Đăng xuất")).on_click(cx.listener(move |be, _, w, cx| { let p = format!("session/{id}"); be.ask(w, cx, move |h| h.delete(&p), |be, r, w, cx| match r { Ok(_) => load(be, "account", w, cx, |s, v| s.account = Some(v)), Err(e) => be.bad(e.text(), cx) }); }))))
            })),
        };
        div().child(me).child(pw).child(part(t("Where you are signed in", "Đang đăng nhập ở đâu"), "", Some(btn("out", Look::Quiet).child(ic(Icon::SIGN_OUT, 14.)).child(t("Sign out here", "Đăng xuất máy này")).on_click(cx.listener(|be, _, w, cx| sign_out(be, w, cx))).into_any_element())).child(list))
    }
    /// The five looks as small seas, and which sea to show.
    fn looks(&self, cx: &mut Context<Self>) -> Div {
        let (c, p) = (th(), &self.prefs);
        let card = |n: u8, cx: &mut Context<Self>| {
            let (on, k) = (p.look == n, of(n, dark()));
            let sea = View { unit: 0.36, horizon: 0.54, sun: 0.78, raft: Some((0.36, 0.80, 62.)), round: Corners { top_left: px(10.), top_right: px(10.), ..Default::default() }, ..View::new(n) };
            col().id(("look", n as usize)).flex_1().min_w(px(118.)).rounded(px(12.)).overflow_hidden().border_2().border_color(if on { c.hot } else { c.line }).bg(k.bg).cursor_pointer().tab_index(0).hover(move |s| s.border_color(if on { c.hot } else { c.line2 })).focus_visible(move |s| s.border_color(c.water))
                .child(div().h(px(92.)).w_full().child(sea::view(sea).size_full()))
                .child(row().px(px(9.)).h(px(32.)).gap(px(5.)).child(line(t(LOOKS[n as usize].0, LOOKS[n as usize].1)).flex_1().font_weight(FontWeight::SEMIBOLD).text_size(px(12.5)).text_color(k.ink)).children([k.side, k.hot, k.water].map(|x| dot(x, 9.))))
                .on_click(cx.listener(move |be, _, _, cx| set_look(be, n, cx)))
        };
        let cards: Vec<_> = (0..5).map(|n| card(n, cx)).collect();
        let scene = segment("scene").children([(0u8, t("With the theme", "Theo giao diện")), (1, t("By the time of day", "Theo giờ trong ngày"))].map(|(n, l)| segment_item(("sc", n as usize), p.scene == n).child(l).on_click(cx.listener(move |be, _, _, cx| set_scene(be, n, cx)))));
        let own = p.scene >= 2;
        let mut one = row().flex_wrap().gap(px(6.));
        for n in 0..5u8 { one = one.child(chip(("sea", n as usize), p.scene == n + 2).when(p.scene == n + 2, |d| d.border_color(c.hot)).child(t(LOOKS[n as usize].0, LOOKS[n as usize].1)).on_click(cx.listener(move |be, _, _, cx| set_scene(be, n + 2, cx)))); }
        col().gap(px(10.)).child(div().flex().flex_wrap().gap(px(10.)).children(cards))
            .child(sheet_of().child(cut(0).child(pair(t("Sea", "Cảnh biển"), if own { t("Always the one chosen below", "Luôn là cảnh chọn bên dưới") } else { "" })).child(scene)).child(cut(1).child(pair(t("Or always this one", "Hoặc luôn một cảnh"), "")).child(one)))
    }
    fn tones(&self, cx: &mut Context<Self>) -> Div {
        let (c, p) = (th(), &self.prefs);
        let mut list = sheet_of().child(cut(0).child(pair(t("Volume", "Độ lớn"), "")).child(segment("volume").children([(1u8, t("Soft", "Nhỏ")), (0, t("Middle", "Vừa")), (2, t("Loud", "To"))].map(|(n, l)| segment_item(("vol", n as usize), p.volume == n).child(l).on_click(cx.listener(move |be, _, _, cx| { be.prefs.volume = n; be.save_prefs(); sound::play(When::Mine.of(be.prefs.sounds.get("mine")), n); cx.notify(); }))))));
        for w in WHENS {
            let now = w.of(p.sounds.get(w.key()));
            let (name, words) = match w { When::Mine => (t("For me", "Việc của mình"), t("Someone gives me an issue or mentions me, or one is due", "Có người giao việc, nhắc đến mình, hoặc việc sắp đến hạn")), When::Chat => ("Chat", t("Someone writes in a room I listen to", "Có tin nhắn mới trong nhóm mình đang theo dõi")), When::News => (t("Other news", "Tin khác"), t("Comments and moves on issues I follow", "Bình luận và thay đổi ở việc mình theo dõi")), When::Done => (t("Done", "Xong việc"), t("When I finish an issue", "Khi mình làm xong một việc")) };
            let mut all = row().flex_wrap().gap(px(6.));
            for s in SOUNDS {
                let on = s == now;
                all = all.child(chip(ElementId::Name(format!("{}-{}", w.key(), s.key()).into()), on).when(on, |d| d.border_color(c.hot)).child(s.name()).on_click(cx.listener(move |be, _, _, cx| { be.prefs.sounds.insert(w.key().into(), s.key().into()); be.save_prefs(); sound::play(s, be.prefs.volume); cx.notify(); })));
            }
            list = list.child(cut(1).flex_col().items_start().gap(px(8.)).py(px(12.)).child(pair(name, words).flex_none()).child(all));
        }
        list
    }
    fn set_app(&self, cx: &mut Context<Self>) -> Div {
        let p = &self.prefs;
        let seg = |name: &'static str| segment(name);
        let lang = seg("lang").child(segment_item("vi", !p.en).child("Tiếng Việt").on_click(cx.listener(|be, _, w, cx| set_english(be, false, w, cx)))).child(segment_item("en", p.en).child("English").on_click(cx.listener(|be, _, w, cx| set_english(be, true, w, cx))));
        let theme = seg("theme").children([(0u8, Icon::DESKTOP, t("Like the system", "Theo máy")), (1, Icon::SUN, t("Light", "Sáng")), (2, Icon::MOON, t("Dark", "Tối"))].map(|(n, i, l)| segment_item(("th", n as usize), p.theme == n).child(ic(i, 13.)).child(l).on_click(cx.listener(move |be, _, w, cx| set_theme(be, n, w, cx)))));
        let (calm, quiet) = (p.calm, p.quiet);
        let list = sheet_of().child(cut(0).child(pair(t("Language", "Ngôn ngữ"), "")).child(lang)).child(cut(1).child(pair(t("Brightness", "Độ sáng"), "")).child(theme))
            .child(cut(2).child(pair(t("Less movement", "Bớt chuyển động"), t("No waves, splashes or sliding cards", "Không sóng, không bắn nước, không thẻ trượt"))).child(toggle("calm", calm).on_click(cx.listener(move |be, _, _, cx| set_still(be, !calm, cx)))))
            .child(cut(3).child(pair(t("Notifications", "Thông báo"), t("Shown by the system when this window is not in front", "Hiện qua hệ thống khi cửa sổ này không ở trước mặt"))).child(toggle("notes", !quiet).on_click(cx.listener(move |be, _, _, cx| { be.prefs.quiet = !quiet; be.save_prefs(); cx.notify(); }))))
            .child(cut(4).child(pair(t("Opening scene", "Màn mở app"), t("The raft sails in while the app gets ready. Any key skips it.", "Bè trôi vào trong lúc app chuẩn bị. Bấm phím bất kỳ để bỏ qua."))).when(!p.no_splash && !calm, |d| d.child(btn("again", Look::Quiet).child(ic(Icon::PLAY, 13.)).child(t("Watch it", "Xem lại")).on_click(cx.listener(|be, _, _, cx| { be.replay = true; cx.notify(); }))))
                .child(toggle("opening", !p.no_splash).on_click(cx.listener(|be, _, _, cx| { be.prefs.no_splash = !be.prefs.no_splash; be.save_prefs(); cx.notify(); }))))
            .child(cut(5).child(pair(t("Link previews", "Xem trước link"), t("What a link shows before you open it", "Link cho thấy gì trước khi bạn mở"))).child(seg("links").children([(0u8, t("Large", "Lớn")), (1, t("Small", "Gọn")), (2, t("Off", "Tắt"))].map(|(n, l)| segment_item(("lnk", n as usize), p.links == n).child(l).on_click(cx.listener(move |be, _, _, cx| { be.prefs.links = n; be.save_prefs(); cx.notify(); }))))));
        let dir = self.e.dir().clone();
        div().when(crate::spaces::prefs_failed(), |d| d.child(row().gap(px(8.)).text_color(th().warn).pb(px(12.)).child(ic(Icon::WARNING_CIRCLE, 16.)).child(div().flex_1().min_w_0().child(t("Settings could not be saved. Check storage permissions and try again.", "Không lưu được cài đặt. Hãy kiểm tra quyền ghi rồi thử lại."))))).child(part(t("Theme", "Giao diện"), t("Colours, and the sea behind the raft.", "Màu của app và cảnh biển sau chiếc bè."), None).child(self.looks(cx)))
            .child(part(t("This app", "App trên máy này"), "", None).child(list))
            .child(part(t("Sounds", "Âm thanh"), t("Press one to hear it.", "Bấm vào một tiếng để nghe thử."), Some(toggle("sounds", !p.mute).on_click(cx.listener(|be, _, _, cx| { be.prefs.mute = !be.prefs.mute; be.save_prefs(); cx.notify(); })).into_any_element())).when(!p.mute, |d| d.child(self.tones(cx))))
            .child(part(t("Keyboard", "Bàn phím"), t("Nearly everything works without the mouse.", "Gần như việc gì cũng làm được mà không cần chuột."), Some(btn("keys", Look::Plain).child(ic(Icon::KEYBOARD, 15.)).child(t("Show the shortcuts", "Xem phím tắt")).on_click(cx.listener(|be, _, w, cx| { be.show(Dialog::Keys, cx); let f = be.focus.clone(); w.focus(&f, cx); })).into_any_element())))
            .child(part(format!("Raftmates {}", crate::system::VERSION), t("Pictures you have seen are kept on this computer, 400 MB at most.", "Ảnh đã xem được giữ trên máy này, tối đa 400 MB."), Some(row().gap(px(6.)).child(btn("folder", Look::Quiet).child(ic(Icon::FOLDER_OPEN, 14.)).child(t("Its folder", "Mở thư mục")).on_click(move |_, _, cx| cx.reveal_path(&dir.join("prefs.json")))).child(btn("newer", Look::Plain).child(t("Look for a newer version", "Kiểm tra bản mới")).on_click(cx.listener(|be, _, w, cx| be.ask(w, cx, |h| h.plain("download/latest.json"), |be, r, _, cx| { match r { Ok(v) => { be.newer = crate::system::newer(&v); if be.newer.is_none() { be.say(t("You have the newest version", "Bạn đang dùng bản mới nhất"), cx); } } Err(_) => be.say(t("There is no newer version on the group's server", "Máy chủ của nhóm chưa có bản mới"), cx) } })))).into_any_element())))
    }
    fn set_people(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let (admin, me) = (self.admin(), self.me());
        let owner = self.s().role() == Role::Owner;
        let l = query::people(self.s(), true);
        let list = sheet_of().children(l.into_iter().enumerate().map(|(n, u)| {
            let id = u.id;
            let mine = Some(id) == me;
            let may = admin && !(mine && !owner) && (u.role != Role::Owner || owner);
            let at: SharedString = format!("pm-{id}").into();
            let (a2, u2) = (at.clone(), u.clone());
            cut(n).when(!u.active, |d| d.opacity(0.55)).child(avatar(Some(&u), 34.)).child(pair(if mine { t(format!("{} (you)", u.name), format!("{} (bạn)", u.name)) } else { u.name.to_string() }, format!("@{}{}", u.handle, if u.active { "" } else { t(" · removed", " · đã rời nhóm") })))
                .child(div().flex_none().px(px(9.)).py(px(2.)).rounded_full().bg(c.bg3).text_size(px(12.)).text_color(c.ink2).child(role_name(u.role)))
                .when(may, |d| d.child(icon_btn(id2("pb", id), Icon::DOTS_THREE_BOLD, t("Change", "Sửa"), "").child(spot(at)).on_click(cx.listener(move |be, _, w, cx| person_menu(be, a2.clone(), u2.clone(), w, cx)))))
        }));
        let invite = admin.then(|| btn("invite", Look::Main).child(ic(Icon::USER_PLUS, 14.)).child(t("Invite someone", "Mời bạn bè")).on_click(cx.listener(|be, _, w, cx| invite(be, w, cx))).into_any_element());
        let mut d = div().child(part(t("People", "Mọi người"), t("Only people with an invite link can get in.", "Chỉ người có link mời mới vào được."), invite).child(list));
        if let Some(l) = self.settings.invites.as_ref().filter(|l| !l.is_empty()) {
            d = d.child(part(t("Open invites", "Link mời đang mở"), "", None).child(sheet_of().children(l.iter().enumerate().map(|(n, x)| {
                let id = x["id"].as_str().unwrap_or("").to_string();
                let role = serde_json::from_value::<Role>(x["role"].clone()).unwrap_or(Role::Member);
                cut(n).child(div().text_color(c.ink3).child(ic(Icon::LINK_SIMPLE, 17.))).child(pair(role_name(role), format!("{} · {} {}", plural(x["uses"].as_u64().unwrap_or(1) as usize, "place left", "places left", "lượt còn lại"), t("until", "đến"), date::moment(x["expiresAt"].as_i64().unwrap_or(0)))))
                    .child(btn(id_of("iv", &id), Look::Quiet).child(t("Cancel it", "Hủy link")).on_click(cx.listener(move |be, _, w, cx| { let p = format!("invites/{id}"); be.ask(w, cx, move |h| h.delete(&p), |be, r, w, cx| match r { Ok(_) => load(be, "invites", w, cx, |s, v| s.invites = v.as_array().cloned()), Err(e) => be.bad(e.text(), cx) }); })))
            }))));
        }
        let role = |r: Role, w: &'static str| row().items_start().gap(px(12.)).child(div().flex_none().w(px(96.)).font_weight(FontWeight::MEDIUM).child(role_name(r))).child(div().flex_1().text_color(c.ink2).child(w));
        d.child(part(t("What each role can do", "Mỗi vai trò làm được gì"), "", None).child(col().gap(px(7.)).child(role(Role::Viewer, t("Reads, comments and reacts", "Xem, bình luận và thả cảm xúc"))).child(role(Role::Member, t("Also creates and changes issues, projects, cycles, labels and emoji", "Thêm quyền tạo và sửa issue, project, cycle, nhãn và emoji"))).child(role(Role::Admin, t("Also invites people, sets up statuses, and deletes for good", "Thêm quyền mời người, chỉnh trạng thái, xóa hẳn"))).child(role(Role::Owner, t("Also restores backups and chooses admins", "Thêm quyền khôi phục bản sao lưu và chọn quản trị")))))
    }
    fn set_labels(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let l = query::labels(self.s());
        let mut used: HashMap<Id, usize> = HashMap::new();
        for i in self.s().issues.values().filter(|i| i.trashed_at.is_none()) { for x in &i.label_ids { *used.entry(*x).or_default() += 1; } }
        let one = |x: &Arc<Label>, cx: &mut Context<Self>| {
            let id = x.id;
            let (x2, n) = (x.clone(), used.get(&id).copied().unwrap_or(0));
            row().id(id2("lb", id)).group("lb").h(px(38.)).px(px(12.)).gap(px(10.)).rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(c.bg2)).when(x.is_group, |d| d.child(div().text_color(c.ink3).child(ic(Icon::FOLDER, 15.)))).when(!x.is_group, |d| d.child(dot(hex(&x.color), 11.)))
                .child(div().font_weight(if x.is_group { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).child(x.name.to_string())).child(line(x.description.to_string()).flex_1().text_size(px(12.5)).text_color(c.ink3)).when(!x.is_group, |d| d.child(count(n)))
                .child(div().opacity(0.).group_hover("lb", |s| s.opacity(1.)).child(icon_btn(id2("lx", id), Icon::TRASH, t("Delete", "Xóa"), "").on_click(cx.listener({ let x = x.clone(); move |be, _, w, cx| { cx.stop_propagation(); let words = if x.is_group { t("Its labels stay, without a group.", "Nhãn bên trong vẫn còn, chỉ là không thuộc nhóm nào.").to_string() } else { t(format!("It is taken off {}.", plural(n, "issue", "issues", "")), format!("Nhãn sẽ bị gỡ khỏi {n} issue.")) }; confirm(be, &t(format!("Delete “{}”?", x.name), format!("Xóa “{}”?", x.name)), words, t("Delete", "Xóa"), w, cx, move |be, w, cx| { let s = act::delete("label", id); be.quiet(s, w, cx); }); } }))))
                .on_click(cx.listener(move |be, _, w, cx| label_form(be, Some(x2.clone()), false, None, w, cx)))
        };
        let mut d = col().gap(px(1.));
        for g in l.iter().filter(|x| x.is_group) {
            let gid = g.id;
            d = d.child(one(g, cx)).child(col().ml(px(18.)).pl(px(8.)).border_l_1().border_color(c.line).children(l.iter().filter(|x| x.group_id == Some(gid)).map(|x| one(x, cx))).child(row().id(id2("la", gid)).h(px(32.)).px(px(12.)).gap(px(7.)).text_size(px(12.5)).text_color(c.ink3).cursor_pointer().hover(move |s| s.text_color(c.ink)).child(ic(Icon::PLUS, 12.)).child(t("Add to this group", "Thêm vào nhóm này")).on_click(cx.listener(move |be, _, w, cx| label_form(be, None, false, Some(gid), w, cx)))));
        }
        for x in l.iter().filter(|x| !x.is_group && x.group_id.is_none_or(|g| !l.iter().any(|y| y.id == g))) { d = d.child(one(x, cx)); }
        let tools = row().gap(px(8.)).child(btn("new-lg", Look::Quiet).child(t("New group", "Thêm nhóm")).on_click(cx.listener(|be, _, w, cx| label_form(be, None, true, None, w, cx)))).child(btn("new-l", Look::Main).child(ic(Icon::PLUS_BOLD, 12.)).child(t("New label", "Thêm nhãn")).on_click(cx.listener(|be, _, w, cx| label_form(be, None, false, None, w, cx))));
        part(t("Labels", "Nhãn"), t("Inside a group an issue can have only one label, such as one area or one kind.", "Trong một nhóm nhãn, mỗi issue chỉ mang một nhãn, ví dụ một mảng hoặc một loại."), Some(tools.into_any_element())).when(l.is_empty(), |d| d.child(div().text_color(c.ink3).child(t("No labels yet", "Chưa có nhãn nào")))).child(d)
    }
    fn set_steps(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let l = query::statuses(self.s());
        let mut d = col().gap(px(14.));
        for k in [StatusType::Triage, StatusType::Backlog, StatusType::Todo, StatusType::Started, StatusType::Done, StatusType::Canceled] {
            let same: Vec<_> = l.iter().filter(|x| x.kind == k).cloned().collect();
            let n = same.len();
            d = d.child(col().gap(px(2.)).child(row().h(px(28.)).gap(px(8.)).child(small_title(kind_name(k)).flex_1()).child(icon_btn(SharedString::from(format!("sa-{k:?}")), Icon::PLUS, t("Add a status", "Thêm trạng thái"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| step_form(be, None, k, w, cx)))))
                .children(same.into_iter().enumerate().map(|(at, x)| {
                    let (id, x2) = (x.id, x.clone());
                    row().id(id2("st", id)).group("st").h(px(38.)).px(px(12.)).gap(px(10.)).rounded(px(8.)).bg(c.bg2).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(status_of(self.s(), id, 16.)).child(div().flex_1().child(x.name.to_string()))
                        .child(row().opacity(0.).group_hover("st", |s| s.opacity(1.)).when(at > 0, |d| d.child(icon_btn(id2("su", id), Icon::CARET_UP, t("Up", "Lên"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); shift(be, k, at, -1, w, cx); })))).when(at + 1 < n, |d| d.child(icon_btn(id2("sd", id), Icon::CARET_DOWN, t("Down", "Xuống"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); shift(be, k, at, 1, w, cx); }))))
                            .child(icon_btn(id2("sx", id), Icon::TRASH, t("Delete", "Xóa"), "").size(px(25.)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); drop_step(be, id, w, cx); }))))
                        .on_click(cx.listener(move |be, _, w, cx| step_form(be, Some(x2.clone()), k, w, cx)))
                })));
        }
        part(t("Statuses", "Trạng thái"), t("Each kind can have several, such as “In review” next to “In progress”.", "Mỗi loại có thể có nhiều trạng thái, ví dụ “Chờ xem lại” bên cạnh “Đang làm”."), None).child(d)
    }
    fn set_templates(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let l = query::templates(self.s());
        let list = if l.is_empty() { div().text_color(c.ink3).child(t("No templates yet", "Chưa có mẫu nào")) } else { sheet_of().children(l.into_iter().enumerate().map(|(n, x)| {
            let (id, x2) = (x.id, x.clone());
            cut(n).child(div().text_color(c.ink3).child(ic(Icon::FILE_TEXT, 18.))).child(pair(x.name.to_string(), x.title.to_string())).child(btn(id2("te", id), Look::Quiet).child(t("Edit", "Sửa")).on_click(cx.listener(move |be, _, w, cx| template_form(be, Some(x2.clone()), w, cx)))).child(icon_btn(id2("tx", id), Icon::TRASH, t("Delete", "Xóa"), "").on_click(cx.listener(move |be, _, w, cx| confirm(be, t("Delete this template?", "Xóa mẫu này?"), t("Issues made from it stay.", "Issue đã tạo từ mẫu vẫn còn."), t("Delete", "Xóa"), w, cx, move |be, w, cx| { let s = act::delete("template", id); be.quiet(s, w, cx); }))))
        })) };
        part(t("Templates", "Mẫu issue"), t("For things you write often, such as a bug report. Pick one in the new issue form.", "Cho những thứ hay viết lại, ví dụ báo lỗi. Chọn mẫu ngay trong khung tạo issue."), Some(btn("new-t", Look::Main).child(ic(Icon::PLUS_BOLD, 12.)).child(t("New template", "Thêm mẫu")).on_click(cx.listener(|be, _, w, cx| template_form(be, None, w, cx))).into_any_element())).child(list)
    }
    fn set_group(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(ws) = self.s().ws().cloned() else { return div() };
        let auto = ws.cycle_auto;
        let key = self.settings.fields.get("key").map_or(String::new(), |f| f.read(cx).text().to_uppercase());
        let weeks = segment("weeks").children([1i64, 2, 3, 4, 6].map(|n| segment_item(("wk", n as usize), ws.cycle_weeks == n).child(plural(n as usize, "week", "weeks", "tuần")).on_click(cx.listener(move |be, _, w, cx| ws_set(be, json!({"cycleWeeks": n}), w, cx)))));
        div().child(part(if self.sid() == io::MAIN { t("The group", "Nhóm") } else { t("This space", "Không gian này") }, "", None).child(row().items_start().gap(px(12.)).children(self.labelled("ws", t("Name", "Tên"), String::new(), window, cx)).children(self.labelled("key", t("Issue code", "Mã issue"), t(format!("Issues are called {key}-12"), format!("Issue sẽ có dạng {key}-12")), window, cx))).children(self.oops()))
            .child(part("Cycle", "", None).child(sheet_of().child(cut(0).child(pair(t("Usual length", "Độ dài thường dùng"), "")).child(weeks)).child(cut(1).child(pair(t("Run by itself", "Tự chạy"), t("When a cycle ends, unfinished issues move to the next one, and there is always one ahead", "Hết cycle, việc chưa xong tự chuyển sang cycle sau, và luôn có sẵn một cycle kế tiếp"))).child(toggle("auto", auto).on_click(cx.listener(move |be, _, w, cx| ws_set(be, json!({"cycleAuto": !auto}), w, cx)))))))
            .when(self.s().role() == Role::Owner && self.sid() != io::MAIN && !self.e.url().is_empty(), |d| d.child(part(t("Delete this space", "Xóa không gian này"), t("Everything in it goes for everybody. Your other groups are not touched.", "Mọi thứ trong đó mất với tất cả mọi người. Các nhóm khác của bạn không bị ảnh hưởng."), Some(btn("close", Look::Bad).child(t("Delete it…", "Xóa…")).on_click(cx.listener(|be, _, w, cx| crate::spaces::delete(be, w, cx))).into_any_element()))))
    }
    fn set_tools(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(x) = &self.settings.tools else { return self.wait() };
        let key = self.s().key().to_string();
        let (discord, github) = (x["discord"].as_str().is_some(), x["github"].as_str().map(str::to_string));
        let steps = |l: Vec<String>| col().gap(px(6.)).children(l.into_iter().enumerate().map(|(n, s)| row().items_start().gap(px(10.)).child(row().flex_none().justify_center().size(px(20.)).rounded_full().bg(c.bg3).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).child((n + 1).to_string())).child(div().flex_1().min_w_0().child(s))));
        let put = |v: Value| move |be: &mut Be, w: &mut Window, cx: &mut Context<Be>| { let v = v.clone(); be.ask(w, cx, move |h| h.post("integrations", &v), |be, r, _, cx| match r { Ok(v) => { be.settings.error = None; be.settings.tools = Some(v); be.say(t("Saved", "Đã lưu"), cx); } Err(e) => be.settings.error = Some(e.text()) }); };
        let on = github.is_some();
        let flip = put(json!({"github": !on}));
        let off = put(json!({"discord": null}));
        let field = self.settings.fields.get("discord").cloned();
        let copy_row = |k: &'static str, l: &'static str, v: String, cx: &mut Context<Self>| { let v2 = v.clone(); row().gap(px(10.)).child(div().flex_none().w(px(96.)).text_color(c.ink2).child(l)).child(line(v).flex_1().px(px(10.)).py(px(5.)).rounded(px(7.)).bg(c.bg2).font_family(MONO).text_size(px(12.))).child(icon_btn(k, Icon::COPY, t("Copy", "Chép"), "").on_click(cx.listener(move |be, _, _, cx| be.copy(v2.clone(), t("Copied", "Đã chép"), cx)))) };
        let hook = format!("{}/hooks/github", io::api(self.e.url()));
        let mut g = part("GitHub", t(format!("A pull request that names an issue, such as {key}-12 in its title or branch, moves that issue to “In progress”, and to “Done” when it is merged."), format!("Pull request có nhắc tới issue, ví dụ {key}-12 trong tiêu đề hoặc tên nhánh, sẽ tự chuyển issue sang “Đang làm”, và sang “Xong” khi được merge.")), Some(toggle("github", on).on_click(cx.listener(move |be, _, w, cx| flip(be, w, cx))).into_any_element()));
        if let Some(s) = github {
            g = g.child(steps(vec![t("On GitHub, open the repository: Settings, Webhooks, Add webhook.", "Trên GitHub, mở repository: Settings, Webhooks, Add webhook.").into(), t("Paste these two. Set the content type to application/json.", "Dán hai dòng này vào. Content type chọn application/json.").into(), t("Choose “Let me select individual events”, tick Pull requests, and save.", "Chọn “Let me select individual events”, tích Pull requests, rồi lưu.").into()])).child(copy_row("c-url", "Payload URL", hook, cx)).child(copy_row("c-sec", "Secret", s, cx));
        }
        div().child(part("Discord", t("Posts new issues, finished issues and comments into one channel, so nobody has to keep the app open.", "Đăng issue mới, issue xong và bình luận vào một kênh, để không ai phải mở app suốt."), None).child(steps(vec![t("In Discord: channel settings, Integrations, Webhooks, New webhook, Copy webhook URL.", "Trong Discord: cài đặt kênh, Tích hợp (Integrations), Webhook, tạo mới, chép URL webhook.").into(), t("Paste it here and save.", "Dán vào đây rồi lưu.").into()]))
            .children(field.map(|f| boxed(&f, window, cx))).children(self.oops())
            .child(row().gap(px(8.)).child(btn("d-save", Look::Main).child(t("Save", "Lưu")).on_click(cx.listener(move |be, _, w, cx| { let u = be.settings.fields.get("discord").map_or(String::new(), |f| f.read(cx).trimmed().to_string()); put(json!({"discord": if u.is_empty() { Value::Null } else { json!(u) }}))(be, w, cx); })))
                .when(discord, |d| d.child(btn("d-test", Look::Plain).child(t("Send a test", "Gửi thử")).on_click(cx.listener(|be, _, w, cx| be.ask(w, cx, |h| h.post("integrations/test", &json!({})), |be, r, _, cx| match r { Ok(v) if v["ok"] == json!(true) => be.say(t("Sent. Look at the channel.", "Đã gửi. Bạn xem kênh Discord nhé."), cx), Ok(_) => be.bad(t("Discord did not accept it. Is the webhook still there?", "Discord không nhận. Webhook còn đó không?"), cx), Err(e) => be.bad(e.text(), cx) })))).child(btn("d-off", Look::Quiet).child(t("Turn off", "Tắt")).on_click(cx.listener(move |be, _, w, cx| { if let Some(f) = be.settings.fields.get("discord").cloned() { f.update(cx, |f, cx| f.set("", cx)); } off(be, w, cx); }))))))
            .child(g)
    }
    fn agents_home(&self, cx: &mut Context<Self>) -> Div {
        part("AI agent", t("One key works in all your spaces, this one too. In each, the agent may do what you may do there. Keys are made and deleted in your first space.", "Một khóa dùng được cho mọi không gian của bạn, cả ở đây. Ở mỗi nơi, agent có quyền đúng như bạn ở đó. Khóa được tạo và xóa ở không gian đầu tiên."), Some(btn("ag-home", Look::Main).child(t("Open the keys", "Mở chỗ tạo khóa")).on_click(cx.listener(|_, _, w, cx| crate::spaces::home_to(Tab::Agents, w, cx))).into_any_element()))
    }
    fn set_agents(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let many = crate::spaces::many(cx);
        // Keys are made in one place, and each works in all spaces.
        let old = self.settings.agents.as_ref().is_some_and(|l| !l.is_empty());
        if !self.home && !old { return div().child(self.agents_home(cx)); }
        let url = format!("{}/mcp", io::split(self.e.url()).0);
        let make = btn("ag-new", Look::Main).child(ic(Icon::PLUS_BOLD, 12.)).child(t("New key", "Tạo khóa")).on_click(cx.listener(|be, _, w, cx| new_agent(be, w, cx)));
        let mut d = div();
        if !self.home { d = d.child(self.agents_home(cx)); } else { d = d.child(part("AI agent", t("Claude Code, Codex, Cursor and others can read, create and change issues, labels, projects and cycles for you. They connect over MCP with a key you make here.", "Claude Code, Codex, Cursor… có thể đọc, tạo, sửa issue, nhãn, project và cycle thay bạn. Chúng kết nối qua MCP bằng khóa bạn tạo ở đây."), Some(make.into_any_element())).when(many, |d| d.child(div().text_color(c.ink2).child(t("One key is enough for all your spaces. In each, the agent may do what you may do there.", "Một khóa dùng được cho mọi không gian của bạn. Ở mỗi nơi, agent có quyền đúng như bạn ở đó.")))).children(self.settings.fresh.as_ref().map(|(name, key)| {
            let cmd = claude_code(&url, key);
            let row_of = |k: &'static str, l: &'static str, v: String, cx: &mut Context<Self>| { let v2 = v.clone(); row().gap(px(10.)).child(div().flex_none().w(px(96.)).text_color(c.ink2).child(l)).child(line(v).flex_1().px(px(10.)).py(px(5.)).rounded(px(7.)).bg(c.bg2).font_family(MONO).text_size(px(12.))).child(icon_btn(k, Icon::COPY, t("Copy", "Chép"), "").on_click(cx.listener(move |be, _, _, cx| be.copy(v2.clone(), t("Copied", "Đã chép"), cx)))) };
            col().p(px(16.)).gap(px(10.)).rounded(px(12.)).border_1().border_color(c.water).child(div().font_weight(FontWeight::SEMIBOLD).child(t(format!("The key for {name} is ready"), format!("Khóa cho {name} đã sẵn sàng")))).child(div().text_color(c.ink2).child(t("It is shown only now. Whoever has it can act as you here, so don't send it to anyone.", "Khóa chỉ hiện lần này. Ai có nó đều làm được việc thay bạn ở đây, nên đừng gửi cho ai.")))
                .child(row_of("ag-cmd", "Claude Code", cmd, cx)).child(row_of("ag-url", t("Address", "Địa chỉ"), url.clone(), cx)).child(row_of("ag-key", "Header", format!("Authorization: Bearer {key}"), cx))
                .child(div().text_size(px(12.5)).text_color(c.ink3).child(t("For Claude Code, run the first line in a terminal. Other apps ask for the address and the header.", "Với Claude Code, chạy dòng đầu trong terminal. App khác sẽ hỏi địa chỉ và header.")))
        })).children(self.oops())); }
        let now = date::now();
        d = match &self.settings.agents {
            None => d.when(self.settings.error.is_none(), |d| d.child(self.wait())),
            Some(l) if l.is_empty() => d.child(div().pb(px(30.)).text_color(c.ink3).child(t("No keys yet.", "Chưa có khóa nào."))),
            Some(l) => d.child(part(if self.home { t("Your keys", "Khóa của bạn") } else { t("Keys for this space alone", "Khóa chỉ dùng ở không gian này") }, if self.home { "" } else { t("Made with version 1.8.0. They keep working here.", "Tạo từ bản 1.8.0, vẫn dùng được ở đây.") }, None).child(sheet_of().children(l.iter().enumerate().map(|(n, x)| {
                let (id, name) = (x["id"].as_str().unwrap_or("").to_string(), x["name"].as_str().unwrap_or("").to_string());
                let used = x["usedAt"].as_i64().map_or_else(|| t("Not used yet", "Chưa dùng").to_string(), |at| { let a = date::ago(at, now); t(format!("Used {a}"), format!("Dùng {a}")) });
                cut(n).child(div().text_color(c.ink3).child(ic(Icon::ROBOT, 19.))).child(pair(name.clone(), if x["read"] == json!(true) { format!("{} · {used}", t("Only reads", "Chỉ đọc")) } else { used }))
                    .child(btn(id_of("ag", &id), Look::Quiet).child(t("Delete", "Xóa")).on_click(cx.listener(move |be, _, w, cx| { let id = id.clone(); confirm(be, &t(format!("Delete the key for {name}?"), format!("Xóa khóa của {name}?")), t("The agent that uses it is cut off at once. What it did stays.", "Agent đang dùng khóa này bị ngắt ngay. Những gì nó đã làm vẫn còn."), t("Delete", "Xóa"), w, cx, move |be, w, cx| { let p = format!("agents/{id}"); be.ask(w, cx, move |h| h.delete(&p), |be, r, w, cx| match r { Ok(_) => { be.settings.fresh = None; load(be, "agents", w, cx, |s, v| s.agents = v.as_array().cloned()) } Err(e) => be.bad(e.text(), cx) }); }); })))
            })))),
        };
        let row_of = |i: Icon, s: &'static str| row().items_start().gap(px(10.)).child(div().flex_none().pt(px(2.)).text_color(c.ink3).child(ic(i, 15.))).child(div().flex_1().min_w_0().text_color(c.ink2).child(s));
        d.child(part(t("Good to know", "Nên biết"), "", None).child(col().gap(px(8.)).child(row_of(Icon::USER_CIRCLE, t("An agent can do what you can, no more, and everyone sees which agent did it.", "Agent chỉ làm được những gì bạn làm được, và ai cũng thấy việc nào do agent làm."))).child(row_of(Icon::TRASH, t("It can move issues to the trash, but can't delete for good, invite people, change roles or touch backups.", "Agent chuyển được issue vào thùng rác, nhưng không xóa hẳn, không mời người, không đổi vai trò, không đụng tới sao lưu."))).child(row_of(Icon::LOCK_SIMPLE, t("Changing your password doesn't stop a key. Delete the key for that.", "Đổi mật khẩu không làm khóa hết hiệu lực. Muốn ngắt thì xóa khóa.")))))
    }
    fn set_storage(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(s) = &self.settings.storage else { return self.wait() };
        let n = |v: &Value| v.as_i64().unwrap_or(0);
        let (used, cap, saved) = (n(&s["used"]), n(&s["cap"]).max(1), n(&s["saved"]));
        let kind = |k: &str| match k { "image" => t("Pictures", "Ảnh"), "video" => "Video", "audio" => t("Sound", "Âm thanh"), "thumb" => t("Small previews", "Ảnh thu nhỏ"), "avatar" => t("Profile pictures", "Ảnh đại diện"), "emoji" => "Emoji", _ => t("Other files", "File khác") };
        let mut kinds: Vec<&Value> = s["by"].as_array().map(|l| l.iter().collect()).unwrap_or_default();
        kinds.sort_by_key(|k| -n(&k["size"]));
        let gone = n(&s["deleted"]["n"]);
        let list = sheet_of().children(kinds.iter().enumerate().map(|(i, k)| cut(i).min_h(px(38.)).py(px(4.)).child(div().flex_1().child(kind(k["kind"].as_str().unwrap_or("")))).child(count(n(&k["n"]) as usize)).child(div().w(px(80.)).text_right().child(size_of(n(&k["size"]))))))
            .when(gone > 0, |d| d.child(cut(1).min_h(px(38.)).py(px(4.)).child(pair(t("Deleted, kept for 35 days", "Đã xóa, còn giữ 35 ngày"), "")).when(self.admin(), |d| d.child(btn("purge", Look::Quiet).h(px(26.)).child(t("Free it now", "Dọn ngay")).on_click(cx.listener(|be, _, w, cx| confirm(be, t("Free this space now?", "Dọn ngay?"), t("Deleted files can't be brought back afterwards, not even from a backup.", "File đã xóa sẽ không lấy lại được nữa, kể cả từ bản sao lưu."), t("Free it", "Dọn"), w, cx, |be, w, cx| be.ask(w, cx, |h| h.post("storage/purge", &json!({})), |be, r, w, cx| match r { Ok(v) => { be.say(plural(v["files"].as_u64().unwrap_or(0) as usize, "file removed", "files removed", "file đã dọn"), cx); load(be, "storage", w, cx, |s, v| s.storage = Some(v)); } Err(e) => be.bad(e.text(), cx) })))))).child(count(gone as usize)).child(div().w(px(80.)).text_right().child(size_of(n(&s["deleted"]["size"]))))));
        let mut d = div().child(part(t("Storage", "Dung lượng"), t("Everything runs on Cloudflare's free plan. When a limit is reached the app pauses; it never costs anything.", "Mọi thứ chạy trên gói miễn phí của Cloudflare. Chạm mức thì app tạm dừng, không bao giờ tính tiền."), None)
            .child(row().gap(px(8.)).items_end().child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(26.)).line_height(px(32.)).child(size_of(used))).child(div().pb(px(3.)).text_color(c.ink2).child(t(format!("of {}", size_of(cap)), format!("trên {}", size_of(cap)))))).child(meter((used as f32 / cap as f32).max(0.004), if used * 10 > cap * 9 { c.bad } else { c.water }, 10.))
            .when(saved > 1_000_000, |d| d.child(div().text_color(c.good).child(t(format!("{} saved by shrinking pictures and videos", size_of(saved)), format!("Nén ảnh và video đã tiết kiệm {}", size_of(saved)))))).when(!kinds.is_empty() || gone > 0, |d| d.child(list)));
        if let Some(l) = s["largest"].as_array().filter(|l| !l.is_empty()) {
            d = d.child(part(t("Largest files", "File lớn nhất"), "", None).child(sheet_of().children(l.iter().enumerate().map(|(i, f)| {
                let issue = f["issueId"].as_str().and_then(Id::parse).filter(|i| self.s().issues.contains_key(i));
                cut(i).min_h(px(38.)).py(px(4.)).child(line(f["name"].as_str().unwrap_or("").to_string()).flex_1()).when_some(issue, |d, id| d.child(btn(("big", i), Look::Quiet).h(px(26.)).child(self.s().issues.get(&id).map_or(String::new(), |x| self.e.store.issue_key(x))).on_click(cx.listener(move |be, _, w, cx| be.go(Route::Issue(id), w, cx))))).child(div().w(px(80.)).text_right().child(size_of(n(&f["size"]))))
            }))));
        }
        let t2 = &s["today"];
        let bar = |l: &'static str, v: i64, max: i64| col().flex_1().gap(px(5.)).child(row().text_size(px(12.5)).child(div().flex_1().text_color(c.ink2).child(l)).child(div().text_color(c.ink3).child(format!("{}%", v * 100 / max)))).child(meter(v as f32 / max as f32, if v * 10 > max * 8 { c.bad } else { c.water }, 6.)).child(div().text_size(px(12.)).text_color(c.ink3).child(format!("{} / {}", lang::number(v), lang::number(max))));
        d.child(part(t("Today's free allowance", "Mức miễn phí hôm nay"), t("An estimate counted by the app itself. It starts again at 7:00 AM Vietnam time.", "Số ước tính do app tự đếm. Đếm lại từ 7 giờ sáng."), None).child(row().gap(px(20.)).child(bar(t("Requests", "Lượt gọi"), n(&t2["requests"]), 100_000)).child(bar(t("Rows read", "Dòng đọc"), n(&t2["read"]), 5_000_000)).child(bar(t("Rows written", "Dòng ghi"), n(&t2["written"]), 100_000)).when(n(&t2["passed"]) > 0, |d| d.child(bar(t("Calls through the server", "Cuộc gọi qua máy chủ"), n(&t2["passed"]), n(&s["passMost"]).max(1))))))
    }
    fn set_backup(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let (admin, owner) = (self.admin(), self.s().role() == Role::Owner);
        let busy = self.settings.busy;
        let p = self.settings.part.part();
        let words = |k: &'static str, l: &'static str| if busy == Some(k) { if p > 0. { format!("{:.0}%", p * 100.) } else { t("One moment…", "Chờ chút…").to_string() } } else { l.into() };
        let mut d = div();
        if admin {
            let list = match &self.settings.backups {
                None => self.wait(),
                Some(l) if l.is_empty() => div().text_color(c.ink3).child(t("The first one is made tonight", "Bản đầu tiên sẽ có đêm nay")),
                Some(l) => sheet_of().children(l.iter().enumerate().map(|(n, x)| {
                    let (id, at) = (x["id"].as_str().unwrap_or("").to_string(), x["at"].as_i64().unwrap_or(0));
                    let kind = match x["kind"].as_str() { Some("auto") => t("nightly", "hằng đêm"), Some("before") => t("before a restore", "trước khi khôi phục"), _ => t("by hand", "tạo tay") };
                    cut(n).child(div().text_color(c.ink3).child(ic(Icon::DATABASE, 17.))).child(pair(date::moment(at), format!("{kind} · {} issue · {}", x["issues"].as_i64().unwrap_or(0), size_of(x["size"].as_i64().unwrap_or(0))))).when(owner, |d| d.child(btn(id_of("bk", &id), Look::Quiet).child(t("Restore", "Khôi phục")).on_click(cx.listener(move |be, _, w, cx| { let id = id.clone(); sure(be, w, cx, move |be, w, cx| { let p = format!("backups/{id}/restore"); be.settings.busy = Some("restore"); be.ask(w, cx, move |h| h.post(&p, &json!({})), |be, r, w, cx| { be.settings.busy = None; match r { Ok(_) => open(be, Tab::Backup, w, cx), Err(e) => be.bad(e.text(), cx) } }); }); }))))
                })),
            };
            d = d.child(part(t("Backups", "Sao lưu"), t("Made every night when something has changed. The last 7 days and one a week for 4 weeks are kept.", "Tự tạo mỗi đêm nếu có thay đổi. Giữ 7 ngày gần nhất và mỗi tuần một bản trong 4 tuần."), Some(btn("bk-now", Look::Plain).child(words("backup", t("Back up now", "Sao lưu ngay"))).on_click(cx.listener(|be, _, w, cx| { if be.settings.busy.is_some() { return; } be.settings.busy = Some("backup"); be.settings.part = Arc::default(); be.ask(w, cx, |h| h.post("backups", &json!({})), |be, r, w, cx| { be.settings.busy = None; match r { Ok(_) => { load(be, "backups", w, cx, |s, v| s.backups = v.as_array().cloned()); be.say(t("Backup made", "Đã sao lưu"), cx); } Err(e) => be.bad(e.text(), cx) } }); cx.notify(); })).into_any_element())).child(list));
        }
        d = d.child(part(t("Keep a copy yourself", "Tự giữ một bản"), t("The ZIP holds everything, pictures and videos too, and can be restored here. The CSV opens in Excel.", "File ZIP có tất cả, gồm cả ảnh và video, và khôi phục lại được ở đây. File CSV mở được bằng Excel."), None).child(row().flex_wrap().gap(px(8.))
            .child(btn("zip", Look::Plain).child(ic(Icon::FILE_ZIP, 14.)).child(words("zip", t("Everything (ZIP)", "Tất cả (ZIP)"))).on_click(cx.listener(|be, _, w, cx| export_zip(be, w, cx)))).child(btn("csv", Look::Plain).child(ic(Icon::DOWNLOAD_SIMPLE, 14.)).child(words("csv", t("Issues (CSV)", "Issue (CSV)"))).on_click(cx.listener(|be, _, w, cx| export_csv(be, w, cx))))
            .when(owner, |d| d.child(btn("unzip", Look::Quiet).child(ic(Icon::UPLOAD_SIMPLE, 14.)).child(words("unzip", t("Restore from a file", "Khôi phục từ file"))).on_click(cx.listener(|be, _, w, cx| if be.settings.busy.is_none() { crate::system::choose(cx, w, false, |be, l, w, cx| if let Some(p) = l.into_iter().next() { sure(be, w, cx, move |be, w, cx| import_zip(be, p.clone(), w, cx)); }); }))))));
        if admin { d = d.child(part(t("Bring issues from Linear", "Chuyển issue từ Linear sang"), t("In Linear: Settings, Administration, Import Export, Export data. Then choose the CSV file here. Numbers, texts, labels, projects and milestones come along; comments and pictures do not.", "Trong Linear: Settings, Administration, Import Export, Export data. Rồi chọn file CSV ở đây. Số issue, mô tả, nhãn, project và milestone được giữ; bình luận và ảnh thì không có trong file."), Some(btn("from-csv", Look::Plain).child(ic(Icon::UPLOAD_SIMPLE, 14.)).child(t("Choose the CSV file", "Chọn file CSV")).on_click(cx.listener(|_, _, w, cx| crate::system::choose(cx, w, false, |be, l, w, cx| if let Some(p) = l.into_iter().next() { read_csv(be, p, w, cx); }))).into_any_element()))); }
        d
    }
    pub fn import(&self, i: &Import, cx: &mut Context<Self>) -> Div {
        let c = th();
        let mut l = col().gap(px(6.));
        for (n, (name, id)) in i.who.iter().enumerate() {
            let u = id.and_then(|u| self.s().users.get(&u));
            let at: SharedString = format!("who-{n}").into();
            let a2 = at.clone();
            l = l.child(row().gap(px(10.)).child(line(name.clone()).flex_1()).child(div().text_color(c.ink3).child(ic(Icon::ARROW_RIGHT, 13.))).child(btn(("who", n), Look::Plain).relative().w(px(210.)).justify_start().child(spot(at)).child(avatar(u.map(|u| &**u), 18.)).child(line(u.map_or(t("Nobody", "Không ai").to_string(), |u| u.name.to_string()))).on_click(cx.listener(move |be, _, w, cx| menu::open(be, Spot::Named(a2.clone()), None, Rc::new(move |be, _| {
                let set = move |be: &mut Be, x: Option<Id>, cx: &mut Context<Be>| { if let Some(Dialog::Import(i)) = &mut be.dialog { i.who[n].1 = x; } cx.notify(); };
                std::iter::once(item(Sign::Person(None), t("Nobody", "Không ai"), move |be, _, cx| set(be, None, cx))).chain(query::people(be.s(), false).into_iter().map(|u| { let id = u.id; item(Sign::Person(Some(u.clone())), u.name.to_string(), move |be, _, cx| set(be, Some(id), cx)) })).collect::<Vec<Item>>()
            }), w, cx)))));
        }
        sheet().w(px(520.)).child(row().px(px(20.)).pt(px(17.)).pb(px(8.)).child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(16.)).child(plural(i.list.len(), "issue found", "issues found", "issue trong file"))))
            .child(col().px(px(20.)).gap(px(12.)).when(!i.who.is_empty(), |d| d.child(div().text_color(c.ink2).child(t("Who is who? People without an account here can stay empty.", "Ai là ai? Người chưa có tài khoản ở đây thì cứ để trống."))).child(div().id("who").max_h(px(300.)).overflow_y_scroll().child(l))).child(div().text_size(px(12.5)).text_color(c.ink3).child(t("Running it again skips what is already here.", "Chạy lại lần nữa sẽ bỏ qua issue đã có."))).children(i.error.clone().map(|e| div().text_color(c.bad).child(e))).when(i.busy, |d| d.child(meter(i.part, c.water, 6.))))
            .child(row().justify_end().gap(px(8.)).px(px(20.)).py(px(15.)).when(!i.busy, |d| d.child(btn("im-no", Look::Quiet).child(t("Cancel", "Thôi")).on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx))))).child(btn("im-go", Look::Main).when(i.busy, |d| d.opacity(0.6)).child(if i.busy { format!("{:.0}%", i.part * 100.) } else { t("Bring them over", "Chuyển sang").into() }).on_click(cx.listener(|be, _, w, cx| run_import(be, w, cx)))))
    }
}
fn size_of(n: i64) -> String { lang::size(n) }
fn id_of(a: &str, b: &str) -> ElementId { ElementId::Name(format!("{a}-{b}").into()) }
/// Going back to a backup is asked for with words that can't be pressed by accident.
fn sure(be: &mut Be, w: &mut Window, cx: &mut Context<Be>, go: impl Fn(&mut Be, &mut Window, &mut Context<Be>) + 'static) {
    let word = t("restore", "khoi phuc");
    let go = Rc::new(go);
    Form::new(t("Go back to this backup?", "Quay về bản sao lưu này?"), t("Restore", "Khôi phục"), move |be, m, w, cx| {
        if text::fold(m["word"].as_str().unwrap_or("")) != word { return wrong(be, t(format!("Type “{word}” to go on"), format!("Gõ “{word}” để tiếp tục")), cx); }
        be.close_dialog(w, cx);
        go(be, w, cx);
    }).note(t("Everything changed since then is replaced for everyone. A backup of right now is made first, and nobody loses their account.", "Mọi thay đổi từ lúc đó sẽ bị thay thế với cả nhóm. App sẽ sao lưu hiện trạng trước, và không ai mất tài khoản.")).text(be, "word", &t(format!("Type “{word}” to go on"), format!("Gõ “{word}” để tiếp tục")), "", Kind::Line, "", w, cx).open(be, w, cx);
}
/// What to run once for Claude Code to know the group. It reads the same in a Linux shell, cmd and PowerShell.
pub fn claude_code(url: &str, key: &str) -> String { format!("claude mcp add --scope user --transport http raftmates {url} --header \"Authorization: Bearer {key}\"") }
fn new_agent(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let f = Form::new(t("A key for an agent", "Khóa cho agent"), t("Make the key", "Tạo khóa"), |be, m, w, cx| {
        let name = m["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() { return wrong(be, t("Give it a name", "Đặt tên cho nó đã"), cx); }
        let body = json!({"name": name, "read": m["may"] == json!("read")});
        be.ask(w, cx, move |h| h.post("agents", &body), move |be, r, w, cx| match r {
            Ok(v) => { be.close_dialog(w, cx); be.settings.fresh = v["token"].as_str().map(|k| (name, k.to_string())); load(be, "agents", w, cx, |s, v| s.agents = v.as_array().cloned()); cx.notify(); }
            Err(e) => wrong(be, e.text(), cx),
        });
    });
    f.text(be, "name", t("Name, shown beside what it does", "Tên, hiện cạnh những việc nó làm"), "Claude Code", Kind::Line, "", w, cx).with("may", t("It can", "Nó được"), Of::Pick("write".into(), vec![("write".into(), t("Read and change", "Đọc và sửa").into()), ("read".into(), t("Only read", "Chỉ đọc").into())])).open(be, w, cx);
}
fn invite(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let mut roles = vec![("member".to_string(), role_name(Role::Member).to_string()), ("viewer".into(), role_name(Role::Viewer).into())];
    if be.s().role() == Role::Owner { roles.push(("admin".into(), role_name(Role::Admin).into())); }
    Form::new(t(format!("Invite to {}", be.title()), format!("Mời vào {}", be.title())), t("Make the link", "Tạo link"), |be, m, w, cx| {
        let uses = m["uses"].as_str().and_then(|x| x.parse::<u32>().ok()).unwrap_or(1);
        let body = json!({"role": m["role"], "uses": uses});
        be.ask(w, cx, move |h| h.post("invites", &body), move |be, r, w, cx| match r {
            Ok(v) => { let link = format!("{}/join#{}", be.e.url(), v["token"].as_str().unwrap_or("")); be.show(Dialog::Link { title: t("Send this link", "Gửi link này đi").into(), words: format!("{} {}", if uses > 1 { t(format!("Works for {uses} people, for 7 days."), format!("Dùng được cho {uses} người, trong 7 ngày.")) } else { t("Works for one person, for 7 days.", "Dùng được cho một người, trong 7 ngày.").into() }, t("It shows where to get the app and opens it. Whoever has the link can use it, so send it only to them.", "Mở link ra sẽ thấy chỗ tải app rồi vào nhóm. Ai có link cũng dùng được, nên chỉ gửi đúng người nhé.")), link }, cx); load(be, "invites", w, cx, |s, v| s.invites = v.as_array().cloned()); }
            Err(e) => wrong(be, e.text(), cx),
        });
    }).with("role", t("They can", "Vai trò"), Of::Pick("member".into(), roles)).with("uses", t("For how many people", "Cho mấy người"), Of::Pick("1".into(), ["1", "2", "3", "5", "10"].iter().map(|n| (n.to_string(), n.to_string())).collect())).open(be, w, cx);
}
fn person_menu(be: &mut Be, at: SharedString, u: Arc<User>, w: &mut Window, cx: &mut Context<Be>) {
    let id = u.id;
    menu::open(be, Spot::Named(at), None, Rc::new(move |be, _| {
        let owner = be.s().role() == Role::Owner;
        let mut v = vec![menu::head(t("Role", "Vai trò"))];
        for r in [Role::Owner, Role::Admin, Role::Member, Role::Viewer] {
            if r == Role::Owner && !owner { continue; }
            v.push(item(Sign::None, role_name(r), move |be, w, cx| be.send(act::Step { ops: vec![store::op("user.setRole", json!({"id": id, "role": r}))], ..Default::default() }, w, cx, |be, r, _, cx| if let Err(e) = r { be.bad(e.text(), cx); })).on(u.role == r));
        }
        v.push(menu::head(""));
        if u.active { let n = u.name.to_string(); v.push(icon_item(Icon::KEY, t("New password link", "Tạo link đặt lại mật khẩu"), move |be, w, cx| { let n = n.clone(); be.ask(w, cx, move |h| h.post("resets", &json!({"userId": id})), move |be, r, _, cx| match r { Ok(v) => { let link = format!("{}/reset#{}", be.e.url(), v["token"].as_str().unwrap_or("")); be.show(Dialog::Link { title: t("Send this link", "Gửi link này đi").into(), words: t(format!("Send this to {n}. It sets a new password once, within a day."), format!("Gửi link này cho {n}. Dùng để đặt mật khẩu mới một lần, trong 1 ngày.")), link }, cx); } Err(e) => be.bad(e.text(), cx) }); })); }
        if Some(id) != be.me() {
            let set = move |be: &mut Be, on: bool, w: &mut Window, cx: &mut Context<Be>| be.send(act::Step { ops: vec![store::op("user.setActive", json!({"id": id, "active": on}))], ..Default::default() }, w, cx, |be, r, _, cx| if let Err(e) = r { be.bad(e.text(), cx); });
            let n = u.name.to_string();
            v.push(if u.active { icon_item(Icon::SIGN_OUT, t("Remove from the group", "Cho rời nhóm"), move |be, w, cx| confirm(be, &t(format!("Remove {n}?"), format!("Cho {n} rời nhóm?")), t("They are signed out at once. Their issues and comments stay.", "Người này bị đăng xuất ngay. Issue và bình luận của họ vẫn còn."), t("Remove", "Cho rời nhóm"), w, cx, move |be, w, cx| set(be, false, w, cx))).bad() } else { icon_item(Icon::USER_PLUS, t("Let back in", "Cho vào lại"), move |be, w, cx| set(be, true, w, cx)) });
        }
        v
    }), w, cx);
}
fn label_form(be: &mut Be, l: Option<Arc<Label>>, group: bool, into: Option<Id>, w: &mut Window, cx: &mut Context<Be>) {
    let group = l.as_ref().map_or(group, |l| l.is_group);
    let id = l.as_ref().map(|l| l.id);
    let n = be.s().labels.len();
    let groups: Vec<(String, String)> = std::iter::once((String::new(), t("No group", "Không nhóm").to_string())).chain(query::labels(be.s()).into_iter().filter(|x| x.is_group).map(|x| (x.id.to_string(), x.name.to_string()))).collect();
    let many = groups.len() > 1;
    let cur = l.as_ref().map_or(into, |l| l.group_id).map_or(String::new(), |g| g.to_string());
    let mut f = Form::new(match (id.is_some(), group) { (true, true) => t("Edit group", "Sửa nhóm nhãn"), (false, true) => t("New group of labels", "Nhóm nhãn mới"), (true, false) => t("Edit label", "Sửa nhãn"), _ => t("New label", "Nhãn mới") }, t("Save", "Lưu"), move |be, mut m, w, cx| {
        if m["name"].as_str().unwrap_or("").is_empty() { return wrong(be, t("Give it a name", "Đặt tên đã nhé"), cx); }
        if m.get("groupId") == Some(&json!("")) { m["groupId"] = Value::Null; }
        let s = match id { Some(id) => act::set("label", id, Value::Object(m)), None => { m.entry("description").or_insert(json!("")); m.entry("color").or_insert(json!("#6f7d7b")); m.entry("groupId").or_insert(Value::Null); m.insert("isGroup".into(), json!(group)); act::add("label", Value::Object(m), json!({})).1 } };
        save(be, s, w, cx, |_, _, _| {});
    }).text(be, "name", t("Name", "Tên"), l.as_ref().map_or("", |l| &l.name), Kind::Line, if group { t("Such as: Area, Kind", "Ví dụ: Mảng, Loại việc") } else { "" }, w, cx);
    if !group {
        f = f.with("color", t("Colour", "Màu"), Of::Color(l.as_ref().map_or(PALETTE[n * 5 % PALETTE.len()].into(), |l| l.color.to_string()))).text(be, "description", t("When to use it (optional)", "Dùng khi nào (không bắt buộc)"), l.as_ref().map_or("", |l| &l.description), Kind::Line, "", w, cx);
        if many { f = f.with("groupId", t("Group", "Nhóm"), Of::Pick(cur, groups)); }
    }
    f.open(be, w, cx);
}
fn step_form(be: &mut Be, x: Option<Arc<Status>>, k: StatusType, w: &mut Window, cx: &mut Context<Be>) {
    let id = x.as_ref().map(|x| x.id);
    let color = match k { StatusType::Triage => "#9d5bd2", StatusType::Backlog => "#8b9a97", StatusType::Todo => "#6f7d7b", StatusType::Started => "#e0900c", StatusType::Done => "#1d9a6c", StatusType::Canceled => "#a3aeac" };
    Form::new(if id.is_some() { t("Edit status", "Sửa trạng thái") } else { t("New status", "Trạng thái mới") }, t("Save", "Lưu"), move |be, mut m, w, cx| {
        if m["name"].as_str().unwrap_or("").is_empty() { return wrong(be, t("Give it a name", "Đặt tên đã nhé"), cx); }
        let s = match id { Some(id) => act::set("status", id, Value::Object(m)), None => { m.insert("type".into(), json!(k)); m.insert("sort".into(), json!(act::end(be.s().statuses.values().filter(|x| x.kind == k).map(|x| &x.sort)))); act::add("status", Value::Object(m), json!({})).1 } };
        save(be, s, w, cx, |_, _, _| {});
    }).text(be, "name", t("Name", "Tên"), x.as_ref().map_or("", |x| &x.name), Kind::Line, "", w, cx).with("color", t("Colour", "Màu"), Of::Color(x.as_ref().map_or(color.into(), |x| x.color.to_string()))).open(be, w, cx);
}
fn shift(be: &mut Be, k: StatusType, at: usize, by: i32, w: &mut Window, cx: &mut Context<Be>) {
    let mut l: Vec<_> = query::statuses(be.s()).into_iter().filter(|x| x.kind == k).collect();
    if at >= l.len() { return; }
    let x = l.remove(at);
    let to = (at as i32 + by).clamp(0, l.len() as i32) as usize;
    let Some(key) = rank::many(to.checked_sub(1).map(|i| &*l[i].sort), l.get(to).map(|x| &*x.sort), 1).and_then(|k| k.into_iter().next()) else { return };
    let s = act::set("status", x.id, json!({"sort": key}));
    be.quiet(s, w, cx);
}
fn drop_step(be: &mut Be, id: Id, w: &mut Window, cx: &mut Context<Be>) {
    let Some(x) = be.s().statuses.get(&id).cloned() else { return };
    let l: Vec<(String, String)> = query::statuses(be.s()).into_iter().filter(|y| y.id != id).map(|y| (y.id.to_string(), y.name.to_string())).collect();
    let near = query::statuses(be.s()).into_iter().find(|y| y.id != id && y.kind == x.kind).map(|y| y.id.to_string()).or_else(|| l.first().map(|x| x.0.clone())).unwrap_or_default();
    Form::new(t(format!("Delete “{}”?", x.name), format!("Xóa “{}”?", x.name)), t("Delete", "Xóa"), move |be, m, w, cx| { let s = act::plain("status.delete", json!({"id": id, "moveTo": m["to"]})); save(be, s, w, cx, |_, _, _| {}); }).with("to", t("Its issues move to", "Issue của nó chuyển sang"), Of::Pick(near, l)).open(be, w, cx);
}
fn template_form(be: &mut Be, x: Option<Arc<Template>>, w: &mut Window, cx: &mut Context<Be>) {
    let old = x.as_ref().map(|x| (x.id, x.sort.clone(), x.props.clone()));
    let p = |k: &str| x.as_ref().and_then(|x| x.props.get(k)).map_or(String::new(), |v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    let none = |l: &str| (String::new(), l.to_string());
    let status: Vec<_> = std::iter::once(none(t("As usual", "Như thường lệ"))).chain(query::statuses(be.s()).into_iter().map(|s| (s.id.to_string(), s.name.to_string()))).collect();
    let prio: Vec<_> = (0..5u8).map(|n| (n.to_string(), query::priority_name(n).to_string())).collect();
    let label: Vec<_> = std::iter::once(none(t("None", "Không có"))).chain(query::labels(be.s()).into_iter().filter(|l| !l.is_group).map(|l| (l.id.to_string(), l.name.to_string()))).collect();
    let first = x.as_ref().and_then(|x| x.props.get("labelIds")).and_then(|l| l[0].as_str()).unwrap_or("").to_string();
    let (first2, pr) = (first.clone(), p("priority"));
    Form::new(if old.is_some() { t("Edit template", "Sửa mẫu") } else { t("New template", "Mẫu mới") }, t("Save", "Lưu"), move |be, m, w, cx| {
        let g = |k: &str| m[k].as_str().unwrap_or("").to_string();
        if g("name").is_empty() { return wrong(be, t("Give it a name", "Đặt tên đã nhé"), cx); }
        let (id, sort, mut props) = old.clone().unwrap_or_else(|| (Id::new(), act::end(be.s().templates.values().map(|t| &t.sort)).into(), Default::default()));
        if g("status").is_empty() { props.remove("statusId"); } else { props.insert("statusId".into(), json!(g("status"))); }
        props.insert("priority".into(), json!(g("priority").parse::<u8>().unwrap_or(0)));
        if g("label") != first2 { props.insert("labelIds".into(), if g("label").is_empty() { json!([]) } else { json!([g("label")]) }); }
        let v = json!({"id": id, "name": g("name"), "title": g("title"), "body": if g("body").is_empty() { Value::Null } else { json!(g("body")) }, "props": props, "sort": sort});
        let s = act::Step { ops: vec![store::op("template.save", v.clone())], patches: vec![if be.s().templates.contains_key(&id) { store::Patch::set("template", id, v) } else { store::Patch::put("template", id, v) }], ..Default::default() };
        save(be, s, w, cx, |_, _, _| {});
    }).text(be, "name", t("Name of the template", "Tên mẫu"), x.as_ref().map_or("", |x| &x.name), Kind::Line, t("Such as: Bug report", "Ví dụ: Báo lỗi"), w, cx).text(be, "title", t("Title to start with", "Tiêu đề điền sẵn"), x.as_ref().map_or("", |x| &x.title), Kind::Line, "", w, cx)
        .text(be, "body", t("Text to start with", "Nội dung điền sẵn"), x.as_ref().and_then(|x| x.body.as_deref()).unwrap_or(""), Kind::Markdown, "", w, cx)
        .with("status", t("Status", "Trạng thái"), Of::Pick(p("statusId"), status)).with("priority", t("Priority", "Độ ưu tiên"), Of::Pick(if pr.is_empty() { "0".into() } else { pr }, prio)).with("label", t("Label", "Nhãn"), Of::Pick(first, label)).open(be, w, cx);
}

// ---- in and out
/// Runs something long beside the window and shows how far it is.
fn long(be: &mut Be, name: &'static str, w: &mut Window, cx: &mut Context<Be>, f: impl FnOnce(&io::Http, &Progress) -> Result<String, String> + Send + 'static, then: impl FnOnce(&mut Be, Result<String, String>, &mut Window, &mut Context<Be>) + 'static) {
    let Some(h) = be.e.http().cloned().filter(|_| be.settings.busy.is_none()) else { return };
    let tell: Arc<Progress> = Arc::default();
    (be.settings.busy, be.settings.part) = (Some(name), tell.clone());
    let rx = io::run(move || f(&h, &tell));
    cx.spawn(async move |be, cx| loop { cx.background_executor().timer(Duration::from_millis(200)).await; if !be.update(cx, |be, cx| { cx.notify(); be.settings.busy == Some(name) }).unwrap_or(false) { break; } }).detach();
    cx.spawn_in(w, async move |be, cx| { let r = rx.recv().await.unwrap_or(Err(String::new())); let _ = be.update_in(cx, |be, w, cx| { be.settings.busy = None; then(be, r, w, cx); cx.notify(); }); }).detach();
}
fn told(be: &mut Be, r: Result<String, String>, cx: &mut Context<Be>) { match r { Ok(p) => { let p = PathBuf::from(p); let n = p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string()); cx.reveal_path(&p); be.say(t(format!("Saved {n} to Downloads"), format!("Đã lưu {n} vào Downloads")), cx); } Err(e) => be.bad(e, cx) } }
fn no_room(_: std::io::Error) -> String { t("The file could not be saved on this computer", "Không lưu được file vào máy này").into() }
fn export_zip(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let to = disk::free_path(&crate::system::downloads(), &import::file_name(be.s(), "", "zip", &date::today()));
    long(be, "zip", w, cx, move |h, tell| {
        let d = h.get("export").map_err(|e| e.text())?;
        let part = to.with_extension("zip.part");
        let made = (|| {
            let mut z = Zip::create(&part).map_err(no_room)?;
            z.add("data.json", d.to_string().as_bytes()).map_err(no_room)?;
            let l: Vec<&Value> = d["data"]["file"].as_array().map(|l| l.iter().filter(|f| f["ready"] == json!(true) && f["deletedAt"].is_null()).collect()).unwrap_or_default();
            tell.total.store(l.len().max(1) as u64, Relaxed);
            for f in l {
                let id = f["id"].as_str().unwrap_or("");
                // One lost file must not cost the other ones; a lost connection must be heard of.
                match h.bytes(&format!("api/files/{id}"), MAX_FILE + 1, &|_| {}) { Ok(b) => z.add(&format!("files/{id}"), &b).map_err(|e| e.to_string())?, Err(e) if e.passing() => return Err(e.text()), Err(_) => {} }
                tell.sent.fetch_add(1, Relaxed);
            }
            z.finish().map_err(no_room)?;
            std::fs::rename(&part, &to).map_err(no_room)
        })();
        if made.is_err() { let _ = std::fs::remove_file(&part); }
        made.map(|_| to.to_string_lossy().to_string())
    }, |be, r, _, cx| told(be, r, cx));
}
fn export_csv(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let to = disk::free_path(&crate::system::downloads(), &import::file_name(be.s(), "-issues", "csv", &date::today()));
    if be.settings.busy.is_some() { return; }
    be.settings.busy = Some("csv");
    be.ask(w, cx, |h| h.get("export"), move |be, r, _, cx| {
        be.settings.busy = None;
        let r = r.map_err(|e| e.text()).and_then(|d| {
            let texts = d["data"]["description"].as_array().map(|l| l.iter().filter_map(|x| Some((Id::parse(x["id"].as_str()?)?, x["doc"].as_str()?.to_string()))).collect()).unwrap_or_default();
            std::fs::write(&to, import::to_csv(be.s(), &texts)).map_err(no_room).map(|_| to.to_string_lossy().to_string())
        });
        told(be, r, cx);
    });
    cx.notify();
}
fn import_zip(be: &mut Be, p: PathBuf, w: &mut Window, cx: &mut Context<Be>) {
    long(be, "unzip", w, cx, move |h, tell| {
        let bad = || t("This is not a usable backup", "File này không phải bản sao lưu dùng được").to_string();
        let json = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let mut z = if json { None } else { Some(Unzip::open(&p).map_err(|_| bad())?) };
        let raw = match &mut z { Some(z) => z.read("data.json"), None => std::fs::read(&p) }.map_err(|_| bad())?;
        let d: Value = serde_json::from_slice(&raw).map_err(|_| bad())?;
        h.post("restore", &d).map_err(|e| e.text())?;
        let Some(z) = &mut z else { return Ok(String::new()) };
        let l: Vec<&Value> = d["data"]["file"].as_array().map(|l| l.iter().filter(|f| f["ready"] == json!(true) && f["deletedAt"].is_null()).collect()).unwrap_or_default();
        tell.total.store(l.len().max(1) as u64, Relaxed);
        for f in l {
            tell.sent.fetch_add(1, Relaxed);
            let (Some(id), n) = (f["id"].as_str().and_then(Id::parse), f["size"].as_u64().unwrap_or(0)) else { continue };
            let name = format!("files/{id}");
            // Bytes that are still there need not travel again.
            if !z.has(&name) || h.bytes(&format!("api/files/{id}"), MAX_FILE + 1, &|_| {}).is_ok_and(|b| b.len() as u64 == n) { continue; }
            let Ok(b) = z.read(&name) else { continue };
            let meta = ["name", "kind", "width", "height", "duration", "hash", "originalSize"].iter().filter_map(|k| f.get(*k).filter(|v| !v.is_null()).map(|v| (k.to_string(), v.clone()))).collect();
            h.upload(id, &b, meta, &Progress::default(), "?restore").map_err(|e| e.text())?;
        }
        Ok(String::new())
    }, |be, r, w, cx| match r { Ok(_) => { crate::media::forget(); be.say(t("Restored", "Đã khôi phục"), cx); if let Route::Settings(tab) = be.route { open(be, tab, w, cx); } } Err(e) => be.bad(e, cx) });
}
fn read_csv(be: &mut Be, p: PathBuf, w: &mut Window, cx: &mut Context<Be>) {
    let r = std::fs::metadata(&p).ok().filter(|m| m.len() < 50 << 20).and_then(|_| std::fs::read(&p).ok()).ok_or_else(|| t("This file can't be read", "Không đọc được file này").to_string()).and_then(|b| import::read_issues(&String::from_utf8_lossy(&b)));
    match r {
        Ok(l) if l.is_empty() => be.bad(t("There are no issues in this file", "File này không có issue nào"), cx),
        Ok(l) => { let who = import::people(&l).into_iter().map(|n| { let g = import::guess_person(be.s(), &n); (n, g) }).collect(); be.show(Dialog::Import(Import { busy: false, list: Rc::new(l), who, part: 0., error: None }), cx); let f = be.focus.clone(); w.focus(&f, cx); }
        Err(e) => be.bad(e, cx),
    }
}
fn run_import(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(Dialog::Import(i)) = &mut be.dialog else { return };
    if i.busy { return; }
    (i.busy, i.error, i.part) = (true, None, 0.);
    let who: HashMap<String, Option<Id>> = i.who.iter().cloned().collect();
    let l = i.list.clone();
    let p = import::plan(be.s(), &l, &who, &date::today());
    let n = p.parts.len();
    next_part(be, p.parts.into(), n, (p.added, p.skipped), w, cx);
    cx.notify();
}
fn next_part(be: &mut Be, mut parts: std::collections::VecDeque<Vec<store::Op>>, n: usize, out: (usize, usize), w: &mut Window, cx: &mut Context<Be>) {
    if let Some(Dialog::Import(i)) = &mut be.dialog { i.part = 1. - parts.len() as f32 / n.max(1) as f32; }
    let Some(ops) = parts.pop_front() else {
        be.close_dialog(w, cx);
        be.go(Route::All, w, cx);
        return be.say(t(format!("{} brought over{}", plural(out.0, "issue", "issues", ""), if out.1 > 0 { format!(", {} were already here", out.1) } else { String::new() }), format!("Đã chuyển {} issue{}", out.0, if out.1 > 0 { format!(", {} issue đã có sẵn", out.1) } else { String::new() })), cx);
    };
    let soft = ops.iter().all(|o| o.op == "cycle.create");
    be.send(act::Step { ops, ..Default::default() }, w, cx, move |be, r, w, cx| match r {
        // A cycle that can't come along is no reason to stop.
        Err(e) if !soft => if let Some(Dialog::Import(i)) = &mut be.dialog { (i.busy, i.error) = (false, Some(e.text())); },
        _ => next_part(be, parts, n, out, w, cx),
    });
}
