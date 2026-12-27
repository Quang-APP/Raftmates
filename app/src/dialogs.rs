//! Everything that stands over the page: questions, forms, pictures, shortcuts.

use std::rc::Rc;

use raftmates_core::{act, engine::Conflict, query, *};
use gpui::{prelude::*, *};
use serde_json::{Map, Value, json};

use crate::{app::*, field::*, icons::Icon, media, menu::{self, Act, Spot, icon_item, item}, raft, theme::*, ui::*, view::Prose};

pub enum Dialog {
    Keys,
    Confirm { title: String, words: String, yes: String, act: Act },
    Conflict(Conflict),
    History { issue: Id, list: Option<Vec<(Ms, Option<Id>, String)>>, at: usize },
    Picture { list: Vec<Id>, at: usize, zoom: bool },
    Form(Form),
    /// Something to hand to a friend, such as an invite link.
    Link { title: String, words: String, link: String },
    Finish { cycle: Id, next: bool, busy: bool, error: Option<String> },
    Landed { done: usize, total: usize },
    Import(crate::settings::Import),
    Emoji(crate::emoji::Adding),
    Share(crate::calls::Sharing),
    Poll(crate::chat::Asking),
}
pub type Send = Rc<dyn Fn(&mut Be, Map<String, Value>, &mut Window, &mut Context<Be>)>;
pub struct Form { pub title: String, pub note: String, pub inputs: Vec<Input>, pub yes: &'static str, pub error: Option<String>, pub busy: bool, pub send: Send, pub subs: Vec<Subscription> }
pub struct Input { pub key: &'static str, pub label: String, pub hint: String, pub kind: Of }
pub enum Of { Text(Entity<Field>), Day(Option<Day>, bool), Color(String), Emoji(String, &'static [&'static str]), Pick(String, Vec<(String, String)>), /** Some of the group, or nobody named: everyone. */ People(Option<Vec<Id>>), Switch(bool) }
impl Form {
    pub fn new(title: impl Into<String>, yes: &'static str, send: impl Fn(&mut Be, Map<String, Value>, &mut Window, &mut Context<Be>) + 'static) -> Form { Form { title: title.into(), note: String::new(), inputs: vec![], yes, error: None, busy: false, send: Rc::new(send), subs: vec![] } }
    pub fn note(mut self, s: impl Into<String>) -> Self { self.note = s.into(); self }
    pub fn text(mut self, be: &mut Be, key: &'static str, label: &str, value: &str, kind: Kind, hint: &str, w: &mut Window, cx: &mut Context<Be>) -> Self {
        let f = if kind == Kind::Markdown { be.editor("", w, cx) } else { be.field(kind, "", w, cx) };
        f.update(cx, |f, cx| f.set(value, cx));
        self.subs.push(cx.subscribe_in(&f, w, |be, _, e, w, cx| match e { FieldEvent::Submit => submit(be, w, cx), FieldEvent::Escape => be.close_dialog(w, cx), FieldEvent::Change => { if let Some(Dialog::Form(f)) = &mut be.dialog { f.error = None; } cx.notify(); } _ => {} }));
        self.inputs.push(Input { key, label: label.into(), hint: hint.into(), kind: Of::Text(f) });
        self
    }
    pub fn with(mut self, key: &'static str, label: &str, kind: Of) -> Self { self.inputs.push(Input { key, label: label.into(), hint: String::new(), kind }); self }
    fn values(&self, cx: &App) -> Map<String, Value> { self.inputs.iter().map(|i| (i.key.to_string(), match &i.kind { Of::Text(f) => { let f = f.read(cx); if f.kind == Kind::Secret { json!(f.text()) } else { json!(f.trimmed()) } } Of::Day(d, _) => json!(d), Of::Color(s) | Of::Emoji(s, _) | Of::Pick(s, _) => json!(s), Of::People(l) => json!(l), Of::Switch(b) => json!(b) })).collect() }
    pub fn open(self, be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
        let first = self.inputs.iter().find_map(|i| match &i.kind { Of::Text(f) => Some(f.clone()), _ => None });
        be.show(Dialog::Form(self), cx);
        match first { Some(f) => { f.update(cx, |f, cx| f.select_all(cx)); let h = f.read(cx).focus.clone(); w.focus(&h, cx); } None => { let f = be.focus.clone(); w.focus(&f, cx); } }
    }
}
pub fn submit(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(Dialog::Form(f)) = &mut be.dialog else { return };
    if f.busy { return; }
    let (v, send) = (f.values(cx), f.send.clone());
    f.error = None;
    send(be, v, w, cx);
    cx.notify();
}
/// Shows what is wrong inside the form.
pub fn wrong(be: &mut Be, s: impl Into<String>, cx: &mut Context<Be>) { if let Some(Dialog::Form(f)) = &mut be.dialog { f.error = Some(s.into()); f.busy = false; } cx.notify(); }
/// Sends a step from a form: closes it when it worked, says why when not.
pub fn save(be: &mut Be, s: act::Step, w: &mut Window, cx: &mut Context<Be>, then: impl FnOnce(&mut Be, &mut Window, &mut Context<Be>) + 'static) {
    if let Some(Dialog::Form(f)) = &mut be.dialog { f.busy = true; }
    be.send(s, w, cx, move |be, r, w, cx| match r { Ok(()) => { be.close_dialog(w, cx); then(be, w, cx); } Err(e) => wrong(be, e.text(), cx) });
}
pub fn confirm(be: &mut Be, title: &str, words: impl Into<String>, yes: &str, w: &mut Window, cx: &mut Context<Be>, act: impl Fn(&mut Be, &mut Window, &mut Context<Be>) + 'static) {
    be.show(Dialog::Confirm { title: title.into(), words: words.into(), yes: yes.into(), act: Rc::new(act) }, cx);
    let f = be.focus.clone(); w.focus(&f, cx);
}
pub const ICONS: &[&str] = &["🔭", "🎯", "🔥", "🐛", "🎨", "🧱", "🎮", "🧭", "⚓", "🌊", "🏝️", "⏰", "🚀", "🛠️", "📦", "📱", "🎧", "🧪", "📚", "💡", "🐙", "🐳", "🦀", "⛵"];
pub fn view_form(be: &mut Be, v: Option<std::sync::Arc<SavedView>>, cfg: ViewConfig, w: &mut Window, cx: &mut Context<Be>) {
    let id = v.as_ref().map(|v| v.id);
    let f = Form::new(if id.is_some() { t("Edit view", "Sửa bộ lọc") } else { t("Save this view", "Lưu bộ lọc này") }, t("Save", "Lưu"), move |be, m, w, cx| {
        let name = m["name"].as_str().unwrap_or("").to_string();
        if name.is_empty() { return wrong(be, t("Give it a name", "Đặt tên đã nhé"), cx); }
        let (icon, shared) = (m["icon"].as_str().unwrap_or("🔭").to_string(), m["shared"].as_bool().unwrap_or(false));
        match id {
            Some(id) => { let s = act::set("view", id, json!({"name": name, "icon": icon, "shared": shared})); save(be, s, w, cx, |_, _, _| {}); }
            None => { let (id, s) = act::new_view(&be.e.store, &name, &icon, shared, &cfg); save(be, s, w, cx, move |be, w, cx| { be.prefs.lists.remove("all"); be.save_prefs(); be.go(Route::View(id), w, cx); }); }
        }
    }).text(be, "name", t("Name", "Tên"), v.as_ref().map_or("", |v| &v.name), Kind::Line, "", w, cx)
        .with("icon", t("Picture", "Biểu tượng"), Of::Emoji(v.as_ref().map_or("🔭".into(), |v| v.icon.to_string()), ICONS)).with("shared", t("Everyone in the group sees it", "Cả nhóm cùng thấy"), Of::Switch(v.as_ref().is_some_and(|v| v.shared)));
    f.open(be, w, cx);
}

/// The dim layer around a sheet. A press beside the sheet closes it.
pub fn over(key: &'static str, sheet: Div, window: &Window, shut: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let low = window.viewport_size().height < px(640.);
    div().id(key).absolute().inset_0().occlude().flex().justify_center().when(low, |d| d.items_center()).when(!low, |d| d.items_start().pt(px((f32::from(window.viewport_size().height) * 0.09).min(110.))))
        .bg(rgba(0x06100fff).opacity(0.42)).on_mouse_down(MouseButton::Left, shut)
        .child(sheet.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).with_animation(SharedString::from(format!("{key}-in")), anim(SLOW), |d, x| d.opacity(out(x)).mt(px((1. - back(x)) * 22.))))
}
pub const KEYS: &[(&str, &str, &[(&str, &str, &str)])] = &[
    ("Everywhere", "Mọi nơi", &[("C", "New issue", "Tạo issue"), ("Ctrl K", "Search and commands", "Tìm và chạy lệnh"), ("G M", "My work", "Việc của mình"), ("G I", "Inbox", "Hộp thư"), ("G A", "All issues", "Mọi issue"), ("G C", "The cycle now", "Cycle đang chạy"), ("G P", "Projects", "Project"), ("G D", "Documents", "Tài liệu"), ("G R", "Chat", "Chat"), ("G S", "Settings", "Cài đặt"), ("[", "Sidebar", "Thanh bên"), ("]", "Wide or narrow page", "Trải rộng hoặc thu trang"), ("Alt 1", "The first space, Alt 2 the second", "Không gian đầu, Alt 2 cái thứ hai"), ("Alt ←", "Back", "Quay lại"), ("Ctrl Z", "Undo", "Hoàn tác"), ("?", "This list", "Bảng này")]),
    ("In a list", "Trong danh sách", &[("J K", "Down and up", "Xuống và lên"), ("← →", "Next column", "Sang cột khác"), ("↵", "Open", "Mở"), ("X", "Select", "Chọn"), ("⇧ ↓", "Select more", "Chọn thêm"), ("Ctrl A", "Select all", "Chọn hết"), ("F", "Filter", "Lọc"), ("V", "List or board", "Danh sách hoặc bảng"), ("Esc", "Unselect", "Bỏ chọn")]),
    ("On an issue", "Với một issue", &[("S", "Status", "Trạng thái"), ("P", "Priority", "Độ ưu tiên"), ("A", "Assignee", "Người làm"), ("I", "Take it", "Nhận việc"), ("L", "Labels", "Nhãn"), ("D", "Due date", "Hạn"), ("⇧ P", "Project", "Project"), ("⇧ C", "Cycle", "Cycle"), ("⇧ E", "Estimate", "Ước lượng"), ("E", "Edit the text", "Sửa mô tả"), ("R", "Comment", "Bình luận"), ("⇧ S", "Sub-issue", "Việc con"), ("Del", "To the trash", "Vào thùng rác")]),
    ("While writing", "Khi viết", &[("@", "Mention someone", "Nhắc ai đó"), ("#", "Link an issue or a document", "Gắn issue hoặc tài liệu"), ("/", "Insert a block", "Chèn khối"), (": s m i", "Emoji", "Emoji"), ("Ctrl B", "Bold", "Đậm"), ("Ctrl I", "Italic", "Nghiêng"), ("Ctrl E", "Code", "Mã"), ("Ctrl U", "Link", "Link"), ("Ctrl V", "Paste a picture", "Dán ảnh"), ("Ctrl ↵", "Send or save", "Gửi hoặc lưu")]),
    ("In the chat", "Trong chat", &[("↵", "Send", "Gửi"), ("⇧ ↵", "New line", "Xuống dòng"), ("↑", "Edit my last message", "Sửa tin cuối của mình"), ("Alt ↓", "Next room", "Nhóm kế tiếp"), ("Alt ⇧ ↓", "Next room with news", "Nhóm có tin mới"), ("Ctrl F", "Search in the room", "Tìm trong nhóm"), ("PgUp", "Older messages", "Tin cũ hơn"), ("Esc", "Out of the field, then out", "Rời ô viết, rồi ra ngoài"), ("P", "New poll, outside the field", "Tạo bình chọn, khi đã rời ô viết")]),
    ("In a call", "Trong cuộc gọi", &[("Ctrl ⇧ M", "Microphone on or off", "Bật tắt mic"), ("Ctrl ⇧ D", "Sound on or off", "Bật tắt loa"), ("Ctrl ⇧ V", "Camera", "Camera"), ("Ctrl ⇧ S", "Share the screen", "Share màn hình"), ("Ctrl ⇧ H", "Raise a hand", "Giơ tay"), ("F11", "Fill the screen", "Toàn màn hình"), ("Ctrl ⇧ E", "Leave", "Rời cuộc gọi")]),
    ("On a canvas", "Trên canvas", &[("N", "Sticky note", "Ghi chú"), ("T", "Text", "Chữ"), ("R O D", "Box, oval, diamond", "Hộp, bầu dục, thoi"), ("A L", "Arrow, line", "Mũi tên, đường thẳng"), ("P M", "Pen, highlighter", "Bút, bút dạ quang"), ("E", "Eraser", "Tẩy"), ("F", "Frame", "Khung"), ("I", "Card of an issue", "Thẻ issue"), ("V H", "Choose, push", "Chọn, kéo canvas"), ("⇥", "The next one, tied to it", "Thêm vật kế tiếp, nối sẵn")]),
    ("Around a canvas", "Xem và sắp canvas", &[("1", "Show everything", "Xem toàn bộ"), ("0", "Real size", "Cỡ thật"), ("2", "Show what is chosen", "Xem phần đang chọn"), ("+ -", "Larger, smaller", "Phóng to, thu nhỏ"), ("↵", "Write on it", "Viết lên vật"), ("Ctrl D", "Duplicate", "Nhân đôi"), ("Ctrl G", "Group", "Nhóm lại"), ("Ctrl L", "Lock", "Khóa"), ("Ctrl ]", "To the front", "Lên trên cùng"), ("Ctrl [", "To the back", "Xuống dưới cùng")]),
];

pub fn key(be: &mut Be, name: &str, w: &mut Window, cx: &mut Context<Be>) -> bool {
    match (&mut be.dialog, name) {
        (Some(Dialog::Conflict(_)), _) => return name == "escape",
        (Some(Dialog::Import(i)), "escape") if i.busy => {}
        (Some(Dialog::Emoji(i)), "escape") if i.busy => {}
        (Some(Dialog::Emoji(_)), "enter" | "ctrl-enter") => crate::emoji::send(be, w, cx),
        (Some(Dialog::Emoji(_)), "ctrl-v") => if let Some(c) = cx.read_from_clipboard() { let l = media::from_clipboard(&c); crate::emoji::take(be, l, w, cx); },
        (_, "escape") => be.close_dialog(w, cx),
        (Some(Dialog::Poll(_)), "enter" | "ctrl-enter") => crate::chat::send_poll(be, w, cx),
        (Some(Dialog::Share(_)), "enter") => crate::stage::share_now(be, w, cx),
        (Some(Dialog::Share(s)), "left" | "up" | "right" | "down") => { s.step(if matches!(name, "left" | "up") { -1 } else { 1 }); cx.notify(); }
        (Some(Dialog::Confirm { act, .. }), "enter") => { let a = act.clone(); be.close_dialog(w, cx); a(be, w, cx); }
        (Some(Dialog::Form(_)), "enter" | "ctrl-enter") => submit(be, w, cx),
        (Some(Dialog::Picture { list, at, zoom }), "right" | "left" | "down" | "up") => { let n = list.len(); *at = if name == "right" || name == "down" { (*at + 1) % n } else { (*at + n - 1) % n }; *zoom = false; cx.notify(); }
        (Some(Dialog::Picture { zoom, .. }), "space") => { *zoom = !*zoom; cx.notify(); }
        (Some(Dialog::Keys), "?") | (Some(Dialog::Landed { .. }), "enter") | (Some(Dialog::Picture { .. }), "enter") => be.close_dialog(w, cx),
        _ => return false,
    }
    true
}
impl Be {
    pub fn head(&self, s: &str, cx: &mut Context<Self>) -> Div { row().flex_none().px(px(20.)).pt(px(17.)).pb(px(8.)).child(div().flex_1().min_w_0().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(16.)).line_height(px(23.)).child(s.to_string())).child(icon_btn("dlg-x", Icon::X, t("Close", "Đóng"), "Esc").on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx)))) }
    pub fn foot(&self) -> Div { row().flex_none().justify_end().gap(px(8.)).px(px(20.)).py(px(15.)) }
    pub fn no(&self, l: &'static str, cx: &mut Context<Self>) -> Stateful<Div> { btn("dlg-no", Look::Quiet).child(l).on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx))) }
    pub fn dialog_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = th();
        let d = self.dialog.as_ref()?;
        let sheet = match d {
            Dialog::Picture { list, at, zoom } => return Some(deferred(self.picture(list.clone(), *at, *zoom, window, cx)).with_priority(4).into_any_element()),
            Dialog::Keys => {
                let mut b = row().items_start().flex_wrap().gap(px(26.)).px(px(22.)).pb(px(22.));
                for (en, vi, l) in KEYS { let mut k = col().w(px(330.)).gap(px(2.)).child(div().pb(px(5.)).pt(px(8.)).font_weight(FontWeight::SEMIBOLD).child(t(*en, *vi))); for (key, a, b) in *l { k = k.child(row().h(px(26.)).child(div().flex_1().text_color(c.ink2).child(t(*a, *b))).child(if key.starts_with(": s") { keycap(":smile") } else { keys(key) })); } b = b.child(k); }
                sheet().w(px(740.)).max_h(relative(0.84)).child(self.head(t("Keyboard shortcuts", "Phím tắt"), cx)).child(div().id("keys").flex_1().min_h_0().overflow_y_scroll().child(b))
            }
            Dialog::Share(s) => self.sharing(s, window, cx),
            Dialog::Confirm { title, words, yes, act } => { let a = act.clone(); sheet().w(px(420.)).child(self.head(title, cx)).child(div().px(px(20.)).text_color(c.ink2).child(words.clone())).child(self.foot().child(self.no(t("Cancel", "Thôi"), cx)).child(btn("dlg-yes", Look::Bad).child(yes.clone()).on_click(cx.listener(move |be, _, w, cx| { be.close_dialog(w, cx); a(be, w, cx); })))) }
            Dialog::Link { title, words, link } => {
                let (l, l2) = (link.clone(), link.clone());
                sheet().w(px(520.)).child(self.head(title, cx)).child(col().px(px(20.)).gap(px(12.)).child(div().text_color(c.ink2).child(words.clone())).child(div().p(px(12.)).rounded(px(9.)).bg(c.bg2).border_1().border_color(c.line).font_family(MONO).text_size(px(12.)).child(l))).child(self.foot().child(btn("dlg-copy", Look::Main).child(ic(Icon::COPY, 14.)).child(t("Copy", "Chép")).on_click(cx.listener(move |be, _, w, cx| { be.copy(l2.clone(), t("Link copied", "Đã chép link"), cx); be.close_dialog(w, cx); }))))
            }
            Dialog::Conflict(k) => {
                let who = k.user.and_then(|u| self.s().users.get(&u)).map_or(t("Someone", "Ai đó").to_string(), |u| u.name.to_string());
                let theirs = self.s().descriptions.get(&k.issue).and_then(|d| d.doc.clone()).unwrap_or_default();
                let side = |name: String, key: &str, s: &str, cx: &mut Context<Self>| col().flex_1().min_w_0().gap(px(6.)).child(small_title(name)).child(div().id(SharedString::from(key.to_string())).h(px(330.)).overflow_y_scroll().p(px(13.)).rounded(px(10.)).border_1().border_color(c.line).child(if s.trim().is_empty() { div().text_color(c.ink3).child(t("(empty)", "(trống)")) } else { self.prose(s, Prose { name: key.into(), size: 13.5, tick: None, find: None }, cx) }));
                let (id, mine, v) = (k.issue, k.mine.clone(), self.s().descriptions.get(&k.issue).map_or(k.version, |d| d.version));
                sheet().w(px(860.)).child(row().px(px(20.)).pt(px(17.)).pb(px(10.)).child(div().font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(16.)).child(t(format!("{who} changed this text while you were writing"), format!("{who} đã sửa nội dung này trong lúc bạn viết")))))
                    .child(row().items_start().px(px(20.)).gap(px(14.)).child(side(who.clone(), "theirs", &theirs, cx)).child(side(t("You", "Bạn").into(), "mine", &k.mine, cx)))
                    .child(row().px(px(20.)).py(px(15.)).gap(px(8.)).child(div().flex_1().text_size(px(12.5)).text_color(c.ink3).child(t("The other version stays under Earlier versions.", "Bản còn lại vẫn nằm trong mục Bản trước đây."))).child(btn("keep-theirs", Look::Plain).child(t(format!("Keep {who}'s"), format!("Giữ bản của {who}"))).on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx))))
                        .child(btn("keep-mine", Look::Main).child(t("Keep mine", "Giữ bản của mình")).on_click(cx.listener(move |be, _, w, cx| { let s = act::describe(&be.e.store, id, &mine, v, true); be.quiet(s, w, cx); be.close_dialog(w, cx); }))))
            }
            Dialog::History { issue, list, at } => {
                let (id, at) = (*issue, *at);
                let body = match list {
                    None => div().p(px(20.)).text_color(c.ink3).child(t("One moment…", "Chờ một chút…")).into_any_element(),
                    Some(l) if l.is_empty() => div().px(px(20.)).pb(px(20.)).text_color(c.ink3).child(t("There are no earlier versions yet.", "Chưa có bản nào trước đây.")).into_any_element(),
                    Some(l) => {
                        let mut side = col().flex_none().w(px(210.)).gap(px(2.));
                        for (n, (when, u, _)) in l.iter().enumerate() { let u = u.and_then(|u| self.s().users.get(&u)); side = side.child(row().id(n).h(px(34.)).gap(px(8.)).px(px(9.)).rounded(px(8.)).cursor_pointer().when(n == at, |d| d.bg(c.bg3)).when(n != at, |d| d.hover(move |s| s.bg(c.bg2))).child(avatar(u.map(|u| &**u), 19.)).child(date::moment(*when)).on_click(cx.listener(move |be, _, _, cx| { if let Some(Dialog::History { at, .. }) = &mut be.dialog { *at = n; } cx.notify(); }))); }
                        let doc = l.get(at).map_or("", |x| x.2.as_str());
                        row().items_start().px(px(20.)).gap(px(14.)).child(div().id("hist").h(px(400.)).overflow_y_scroll().child(side)).child(div().id("hist-doc").flex_1().min_w_0().h(px(400.)).overflow_y_scroll().p(px(14.)).rounded(px(10.)).border_1().border_color(c.line).child(self.prose(doc, Prose { name: format!("h{at}"), size: 13.5, tick: None, find: None }, cx))).into_any_element()
                    }
                };
                let doc = list.as_ref().and_then(|l| l.get(at)).map(|x| x.2.clone());
                sheet().w(px(820.)).child(self.head(t("Earlier versions", "Bản trước đây"), cx)).child(body).when_some(doc.filter(|_| self.can()), |d, s| d.child(self.foot().child(btn("bring", Look::Main).child(t("Bring this one back", "Lấy lại bản này")).on_click(cx.listener(move |be, _, w, cx| { if be.s().pages.contains_key(&id) { let (mut p, _) = raftmates_core::pen::Pen::new(&be.e, id); p.write(&mut be.e, &s); } else { let v = be.s().descriptions.get(&id).map_or(0, |d| d.version); let x = act::describe(&be.e.store, id, &s, v, true); be.quiet(x, w, cx); } be.close_dialog(w, cx); be.say(t("Brought back", "Đã lấy lại bản này"), cx); })))))
            }
            Dialog::Form(f) => self.form(f, window, cx),
            Dialog::Finish { cycle, next, busy, error } => self.finish(*cycle, *next, *busy, error.clone(), cx),
            Dialog::Landed { done, total } => sheet().w(px(420.)).items_center().pt(px(24.)).child(raft::scene(raft::Scene::Island)).child(div().pt(px(8.)).font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(22.)).line_height(px(32.)).child(t("Land ahoy!", "Cập bến rồi!"))).child(div().pt(px(6.)).font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(34.)).line_height(px(44.)).text_color(c.water).child(format!("{done}/{total}")))
                .child(div().px(px(30.)).text_center().text_color(c.ink2).child(if done == total && *total > 0 { t("Everything on board made it.", "Mọi việc trên bè đều tới nơi.") } else { t("The rest is on its way with the next trip.", "Phần còn lại đi tiếp chuyến sau.") })).child(self.foot().w_full().justify_center().child(btn("nice", Look::Main).child(t("Nice", "Tuyệt")).on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx))))),
            Dialog::Import(i) => self.import(i, cx),
            Dialog::Poll(a) => sheet().w(px(470.)).max_h(relative(0.88)).child(self.head(t("New poll", "Tạo bình chọn"), cx)).child(div().id("poll-form").flex_1().min_h_0().overflow_y_scroll().child(self.asking(a, window, cx))).child(self.foot().child(self.no(t("Cancel", "Thôi"), cx)).child(btn("dlg-yes", Look::Main).child(t("Ask", "Gửi")).on_click(cx.listener(|be, _, w, cx| crate::chat::send_poll(be, w, cx))))),
            Dialog::Emoji(a) => sheet().w(px(520.)).child(self.head(t("Emoji of your own", "Emoji của nhóm mình"), cx)).child(self.adding(a, window, cx)),
        };
        let stays = matches!(d, Dialog::Conflict(_) | Dialog::Form(_) | Dialog::Poll(_) | Dialog::Emoji(_)) || matches!(d, Dialog::Import(i) if i.busy);
        Some(deferred(over("dialog", sheet, window, cx.listener(move |be, _: &MouseDownEvent, w, cx| if !stays { be.close_dialog(w, cx) }))).with_priority(3).into_any_element())
    }
    fn form(&self, f: &Form, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let mut b = col().px(px(20.)).pt(px(4.)).gap(px(14.));
        if !f.note.is_empty() { b = b.child(div().text_color(c.ink2).child(f.note.clone())); }
        for (n, i) in f.inputs.iter().enumerate() {
            let label = || div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(c.ink2).child(i.label.clone());
            let set = move |be: &mut Be, k: Of, cx: &mut Context<Be>| { if let Some(Dialog::Form(f)) = &mut be.dialog && let Some(i) = f.inputs.get_mut(n) { i.kind = k; f.error = None; } cx.notify(); };
            b = b.child(match &i.kind {
                Of::Text(e) => col().gap(px(5.)).child(label()).child(boxed(e, window, cx).when(e.read(cx).kind != Kind::Line && e.read(cx).kind != Kind::Secret, |d| d.min_h(px(84.)))).when(!i.hint.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(c.ink3).child(i.hint.clone()))),
                Of::Day(v, clear) => {
                    let (key, clear, v2) = (i.key, *clear, v.clone());
                    row().gap(px(10.)).child(div().flex_1().child(label())).child(btn(key, Look::Plain).relative().child(spot(key)).child(ic(Icon::CALENDAR_BLANK, 14.)).child(v.as_ref().map_or(t("Choose a day", "Chọn ngày").to_string(), |d| date::near(d, &date::today()))).on_click(cx.listener(move |be, _, w, cx| {
                        menu::day(be, Spot::Named(key.into()), v2.clone(), clear, move |be, d, _, cx| {
                            // Moving the first day keeps the length.
                            if let Some(Dialog::Form(f)) = &mut be.dialog && key == "startDate" && let Some(d) = &d { let old = f.inputs.iter().find_map(|i| match &i.kind { Of::Day(Some(o), _) if i.key == "startDate" => Some(o.clone()), _ => None }); if let Some(o) = old { for i in &mut f.inputs { if i.key == "endDate" && let Of::Day(Some(e), _) = &mut i.kind { *e = date::add(d, date::between(&o, e)); } } } }
                            set(be, Of::Day(d, clear), cx);
                        }, w, cx);
                    })))
                }
                Of::Color(v) => col().gap(px(7.)).child(label()).child(row().flex_wrap().gap(px(8.)).children(PALETTE.iter().map(|p| { let on = p == v; row().id(*p).justify_center().size(px(26.)).rounded_full().bg(hex(p)).text_color(white()).cursor_pointer().when(on, |d| d.border_2().border_color(c.ink)).when(on, |d| d.child(ic(Icon::CHECK_BOLD, 12.))).on_click(cx.listener(move |be, _, _, cx| set(be, Of::Color(p.to_string()), cx))) }))),
                Of::Emoji(v, l) => { let l = *l; let other = !l.contains(&v.as_str());
                    let more = row().id("icon-more").relative().justify_center().h(px(34.)).px(px(if other { 5. } else { 9. })).gap(px(5.)).rounded(px(9.)).cursor_pointer().text_color(c.ink3).hover(move |s| s.bg(c.bg3)).when(other, |d| d.bg(c.water_soft).border_1().border_color(c.water).child(crate::emoji::glyph(v, 22.)))
                        .child(spot("icon-more")).child(ic(Icon::SMILEY, 18.)).when(!other, |d| d.child(div().text_size(px(12.5)).child(t("More", "Chọn khác"))))
                        .on_click(cx.listener(move |be, _, w, cx| crate::emoji::open(be, Spot::Named("icon-more".into()), true, w, cx, move |be, p, _, cx| set(be, Of::Emoji(p.key(), l), cx))));
                    col().gap(px(7.)).child(label()).child(row().flex_wrap().gap(px(3.)).children(l.iter().map(|e| { let on = e == v; row().id(*e).justify_center().size(px(34.)).rounded(px(9.)).cursor_pointer().when(on, |d| d.bg(c.water_soft).border_1().border_color(c.water)).when(!on, |d| d.hover(move |s| s.bg(c.bg3))).child(emoji(e, 22.)).on_click(cx.listener(move |be, _, _, cx| set(be, Of::Emoji(e.to_string(), l), cx))) })).child(more)) }
                Of::Pick(v, l) => { let (key, now, l2) = (i.key, v.clone(), l.clone()); row().gap(px(10.)).child(div().flex_1().child(label())).child(btn(key, Look::Plain).relative().child(spot(key)).child(l.iter().find(|x| x.0 == *v).map_or(String::new(), |x| x.1.clone())).child(ic(Icon::CARET_DOWN, 11.)).on_click(cx.listener(move |be, _, w, cx| { let (l, now) = (l2.clone(), now.clone()); menu::open(be, Spot::Named(key.into()), (l.len() > 8).then_some(t("Search", "Tìm")), Rc::new(move |_, q| l.iter().filter(|x| q.is_empty() || text::score(&text::fold(&x.1), &text::fold(q)).is_some()).map(|(k, n)| { let (k2, l) = (k.clone(), l.clone()); item(menu::Sign::None, n.clone(), move |be, _, cx| set(be, Of::Pick(k2.clone(), l.clone()), cx)).on(*k == now) }).collect()), w, cx); }))) }
                Of::People(l) => {
                    let me = self.me();
                    let all = l.is_none();
                    let pill = |on: bool| row().flex_none().gap(px(6.)).h(px(30.)).pl(px(5.)).pr(px(10.)).rounded_full().border_1().border_color(if on { c.water } else { c.line }).bg(if on { c.water_soft } else { c.card }).cursor_pointer().hover(move |s| s.border_color(if on { c.water } else { c.line2 }));
                    let mut r = row().flex_wrap().gap(px(6.)).child(pill(all).id("who-all").pl(px(9.)).child(ic(Icon::USERS_THREE, 15.)).child(t("Everyone", "Cả nhóm")).on_click(cx.listener(move |be, _, _, cx| set(be, Of::People(None), cx))));
                    for u in query::people(self.s(), false).into_iter().filter(|u| Some(u.id) != me) {
                        let (id, on, l) = (u.id, l.as_ref().is_some_and(|l| l.contains(&u.id)), l.clone());
                        r = r.child(pill(on).id(crate::issues::id2("who", id)).child(avatar(Some(&u), 20.)).child(u.name.to_string()).on_click(cx.listener(move |be, _, _, cx| { let mut n = l.clone().unwrap_or_else(|| me.into_iter().collect()); if on { n.retain(|x| *x != id); } else { n.push(id); } set(be, Of::People(if n.iter().all(|x| Some(*x) == me) { None } else { Some(n) }), cx); })));
                    }
                    col().gap(px(7.)).child(label()).child(r).child(div().text_size(px(12.)).text_color(c.ink3).child(if all { t("Whoever joins the group later sees it, too.", "Người vào nhóm sau này cũng thấy.") } else { t("Nobody else sees that it exists.", "Người khác không biết là có nhóm chat này.") }))
                }
                Of::Switch(v) => { let v = *v; row().gap(px(10.)).child(div().flex_1().child(label())).child(toggle(i.key, v).on_click(cx.listener(move |be, _, _, cx| set(be, Of::Switch(!v), cx)))) }
            });
        }
        if let Some(e) = &f.error { b = b.child(row().gap(px(8.)).px(px(11.)).py(px(8.)).rounded(px(8.)).bg(c.bad_soft).text_color(c.bad).child(ic(Icon::WARNING_CIRCLE, 16.)).child(div().flex_1().min_w_0().child(e.clone()))); }
        sheet().w(px(480.)).max_h(relative(0.88)).child(self.head(&f.title, cx)).child(div().id("form").flex_1().min_h_0().overflow_y_scroll().child(b)).child(self.foot().child(self.no(t("Cancel", "Thôi"), cx)).child(btn("dlg-yes", Look::Main).when(f.busy, |d| d.opacity(0.6)).child(f.yes).on_click(cx.listener(|be, _, w, cx| submit(be, w, cx)))))
    }
    /// A picture as large as the window. The arrows walk through the others.
    fn picture(&self, list: Vec<Id>, at: usize, zoom: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = list[at.min(list.len() - 1)];
        let f = self.s().files.get(&id).cloned();
        let name = f.as_ref().map_or(String::new(), |f| f.name.to_string());
        let pic = media::full(id).or_else(|| media::inline(f.as_ref().and_then(|f| f.thumb_id).unwrap_or(id)));
        let v = window.viewport_size();
        let (w, h) = f.as_ref().map_or((800., 600.), |f| (f.width.unwrap_or(800.) as f32, f.height.unwrap_or(600.) as f32));
        let k = if zoom { 1. / window.scale_factor().max(1.) } else { ((f32::from(v.width) - 130.) / w).min((f32::from(v.height) - 110.) / h).min(1.) };
        let b = |n: &'static str, i: Icon, l: &'static str| row().id(n).justify_center().size(px(38.)).rounded(px(10.)).text_color(white()).bg(white().opacity(0.1)).cursor_pointer().hover(|s| s.bg(white().opacity(0.24))).child(ic(i, 18.)).tooltip(tip(l, ""));
        let many = list.len() > 1;
        let turn = |by: i32| cx.listener(move |be: &mut Be, _: &ClickEvent, _, cx: &mut Context<Be>| { cx.stop_propagation(); if let Some(Dialog::Picture { list, at, zoom }) = &mut be.dialog { *at = (*at as i32 + by).rem_euclid(list.len() as i32) as usize; *zoom = false; } cx.notify(); });
        let (prev, next) = (turn(-1), turn(1));
        div().id("picture").absolute().inset_0().occlude().bg(rgba(0x040a09ff).opacity(0.9)).font_family(SANS).text_color(white()).on_click(cx.listener(|be, _, w, cx| be.close_dialog(w, cx)))
            .child(div().id("pic-area").absolute().inset_0().overflow_scroll().flex().when(!zoom, |d| d.items_center().justify_center()).child(div().id("pic").flex_none().w(px(w * k)).h(px(h * k)).cursor_pointer().when_some(pic, |d, p| d.child(img(p).size_full().object_fit(ObjectFit::Contain))).on_click(cx.listener(|be, _, _, cx| { cx.stop_propagation(); if let Some(Dialog::Picture { zoom, .. }) = &mut be.dialog { *zoom = !*zoom; } cx.notify(); })).with_animation(("pic-in", at), anim(FAST), |d, x| d.opacity(out(x)))))
            .child(row().absolute().top(px(12.)).left(px(18.)).right(px(14.)).gap(px(8.)).child(line(name).flex_1().text_color(white().opacity(0.85))).when(many, |d| d.child(div().text_color(white().opacity(0.6)).child(format!("{}/{}", at + 1, list.len())))).child(b("pic-save", Icon::DOWNLOAD_SIMPLE, t("Save to Downloads", "Lưu vào Downloads")).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.save_file(id, w, cx); }))).child(b("pic-x", Icon::X, t("Close", "Đóng"))))
            .when(many, |d| d.child(div().absolute().left(px(14.)).top(relative(0.5)).child(b("pic-prev", Icon::CARET_LEFT, t("Previous", "Trước")).on_click(prev))).child(div().absolute().right(px(14.)).top(relative(0.5)).child(b("pic-next", Icon::CARET_RIGHT, t("Next", "Sau")).on_click(next))))
            .into_any_element()
    }
}
#[allow(unused)]
fn unused() { let _ = icon_item(Icon::X, "", |_, _, _| {}); }
