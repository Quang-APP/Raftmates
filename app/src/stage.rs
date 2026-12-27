//! What the window shows of a call: the stage with its faces, screens and buttons, the panel at the foot of the sidebar, a ringing
//! call, a screen that goes along in a corner, and the settings for voice and camera. What happens there is in calls.rs.

use std::{hash::{Hash, Hasher}, rc::Rc, sync::Arc};

use raftmates_call::{call::Call, engine::Link, keys, voice::Filter, wire::Kind, yuv::Shown};
use raftmates_core::{chat, engine::Calling, *};
use gpui::{prelude::*, *};

use crate::{app::*, calls::{self, InCall, Mate, Pop, Sharing, View}, cues, dialogs::Dialog, icons::Icon, menu::Spot, issues::id2, settings::{cut, pair, part, sheet_of}, theme::*, ui::*};

// ---- films
/// A picture of the call in the form the window library wants.
struct Pic(Arc<Shown>);
impl Nv12 for Pic {
    fn size(&self) -> (u32, u32) { (self.0.w as u32, self.0.h as u32) }
    fn luma(&self) -> &[u8] { &self.0.y }
    fn chroma(&self) -> &[u8] { &self.0.uv }
}
/// Hands the graphics card the newest picture of somebody.
struct Eye { line: std::sync::Weak<Call>, leg: String, kind: Kind }
impl Reel for Eye { fn now(&self) -> Option<(u64, Arc<dyn Nv12>)> { let (n, p) = self.line.upgrade()?.picture(&self.leg, self.kind)?; Some((n, Arc::new(Pic(p)))) } }
#[derive(Clone, Copy, PartialEq)]
enum Fill { /** All of it, with bands beside it. */ Whole, /** No bands, but the edges may be cut. */ Cover }
fn film(n: &InCall, leg: &str, kind: Kind, how: Fill, round: f32) -> impl IntoElement {
    let (line, leg, mirror) = (Arc::downgrade(&n.line), leg.to_string(), kind == Kind::Camera && leg == n.leg);
    canvas(|_, _, _| (), move |b, _, w, _| {
        let Some((pw, ph)) = line.upgrade().and_then(|l| l.picture(&leg, kind)).map(|(_, p)| (p.w as f32, p.h as f32)) else { return };
        let (bw, bh) = (f32::from(b.size.width), f32::from(b.size.height));
        let k = if how == Fill::Whole { (bw / pw).min(bh / ph) } else { (bw / pw).max(bh / ph) };
        let at = Bounds::centered_at(b.center(), size(px(pw * k), px(ph * k)));
        let mut h = std::hash::DefaultHasher::new();
        (&leg, kind == Kind::Camera).hash(&mut h);
        let reel = Arc::new(Eye { line: line.clone(), leg: leg.clone(), kind });
        w.with_content_mask(Some(ContentMask { bounds: b, ..Default::default() }), |w| w.paint_film(at, Corners::all(px(round)), h.finish(), reel, mirror));
    }).size_full()
}

// ---- a slider
pub struct Pull { spot: SharedString, set: Rc<dyn Fn(&mut Be, f32, &mut Context<Be>)> }
pub fn pulled(be: &mut Be, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Be>) {
    let Some(p) = &be.pull else { return };
    if e.pressed_button != Some(MouseButton::Left) { be.pull = None; return cx.notify(); }
    if let Some(b) = spot_of(&p.spot) { let (set, x) = (p.set.clone(), (f32::from(e.position.x - b.left()) / f32::from(b.size.width)).clamp(0., 1.)); set(be, x, cx); }
}
/// `at` runs from 0 to 1; `middle` marks the place where nothing is changed.
fn slider(name: impl Into<SharedString>, at: f32, middle: Option<f32>, cx: &mut Context<Be>, set: impl Fn(&mut Be, f32, &mut Context<Be>) + 'static) -> Stateful<Div> {
    let (c, name) = (th(), name.into());
    let at = at.clamp(0., 1.);
    let (set, n2): (Rc<dyn Fn(&mut Be, f32, &mut Context<Be>)>, _) = (Rc::new(set), name.clone());
    div().id(name.clone()).relative().flex_1().min_w(px(90.)).h(px(20.)).cursor_pointer()
        .child(spot(name))
        .child(div().absolute().left_0().right_0().top(px(8.)).h(px(4.)).rounded_full().bg(c.line2))
        .child(div().absolute().left_0().w(relative(at)).top(px(8.)).h(px(4.)).rounded_full().bg(c.water))
        .when_some(middle, |d, m| d.child(div().absolute().left(relative(m)).top(px(5.)).w(px(2.)).h(px(10.)).rounded_full().bg(c.ink3.opacity(0.6))))
        .child(div().absolute().left(relative(at)).ml(px(-7.)).top(px(3.)).size(px(14.)).rounded_full().bg(white()).border_1().border_color(c.line2).shadow_sm())
        .on_mouse_down(MouseButton::Left, cx.listener(move |be, e: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            be.pull = Some(Pull { spot: n2.clone(), set: set.clone() });
            if let Some(b) = spot_of(&n2) { let s = set.clone(); s(be, (f32::from(e.position.x - b.left()) / f32::from(b.size.width)).clamp(0., 1.), cx); }
        }))
}

// ---- colours of the stage: dark in every theme, since pictures look best on it
fn night() -> Theme { of(LOOK.load(std::sync::atomic::Ordering::Relaxed), true) }
const GOOD: u32 = 0x4fd09a;
const RED: u32 = 0xe5484d;
fn long(from: i64) -> String { let s = ((date::now() - from) / 1000).max(0); if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }
fn first(u: &User) -> String { u.name.split_whitespace().next_back().unwrap_or(&u.name).to_string() }
fn signs(f: &str, size: f32) -> Div {
    row().flex_none().gap(px(4.)).when(f.contains('m'), |d| d.child(div().text_color(rgb(RED)).child(ic(Icon::MICROPHONE_SLASH_FILL, size)))).when(f.contains('d'), |d| d.child(div().text_color(rgb(RED)).child(ic(Icon::SPEAKER_SLASH_FILL, size))))
}
fn live_mark(size: f32) -> Div { row().flex_none().h(px(size * 1.7)).px(px(size * 0.6)).rounded(px(size * 0.45)).bg(rgb(RED)).text_color(white()).font_weight(FontWeight::BOLD).text_size(px(size)).line_height(px(size * 1.7)).child("LIVE") }

/// One thing on the stage: a person, or the screen of one.
#[derive(Clone)]
struct Tile { m: Mate, kind: Kind, me: bool }
impl Tile { fn key(&self) -> (String, Kind) { (self.m.leg.clone(), self.kind) } }

/// How many beside each other, so that each is as large as can be.
fn best(n: usize, w: f32, h: f32, gap: f32) -> (usize, f32) {
    (1..=n.max(1)).map(|c| { let r = n.div_ceil(c); let tw = ((w - gap * (c as f32 - 1.)) / c as f32).min((h - gap * (r as f32 - 1.)) / r as f32 * 16. / 9.); (c, tw) }).fold((1, 0.), |a, b| if b.1 > a.1 + 0.5 { b } else { a })
}

impl Be {
    /// Why somebody in my call still can't be heard, when it takes longer than it should.
    fn no_way(&self, n: &InCall) -> Option<String> {
        let long = n.mates.iter().any(|m| m.leg != n.leg && !n.links.get(&m.leg).is_some_and(Link::on) && n.waits.get(&m.leg).is_some_and(|t| t.elapsed().as_secs() >= 8));
        long.then(|| match self.e.pass {
            Some(true) => t("Still no connection to somebody. They may use an older Raftmates: once they update it and join again, the call goes through.", "Vẫn chưa nối được với một người. Có thể máy họ còn dùng bản Raftmates cũ: cập nhật rồi vào lại là gọi được."),
            Some(false) => t("These networks block direct connections, and today's free share for calls through the server is used up. It is back at 7:00 AM Vietnam time. Until then, try another network, such as a phone's.", "Hai mạng này chặn nối thẳng, mà lượt gọi miễn phí qua máy chủ hôm nay đã hết. 7 giờ sáng có lại, trong lúc chờ hãy thử mạng khác, ví dụ phát 4G từ điện thoại."),
            None => t("This network makes direct connections hard. If somebody stays silent, try another network, such as a phone's.", "Mạng này khó nối thẳng. Nếu có người mãi không nghe được, thử đổi mạng khác, ví dụ phát 4G từ điện thoại."),
        }.to_string())
    }
    /// The stage has the whole window.
    pub fn filled(&self) -> bool { self.calls.now.as_ref().is_some_and(|n| n.view == View::Full && self.route == Route::Room(n.room)) }

    pub fn stage(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let n = self.calls.now.as_ref()?;
        let me = self.me()?;
        let c = night();
        n.sizes.borrow_mut().clear();
        let mut tiles: Vec<Tile> = vec![];
        for m in n.everyone(me) {
            let mine = m.leg == n.leg;
            if m.has('s') || mine && n.share.0.is_some() { tiles.push(Tile { m: m.clone(), kind: Kind::Screen, me: mine }); }
            tiles.push(Tile { m, kind: Kind::Camera, me: mine });
        }
        // Screens stand first.
        tiles.sort_by_key(|t| t.kind != Kind::Screen);
        let full = n.view == View::Full;
        let view = window.viewport_size();
        let side = if full || self.prefs.slim { 0. } else { SIDE };
        let (w, h) = spot_of("stage-area").map_or((f32::from(view.width) - side - 32., f32::from(view.height) * 0.4), |b| (f32::from(b.size.width), f32::from(b.size.height)));
        let gap = 10.;
        let big = n.big.as_ref().and_then(|b| tiles.iter().find(|t| t.key() == *b).cloned());
        let idle = full && n.touched.elapsed().as_millis() > 2800 && self.calls.pop.is_none() && self.menus.is_empty() && self.picker.is_none();
        // Left alone, a screen that fills the window shows nothing but itself.
        if idle && let Some(b) = big.as_ref().filter(|b| b.kind == Kind::Screen && n.line.picture(&b.m.leg, b.kind).is_some()) {
            n.sizes.borrow_mut().insert(b.key(), f32::from(view.height) as u32);
            return Some(div().id("alone").relative().size_full().bg(black()).child(spot("stage")).on_mouse_move(cx.listener(|be, _, _, cx| { if let Some(n) = &mut be.calls.now { n.touched = std::time::Instant::now(); } cx.notify(); })).child(film(n, &b.m.leg, b.kind, Fill::Whole, 0.)));
        }
        let area = if let Some(b) = big {
            let rest: Vec<Tile> = tiles.iter().filter(|t| t.key() != b.key()).cloned().collect();
            let strip = if rest.is_empty() { 0. } else { (h * 0.2).clamp(64., 118.) };
            col().size_full().gap(px(gap)).child(div().flex_1().min_h_0().w_full().child(self.tile(&b, h - strip - gap, true, cx)))
                .when(strip > 0., |d| d.child(row().id("strip").flex_none().h(px(strip)).w_full().gap(px(gap)).justify_center().overflow_x_scroll().children(rest.iter().map(|t| div().flex_none().h_full().w(px(strip * 16. / 9.)).child(self.tile(t, strip, false, cx))))))
        } else {
            let (cols, tw) = best(tiles.len(), w, h, gap);
            let tw = tw.clamp(60., if tiles.len() == 1 { 560. } else { 1400. });
            let th_ = tw * 9. / 16.;
            col().size_full().justify_center().gap(px(gap)).children(tiles.chunks(cols).map(|r| row().justify_center().gap(px(gap)).children(r.iter().map(|t| div().flex_none().w(px(tw)).h(px(th_)).child(self.tile(t, th_, false, cx))))))
        };
        let room = self.s().rooms.get(&n.room).map_or(String::new(), |r| chat::title(self.s(), r));
        let head = row().flex_none().h(px(34.)).px(px(4.)).gap(px(8.)).text_size(px(13.)).text_color(c.ink2).child(div().text_color(rgb(GOOD)).child(ic(Icon::PHONE_CALL_FILL, 14.)))
            .child(line(room).font_weight(FontWeight::SEMIBOLD).text_color(c.ink)).child(div().flex_none().child(long(n.began))).child(div().flex_1())
            .when(!n.seen_by.is_empty(), |d| { let l: Vec<_> = n.seen_by.iter().filter_map(|l| self.s().users.get(&n.mate(l)?.u).cloned()).collect(); let names = l.iter().map(|u| u.name.to_string()).collect::<Vec<_>>().join(", "); d.child(row().id("seen-by").flex_none().gap(px(5.)).child(ic(Icon::EYE_FILL, 14.)).child(faces(&l, 18., 5)).tooltip(tip(t(format!("They see your screen: {names}"), format!("Đang xem màn hình của bạn: {names}")), ""))) });
        let trouble = [
            n.no_mic.as_deref().map(calls::no_mic),
            n.no_ear.as_ref().map(|_| t("No loudspeaker works on this computer, so you hear nothing.", "Máy này không phát được tiếng nên bạn sẽ không nghe thấy gì.").to_string()),
            self.no_way(n),
        ].into_iter().flatten().next();
        Some(col().id("stage").relative().size_full().bg(c.bg).text_color(c.ink).px(px(14.)).pb(px(12.)).pt(px(if full { 12. } else { 2. })).child(spot("stage"))
            .on_mouse_move(cx.listener(|be, _, _, cx| if let Some(n) = &mut be.calls.now && n.view == View::Full { if n.touched.elapsed().as_millis() > 2700 { cx.notify(); } n.touched = std::time::Instant::now(); }))
            .when(!idle, |d| d.child(head))
            .children(trouble.map(|w| row().flex_none().mb(px(8.)).gap(px(8.)).px(px(12.)).min_h(px(34.)).rounded(px(9.)).bg(c.warn_soft).text_color(c.warn).text_size(px(12.5)).child(ic(Icon::WARNING, 15.)).child(div().flex_1().min_w_0().child(w))))
            .child(div().relative().flex_1().min_h_0().child(spot("stage-area")).child(canvas(move |b, win, _| if (f32::from(b.size.width) - w).abs() > 1. || (f32::from(b.size.height) - h).abs() > 1. { win.request_animation_frame(); }, |_, _, _, _| {}).absolute().size_full()).child(area))
            .when(!idle, |d| d.child(self.buttons(n, cx))))
    }

    fn tile(&self, x: &Tile, high: f32, big: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = night();
        let Some(n) = &self.calls.now else { return div().id("none") };
        let (leg, kind, screen) = (x.m.leg.clone(), x.kind, x.kind == Kind::Screen);
        let u = self.s().users.get(&x.m.u).cloned();
        let name = u.as_ref().map_or(String::new(), |u| if x.me { t("You", "Bạn").to_string() } else { u.name.to_string() });
        let speaks = !screen && n.speaking.contains(&leg);
        let tiny = high < 130.;
        n.sizes.borrow_mut().insert(x.key(), high as u32);
        let id = SharedString::from(format!("tile-{leg}-{}", screen as u8));
        let link = n.links.get(&leg);
        let color = u.as_ref().map_or(c.water, |u| hex(&u.color));
        let deep = |l: f32| Hsla { s: color.s * 0.55, l, ..color };
        let shown = n.line.picture(&leg, kind).is_some();
        let mut d = div().id(id.clone()).group(id.clone()).relative().size_full().rounded(px(if tiny { 9. } else { 12. })).overflow_hidden().cursor_pointer();
        if screen {
            d = d.bg(black());
            if shown && (x.me || n.open.contains(&leg)) {
                d = d.child(film(n, &leg, kind, Fill::Whole, 0.));
            } else if x.me || n.open.contains(&leg) {
                d = d.child(col().size_full().items_center().justify_center().gap(px(8.)).text_color(c.ink2).text_size(px(12.5)).child(self.dots_now()).child(if x.me { t("Waiting for the first picture…", "Đang lấy hình màn hình…") } else { t("The picture is on its way…", "Đang nhận hình…") }));
            } else {
                let l2 = leg.clone();
                d = d.bg(linear_gradient(140., linear_color_stop(deep(0.24), 0.), linear_color_stop(deep(0.08), 1.)))
                    .child(col().size_full().items_center().justify_center().gap(px(if tiny { 5. } else if high < 200. { 8. } else { 12. })).when(!tiny && high < 200., |d| d.pb(px(18.))).when(!tiny, |d| d.when(high >= 200., |d| d.child(div().text_color(c.ink).child(ic(Icon::SCREENCAST_FILL, 30.)))).child(div().max_w_full().px(px(12.)).truncate().font_weight(FontWeight::SEMIBOLD).child(t(format!("{name} shares a screen"), format!("{name} đang share màn hình")))))
                        .child(btn(SharedString::from(format!("look-{leg}")), Look::Main).h(px(if tiny { 26. } else if high < 200. { 30. } else { 34. })).child(t("Watch", "Xem stream")).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); calls::open_screen(be, &l2, true, cx); }))));
            }
        } else if shown && (x.me && n.cam.1 || x.m.has('c')) {
            d = d.bg(deep(0.10)).child(film(n, &leg, kind, Fill::Cover, if tiny { 9. } else { 12. }));
        } else {
            let size = (high * 0.42).clamp(30., 132.);
            d = d.bg(linear_gradient(150., linear_color_stop(deep(0.27), 0.), linear_color_stop(deep(0.12), 1.)))
                .child(row().size_full().justify_center().child(div().relative().rounded_full().p(px(3.)).border_2().border_color(if speaks { rgb(GOOD).into() } else { transparent_black() }).child(face_of(u.as_deref(), size, 1.)).when(x.m.has('d'), |d| d.child(div().absolute().right_0().bottom_0().p(px(size * 0.05)).rounded_full().bg(deep(0.12)).text_color(rgb(RED)).child(ic(Icon::SPEAKER_SLASH_FILL, (size * 0.24).max(11.)))))));
        }
        let shade = || row().max_w_full().gap(px(6.)).h(px(if tiny { 20. } else { 26. })).px(px(if tiny { 6. } else { 9. })).rounded(px(7.)).bg(rgba(0x060d0cff).opacity(0.66)).text_color(white()).text_size(px(if tiny { 11. } else { 12.5 })).font_weight(FontWeight::MEDIUM);
        let state = match link {
            _ if x.me => None,
            Some(Link::Direct) => None,
            Some(Link::Through(v)) => Some((Icon::ARROWS_MERGE, t(format!("by way of {}", n.mate(v).and_then(|m| self.s().users.get(&m.u)).map_or("?".into(), |u| first(u))), format!("nối qua {}", n.mate(v).and_then(|m| self.s().users.get(&m.u)).map_or("?".into(), |u| first(u)))))),
            Some(Link::Server) => Some((Icon::ARROWS_MERGE, t("by way of the server", "nối qua máy chủ").to_string())),
            Some(Link::Lost) => Some((Icon::WIFI_SLASH, t("Connecting again…", "Đang nối lại…").to_string())),
            Some(Link::Finding) | None => Some((Icon::WIFI_HIGH, t("Connecting…", "Đang kết nối…").to_string())),
        };
        let dim = !x.me && matches!(link, None | Some(Link::Finding | Link::Lost));
        let shape = n.shapes.get(&x.key());
        let (l2, l3, l4, k2) = (leg.clone(), leg.clone(), leg.clone(), kind);
        let menu_at: SharedString = format!("more-{id}").into();
        let m2 = menu_at.clone();
        d.when(dim && !screen, |d| d.opacity(0.62))
            .child(div().absolute().inset_0().child(spot(if screen { format!("screen-{leg}") } else { format!("mate-{leg}") })))
            .child(row().absolute().left(px(if tiny { 5. } else { 9. })).bottom(px(if tiny { 5. } else { 9. })).right(px(if tiny { 5. } else { 9. })).gap(px(6.))
                .when(!(tiny && screen && !shown), |d| d.child(shade().when(screen, |d| d.child(ic(Icon::SCREENCAST, 13.))).child(line(name)).when(!screen && x.m.has('m'), |d| d.child(signs("m", 13.)))))
                .children(state.filter(|_| !screen).map(|(i, w)| shade().child(ic(i, 13.)).when(!tiny, |d| d.child(line(w))))))
            .when(screen && !tiny, |d| d.child(row().absolute().right(px(9.)).top(px(9.)).gap(px(6.))
                .when(shown && !x.me, |d| d.children(shape.map(|s| shade().child(format!("{}p", s.1))))).child(live_mark(11.))))
            .when(!screen && x.m.has('h'), |d| d.child(div().absolute().left(px(8.)).top(px(6.)).child(emoji("✋", if tiny { 20. } else { 30. }))))
            .when(speaks, |d| d.child(div().absolute().inset_0().rounded(px(if tiny { 9. } else { 12. })).border_2().border_color(rgb(GOOD))))
            .child(row().absolute().right(px(7.)).top(px(if screen && !tiny { 41. } else { 7. })).gap(px(4.)).opacity(0.).group_hover(id, |s| s.opacity(1.))
                .when(screen && !x.me && n.open.contains(&leg), |d| d.child(stage_btn(SharedString::from(format!("shut-{leg}")), Icon::X, t("Stop watching", "Thôi xem")).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); calls::open_screen(be, &l3, false, cx); }))))
                .when(!x.me, |d| d.child(stage_btn(menu_at.clone(), Icon::DOTS_THREE_BOLD, t("Volume and more", "Âm lượng và thêm")).child(spot(menu_at)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); calls::pop(be, Pop::Mate(l2.clone()), m2.clone(), w, cx); })))))
            .on_click(cx.listener(move |be, e: &ClickEvent, w, cx| {
                let Some(n) = &mut be.calls.now else { return };
                let shut = k2 == Kind::Screen && l4 != n.leg && !n.open.contains(&l4);
                if shut { return calls::open_screen(be, &l4, true, cx); }
                if e.click_count() == 2 { n.big = Some((l4.clone(), k2)); let v = if n.view == View::Full { View::Whole } else { View::Full }; return calls::set_view(be, v, w, cx); }
                let k = (l4.clone(), k2);
                n.big = if n.big.as_ref() == Some(&k) { None } else { Some(k) };
                cx.notify();
            }))
            .when(big && !screen, |d| d.max_w(px(high * 16. / 9.)).mx_auto())
    }
    fn dots_now(&self) -> Div { row().gap(px(4.)).children((0..3).map(|_| dot(night().ink3, 6.))) }

    fn buttons(&self, n: &InCall, cx: &mut Context<Self>) -> Div {
        let c = night();
        let share = n.share.0.is_some();
        let grid = n.big.is_none();
        let half = n.view == View::Half;
        let full = n.view == View::Full;
        // A round button with a small one on its shoulder for the devices.
        let caret = |id: &'static str, words: &'static str| row().id(id).justify_center().h(px(42.)).w(px(22.)).rounded_r(px(13.)).bg(c.bg3).text_color(c.ink2).cursor_pointer().hover(move |s| s.bg(c.line2)).child(spot(id)).child(ic(Icon::CARET_UP, 11.)).tooltip(tip(words, ""));
        let left = |d: Stateful<Div>| d.rounded_r(px(0.)).rounded_l(px(13.)).w(px(44.));
        row().flex_none().pt(px(11.)).gap(px(8.)).justify_center()
            .child(row().gap(px(1.)).child(left(big_btn("c-mic", if n.mute { Icon::MICROPHONE_SLASH_FILL } else { Icon::MICROPHONE_FILL }, if n.mute { t("Turn the microphone on", "Bật mic") } else { t("Turn the microphone off", "Tắt mic") }, "Ctrl ⇧ M", if n.mute { Tone::Off } else { Tone::Plain })).on_click(cx.listener(|be, _, _, cx| calls::mute(be, cx))))
                .child(caret("c-mic-more", t("Microphone and loudspeaker", "Chọn micro và loa")).on_click(cx.listener(|be, _, w, cx| calls::sound_menu(be, Spot::Named("c-mic-more".into()), w, cx)))))
            .child(big_btn("c-ear", if n.deaf { Icon::SPEAKER_SLASH_FILL } else { Icon::HEADPHONES }, if n.deaf { t("Listen again", "Bật loa") } else { t("Stop listening", "Tắt loa") }, "Ctrl ⇧ D", if n.deaf { Tone::Off } else { Tone::Plain }).on_click(cx.listener(|be, _, _, cx| calls::deafen(be, cx))))
            .child(row().gap(px(1.)).child(left(big_btn("c-cam", if n.cam.0 { Icon::VIDEO_CAMERA_FILL } else { Icon::VIDEO_CAMERA_SLASH }, if n.cam.0 { t("Turn the camera off", "Tắt camera") } else { t("Turn the camera on", "Bật camera") }, "Ctrl ⇧ V", if n.cam.0 { Tone::On } else { Tone::Plain })).on_click(cx.listener(|be, _, _, cx| calls::camera(be, cx))))
                .child(caret("c-cam-more", t("Choose the camera", "Chọn camera")).on_click(cx.listener(|be, _, w, cx| calls::camera_menu(be, Spot::Named("c-cam-more".into()), w, cx)))))
            .child(if share {
                row().gap(px(1.)).child(left(big_btn("c-share", if share { Icon::SCREENCAST_FILL } else { Icon::SCREENCAST }, if share { t("Stop sharing", "Dừng share") } else { t("Share an app or the screen", "Share app hoặc màn hình") }, "Ctrl ⇧ S", if share { Tone::On } else { Tone::Plain })).on_click(cx.listener(|be, _, w, cx| calls::share(be, w, cx)))).child(caret("c-share-more", t("Share another app or screen", "Đổi app hoặc màn hình khác")).on_click(cx.listener(|be, _, w, cx| calls::share_other(be, w, cx)))).into_any_element()
            } else { big_btn("c-share", if share { Icon::SCREENCAST_FILL } else { Icon::SCREENCAST }, if share { t("Stop sharing", "Dừng share") } else { t("Share an app or the screen", "Share app hoặc màn hình") }, "Ctrl ⇧ S", if share { Tone::On } else { Tone::Plain }).on_click(cx.listener(|be, _, w, cx| calls::share(be, w, cx))).into_any_element() })
            .child(big_btn("c-hand", if n.hand { Icon::HAND_PALM_FILL } else { Icon::HAND_PALM }, if n.hand { t("Lower the hand", "Hạ tay") } else { t("Raise a hand", "Giơ tay") }, "Ctrl ⇧ H", if n.hand { Tone::On } else { Tone::Plain }).on_click(cx.listener(|be, _, _, cx| calls::hand(be, cx))))
            .child(big_btn("c-react", Icon::SMILEY, t("Throw an emoji", "Thả emoji"), "", Tone::Plain).child(spot("c-react")).on_click(cx.listener(|be, _, w, cx| { calls::pop(be, Pop::React, "c-react".into(), w, cx); })))
            .child(big_btn("c-fun", Icon::MUSIC_NOTES, t("Fun sounds", "Tiếng vui"), "", Tone::Plain).child(spot("c-fun")).on_click(cx.listener(|be, _, w, cx| { calls::pop(be, Pop::Fun, "c-fun".into(), w, cx); })))
            .child(big_btn("c-out", Icon::PHONE_DISCONNECT_FILL, t("Leave", "Rời cuộc gọi"), "Ctrl ⇧ E", Tone::Out).w(px(58.)).on_click(cx.listener(|be, _, _, cx| calls::leave(be, false, cx))))
            .child(div().w(px(1.)).h(px(24.)).mx(px(3.)).bg(c.line2))
            .when(!grid, |d| d.child(big_btn("c-grid", Icon::SQUARES_FOUR, t("Everybody the same size", "Xem đều mọi người"), "", Tone::Quiet).on_click(cx.listener(|be, _, _, cx| { if let Some(n) = &mut be.calls.now { n.big = None; } cx.notify(); }))))
            .when(!full, |d| d.child(big_btn("c-whole", if half { Icon::ARROWS_OUT } else { Icon::CHAT_CIRCLE }, if half { t("Larger, without the chat", "Phóng to, ẩn chat") } else { t("Show the chat", "Hiện chat") }, "", Tone::Quiet).on_click(cx.listener(move |be, _, w, cx| calls::set_view(be, if half { View::Whole } else { View::Half }, w, cx)))))
            .child(big_btn("c-full", if full { Icon::CORNERS_IN } else { Icon::CORNERS_OUT }, if full { t("Leave full screen", "Thoát toàn màn hình") } else { t("Full screen", "Toàn màn hình") }, "F11", Tone::Quiet).on_click(cx.listener(move |be, _, w, cx| calls::set_view(be, if full { View::Whole } else { View::Full }, w, cx))))
    }

    // ---- what floats over the app
    pub fn call_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut l = div().absolute().inset_0();
        let mut any = false;
        if let Some(d) = self.ringing(cx).or_else(|| crate::spaces::busy(self, cx).and_then(|o| o.update(cx, |o, cx| o.ringing(cx)))) { l = l.child(d); any = true; }
        if let Some(f) = calls::floating(self) { l = l.child(self.corner(f, cx)); any = true; }
        if any { l = l.child(div()); }
        let pop = self.popped(window, cx);
        if !any && pop.is_none() { return None; }
        Some(deferred(l.children(pop)).with_priority(6).into_any_element())
    }
    fn ringing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = th();
        let r = self.calls.ring.as_ref()?;
        let u = self.s().users.get(&r.by)?.clone();
        let room = r.room;
        let round = |id: &'static str, i: Icon, bg: u32, words: &'static str, k: &'static str| row().id(id).justify_center().size(px(44.)).rounded_full().bg(rgb(bg)).text_color(white()).cursor_pointer().hover(|s| s.opacity(0.86)).child(ic(i, 20.)).tooltip(tip(words, k));
        Some(row().absolute().top(px(18.)).left_0().right_0().justify_center().child(sheet().w(px(372.)).p(px(16.)).child(row().gap(px(14.))
            .child(div().relative().flex_none().child(div().absolute().inset(px(-5.)).rounded_full().border_2().border_color(rgb(GOOD)).with_animation("ring", Animation::new(std::time::Duration::from_millis(1500)).repeat(), |d, x| d.opacity(1. - x).inset(px(-2. - 9. * x)))).child(avatar(Some(&u), 50.)))
            .child(col().flex_1().min_w_0().child(line(u.name.to_string()).font_weight(FontWeight::BOLD).text_size(px(15.))).child(div().text_size(px(12.5)).text_color(c.ink2).child(if self.front { t("is calling you…", "đang gọi cho bạn…").to_string() } else { t(format!("is calling you in {}…", self.title()), format!("đang gọi cho bạn ở {}…", self.title())) })))
            .child(round("ring-no", Icon::PHONE_X, RED, t("Not now", "Từ chối"), "Ctrl ⇧ ⌫").on_click(cx.listener(|be, _, _, cx| calls::refuse(be, cx))))
            .child(round("ring-yes", Icon::PHONE_CALL_FILL, 0x2fa36b, t("Answer", "Nghe"), "Ctrl ⇧ ↵").on_click(cx.listener(move |be, _, w, cx| calls::join(be, room, w, cx)))))
            .with_animation("ring-in", anim(SLOW), |d, x| d.opacity(out(x)).mt(px((1. - back(x)) * -26.)))).into_any_element())
    }
    /// The screen I was looking at goes along while I am elsewhere.
    fn corner(&self, (leg, kind): (String, Kind), cx: &mut Context<Self>) -> AnyElement {
        let Some(n) = &self.calls.now else { return div().into_any_element() };
        n.sizes.borrow_mut().insert((leg.clone(), kind), 200);
        let name = n.mate(&leg).and_then(|m| self.s().users.get(&m.u)).map_or(String::new(), |u| u.name.to_string());
        let (room, l2) = (n.room, leg.clone());
        let ratio = n.shapes.get(&(leg.clone(), kind)).map_or(16. / 9., |s| (s.0 as f32 / s.1 as f32).clamp(0.6, 2.4));
        div().id("corner").group("corner").absolute().right(px(18.)).bottom(px(18.)).w(px(336.)).h(px(336. / ratio)).rounded(px(12.)).overflow_hidden().bg(black()).shadow_xl().border_1().border_color(th().line2).cursor_pointer().occlude()
            .child(film(n, &leg, kind, Fill::Whole, 0.))
            .child(row().absolute().left(px(8.)).bottom(px(8.)).h(px(22.)).px(px(8.)).rounded(px(6.)).gap(px(6.)).bg(rgba(0x060d0cff).opacity(0.66)).text_color(white()).text_size(px(11.5)).child(live_mark(8.5)).child(name))
            .child(row().absolute().right(px(7.)).top(px(7.)).gap(px(4.)).opacity(0.).group_hover("corner", |s| s.opacity(1.)).child(stage_btn("corner-x", Icon::X, t("Stop watching", "Thôi xem")).on_click(cx.listener(move |be, _, _, cx| { cx.stop_propagation(); calls::open_screen(be, &l2, false, cx); }))))
            .on_click(cx.listener(move |be, _, w, cx| be.go(Route::Room(room), w, cx))).into_any_element()
    }
    fn popped(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        let (pop, at) = self.calls.pop.clone()?;
        let n = self.calls.now.as_ref()?;
        let body = match pop {
            Pop::React => {
                let mut l: Vec<String> = crate::emoji::recent(self).into_iter().filter(|k| crate::emoji::read_key(k).is_none_or(|i| self.s().emojis.contains_key(&i))).take(15).collect();
                for e in ["👏", "🤣", "💯", "👍", "😍", "😭", "🙏", "💀", "🤔", "👎", "🍿", "🚀", "🥳", "😎", "🐟"] { if l.len() < 15 && !l.iter().any(|x| x == e) { l.push(e.into()); } }
                let mut g = row().flex_wrap().w(px(8. * 40. + 14.)).p(px(7.)).children(l.into_iter().enumerate().map(|(i, k)| { let k2 = k.clone(); row().id(("thr", i)).justify_center().size(px(40.)).rounded(px(10.)).cursor_pointer().hover(move |s| s.bg(c.bg3)).active(|s| s.opacity(0.6)).child(crate::emoji::glyph(&k, 25.)).on_click(cx.listener(move |be, _, _, cx| calls::react(be, &k2, cx))) }));
                g = g.child(row().id("thr-all").justify_center().size(px(40.)).rounded(px(10.)).text_color(c.ink2).cursor_pointer().hover(move |s| s.bg(c.bg3)).child(ic(Icon::PLUS, 18.)).tooltip(tip(t("Any other", "Emoji khác"), "")).on_click(cx.listener(|be, _, w, cx| { be.calls.pop = None; crate::emoji::open(be, Spot::Named("c-react".into()), true, w, cx, |be, p, _, cx| { let k = p.key(); crate::emoji::used(be, k.clone()); calls::react(be, &k, cx); be.calls.pop = Some((Pop::React, "c-react".into())); }); })));
                sheet().child(g)
            }
            Pop::Fun => {
                let hush = self.prefs.voice.no_fun;
                sheet().w(px(398.)).child(row().px(px(14.)).pt(px(11.)).pb(px(7.)).child(div().flex_1().child(small_title(t("Everybody hears these", "Mọi người trong cuộc gọi cùng nghe")))).child(div().text_size(px(12.)).text_color(c.ink3).pr(px(8.)).child(t("I hear them", "Mình nghe"))).child(toggle("fun-on", !hush).on_click(cx.listener(move |be, _, _, cx| { be.prefs.voice.no_fun = !hush; be.save_prefs(); cx.notify(); }))))
                    .child(row().flex_wrap().gap(px(6.)).px(px(12.)).pb(px(12.)).children(cues::FUN.iter().map(|(k, e, en, vi)| { let k = *k; row().id(k).w(px(120.)).h(px(38.)).gap(px(7.)).px(px(8.)).rounded(px(9.)).bg(c.bg2).cursor_pointer().hover(move |s| s.bg(c.bg3)).active(|s| s.opacity(0.6)).child(emoji(e, 18.)).child(line(t(*en, *vi)).text_size(px(12.)).font_weight(FontWeight::MEDIUM)).on_click(cx.listener(move |be, _, _, cx| calls::play(be, k, cx))) })))
            }
            Pop::Mate(leg) => {
                let m = n.mate(&leg)?.clone();
                let u = self.s().users.get(&m.u)?.clone();
                let (v, tv) = self.prefs.voice.heard.get(&m.u).copied().unwrap_or((1., 1.));
                let (ms, loss, up, down) = n.health.get(&leg).copied().unwrap_or_default();
                let (id, l2, l3) = (m.u, leg.clone(), leg.clone());
                let one = |i: Icon, words: &'static str, name: &'static str, v: f32, cx: &mut Context<Self>, set: Box<dyn Fn(&mut Be, f32, &mut Context<Be>)>| col().px(px(14.)).py(px(8.)).gap(px(3.)).child(row().text_size(px(12.5)).child(div().flex_1().child(words)).child(div().text_color(c.ink3).child(format!("{}%", (v * 100.).round())))).child(row().gap(px(9.)).child(div().text_color(c.ink3).child(ic(if v == 0. { Icon::SPEAKER_SLASH } else { i }, 15.))).child(slider(name, v / 2., Some(0.5), cx, move |be, x, cx| set(be, if (x - 0.5).abs() < 0.025 { 1. } else { (x * 40.).round() / 20. }, cx))));
                let way = match n.links.get(&leg) { Some(Link::Direct) => t("Straight from machine to machine", "Nối thẳng máy với máy").to_string(), Some(Link::Through(x)) => { let w = n.mate(x).and_then(|m| self.s().users.get(&m.u)).map_or("?".into(), |u| u.name.to_string()); t(format!("By way of {w}'s computer"), format!("Đi vòng qua máy của {w}")) } Some(Link::Server) => t("By way of the group's server, locked end to end", "Đi vòng qua máy chủ của nhóm, vẫn mã hóa hai đầu").into(), _ => t("Not connected yet", "Chưa nối được").into() };
                sheet().w(px(268.)).pb(px(8.)).child(row().gap(px(10.)).p(px(14.)).pb(px(6.)).child(avatar(Some(&u), 34.)).child(col().flex_1().min_w_0().child(line(u.name.to_string()).font_weight(FontWeight::SEMIBOLD)).child(line(way).text_size(px(12.)).text_color(c.ink3))))
                    .child(one(Icon::SPEAKER_HIGH, t("Voice", "Giọng nói"), "vol-voice", v, cx, Box::new(move |be, x, cx| calls::volume(be, &l2, id, Some(x), None, cx))))
                    .when(m.has('s'), |d| d.child(one(Icon::SCREENCAST, t("Sound of the screen", "Tiếng của màn hình"), "vol-tv", tv, cx, Box::new(move |be, x, cx| calls::volume(be, &l3, id, None, Some(x), cx)))))
                    .when(ms > 0, |d| d.child(row().flex_wrap().gap_x(px(12.)).mx(px(14.)).mt(px(4.)).pt(px(8.)).border_t_1().border_color(c.line).text_size(px(12.)).text_color(c.ink3).child(format!("{ms} ms")).child(t(format!("{:.1}% lost", loss * 100.), format!("rớt {:.1}%", loss * 100.))).child(format!("↑ {}", speed(up))).child(format!("↓ {}", speed(down)))))
            }
        };
        let b = spot_of(&at).unwrap_or_else(|| Bounds::new(window.mouse_position(), size(px(0.), px(0.))));
        let shut = div().id("pop-shut").absolute().inset_0().occlude().on_mouse_down(MouseButton::Left, cx.listener(|be, _, w, cx| { cx.stop_propagation(); calls::unpop(be, w, cx); }));
        let up = b.top() > window.viewport_size().height / 2.;
        let place = if up { anchored().position(point(b.center().x - px(130.), b.top() - px(8.))).anchor(Anchor::BottomLeft) } else { anchored().position(point(b.left() - px(220.), b.bottom() + px(6.))).anchor(Anchor::TopLeft) };
        Some(div().absolute().inset_0().child(shut).child(place.snap_to_window_with_margin(px(8.)).child(body.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).with_animation(SharedString::from(format!("pop-{at}")), anim(FAST), |d, x| d.opacity(out(x))))))
    }

    // ---- in the sidebar and in a room
    /// Those who sit in the call of a room, under its name in the sidebar.
    pub fn side_call(&self, room: Id, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        let k = calls::of_room(self, room)?;
        let n = self.calls.now.as_ref().filter(|n| n.room == room);
        Some(col().pl(px(47.)).pr(px(6.)).pb(px(4.)).gap(px(1.)).children(calls::people(self, k).into_iter().map(|(u, s)| {
            let speaks = n.is_some_and(|n| n.speaking.contains(&s.leg));
            let f = n.filter(|n| n.leg == s.leg).map_or(s.f.clone(), |n| n.everyone(u.id).into_iter().find(|m| m.leg == s.leg).map_or(s.f.clone(), |m| m.f));
            row().id(SharedString::from(format!("sc-{}", s.leg))).h(px(26.)).px(px(5.)).gap(px(7.)).rounded(px(7.)).cursor_pointer().text_size(px(12.5)).text_color(if speaks { white() } else { c.side_ink.opacity(0.78) }).hover(move |s| s.bg(c.side2))
                .child(div().flex_none().rounded_full().border_2().border_color(if speaks { rgb(GOOD).into() } else { transparent_black() }).child(avatar(Some(&u), 18.))).child(line(u.name.to_string()).flex_1())
                .when(f.contains('h'), |d| d.child(emoji("✋", 13.))).when(f.contains('c'), |d| d.child(ic(Icon::VIDEO_CAMERA_FILL, 12.))).child(signs(&f, 12.)).when(f.contains('s'), |d| d.child(live_mark(8.)))
                .on_click(cx.listener(move |be, _, w, cx| be.go(Route::Room(room), w, cx)))
        })))
    }
    /// My call at the foot of the sidebar, in reach from everywhere.
    pub fn side_panel_call(&self, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        let n = self.calls.now.as_ref()?;
        let title = self.s().rooms.get(&n.room).map_or(String::new(), |r| chat::title(self.s(), r));
        let room = n.room;
        let worst = n.health.iter().filter(|h| n.mate(h.0).is_some()).map(|h| (h.1.0, h.1.1)).max_by_key(|h| h.0 + (h.1 * 3000.) as u32);
        let bad = n.mates.iter().any(|m| m.leg != n.leg && matches!(n.links.get(&m.leg), None | Some(Link::Finding | Link::Lost)));
        let (ink, words): (Hsla, String) = if bad { (c.gold, t("Connecting…", "Đang kết nối…").into()) } else { let slow = worst.is_some_and(|w| w.0 > 220 || w.1 > 0.06); (if slow { c.gold } else { rgb(GOOD).into() }, t("Voice connected", "Đang trong cuộc gọi").into()) };
        let hint = worst.map_or(String::new(), |(ms, loss)| t(format!("{ms} ms there and back, {:.1}% lost", loss * 100.), format!("Đi về {ms} ms, rớt {:.1}% gói", loss * 100.)));
        let b = |id: &'static str, i: Icon, words: &'static str, k: &'static str, on: bool, red: bool| row().id(id).flex_1().justify_center().h(px(30.)).rounded(px(8.)).bg(c.side2).text_color(if red { rgb(0xff8d85).into() } else if on { rgb(GOOD).into() } else { c.side_ink }).cursor_pointer().hover(move |s| s.bg(c.side3)).child(ic(i, 16.)).tooltip(tip(words, k));
        let share = n.share.0.is_some();
        Some(col().flex_none().mx(px(10.)).mt(px(8.)).p(px(8.)).gap(px(7.)).rounded(px(11.)).bg(c.side3.opacity(0.45))
            .child(row().gap(px(8.)).child(row().id("sp-to").flex_1().min_w_0().gap(px(8.)).cursor_pointer().child(div().text_color(ink).child(ic(Icon::CELL_SIGNAL_FULL, 16.))).child(col().flex_1().min_w_0().line_height(px(16.)).child(line(words).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(ink)).child(line(format!("{title} · {}", long(n.began))).text_size(px(11.5)).text_color(c.side_dim))).when(!hint.is_empty(), |d| d.tooltip(tip(hint, ""))).on_click(cx.listener(move |be, _, w, cx| { crate::spaces::come(be, w, cx); be.go(Route::Room(room), w, cx) })))
                .child(row().id("sp-out").flex_none().justify_center().size(px(30.)).rounded(px(8.)).text_color(rgb(0xff8d85)).cursor_pointer().hover(move |s| s.bg(rgb(RED)).text_color(white())).child(ic(Icon::PHONE_DISCONNECT_FILL, 17.)).tooltip(tip(t("Leave", "Rời cuộc gọi"), "Ctrl ⇧ E")).on_click(cx.listener(|be, _, _, cx| calls::leave(be, false, cx)))))
            .child(row().gap(px(5.)).child(b("sp-mic", if n.mute { Icon::MICROPHONE_SLASH } else { Icon::MICROPHONE }, if n.mute { t("Turn the microphone on", "Bật mic") } else { t("Turn the microphone off", "Tắt mic") }, "Ctrl ⇧ M", false, n.mute).on_click(cx.listener(|be, _, _, cx| calls::mute(be, cx))))
                .child(b("sp-ear", if n.deaf { Icon::SPEAKER_SLASH } else { Icon::HEADPHONES }, if n.deaf { t("Listen again", "Bật loa") } else { t("Stop listening", "Tắt loa") }, "Ctrl ⇧ D", false, n.deaf).on_click(cx.listener(|be, _, _, cx| calls::deafen(be, cx))))
                .child(b("sp-cam", if n.cam.0 { Icon::VIDEO_CAMERA_FILL } else { Icon::VIDEO_CAMERA }, "Camera", "Ctrl ⇧ V", n.cam.0, false).on_click(cx.listener(|be, _, _, cx| calls::camera(be, cx))))
                .child(b("sp-share", Icon::SCREENCAST, if share { t("Stop sharing", "Dừng share") } else { t("Share an app or the screen", "Share app hoặc màn hình") }, "Ctrl ⇧ S", share, false).on_click(cx.listener(|be, _, w, cx| calls::share(be, w, cx))))))
    }
    /// Above the talk of a room: others are calling here.
    pub fn call_bar(&self, room: Id, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        let k: &Calling = calls::of_room(self, room)?;
        if self.calls.now.as_ref().is_some_and(|n| n.room == room) { return None; }
        let l: Vec<Arc<User>> = calls::people(self, k).into_iter().map(|p| p.0).collect();
        if l.is_empty() { return None; }
        let names = match &l[..] { [a] => first(a), [a, b] => t(format!("{} and {}", first(a), first(b)), format!("{} và {}", first(a), first(b))), _ => t(format!("{}, {} and {} more", first(&l[0]), first(&l[1]), l.len() - 2), format!("{}, {} và {} người nữa", first(&l[0]), first(&l[1]), l.len() - 2)) };
        let live = k.who.iter().any(|w| w.f.contains('s'));
        Some(row().flex_none().mx(px(16.)).mt(px(10.)).h(px(46.)).pl(px(12.)).pr(px(7.)).gap(px(11.)).rounded(px(12.)).bg(Hsla::from(rgb(0x2fa36b)).opacity(if c.dark { 0.17 } else { 0.12 })).child(div().text_color(rgb(0x2fa36b)).child(ic(Icon::PHONE_CALL_FILL, 17.))).child(faces(&l, 24., 5))
            .child(line(t(format!("{names} in a call"), format!("{names} đang gọi"))).font_weight(FontWeight::SEMIBOLD)).child(div().flex_none().text_color(c.ink3).text_size(px(12.5)).child(long(k.at))).when(live, |d| d.child(live_mark(9.))).child(div().flex_1())
            .child(row().id("bar-join").flex_none().h(px(32.)).px(px(15.)).gap(px(7.)).rounded(px(9.)).bg(rgb(0x2fa36b)).text_color(white()).font_weight(FontWeight::SEMIBOLD).cursor_pointer().hover(|s| s.opacity(0.88)).child(t("Join", "Vào gọi")).on_click(cx.listener(move |be, _, w, cx| calls::join(be, room, w, cx)))))
    }
    /// The button in the head of a room.
    pub fn call_button(&self, r: &Room, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !calls::may_call(self, r) || self.calls.now.as_ref().is_some_and(|n| n.room == r.id) { return None; }
        let id = r.id;
        Some(icon_btn("t-call", Icon::PHONE, if calls::of_room(self, id).is_some() { t("Join the call", "Vào cuộc gọi") } else { t("Call", "Gọi thoại, video") }, "").when(calls::of_room(self, id).is_some(), |d| d.text_color(rgb(0x2fa36b))).on_click(cx.listener(move |be, _, w, cx| calls::join(be, id, w, cx))))
    }
    /// What a call left in the talk of its room.
    pub fn call_line(&self, m: &Message, l: &CallLog, cx: &mut Context<Self>) -> Div {
        let c = th();
        let who: Vec<Arc<User>> = l.who.iter().filter_map(|u| self.s().users.get(u).cloned()).collect();
        let s = (l.end - l.at) / 1000;
        let took = if s >= 3600 { t(format!("{} h {} min", s / 3600, s / 60 % 60), format!("{} giờ {} phút", s / 3600, s / 60 % 60)) } else if s >= 60 { t(format!("{} min", s / 60), format!("{} phút", s / 60)) } else { t(format!("{s} s"), format!("{s} giây")) };
        let mine = m.user_id == self.me();
        let (title, words) = if l.missed { (if mine { t("Nobody answered", "Không ai nghe máy") } else { t("Missed call", "Cuộc gọi nhỡ") }, date::clock(l.at)) } else { (t("Call", "Cuộc gọi"), took) };
        let room = m.room_id;
        row().self_start().max_w_full().gap(px(12.)).my(px(3.)).pl(px(12.)).pr(px(8.)).h(px(52.)).rounded(px(12.)).border_1().border_color(c.line).bg(c.card)
            .child(row().flex_none().justify_center().size(px(32.)).rounded_full().bg(if l.missed { c.bad_soft } else { c.water_soft }).text_color(if l.missed { c.bad } else { c.water }).child(ic(if l.missed { Icon::PHONE_X } else { Icon::PHONE }, 16.)))
            .child(col().min_w_0().line_height(px(18.)).child(line(title).font_weight(FontWeight::SEMIBOLD)).child(line(words).text_size(px(12.5)).text_color(c.ink3)))
            .when(!l.missed, |d| { let names = who.iter().map(|u| u.name.to_string()).collect::<Vec<_>>().join(", "); d.child(div().id(id2("cw", m.id)).pl(px(6.)).child(faces(&who, 22., 6)).tooltip(tip(names, ""))) })
            .child(btn(id2("again", m.id), Look::Quiet).h(px(30.)).ml(px(4.)).child(t("Call", "Gọi lại")).on_click(cx.listener(move |be, _, w, cx| calls::join(be, room, w, cx))))
    }

    // ---- choosing what to share
    pub fn sharing(&self, s: &Sharing, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use raftmates_call::screen::What;
        let c = th();
        let v = &self.prefs.voice;
        let mut screens = 0;
        let mut cards = |what: What| s.list.iter().filter(|x| x.src.what == what).map(|x| {
            let (src, on) = (&x.src, s.at.as_deref() == Some(&x.src.id));
            if what == What::Screen { screens += 1; }
            let (id, id3) = (src.id.clone(), src.id.clone());
            let sign = if what == What::Screen { Icon::MONITOR } else { Icon::APP_WINDOW };
            let (name, more) = match (src.asks(), what) {
                (true, What::Window) => (t("One app", "Một app").to_string(), t("Your system then shows the open apps to choose from", "Hệ thống sẽ hiện các app đang mở để bạn chọn").to_string()),
                (true, _) => (t("The whole screen", "Cả màn hình").to_string(), t("Everything on it can be seen", "Mọi thứ trên màn hình đều thấy được").to_string()),
                (_, What::Screen) => (t(format!("Screen {screens}"), format!("Màn hình {screens}")), format!("{} × {}", src.w, src.h)),
                _ if src.app.is_empty() || src.app == src.name => (src.name.clone(), String::new()),
                _ => (src.app.clone(), src.name.clone()),
            };
            let words = col().flex_1().min_w_0().child(line(name).text_size(px(12.5)).line_height(px(17.)).font_weight(FontWeight::MEDIUM)).when(!more.is_empty(), |d| d.child(if src.asks() { div().text_size(px(12.)).line_height(px(17.)).text_color(c.ink3).child(more) } else { line(more).text_size(px(11.5)).line_height(px(16.)).text_color(c.ink3) }));
            col().id(SharedString::from(format!("src-{}", src.id))).w(px(if src.asks() { 330. } else { 241. })).gap(px(8.)).p(px(7.)).rounded(px(12.)).border_2().border_color(if on { c.hot } else { transparent_black() }).bg(c.bg2).cursor_pointer().when(!on, |d| d.hover(move |s| s.bg(c.bg3)))
                .when(!src.asks(), |d| d.child(row().justify_center().h(px(126.)).w_full().rounded(px(7.)).overflow_hidden().bg(black()).map(|d| match &x.pic { Some(i) => d.child(img(i.clone()).size_full().object_fit(ObjectFit::Contain)), None => d.text_color(rgb(0x6d8580)).child(ic(sign, 26.)) })))
                .child(row().gap(px(8.)).px(px(3.)).pb(px(2.)).h(px(if src.asks() { 62. } else { 34. })).child(match &x.badge { Some(i) => img(i.clone()).flex_none().size(px(20.)).into_any_element(), None => div().flex_none().text_color(c.ink2).child(ic(sign, if src.asks() { 28. } else { 18. })).into_any_element() }).child(words))
                .on_click(cx.listener(move |be, e: &ClickEvent, w, cx| { if let Some(Dialog::Share(s)) = &mut be.dialog { s.at = Some(id.clone()); } if e.click_count() == 2 { share_now(be, w, cx); } cx.notify(); })).when(on, |d| d.child(spot(format!("src-{id3}"))))
        }).collect::<Vec<_>>();
        let (apps, whole) = (cards(What::Window), cards(What::Screen));
        let ask = s.list.iter().any(|x| x.src.asks());
        let other = self.calls.now.as_ref().is_some_and(|n| n.share.0.is_some());
        let head = self.head(if other { t("Share something else", "Đổi app hoặc màn hình đang share") } else { t("Share an app or the screen", "Share app hoặc màn hình") }, cx);
        let foot = self.foot().child(self.no(t("Cancel", "Thôi"), cx));
        let part = |l: &'static str, n: Vec<Stateful<Div>>| col().gap(px(8.)).child(small_title(l)).child(row().items_start().flex_wrap().gap(px(10.)).children(n));
        let body = if s.list.is_empty() { row().justify_center().h(px(190.)).child(self.dots_now()).into_any_element() }
            else if ask { row().items_start().flex_wrap().gap(px(10.)).children(apps).children(whole).into_any_element() }
            else { col().gap(px(16.)).child(if apps.is_empty() { col().gap(px(6.)).child(small_title(t("Open apps", "App đang mở"))).child(div().text_size(px(12.5)).text_color(c.ink3).child(t("No open window was found. A window that is minimized shows up once it is opened.", "Không thấy cửa sổ nào đang mở. App đang thu nhỏ thì mở ra là hiện ở đây."))) } else { part(t("Open apps", "App đang mở"), apps) }).when(!whole.is_empty(), |d| d.child(part(t("Whole screen", "Cả màn hình"), whole))).into_any_element() };
        let set = |f: fn(&mut calls::Voice, usize), n: usize| cx.listener(move |be: &mut Be, _: &ClickEvent, _: &mut Window, cx: &mut Context<Be>| { f(&mut be.prefs.voice, n); be.save_prefs(); cx.notify(); });
        let kind = segment("sh-kind").child(segment_item("sharp", !v.smooth).child(ic(Icon::TEXT_T, 13.)).child(t("Sharp text", "Chữ rõ nét")).on_click(set(|v, _| { v.smooth = false; }, 0))).child(segment_item("smooth", v.smooth).child(ic(Icon::PLAY, 13.)).child(t("Smooth motion", "Mượt, cho game và phim")).on_click(set(|v, _| { v.smooth = true; if v.fps < 30 { v.fps = 30; } }, 0)));
        let height = segment("sh-high").children([(720usize, "720p"), (1080, "1080p"), (1440, "1440p"), (0, t("As it is", "Nguyên gốc"))].map(|(n, l)| segment_item(("sh", n), v.height == n).child(l).on_click(set(|v, n| v.height = n, n))));
        let fps = segment("sh-fps").children([15usize, 30, 60].map(|n| segment_item(("fps", n), v.fps as usize == n).child(n.to_string()).on_click(set(|v, n| v.fps = n as u32, n))));
        let sound = v.sound;
        let alone = s.chosen().is_some_and(|x| x.what == What::Window && x.pid.is_some());
        let tall = f32::from(window.viewport_size().height);
        sheet().w(px(806f32.min(f32::from(window.viewport_size().width) - 40.))).max_h(px(tall * 0.88)).child(head)
            .child(div().id("srcs").flex_1().min_h(px(100.)).overflow_y_scroll().px(px(20.)).child(body))
            .child(col().px(px(20.)).pt(px(14.)).gap(px(10.)).child(row().flex_wrap().gap(px(10.)).child(kind).child(height).child(row().gap(px(7.)).child(fps).child(div().text_size(px(12.)).text_color(c.ink3).child(t("pictures a second", "hình mỗi giây")))))
                .child(row().gap(px(10.)).child(toggle("sh-sound", sound).on_click(cx.listener(move |be, _, _, cx| { be.prefs.voice.sound = !sound; be.save_prefs(); cx.notify(); }))).child(div().child(if alone { t("With the sound of this app", "Kèm tiếng của app này") } else { t("With the sound of this computer", "Kèm tiếng của máy") })).child(div().text_size(px(12.)).text_color(c.ink3).child(if alone { t("Other apps and the call stay out", "Không lẫn tiếng app khác hay cuộc gọi") } else { t("The voices of the call stay out", "Không lẫn tiếng người trong cuộc gọi") }))))
            .child(foot.child(btn("sh-go", Look::Main).child(ic(Icon::SCREENCAST_FILL, 15.)).child(t("Share", "Bắt đầu share")).on_click(cx.listener(|be, _, w, cx| share_now(be, w, cx)))))
    }

    // ---- settings
    pub fn set_voice(&self, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let c = th();
        let v = &self.prefs.voice;
        let o = &v.o;
        let name = |id: &str, l: Option<&Vec<raftmates_call::device::Device>>| if l.is_none() { "…".to_string() } else if id.is_empty() { t("What the system uses", "Theo hệ thống").to_string() } else { l.and_then(|l| l.iter().find(|d| d.id == id)).map_or_else(|| t("Not plugged in now", "Hiện chưa cắm").into(), |d| d.name.clone()) };
        let dv = self.calls.devices.as_ref();
        let pick = |id: &'static str, words: String, cx: &mut Context<Self>, cam: bool| chip(id, true).max_w(px(320.)).h(px(30.)).child(spot(id)).child(line(words)).child(ic(Icon::CARET_DOWN, 11.)).on_click(cx.listener(move |be, _, w, cx| if cam { calls::camera_menu(be, Spot::Named(id.into()), w, cx) } else { calls::sound_menu(be, Spot::Named(id.into()), w, cx) }));
        let per = |x: f32| div().flex_none().w(px(42.)).text_right().text_size(px(12.5)).text_color(c.ink3).child(format!("{}%", (x * 100.).round()));
        let devices = sheet_of()
            .child(cut(0).child(pair(t("Microphone", "Micro"), "")).child(pick("v-in", name(&o.input, dv.map(|d| &d.0)), cx, false)))
            .child(cut(1).child(pair(t("How loud I speak", "Độ lớn giọng mình"), "")).child(row().w(px(260.)).gap(px(8.)).child(slider("v-gain", o.mic.gain / 2., Some(0.5), cx, |be, x, cx| { be.prefs.voice.o.mic.gain = (x * 40.).round() / 20.; calls::apply(be, cx); })).child(per(o.mic.gain))))
            .child(cut(2).child(pair(t("Loudspeaker or headphones", "Loa hoặc tai nghe"), t("With headphones nobody hears themselves", "Đeo tai nghe thì không ai bị vọng tiếng"))).child(pick("v-out", name(&o.output, dv.map(|d| &d.1)), cx, false)))
            .child(cut(3).child(pair(t("How loud I hear the others", "Độ lớn mọi người"), "")).child(row().w(px(260.)).gap(px(8.)).child(slider("v-vol", o.volume / 2., Some(0.5), cx, |be, x, cx| { be.prefs.voice.o.volume = (x * 40.).round() / 20.; calls::apply(be, cx); })).child(per(o.volume))))
            .child(cut(4).child(pair("Camera", "")).child(pick("v-cam", dv.map_or("…".into(), |d| if o.camera.is_empty() { d.2.first().map_or_else(|| t("No camera was found", "Không tìm thấy camera").into(), |x| x.name.clone()) } else { name(&o.camera, Some(&d.2)) }), cx, true)));
        // The microphone, tried out: a bar as loud as I am, green while it would be sent.
        let run = self.calls.trial.as_ref();
        let (loud, sent) = run.map_or((0., false), |x| x.level);
        let bar = div().relative().flex_1().h(px(9.)).rounded_full().bg(c.bg3).overflow_hidden().child(div().h_full().w(relative((loud * 2.2).clamp(0., 1.))).rounded_full().bg(if sent { rgb(GOOD).into() } else { c.gold }));
        let back = run.is_some_and(|x| x.back);
        let test = col().gap(px(9.)).child(row().gap(px(10.)).child(btn("v-try", if run.is_some() { Look::Plain } else { Look::Main }).child(ic(if run.is_some() { Icon::STOP } else { Icon::MICROPHONE }, 14.)).child(if run.is_some() { t("Stop", "Dừng") } else { t("Try it", "Thử mic") }).on_click(cx.listener(|be, _, w, cx| if be.calls.trial.is_some() { calls::stop_trial(be); cx.notify(); } else { calls::trial(be, false, w, cx) }))).child(bar)
                .child(row().gap(px(7.)).child(toggle("v-back", back).on_click(cx.listener(move |be, _, w, cx| calls::trial(be, !back, w, cx)))).child(div().text_size(px(12.5)).text_color(c.ink2).child(t("Hear myself", "Nghe lại giọng mình")))))
            .children(run.and_then(|x| x.it.as_ref().err()).map(|e| div().text_color(c.bad).child(calls::no_mic(e))))
            .child(div().text_size(px(12.5)).text_color(c.ink3).child(t("Green is sent to the others. Yellow is taken for noise and stays here.", "Màu xanh là đang gửi đi. Màu vàng là tiếng ồn, không gửi.")));
        let mic = o.mic;
        let filter = segment("v-filter").children([(Filter::Off, t("None", "Tắt")), (Filter::Normal, t("Normal", "Vừa")), (Filter::Strong, t("Strong", "Mạnh"))].into_iter().enumerate().map(|(i, (f, l))| segment_item(("vf", i), mic.filter == f).child(l).on_click(cx.listener(move |be, _, _, cx| { be.prefs.voice.o.mic.filter = f; calls::apply(be, cx); }))));
        let way = segment("v-way").child(segment_item("v-open", !mic.push).child(t("When I speak", "Khi mình nói")).on_click(cx.listener(|be, _, _, cx| { be.prefs.voice.o.mic.push = false; calls::apply(be, cx); }))).child(segment_item("v-push", mic.push).child(t("While a key is held", "Khi giữ phím")).on_click(cx.listener(|be, _, _, cx| { be.prefs.voice.o.mic.push = true; calls::apply(be, cx); })));
        let hidden = calls::hidden_keys();
        let key_name = |k: &str| match k { "ctrl-right" => t("Right Ctrl", "Ctrl phải").to_string(), "alt-right" => t("Right Alt", "Alt phải").into(), "capslock" => "Caps Lock".into(), "`" => "` ~".into(), k => k.to_uppercase() };
        let mut n = 0;
        let mut next = || { n += 1; n - 1 };
        let mut speech = sheet_of().child(cut(next()).child(pair(t("The microphone is open", "Mở mic"), "")).child(way));
        if mic.push {
            let l = keys::KEYS.iter().filter(|k| !hidden || !k.0.contains("right") && k.0 != "capslock").map(|k| { let k = k.0; segment_item(SharedString::from(format!("pk-{k}")), v.key == k).child(key_name(k)).on_click(cx.listener(move |be, _, _, cx| { be.prefs.voice.key = k.into(); calls::apply(be, cx); })) }).collect::<Vec<_>>();
            speech = speech.child(cut(next()).child(pair(t("The key", "Phím"), if hidden { t("Under Wayland it only works while this window is in front", "Trên Wayland chỉ có tác dụng khi cửa sổ này ở trước") } else { t("Works in games and other programs too", "Dùng được cả khi đang ở game hay app khác") })).child(segment("v-key").children(l)));
        } else {
            let auto = mic.gate.is_none();
            speech = speech.child(cut(next()).child(pair(t("Notices by itself when I speak", "Tự nhận biết khi mình nói"), if auto { t("Learns how loud your room is", "Tự học theo độ ồn trong phòng") } else { t("Speech starts at the loudness set here", "Chỉ gửi khi to hơn mức này") })).when_some(mic.gate, |d, g| d.child(row().w(px(200.)).gap(px(8.)).child(slider("v-gate", (g + 70.) / 60., None, cx, |be, x, cx| { be.prefs.voice.o.mic.gate = Some((x * 60. - 70.).round()); calls::apply(be, cx); })).child(div().flex_none().w(px(46.)).text_size(px(12.)).text_color(c.ink3).child(format!("{g:.0} dB"))))).child(toggle("v-auto", auto).on_click(cx.listener(move |be, _, _, cx| { be.prefs.voice.o.mic.gate = if auto { Some(-45.) } else { None }; calls::apply(be, cx); }))));
        }
        let flip = |id: &'static str, on: bool, f: fn(&mut calls::Voice), cx: &mut Context<Self>| toggle(id, on).on_click(cx.listener(move |be, _, _, cx| { f(&mut be.prefs.voice); calls::apply(be, cx); }));
        speech = speech.child(cut(next()).child(pair(t("Take out noise", "Lọc ồn"), t("Keyboard, fan, street", "Tiếng gõ phím, quạt, xe cộ"))).child(filter))
            .child(cut(next()).child(pair(t("Take out echo", "Chống vọng"), t("Needed with loudspeakers", "Cần khi dùng loa ngoài"))).child(flip("v-echo", mic.echo, |v| v.o.mic.echo = !v.o.mic.echo, cx)))
            .child(cut(next()).child(pair(t("Even loudness", "Tự cân âm lượng"), t("Whispering and shouting come out alike", "Nói nhỏ hay to đều ra vừa nghe"))).child(flip("v-level", mic.level, |v| v.o.mic.level = !v.o.mic.level, cx)));
        let more = sheet_of().child(cut(0).child(pair(t("Signs of the call", "Âm báo cuộc gọi"), t("Somebody comes, goes, or shows a screen", "Khi có người vào, ra hoặc share màn hình"))).child(flip("v-signs", !v.no_signs, |v| v.no_signs = !v.no_signs, cx)))
            .child(cut(1).child(pair(t("Fun sounds of the others", "Tiếng vui của mọi người"), "")).child(flip("v-fun", !v.no_fun, |v| v.no_fun = !v.no_fun, cx)));
        div().child(part(t("Devices", "Thiết bị"), t("Voices and pictures go straight from computer to computer, encrypted.", "Tiếng và hình đi thẳng từ máy này sang máy kia, có mã hóa."), None).child(devices)).child(part(t("Try the microphone", "Thử micro"), "", None).child(test)).child(part(t("My voice", "Giọng của mình"), "", None).child(speech)).child(part(t("What I hear", "Mình nghe gì"), "", None).child(more))
    }
}
fn speed(kb: u32) -> String { if kb >= 1000 { format!("{:.1} Mbps", kb as f32 / 1000.) } else { format!("{kb} kbps") } }

#[derive(Clone, Copy, PartialEq)]
enum Tone { Plain, /** It runs. */ On, /** Switched off. */ Off, Quiet, Out }
fn big_btn(id: &'static str, i: Icon, words: &'static str, key: &'static str, tone: Tone) -> Stateful<Div> {
    let c = night();
    let (bg, over, ink): (Hsla, Hsla, Hsla) = match tone { Tone::Plain => (c.bg3, c.line2, c.ink), Tone::On => (white(), rgb(0xdfe9e7).into(), rgb(0x10201d).into()), Tone::Off => (rgb(0x4a2024).into(), rgb(0x5c282d).into(), rgb(0xff8d85).into()), Tone::Quiet => (transparent_black(), c.bg3, c.ink2), Tone::Out => (rgb(RED).into(), rgb(0xf0585d).into(), white()) };
    row().id(id).relative().flex_none().justify_center().h(px(42.)).w(px(46.)).rounded(px(13.)).bg(bg).text_color(ink).cursor_pointer().hover(move |s| s.bg(over)).active(|s| s.opacity(0.75)).child(ic(i, 20.)).tooltip(tip(words, key))
}
fn stage_btn(id: impl Into<ElementId>, i: Icon, words: &'static str) -> Stateful<Div> {
    row().id(id).relative().flex_none().justify_center().size(px(26.)).rounded(px(7.)).bg(rgba(0x060d0cff).opacity(0.7)).text_color(white()).cursor_pointer().hover(|s| s.bg(rgba(0x2a3a37ff))).child(ic(i, 14.)).tooltip(tip(words, ""))
}
pub fn share_now(be: &mut Be, w: &mut Window, cx: &mut Context<Be>) {
    let Some(Dialog::Share(s)) = &be.dialog else { return };
    let Some(x) = s.chosen().cloned() else { return };
    be.close_dialog(w, cx);
    calls::start_share(be, &x, cx);
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    #[test]
    fn faces_are_as_large_as_can_be() {
        use super::best;
        assert_eq!(best(1, 1200., 600., 10.).0, 1);
        assert_eq!(best(2, 1200., 600., 10.).0, 2);
        assert_eq!(best(4, 1200., 700., 10.).0, 2);
        assert_eq!(best(5, 1600., 500., 10.).0, 5.min(3));
        assert_eq!(best(3, 400., 900., 10.).0, 1);
        for n in 1..13 { for (w, h) in [(1200., 300.), (700., 700.), (2000., 1000.)] { let (c, tw) = best(n, w, h, 10.); assert!(tw > 0. && c as f32 * tw + (c as f32 - 1.) * 10. <= w + 1. && n.div_ceil(c) as f32 * (tw * 9. / 16. + 10.) <= h + 11.); } }
    }
}
