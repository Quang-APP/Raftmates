//! The way in: sign in, set up a group, join by a link, and choose a new password.

use std::time::Instant;

use raftmates_core::{io::{self, Http, Way}, model::MIN_PASSWORD, *};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use crate::{app::*, field::*, icons::Icon, sea::{self, View}, theme::*, ui::*};

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum Step { SignIn, Setup, Join, Reset, Recover, /** Asking the server about a link. */ Asking, Dead, /** A space that home opens in a moment, and one that wants the old password first. */ Away, Locked }
pub struct Door { pub step: Step, url: String, token: String, fields: Vec<(&'static str, Entity<Field>)>, title: String, words: String, who: String, pub error: Option<String>, pub busy: bool, born: Instant, _subs: Vec<Subscription> }

/// A username from a name: "Nguyễn Thị Linh" becomes "linh".
pub fn handle_of(name: &str) -> String { text::fold(name).split_whitespace().last().unwrap_or("").chars().filter(char::is_ascii_alphanumeric).take(24).collect() }

impl Door {
    fn new(step: Step, url: &str, token: String, names: &[&'static str], window: &mut Window, cx: &mut Context<Be>) -> Door {
        let mut d = Door { step, url: url.into(), token, fields: vec![], title: String::new(), words: String::new(), who: String::new(), error: None, busy: false, born: Instant::now(), _subs: vec![] };
        for n in names {
            let hint = match *n { "server" => "raftmates.ten-nhom.workers.dev", "key" => "RM", "handle" => "linh", _ => "" };
            let f = cx.new(|cx| Field::new(if n.starts_with("password") { Kind::Secret } else { Kind::Line }, hint, window, cx));
            d._subs.push(cx.subscribe_in(&f, window, |be, _, e, w, cx| match e { FieldEvent::Submit => be.enter(w, cx), FieldEvent::Change => { if let Some(d) = &mut be.door { d.error = None; } cx.notify(); } _ => {} }));
            d.fields.push((n, f));
        }
        d
    }
    pub fn sign_in(url: &str, window: &mut Window, cx: &mut Context<Be>) -> Door {
        let d = Door::new(Step::SignIn, url, String::new(), &["server", "handle", "password"], window, cx);
        d.fields[0].1.update(cx, |f, cx| f.set(url.trim_start_matches("https://"), cx));
        let first = d.fields[usize::from(!url.is_empty())].1.read(cx).focus.clone();
        window.focus(&first, cx);
        Door { title: t("Welcome aboard", "Lên bè nào").into(), words: String::new(), ..d }
    }
    pub fn from_link(url: String, way: Way, window: &mut Window, cx: &mut Context<Be>) -> Door {
        let (step, token, names): (_, _, &[&str]) = match way { Way::Setup(k) if k.is_empty() => (Step::Setup, k, &["setup", "workspace", "key", "name", "handle", "password"]), Way::Setup(k) => (Step::Setup, k, &["workspace", "key", "name", "handle", "password"]), Way::Join(k) => (Step::Join, k, &["name", "handle", "password"]), Way::Reset(k) => (Step::Reset, k, &["password"]), Way::Recover(k) => (Step::Recover, k, &["password"]), _ => return Door::sign_in(&url, window, cx) };
        let mut d = Door::new(step, &url, token.clone(), names, window, cx);
        if step == Step::Setup {
            (d.title, d.words) = (t("Build the raft", "Đóng chiếc bè").into(), t("You are the first one here, so you become the owner.", "Bạn là người đầu tiên, nên sẽ là chủ nhóm.").into());
            if let Some(f) = d.fields.iter().find(|f| f.0 == "key") { f.1.update(cx, |f, cx| f.set("RM", cx)); }
            let f = d.fields[0].1.read(cx).focus.clone(); window.focus(&f, cx);
            return d;
        }
        d.step = Step::Asking;
        let rx = io::run(move || { let h = Http::new(&url, None); match step { Step::Recover => h.post("recover", &json!({"key": token})), _ => h.post("token/check", &json!({"token": token, "kind": if step == Step::Join { "invite" } else { "reset" }})) } });
        cx.spawn_in(window, async move |be, cx| {
            let r = rx.recv().await.unwrap_or(Err(io::ApiError::new(0, "network")));
            let _ = be.update_in(cx, |be, w, cx| {
                let Some(d) = &mut be.door else { return };
                match r {
                    Ok(v) => {
                        d.step = step;
                        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
                        match step {
                            Step::Join => { d.title = t(format!("Join {}", s("workspace")), format!("Lên bè {}", s("workspace"))); if !s("by").is_empty() { d.words = t(format!("{} has kept a seat for you.", s("by")), format!("{} đã giữ chỗ cho bạn.", s("by"))); } }
                            Step::Reset => { d.title = t("Choose a new password", "Đặt mật khẩu mới").into(); d.words = format!("@{}", s("handle")); }
                            _ => { d.title = t("Get back on board", "Lên lại bè").into(); d.who = v["owners"][0]["handle"].as_str().unwrap_or("").into(); d.words = format!("@{}", d.who); }
                        }
                        let f = d.fields[0].1.read(cx).focus.clone(); w.focus(&f, cx);
                    }
                    Err(e) => { d.step = Step::Dead; d.title = t("This link no longer works", "Link này không dùng được nữa").into(); d.words = if e.offline() { t("The group can't be reached. Check your connection and open the link again.", "Không kết nối được tới nhóm. Hãy kiểm tra mạng rồi mở lại link.").into() } else { t("It has expired or was already used. Ask an admin of your group for a new one.", "Link đã hết hạn hoặc đã dùng rồi. Hãy xin quản trị nhóm link mới.").into() }; }
                }
                cx.notify();
            });
        }).detach();
        d
    }
    /// Nothing to type: home asks for a new session by itself.
    pub fn away(name: String, _: &mut Context<Be>) -> Door { Door { step: Step::Away, url: String::new(), token: String::new(), fields: vec![], title: name, words: t("Opening this space…", "Đang mở không gian này…").into(), who: String::new(), error: None, busy: true, born: Instant::now(), _subs: vec![] } }
    pub fn locked(name: String, w: &mut Window, cx: &mut Context<Be>) -> Door {
        let d = Door::new(Step::Locked, "", String::new(), &["password"], w, cx);
        let f = d.fields[0].1.read(cx).focus.clone(); w.focus(&f, cx);
        Door { title: name, words: t("Your password was reset by somebody else, so this space stays shut. Type the password you had before, or ask for a new invite link.", "Mật khẩu của bạn do người khác đặt lại, nên không gian này đang khóa. Hãy nhập mật khẩu cũ của bạn, hoặc xin link mời mới.").into(), ..d }
    }
    fn get(&self, n: &str, cx: &App) -> String { self.fields.iter().find(|f| f.0 == n).map_or(String::new(), |f| { let f = f.1.read(cx); if n == "password" { f.text().into() } else { f.trimmed().into() } }) }
}
impl Be {
    /// Sends the form. A link pasted into the address line works as if it was opened.
    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.door else { return };
        if d.busy { return; }
        if matches!(d.step, Step::Away | Step::Locked) {
            let p = Some(d.get("password", cx)).filter(|p| !p.is_empty());
            if d.step == Step::Locked && p.is_none() { return; }
            (d.busy, d.error) = (true, None);
            let id = self.space.clone();
            window.defer(cx, move |w, cx| crate::spaces::reopen(&id, p, w, cx));
            return cx.notify();
        }
        if d.step == Step::SignIn {
            let s = d.get("server", cx);
            match io::read_link(&s) {
                Some((url, way @ (Way::Join(_) | Way::Setup(_) | Way::Reset(_) | Way::Recover(_)))) => { self.door = Some(Door::from_link(url, way, window, cx)); return cx.notify(); }
                _ => match io::server_url(&s) { Some(u) => d.url = u, None => { d.error = Some(t("Type the address of your group, or paste an invite link.", "Nhập địa chỉ của nhóm, hoặc dán link mời vào đây.").into()); return cx.notify(); } },
            }
        }
        let name = d.get("name", cx);
        let handle = Some(d.get("handle", cx)).filter(|h| !h.is_empty()).unwrap_or_else(|| handle_of(&name));
        let (pass, token, tz) = (d.get("password", cx), d.token.clone(), date::zone_name());
        // Nothing but the address yet: a new group may be waiting there for its first person.
        if d.step == Step::SignIn && (handle.is_empty() || pass.is_empty()) { return self.look_there(window, cx); }
        // The whole line from setup-key.txt or a setup link will do.
        let token = if d.step == Step::Setup && token.is_empty() { d.get("setup", cx).rsplit(['#', ' ']).next().unwrap_or("").to_string() } else { token };
        let short = match d.step {
            Step::Setup if token.is_empty() => Some(t("Paste the setup key. It is in the file setup-key.txt, in the folder you deployed from.", "Dán khóa thiết lập vào. Khóa nằm trong file setup-key.txt, ở thư mục bạn đã deploy.")),
            Step::Setup if d.get("workspace", cx).is_empty() => Some(t("Give the group a name.", "Đặt tên cho nhóm đã nhé.")),
            Step::Setup | Step::Join if name.is_empty() => Some(t("Type your name.", "Nhập tên của bạn.")),
            Step::Setup | Step::Join | Step::Reset | Step::Recover if pass.chars().count() < MIN_PASSWORD => Some(t("The password needs at least 10 characters.", "Mật khẩu cần ít nhất 10 ký tự.")),
            _ => None,
        };
        if let Some(s) = short { d.error = Some(s.into()); return cx.notify(); }
        let lang = if self.prefs.en { "en" } else { "vi" };
        let (path, body) = match d.step {
            Step::SignIn => ("login", json!({"handle": handle, "password": pass})),
            Step::Setup => ("setup", json!({"workspace": d.get("workspace", cx), "issueKey": d.get("key", cx), "name": name, "handle": handle, "password": pass, "key": token, "tz": tz, "lang": lang})),
            Step::Join => ("join", json!({"name": name, "handle": handle, "password": pass, "token": token})),
            Step::Reset => ("reset", json!({"token": token, "password": pass})),
            Step::Recover => ("recover", json!({"key": token, "handle": d.who, "password": pass})),
            _ => return,
        };
        (d.busy, d.error) = (true, None);
        let (url, first) = (d.url.clone(), d.step == Step::Setup);
        let u2 = url.clone();
        let rx = io::run(move || Http::new(&u2, None).post(path, &body));
        cx.spawn_in(window, async move |be, cx| {
            let r: Result<Value, _> = rx.recv().await.unwrap_or(Err(io::ApiError::new(0, "network")));
            let _ = be.update_in(cx, |be, w, cx| {
                let was = be.e.phase;
                match r.and_then(|v| be.e.signed_in(&url, &v)) {
                    Ok(()) => { be.prefs.server = url; be.save_prefs(); be.door = None; if first { be.route = Route::Settings(Tab::People); crate::settings::open(be, Tab::People, w, cx); } let f = be.focus.clone(); w.focus(&f, cx); be.settle(was, w, cx); w.defer(cx, crate::spaces::came_home); }
                    Err(e) if e.code == "not_ready" => be.door = Some(Door::from_link(url, Way::Setup(String::new()), w, cx)),
                    Err(e) => if let Some(d) = &mut be.door { d.busy = false; d.error = Some(e.text()); },
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    /// Asks the address whether it already has a group.
    fn look_there(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.door else { return };
        (d.busy, d.error) = (true, None);
        let url = d.url.clone();
        let u2 = url.clone();
        let rx = io::run(move || Http::new(&u2, None).get("state"));
        cx.spawn_in(window, async move |be, cx| {
            let r: Result<Value, _> = rx.recv().await.unwrap_or(Err(io::ApiError::new(0, "network")));
            let _ = be.update_in(cx, |be, w, cx| {
                let Some(d) = &mut be.door else { return };
                if d.step != Step::SignIn || d.url != url { return; }
                d.busy = false;
                match r {
                    Ok(v) if v["setup"] == false => be.door = Some(Door::from_link(url, Way::Setup(String::new()), w, cx)),
                    Ok(v) if !v["setup"].is_boolean() => d.error = Some(t("There is no group at this address.", "Không thấy nhóm nào ở địa chỉ này.").into()),
                    Ok(_) => { d.error = Some(t("Type your username and password.", "Nhập tên đăng nhập và mật khẩu.").into()); let n = if d.get("handle", cx).is_empty() { 1 } else { 2 }; let f = d.fields[n].1.read(cx).focus.clone(); w.focus(&f, cx); }
                    Err(e) => d.error = Some(e.text()),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    pub fn door(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let Some(d) = &self.door else { return div() };
        let label = |n: &str| match n { "server" => t("Address of the group, or an invite link", "Địa chỉ nhóm, hoặc link mời"), "setup" => t("Setup key, from the file setup-key.txt", "Khóa thiết lập, trong file setup-key.txt"), "workspace" => t("Name of the group", "Tên nhóm"), "key" => t("Issue code", "Mã issue"), "name" => t("Your name", "Tên của bạn"), "handle" => t("Username", "Tên đăng nhập"), _ if d.step == Step::Locked => t("Your old password", "Mật khẩu cũ"), _ if d.step == Step::SignIn => t("Password", "Mật khẩu"), _ => t("Password, at least 10 characters", "Mật khẩu, ít nhất 10 ký tự") };
        let mut form = col().gap(px(13.)).pt(px(18.));
        let mut skip = false;
        for (i, (n, f)) in d.fields.iter().enumerate() {
            if !matches!(d.step, Step::SignIn | Step::Setup | Step::Join | Step::Reset | Step::Recover | Step::Locked) { break; }
            if skip { skip = false; continue; }
            let one = |n: &str, f: &Entity<Field>| {
                let secret = n == "password";
                let (shown, f2) = (f.read(cx).show_secret, f.clone());
                let hint = if n == "handle" && d.step != Step::SignIn { let h = handle_of(&d.get("name", cx)); (!h.is_empty() && f.read(cx).is_empty()).then(|| t(format!("Left empty, it will be @{h}"), format!("Để trống thì sẽ là @{h}"))) } else if n == "server" { Some(t("Starting a new group? This line is all it takes.", "Lập nhóm mới thì chỉ cần điền ô này.").to_string()) } else if n == "key" { Some(format!("{}-12", d.get("key", cx).to_uppercase())) } else { None };
                col().flex_1().min_w_0().gap(px(5.)).child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(c.ink2).child(label(n)))
                    .child(div().relative().child(boxed(f, window, cx).py(px(9.)).when(secret, |d| d.pr(px(38.)))).when(secret, |d| d.child(div().absolute().right(px(6.)).top(px(6.)).child(icon_btn("eye", if shown { Icon::EYE_SLASH } else { Icon::EYE }, if shown { t("Hide", "Ẩn") } else { t("Show", "Hiện") }, "").on_click(move |_, _, cx| f2.update(cx, |f, cx| { f.show_secret = !f.show_secret; let s = f.text().to_string(); f.set("", cx); f.set(s, cx); }))))))
                    .when_some(hint, |d, h| d.child(div().text_size(px(12.)).text_color(c.ink3).child(h)))
            };
            // The name of the group and its short code share a line.
            if *n == "workspace" { form = form.child(row().items_start().gap(px(12.)).child(one(n, f)).child(div().w(px(110.)).flex_none().child(one("key", &d.fields[i + 1].1)))); skip = true; } else { form = form.child(one(n, f)); }
        }
        let go = match d.step { Step::SignIn => t("Sign in", "Đăng nhập"), Step::Setup => t("Set sail", "Ra khơi"), Step::Join => t("Come aboard", "Lên bè"), Step::Reset | Step::Recover => t("Save and sign in", "Lưu và đăng nhập"), Step::Locked => t("Open it", "Mở"), Step::Away if !d.busy => t("Try again", "Thử lại"), _ => "" };
        if let Some(e) = &d.error { form = form.child(row().gap(px(8.)).px(px(11.)).py(px(8.)).rounded(px(8.)).bg(c.bad_soft).text_color(c.bad).child(ic(Icon::WARNING_CIRCLE, 16.)).child(div().flex_1().min_w_0().child(e.clone()))); }
        if !go.is_empty() { form = form.child(btn("enter", Look::Main).w_full().h(px(40.)).text_size(px(14.)).when(d.busy, |d| d.opacity(0.7)).child(if d.busy { t("One moment…", "Chờ một chút…") } else { go }).on_click(cx.listener(|be, _, w, cx| be.enter(w, cx)))); }
        if d.step == Step::Asking { form = form.child(div().text_color(c.ink3).child(t("One moment…", "Chờ một chút…"))); }
        if !self.home { form = form.child(btn("back-home", Look::Quiet).w_full().child(t("To my other spaces", "Về không gian khác")).on_click(|_, w, cx| crate::spaces::home(w, cx))); }
        else if d.step != Step::SignIn { form = form.child(btn("back-in", Look::Quiet).w_full().child(t("I already have an account", "Tôi đã có tài khoản")).on_click(cx.listener(|be, _, w, cx| { let u = be.door.as_ref().map_or(String::new(), |d| d.url.clone()); be.door = Some(Door::sign_in(&u, w, cx)); cx.notify(); }))); }
        let lang = |en: bool, l: &'static str| segment_item(l, self.prefs.en == en).h(px(22.)).px(px(8.)).text_size(px(11.5)).child(l).on_click(cx.listener(move |be, _, w, cx| { crate::settings::set_english(be, en, w, cx); let u = be.door.as_ref().map_or(String::new(), |d| d.url.clone()); if be.door.as_ref().is_some_and(|d| d.step == Step::SignIn) { be.door = Some(Door::sign_in(&u, w, cx)); } }));
        let card = col().id("door").w(px(400.)).max_h(relative(0.94)).overflow_y_scroll().p(px(30.)).rounded(px(18.)).bg(c.card).shadow_2xl().occlude()
            .child(row().gap(px(9.)).child(sea::logo(32.)).child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(19.)).child("Raftmates")).child(div().flex_1()).child(segment("lang").child(lang(false, "VI")).child(lang(true, "EN"))))
            .child(div().pt(px(20.)).font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(23.)).line_height(px(31.)).child(d.title.clone())).when(!d.words.is_empty(), |x| x.child(div().pt(px(5.)).text_color(c.ink2).child(d.words.clone()))).child(form);
        let card = card.when(crate::spaces::prefs_failed(), |d| d.child(div().pt(px(9.)).text_color(c.warn).text_size(px(12.)).child(t("Language could not be saved. Check storage permissions.", "Không lưu được ngôn ngữ. Hãy kiểm tra quyền ghi."))));
        let here = self.landed;
        // The water moves for a minute, then rests until somebody moves the mouse.
        if d.born.elapsed().as_secs() < 1 { stir(60); }
        if art::moving() && window.is_window_active() { let v = cx.entity_id(); cx.spawn(async move |_, cx| { cx.background_executor().timer(std::time::Duration::from_millis(40)).await; cx.update(|cx| cx.notify(v)); }).detach(); }
        div().size_full().relative().bg(c.side).child(canvas(|_, _, _| (), move |b, _, w, cx| {
            door_view(f32::from(b.size.width), f32::from(b.size.height)).paint(b, 0., w, cx);
        }).absolute().inset_0())
            .child(grip(row().absolute().top_0().left_0().right_0().h(px(BAR)))).children(window_buttons_at(window, cx))
            .child(div().absolute().inset_0().flex().items_center().justify_center().child(card.with_animation(SharedString::from(format!("door-{}-{here}", d.title)), anim(std::time::Duration::from_millis(420)), move |d, x| d.opacity(if here { out(x) } else { 0. }).mt(px((1. - back(x)) * 34.)))))
    }
}
/// The sea behind the sign-in card. The raft keeps to the free water left of it.
pub fn door_view(wide: f32, high: f32) -> View {
    let u = (high / 820.).clamp(0.6, 1.8);
    let room = ((wide - 400.) / 2. - 30.).max(150.);
    View { unit: u, raft: Some(((room / 2. + 24.) / wide, 0.70, (room * 0.86).min(330. * u))), ..View::new(mood()) }
}
use crate::shell::grip;
fn window_buttons_at(window: &Window, cx: &mut Context<Be>) -> Option<Div> { crate::shell::window_buttons(true, window, cx).map(|b| b.absolute().top(px(8.)).right(px(6.))) }
