//! The frame of the window: sidebar, top bar, window buttons, banners, small messages and scroll bars.

use std::cell::RefCell;

use raftmates_core::{act, engine::Net, query, *};
use gpui::{prelude::*, *};
use serde_json::json;

use crate::{app::*, icons::Icon, menu::{self, Sign, Spot, head, icon_item}, raft, theme::*, ui::*};

thread_local! {
    static GRIP_FIRST: std::cell::Cell<Option<(std::time::Instant, Point<Pixels>)>> = const { std::cell::Cell::new(None) };
    static GRIP_MOVE: std::cell::Cell<Option<Point<Pixels>>> = const { std::cell::Cell::new(None) };
}
/// Navigation can replace a breadcrumb with empty titlebar space before a fast second click.
pub fn disarm_grip() { GRIP_FIRST.set(None); GRIP_MOVE.set(None); }
/// The root sees the first press before its children. Only a real drag-strip press may arm it.
pub fn grip_capture(e: &MouseDownEvent, _: &mut Window, _: &mut App) {
    if e.click_count == 1 || e.button != MouseButton::Left { disarm_grip(); }
}
pub fn grip_release(_: &MouseUpEvent, _: &mut Window, _: &mut App) { GRIP_MOVE.set(None); }
/// X11 can start a WM grab asynchronously after a simple click has already released.
/// Ask for a native move only on genuine held-pointer movement. Wayland uses the
/// existing mouse-press serial while the pointer is still held.
pub fn grip_move(e: &MouseMoveEvent, w: &mut Window, cx: &mut App) {
    if cfg!(windows) { return; }
    let Some(p) = GRIP_MOVE.get() else { return; };
    if e.pressed_button != Some(MouseButton::Left) { GRIP_MOVE.set(None); return; }
    if f32::from(p.x - e.position.x).abs() > 4.0 || f32::from(p.y - e.position.y).abs() > 4.0 {
        disarm_grip();
        #[cfg(test)]
        GRIP_PRESSES.set(GRIP_PRESSES.get() + 1);
        w.start_window_move();
        cx.stop_propagation();
    }
}

#[cfg(test)]
thread_local! { static GRIP_PRESSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
pub fn grip_presses() -> usize { GRIP_PRESSES.get() }

/// Only empty, non-interactive titlebar space may move or maximize the window.
/// On Windows its bounds are a non-client drag region. Never put links or fields inside.
pub fn grip(d: Div) -> Stateful<Div> {
    d.id("grip").when(cfg!(windows), |d| d.window_control_area(WindowControlArea::Drag))
        .on_mouse_down(MouseButton::Left, |e: &MouseDownEvent, w, cx| {
            if e.click_count == 1 {
                GRIP_FIRST.set(Some((std::time::Instant::now(), e.position)));
                if !cfg!(windows) { GRIP_MOVE.set(Some(e.position)); }
                #[cfg(test)]
                if cfg!(windows) { GRIP_PRESSES.set(GRIP_PRESSES.get() + 1); }
            } else if e.click_count == 2 && GRIP_FIRST.take().is_some_and(|(at, p)| {
                at.elapsed() < std::time::Duration::from_secs(1)
                    && f32::from(p.x - e.position.x).abs() <= 4.0
                    && f32::from(p.y - e.position.y).abs() <= 4.0
            }) {
                GRIP_MOVE.set(None);
                #[cfg(test)]
                GRIP_PRESSES.set(GRIP_PRESSES.get() + 1);
                if !cfg!(windows) { w.zoom_window(); }
                // Windows' valid non-client double-click falls through to DefWindowProc.
            } else {
                // A breadcrumb followed by newly exposed drag space is not a double-click
                // on the titlebar. Windows also dispatches this before DefWindowProc.
                disarm_grip();
                cx.stop_propagation();
            }
        })
        .when(!cfg!(windows), |d| d.on_mouse_down(MouseButton::Right, |e: &MouseDownEvent, w, _| { disarm_grip(); w.show_window_menu(e.position); }))
}
pub fn window_buttons(light: bool, window: &Window, cx: &mut Context<Be>) -> Option<Div> {
    if !cfg!(windows) && !matches!(window.window_decorations(), Decorations::Client { .. }) { return None; }
    let c = th();
    let ink = if light { c.side_ink } else { c.ink2 };
    let b = |id: &'static str, i: Icon, area: WindowControlArea, bad: bool| row().id(id).justify_center().w(px(40.)).h(px(32.)).rounded(px(7.)).text_color(ink).hover(move |s| if bad { s.bg(rgb(0xd13438)).text_color(white()) } else { s.bg(if light { c.side2 } else { c.bg3 }) }).child(ic(i, 13.)).when(cfg!(windows), |d| d.window_control_area(area));
    let act = |d: Stateful<Div>, f: fn(&mut Be, &mut Window, &mut Context<Be>), cx: &mut Context<Be>| if cfg!(windows) { d } else { d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(cx.listener(move |be, _, w, cx| f(be, w, cx))) };
    let big = window.is_maximized();
    Some(row().flex_none().child(act(b("win-min", Icon::MINUS, WindowControlArea::Min, false), |_, w, _| w.minimize_window(), cx)).child(act(b("win-max", if big { Icon::COPY_SIMPLE } else { Icon::SQUARE }, WindowControlArea::Max, false), |_, w, _| w.zoom_window(), cx)).child(act(b("win-close", Icon::X, WindowControlArea::Close, true), |be, w, cx| be.quit(w, cx), cx)))
}
/// Without a frame from the system, the edges of the window are ours too.
pub fn edges(window: &Window) -> Vec<Stateful<Div>> {
    if window.is_maximized() || matches!(window.window_decorations(), Decorations::Client { tiling } if tiling.is_tiled()) { return vec![]; }
    let e = |id: &'static str, edge: ResizeEdge, cur: CursorStyle| div().id(id).absolute().cursor(cur).on_mouse_down(MouseButton::Left, move |_, w, cx| { cx.stop_propagation(); w.start_window_resize(edge); });
    let (a, b) = (px(5.), px(13.));
    vec![
        e("e-t", ResizeEdge::Top, CursorStyle::ResizeUpDown).top_0().left_0().w_full().h(a), e("e-b", ResizeEdge::Bottom, CursorStyle::ResizeUpDown).bottom_0().left_0().w_full().h(a), e("e-l", ResizeEdge::Left, CursorStyle::ResizeLeftRight).top_0().left_0().h_full().w(a), e("e-r", ResizeEdge::Right, CursorStyle::ResizeLeftRight).top_0().right_0().h_full().w(a),
        e("e-tl", ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight).top_0().left_0().size(b), e("e-tr", ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft).top_0().right_0().size(b), e("e-bl", ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft).bottom_0().left_0().size(b), e("e-br", ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight).bottom_0().right_0().size(b),
    ]
}

thread_local! { static HOLD: RefCell<Option<(Point<Pixels>, f32)>> = const { RefCell::new(None) }; }
/// A scroll bar drawn over the right edge of a scrolling area, shown while the pointer is over the area.
pub fn bar_for(h: ScrollHandle) -> impl IntoElement { let (a, b) = (h.clone(), h.clone()); bar_of(move || f32::from(a.max_offset().y), move || -f32::from(b.offset().y), move |y| h.set_offset(point(h.offset().x, px(-y)))) }
/// The same for whatever else scrolls: how far it can go, how far it has gone, and what takes it there.
pub fn bar_of(most: impl Fn() -> f32 + 'static, at: impl Fn() -> f32 + 'static, go: impl Fn(f32) + 'static) -> impl IntoElement {
    let go = std::rc::Rc::new(go);
    let c = th();
    canvas(|b, w, _| w.insert_hitbox(b, HitboxBehavior::Normal), move |b, hit, w, _| {
        let (view, more) = (f32::from(b.size.height), most());
        if more < 1. || view < 40. { return; }
        let size_y = (view * view / (view + more)).max(32.);
        let run = view - size_y - 6.;
        let top = 3. + run * (at() / more).clamp(0., 1.);
        let mouse = w.mouse_position();
        let held = HOLD.with(|x| x.borrow().is_some_and(|x| x.0 == b.origin));
        let near = held || hit.is_hovered(w) && mouse.x > b.right() - px(16.);
        if !held && !hit.is_hovered(w) { return; }
        let wide = if near { 8. } else { 5. };
        let thumb = Bounds::new(point(b.right() - px(wide + 3.), b.top() + px(top)), size(px(wide), px(size_y)));
        w.paint_quad(fill(thumb, c.ink3.opacity(if held { 0.7 } else if near { 0.5 } else { 0.28 })).corner_radii(px(wide)));
        let grab = Bounds::new(point(b.right() - px(14.), b.top()), size(px(14.), b.size.height));
        let go2 = go.clone();
        w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| if phase == DispatchPhase::Capture && e.button == MouseButton::Left && grab.contains(&e.position) && hit.is_hovered(w) {
            let y = f32::from(e.position.y - b.top());
            let at = if y >= top && y <= top + size_y { y - top } else { size_y / 2. };
            HOLD.with(|x| *x.borrow_mut() = Some((b.origin, at)));
            go2(((y - at - 3.) / run).clamp(0., 1.) * more);
            cx.stop_propagation(); w.refresh();
        });
        
        if held {
            w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| if phase == DispatchPhase::Capture && let Some((_, at)) = HOLD.with(|x| *x.borrow()) { let y = f32::from(e.position.y - b.top()); go(((y - at - 3.) / run).clamp(0., 1.) * more); cx.stop_propagation(); w.refresh(); });
            w.on_mouse_event(move |_: &MouseUpEvent, phase, w, cx| if phase == DispatchPhase::Capture { HOLD.with(|x| *x.borrow_mut() = None); cx.stop_propagation(); w.refresh(); });
        }
    }).absolute().inset_0()
}
/// A page that scrolls as a whole.
pub fn scroller(name: &'static str, h: &ScrollHandle, inner: impl IntoElement) -> Div { div().flex_1().min_h_0().relative().child(div().id(name).size_full().overflow_y_scroll().track_scroll(h).child(inner)).child(bar_for(h.clone())) }

pub fn empty(s: raft::Scene, title: impl Into<SharedString>, words: impl Into<SharedString>) -> Div {
    let c = th();
    col().flex_1().items_center().justify_center().gap(px(8.)).p(px(30.)).child(raft::scene(s)).child(div().pt(px(6.)).font_family(SHOW).font_weight(FontWeight::BOLD).text_size(px(17.)).child(title.into())).child(div().pb(px(8.)).max_w(px(380.)).text_center().text_color(c.ink2).child(words.into()))
}

impl Be {
    pub fn shell(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.filled() && let Some(s) = self.stage(window, cx) { return div().size_full().child(s); }
        let c = th();
        let slim = self.prefs.slim;
        let page = match self.route {
            Route::Home => self.home(window, cx).into_any_element(), Route::Inbox => self.inbox(window, cx).into_any_element(),
            Route::All => self.all(window, cx).into_any_element(), Route::View(id) => self.saved(id, window, cx).into_any_element(), Route::Trash => self.trash_page(window, cx).into_any_element(),
            Route::Cycles => self.cycles(window, cx).into_any_element(), Route::Cycle(id) => self.cycle(id, window, cx).into_any_element(),
            Route::Projects => self.projects(window, cx).into_any_element(), Route::Project(id) => self.project(id, window, cx).into_any_element(),
            Route::Docs => self.docs(window, cx).into_any_element(), Route::Page(id) => self.paper(id, window, cx).into_any_element(), Route::Chat => self.chat(window, cx).into_any_element(), Route::Room(id) => self.room(id, window, cx).into_any_element(),
            Route::Issue(id) => self.issue(id, window, cx).into_any_element(), Route::Settings(tab) => self.settings_page(tab, window, cx).into_any_element(),
        };
        let key = SharedString::from(format!("page-{}-{:?}", self.space, self.route));
        row().items_stretch().size_full().when(!slim, |d| d.child(self.side(window, cx)))
            .child(col().flex_1().min_w_0().h_full().bg(c.bg).children(self.banner(cx)).child(col().flex_1().min_h_0().child(page).with_animation(key, anim(Duration::from_millis(170)), |d, x| d.opacity(0.25 + 0.75 * out(x)))))
    }
    /// The bar at the top of a page: what it is, and what can be done.
    pub fn top(&self, title: impl IntoElement, tools: impl IntoElement, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let ((b, f), wide) = (self.can_go(), self.prefs.wide);
        let arrow = |id: &'static str, i: Icon, on: bool, text: &'static str, k: &'static str| icon_btn(id, i, text, k).size(px(26.)).when(!on, |d| d.opacity(0.3));
        // Keep the interactive title and native drag region as siblings. A shrinkable title
        // cannot cover its neighbouring tools or drag strip when the window is narrow.
        let drag = grip(div().flex_1().min_w(px(14.)).h_full());
        #[cfg(test)]
        let drag = drag.relative().child(spot("top-drag"));
        row().flex_none().h(px(BAR)).pl(px(12.)).pr(px(6.)).gap(px(4.)).border_b_1().border_color(c.line)
            .when(self.prefs.slim, |d| d.child(icon_btn("side-on", Icon::SIDEBAR_SIMPLE, t("Show the sidebar", "Hiện thanh bên"), "[").on_click(cx.listener(|be, _, _, cx| { be.prefs.slim = false; be.save_prefs(); cx.notify(); }))))
            .child(arrow("nav-back", Icon::ARROW_LEFT, b, t("Back", "Quay lại"), "Alt ←").on_click(cx.listener(|be, _, w, cx| be.go_back(w, cx)))).child(arrow("nav-next", Icon::ARROW_RIGHT, f, t("Forward", "Tới"), "Alt →").on_click(cx.listener(|be, _, w, cx| be.go_ahead(w, cx))))
            .child(row().flex_1().min_w_0().h_full().pl(px(6.)).gap(px(4.)).font_weight(FontWeight::SEMIBOLD).text_size(px(14.))
                .child(row().min_w_0().overflow_hidden().child(title)).child(drag))
            .child(row().flex_none().gap(px(6.)).child(tools)).when(self.can_widen(), |d| d.child(icon_btn("wide", if wide { Icon::ARROWS_IN_LINE_HORIZONTAL } else { Icon::ARROWS_OUT_LINE_HORIZONTAL }, if wide { t("Narrow page", "Thu trang lại") } else { t("Wide page", "Trải rộng trang") }, "]").size(px(28.)).ml(px(4.)).on_click(cx.listener(|be, _, _, cx| be.widen(cx)))))
            .children(window_buttons(false, window, cx))
    }
    /// Lists and boards are always as wide as the window. The other pages have a width that reads well, unless they are asked to be wide.
    fn can_widen(&self) -> bool { matches!(self.route, Route::Home | Route::Inbox | Route::Cycles | Route::Trash | Route::Projects | Route::Project(_) | Route::Issue(_) | Route::Docs | Route::Chat | Route::Settings(_)) || matches!(self.route, Route::Page(_)) && self.paper.as_ref().is_none_or(|p| p.easel.is_none()) }
    pub fn widen(&mut self, cx: &mut Context<Self>) { if self.can_widen() { self.prefs.wide = !self.prefs.wide; self.save_prefs(); cx.notify(); } }
    /// The column a page stands in: `most` wide at most, or the whole window but for a margin.
    pub fn page_col(&self, most: f32) -> Div { let wide = self.prefs.wide; col().w_full().when(!wide, |d| d.max_w(px(most)).mx_auto()).px(px(if wide { 32. } else { 26. })) }
    fn side(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let news = crate::spaces::news(self, cx);
        let far = if self.calls.now.is_none() { crate::spaces::busy(self, cx).and_then(|o| o.update(cx, |o, cx| { let n = o.title(); o.side_panel_call(cx).map(|d| (n, d)) })) } else { None };
        let (s, me) = (self.s(), self.me());
        let today = date::today();
        let mine = s.issues.values().filter(|i| i.assignee_id == me && i.trashed_at.is_none() && s.kind_of(i).open()).count();
        let unread = s.notes.values().filter(|n| n.read_at.is_none() && Some(n.user_id) == me && (n.kind != NoteKind::Chat || s.rooms.contains_key(&n.issue_id))).count();
        let cur = query::current_cycle(s, &today);
        let on = |r: &Route| self.route == *r;
        let nav = |id: SharedString, sign: AnyElement, name: String, r: Route, on: bool, n: usize, key: &'static str, cx: &mut Context<Self>| {
            let tip_text = name.clone();
            row().id(id).flex_none().gap(px(10.)).h(px(31.)).px(px(9.)).rounded(px(8.)).cursor_pointer().text_color(if on { white() } else { c.side_ink.opacity(0.88) }).when(on, |d| d.bg(c.side3).font_weight(FontWeight::SEMIBOLD)).when(!on, |d| d.hover(move |s| s.bg(c.side2)))
                .child(sign).child(line(name).flex_1()).when(n > 0, |d| d.child(row().flex_none().justify_center().min_w(px(19.)).h(px(18.)).px(px(5.)).rounded_full().bg(if key == "G I" { c.hot } else { c.side3 }).text_color(if key == "G I" { c.on_hot } else { c.side_ink }).font_weight(FontWeight::BOLD).text_size(px(11.)).child(if n > 99 { "99+".into() } else { n.to_string() })))
                .when(!key.is_empty(), |d| d.tooltip(tip(tip_text, key))).on_click(cx.listener(move |be, _, w, cx| be.go(r.clone(), w, cx)))
        };
        let icon = |i: Icon| ic(i, 17.).into_any_element();
        let title = |s: &'static str| div().flex_none().px(px(9.)).pt(px(16.)).pb(px(5.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(c.side_dim).child(s);
        let mut l = col().px(px(10.)).pb(px(10.)).gap(px(1.));
        l = l.child(nav("n-home".into(), icon(Icon::HOUSE), t("My work", "Việc của mình").into(), Route::Home, on(&Route::Home), mine, "G M", cx)).child(nav("n-inbox".into(), icon(Icon::TRAY), t("Inbox", "Hộp thư").into(), Route::Inbox, on(&Route::Inbox), unread, "G I", cx)).child(nav("n-all".into(), icon(Icon::LIST_CHECKS), t("All issues", "Mọi issue").into(), Route::All, on(&Route::All), 0, "G A", cx))
            .child(nav("n-cycle".into(), icon(Icon::ARROWS_CLOCKWISE), cur.as_ref().map_or("Cycle".into(), |k| k.title()), cur.as_ref().map_or(Route::Cycles, |k| Route::Cycle(k.id)), matches!(self.route, Route::Cycles | Route::Cycle(_)), 0, "G C", cx)).child(nav("n-proj".into(), icon(Icon::FOLDER), t("Projects", "Project").into(), Route::Projects, on(&Route::Projects), 0, "G P", cx))
            .child(nav("n-docs".into(), icon(Icon::FILE_TEXT), t("Documents", "Tài liệu").into(), Route::Docs, matches!(self.route, Route::Docs | Route::Page(_)), 0, "G D", cx))
            .child(self.side_rooms(cx));
        let mut favs: Vec<_> = s.favorites.values().filter(|f| Some(f.user_id) == me).cloned().collect();
        favs.sort_by(|a, b| a.sort.cmp(&b.sort));
        let mut rows = vec![];
        for f in favs {
            let x = match f.kind {
                FavKind::Issue => s.issues.get(&f.target_id).filter(|i| i.trashed_at.is_none()).map(|i| (status_at(s, &i, 15.), i.title.to_string(), Route::Issue(i.id))),
                FavKind::Project => s.projects.get(&f.target_id).map(|p| (crate::emoji::glyph(&p.icon, 17.).into_any_element(), p.name.to_string(), Route::Project(p.id))),
                FavKind::Page => s.pages.get(&f.target_id).filter(|p| p.trashed_at.is_none()).map(|p| (if p.icon.is_empty() { icon(crate::doc::plain(p)) } else { crate::emoji::glyph(&p.icon, 17.) }, act::page_name(&p.title), Route::Page(p.id))),
                FavKind::View => s.views.get(&f.target_id).map(|v| (crate::emoji::glyph(&v.icon, 17.).into_any_element(), v.name.to_string(), Route::View(v.id))),
                FavKind::Cycle => s.cycles.get(&f.target_id).map(|k| (icon(Icon::ARROWS_CLOCKWISE), k.title(), Route::Cycle(k.id))),
            };
            if let Some((g, n, r)) = x { let o = on(&r); rows.push(nav(format!("f-{}", f.id).into(), g, n, r, o, 0, "", cx)); }
        }
        if !rows.is_empty() { l = l.child(title(t("Favourites", "Yêu thích"))).children(rows); }
        let views: Vec<_> = query::views(s).into_iter().filter(|v| v.shared || Some(v.owner_id) == me).collect();
        if !views.is_empty() { l = l.child(title(t("Views", "Bộ lọc đã lưu"))); for v in views { let r = Route::View(v.id); let o = on(&r); l = l.child(nav(format!("v-{}", v.id).into(), crate::emoji::glyph(&v.icon, 17.).into_any_element(), v.name.to_string(), r, o, 0, "", cx)); } }
        let ps: Vec<_> = query::projects(s).into_iter().filter(|p| p.archived_at.is_none() && !matches!(p.status, ProjectStatus::Done | ProjectStatus::Canceled)).collect();
        if !ps.is_empty() { l = l.child(title(t("Projects", "Project"))); for p in ps { let r = Route::Project(p.id); let o = on(&r); l = l.child(nav(format!("p-{}", p.id).into(), crate::emoji::glyph(&p.icon, 17.).into_any_element(), p.name.to_string(), r, o, 0, "", cx)); } }
        let dot_c = match self.e.net { Net::Online => rgb(0x4fd09a).into(), Net::Connecting => c.gold, _ => rgb(0xff8d85).into() };
        let user = s.my().cloned();
        let unsent = self.e.unsent();
        let state = if unsent > 0 && self.e.net != Net::Online { plural(unsent, "change waiting", "changes waiting", "thay đổi đang chờ gửi") } else if self.e.net == Net::Online { t("Connected", "Đã kết nối").into() } else { t("Not connected", "Chưa kết nối").into() };
        col().flex_none().w(px(SIDE)).h_full().bg(c.side).text_color(c.side_ink)
            .child(row().flex_none().h(px(BAR)).pl(px(10.)).pr(px(6.)).gap(px(2.))
                .child(row().id("ws").relative().min_w_0().gap(px(8.)).h(px(34.)).px(px(5.)).rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(c.side2)).child(spot("ws")).child(div().relative().flex_none().child(crate::spaces::sign(self.sid(), &self.title(), 24.)).when(news, |d| d.child(div().absolute().top(px(-3.)).right(px(-3.)).size(px(10.)).rounded_full().bg(c.hot).border_2().border_color(c.side)))).child(line(s.ws().map_or("Raftmates".into(), |w| w.name.to_string())).font_weight(FontWeight::BOLD).text_size(px(14.))).child(div().text_color(c.side_dim).child(ic(Icon::CARET_DOWN, 11.))).on_click(cx.listener(|be, _, w, cx| ws_menu(be, w, cx))))
                .child(grip(div().flex_1().h_full())).child(icon_btn("side-off", Icon::SIDEBAR_SIMPLE, t("Hide the sidebar", "Ẩn thanh bên"), "[").text_color(c.side_dim).hover(move |s| s.bg(c.side2).text_color(c.side_ink)).on_click(cx.listener(|be, _, _, cx| { be.prefs.slim = true; be.save_prefs(); cx.notify(); }))))
            .child(row().flex_none().px(px(10.)).pb(px(10.)).pt(px(2.)).gap(px(7.))
                .when(self.can(), |d| d.child(btn("new", Look::Main).flex_1().h(px(34.)).child(ic(Icon::PLUS_BOLD, 13.)).child(t("New issue", "Tạo issue")).tooltip(tip(t("New issue", "Tạo issue"), "C")).on_click(cx.listener(|be, _, w, cx| crate::create::open(be, json!({}), w, cx)))))
                .child(row().id("find").justify_center().h(px(34.)).when(self.can(), |d| d.w(px(36.))).when(!self.can(), |d| d.flex_1()).rounded(px(8.)).bg(c.side2).cursor_pointer().hover(move |s| s.bg(c.side3)).child(ic(Icon::MAGNIFYING_GLASS, 16.)).tooltip(tip(t("Search", "Tìm"), "Ctrl K")).on_click(cx.listener(|be, _, w, cx| menu::palette(be, w, cx)))))
            .child(scroller("side", &self.side_scroll, l))
            .children(self.side_panel_call(cx)).children(far.map(|(n, d)| d.child(line(t(format!("In {n}"), format!("Ở {n}"))).px(px(3.)).text_size(px(11.5)).text_color(c.side_dim))))
            .child(row().id("me").relative().flex_none().mx(px(10.)).mt(px(6.)).gap(px(9.)).h(px(38.)).px(px(8.)).rounded(px(8.)).cursor_pointer().hover(move |s| s.bg(c.side2)).when(matches!(self.route, Route::Settings(_)), |d| d.bg(c.side3)).child(avatar(user.as_ref(), 24.)).child(line(user.as_ref().map_or(String::new(), |u| u.name.to_string())).flex_1().font_weight(FontWeight::MEDIUM)).child(dot(dot_c, 8.)).tooltip(tip(state, "")).on_click(cx.listener(|be, _, w, cx| be.go(Route::Settings(Tab::Me), w, cx))))
            .child(div().flex_none().h(px(raft::TALL)))
    }
    fn banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        let bar = |bg: Hsla, ink: Hsla, i: Icon, words: String| row().flex_none().min_h(px(36.)).px(px(16.)).py(px(6.)).gap(px(9.)).bg(bg).text_color(ink).text_size(px(13.)).child(ic(i, 16.)).child(div().flex_1().min_w_0().child(words));
        let n = self.e.unsent();
        if self.e.outbox_paused() {
            let words = t(format!("Sync paused · {n} changes kept on this computer."), format!("Đồng bộ tạm dừng · {n} thay đổi vẫn được giữ trên máy."));
            return Some(bar(c.warn_soft, c.warn, Icon::CLOUD_SLASH, words).relative().child(spot("outbox-banner")).child(btn("retry-outbox", Look::Quiet).relative().child(spot("retry-outbox")).h(px(26.)).child(t("Retry sync", "Thử đồng bộ lại")).on_click(cx.listener(|be, _, _, cx| { be.e.retry_outbox(); cx.notify(); }))));
        }
        if self.e.net == Net::Quota { return Some(bar(c.warn_soft, c.warn, Icon::CLOUD_SLASH, t("Today's free limit is used up. You can keep working; changes are sent when it opens again at 7:00 AM Vietnam time.", "Hôm nay đã dùng hết mức miễn phí. Bạn cứ làm tiếp, thay đổi sẽ được gửi khi mở lại lúc 7 giờ sáng.").into())); }
        if self.e.net != Net::Online && self.down_since.is_some_and(|d| d.elapsed().as_millis() > if self.e.net == Net::Connecting { 6000 } else { 1200 }) {
            let words = if n > 0 { t(format!("No connection. {} kept on this computer and sent later.", plural(n, "change is", "changes are", "")), format!("Mất kết nối. {n} thay đổi đang được giữ trên máy và sẽ gửi sau.")) } else { t("No connection. You can keep working.", "Mất kết nối. Bạn cứ làm tiếp nhé.").into() };
            return Some(bar(c.bg3, c.ink2, Icon::CLOUD_SLASH, words).child(btn("retry", Look::Quiet).h(px(26.)).child(t("Try now", "Thử lại")).on_click(cx.listener(|be, _, _, cx| { be.e.wake(); cx.notify(); }))));
        }
        let x = self.newer.as_ref()?;
        let words = match &x.state { crate::system::Get::Idle => t(format!("Version {} is ready.", x.version), format!("Đã có bản {}.", x.version)), crate::system::Get::Busy(p) => t(format!("Downloading version {}… {p}%", x.version), format!("Đang tải bản {}… {p}%", x.version)), crate::system::Get::Bad(e) => e.clone() };
        Some(bar(c.water_soft, c.water, Icon::ARROWS_CLOCKWISE, words).when(!matches!(x.state, crate::system::Get::Busy(_)), |d| d.child(btn("update", Look::Main).h(px(26.)).child(if x.authenticated { t("Update and restart", "Cập nhật và mở lại") } else { t("Official download", "Tải bản chính thức") }).on_click(cx.listener(crate::system::update))).child(icon_btn("later", Icon::X, t("Later", "Để sau"), "").on_click(cx.listener(|be, _, _, cx| { be.newer = None; cx.notify(); })))))
    }
    pub fn waiting(&self, cx: &mut Context<Self>) -> Div {
        let c = th();
        let words = match self.e.net { Net::Quota => t("Today's free limit is used up. It opens again at 7:00 AM Vietnam time.", "Hôm nay đã dùng hết mức miễn phí. App sẽ mở lại lúc 7 giờ sáng."), Net::Offline => t("The group can't be reached. Trying again…", "Chưa kết nối được tới nhóm. Đang thử lại…"), _ => t("Fetching the group's work…", "Đang lấy dữ liệu của nhóm…") };
        col().size_full().items_center().justify_center().gap(px(10.)).child(raft::scene(raft::Scene::Calm)).child(div().text_color(c.ink2).child(words)).child(row().gap(px(8.)).child(btn("retry", Look::Plain).child(t("Try again", "Thử lại")).on_click(cx.listener(|be, _, _, _| be.e.wake()))).child(btn("out", Look::Quiet).child(t("Sign out", "Đăng xuất")).on_click(cx.listener(|be, _, w, cx| crate::settings::sign_out(be, w, cx)))))
    }
    pub fn toast_layer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = th();
        let mut l = col().absolute().right(px(18.)).bottom(px(if matches!(self.route, Route::Room(_)) { 116. } else { 18. })).gap(px(8.)).items_end();
        for x in &self.toasts {
            let id = x.id;
            let (bg, ink) = if x.bad { (c.bad, if c.dark { c.bg } else { white() }) } else if c.dark { (c.bg3, c.ink) } else { (c.ink, white()) };
            let (open, at, far) = (x.open, x.at, x.space.clone());
            l = l.child(row().id(("toast", id)).occlude().max_w(px(430.)).gap(px(10.)).pl(px(14.)).pr(px(8.)).min_h(px(40.)).py(px(7.)).rounded(px(11.)).bg(bg).text_color(ink).shadow_xl().text_size(px(13.))
                .child(div().min_w_0().child(x.text.clone()))
                .when(x.undo, |d| d.child(row().id("undo").flex_none().h(px(26.)).px(px(9.)).rounded(px(7.)).bg(ink.opacity(0.14)).cursor_pointer().font_weight(FontWeight::SEMIBOLD).hover(move |s| s.bg(ink.opacity(0.25))).child(t("Undo", "Hoàn tác")).on_click(cx.listener(|be, _, _, cx| be.undo(cx)))))
                .when_some(open, |d, i| d.child(row().id("open").flex_none().h(px(26.)).px(px(9.)).rounded(px(7.)).bg(ink.opacity(0.14)).cursor_pointer().font_weight(FontWeight::SEMIBOLD).hover(move |s| s.bg(ink.opacity(0.25))).child(t("Open", "Mở")).on_click(cx.listener(move |be, _, w, cx| { be.toasts.retain(|x| x.id != id); if let Some(s) = far.clone() { return crate::spaces::open_there(s, i, at, w, cx); } let r = be.place_of(i); be.go(r, w, cx); if let Some(c) = at { crate::issue::aim(be, c, cx); } }))))
                .child(row().id("x").flex_none().justify_center().size(px(24.)).rounded(px(6.)).cursor_pointer().opacity(0.6).hover(|s| s.opacity(1.)).child(ic(Icon::X, 12.)).on_click(cx.listener(move |be, _, _, cx| { be.toasts.retain(|x| x.id != id); cx.notify(); })))
                .with_animation(("toast-in", id), anim(SLOW), |d, x| d.opacity(out(x)).mb(px((back(x) - 1.) * 18.))));
        }
        deferred(l).with_priority(20)
    }
}
use std::time::Duration;
fn ws_menu(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let spaces = crate::spaces::items(be, cx);
    menu::open(be, Spot::Named("ws".into()), None, std::rc::Rc::new(move |be, _| {
        let go = |i: Icon, l: &str, r: Route| icon_item(i, l, move |be, w, cx| be.go(r.clone(), w, cx));
        let mut v = spaces.clone();
        v.push(go(Icon::GEAR_SIX, t("Settings", "Cài đặt"), Route::Settings(Tab::Me)).key("G S"));
        if be.admin() { v.push(go(Icon::USER_PLUS, t("Invite someone", "Mời bạn bè"), Route::Settings(Tab::People))); }
        v.push(go(Icon::TRASH, t("Trash", "Thùng rác"), Route::Trash).key("G T"));
        v.push(icon_item(Icon::KEYBOARD, t("Keyboard shortcuts", "Phím tắt"), |be, _, cx| be.show(crate::dialogs::Dialog::Keys, cx)).key("?"));
        v.push(head(""));
        v.extend(crate::spaces::makers());
        if be.e.phase == raftmates_core::engine::Phase::Ready && !be.home && be.space != raftmates_core::io::MAIN { v.push(icon_item(Icon::SIGN_OUT, t("Leave this space", "Rời không gian này"), crate::spaces::leave)); }
        v.push(head(""));
        v.push(icon_item(Icon::SIGN_OUT, t("Sign out", "Đăng xuất"), crate::settings::sign_out));
        v
    }), w, cx);
    let _ = (act::read_notes, Sign::None);
}
