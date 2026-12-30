//! The whole window, driven by keys and clicks as a person would, with the real layout and fonts but no screen.
//! It opens on made-up data (sample.json) and never touches the network.
use core::prelude::v1::test;
use std::{sync::Arc, time::Duration};
use serde_json::json;

use raftmates_core::{chat as talks, engine::{Engine, Phase}, store::{Cache, Store}, *};
use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollWheelEvent, TestAppContext, TestDispatcher, VisualTestContext, point, px, size};

use crate::{app::{Be, Prefs, Route, Mooring, Shell, Tab}, field::{Field, Kind}};

type Cx = &'static mut VisualTestContext;
fn context(seed: u64) -> &'static mut TestAppContext {
    let text = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new_with_deferred_system_fonts("Be Sans"));
    Box::leak(Box::new(TestAppContext::build_with_text_system(TestDispatcher::new(seed), None, text)))
}
fn open(seed: u64) -> (Entity<Be>, Cx) { open_with(seed, true) }
fn open_with(seed: u64, signed_in: bool) -> (Entity<Be>, Cx) {
    let cx = context(seed);
    cx.update(|cx| { cx.text_system().add_fonts(crate::fonts()).unwrap(); });
    let dir = std::env::temp_dir().join(format!("raftmates-ui-{}", Id::new()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = dir.clone();
    crate::spaces::begin(&dir, &Prefs::default());
    let (mut e, rx) = Engine::open(dir);
    e.alone = true;
    if signed_in {
        let c: Cache = serde_json::from_str(include_str!("sample.json")).unwrap();
        e.store = Store::from_cache(c, vec![]);
        e.phase = Phase::Ready;
    }
    let (shell, cx) = cx.add_window_view(move |w, cx| {
        let be = gpui::AppContext::new(cx, |cx| Be::new(e, rx, { let mut p = Prefs { theme: 1, ..Prefs::default() }; (p.voice.o.input, p.voice.o.output) = (raftmates_call::call::NOTHING.into(), raftmates_call::call::NOTHING.into()); p }, Mooring { space: String::new(), home: true, front: true }, w, cx));
        crate::set_be(be.downgrade());
        Shell::new(be, root, None, w, cx)
    });
    cx.simulate_resize(size(px(1280.), px(820.)));
    let be = cx.update(|_, cx| shell.read(cx).be.clone());
    (be, cx)
}
/// Lets everything that was started come to rest, animations included.
fn rest(cx: Cx) -> Cx { cx.run_until_parked(); cx.executor().advance_clock(Duration::from_millis(400)); cx.run_until_parked(); cx }
/// Draws as many pictures as a screen does in a little over a second.
fn frames(cx: Cx) -> Cx { for _ in 0..90 { cx.update(|w, cx| { w.simulate_next_frame(cx); }); cx.run_until_parked(); } cx }
fn keys(cx: Cx, k: &str) -> Cx { cx.simulate_keystrokes(k); rest(cx) }
fn write(cx: Cx, s: &str) -> Cx { cx.simulate_input(s); rest(cx) }
fn go(be: &Entity<Be>, cx: Cx, r: Route) -> Cx { be.update_in(cx, |be, w, cx| be.go(r, w, cx)); rest(cx) }
fn see<R>(be: &Entity<Be>, cx: &mut VisualTestContext, f: impl FnOnce(&Be) -> R) -> R { be.read_with(cx, |be, _| f(be)) }
fn named(be: &Entity<Be>, cx: &mut VisualTestContext, title: &str) -> Arc<Issue> { see(be, cx, |be| be.s().issues.values().find(|i| &*i.title == title).cloned()).unwrap_or_else(|| panic!("no issue {title}")) }

const TABS: [Tab; 13] = [Tab::Me, Tab::App, Tab::Voice, Tab::People, Tab::Labels, Tab::Emoji, Tab::Steps, Tab::Templates, Tab::Group, Tab::Agents, Tab::Tools, Tab::Storage, Tab::Backup];
fn places(be: &Entity<Be>, cx: &mut VisualTestContext) -> Vec<Route> {
    let mut l = vec![Route::Home, Route::Inbox, Route::All, Route::Trash, Route::Cycles, Route::Projects, Route::Docs, Route::Chat];
    see(be, cx, |be| {
        let s = be.s();
        l.extend(s.views.keys().map(|i| Route::View(*i))); l.extend(s.cycles.keys().map(|i| Route::Cycle(*i)));
        l.extend(s.projects.keys().map(|i| Route::Project(*i))); l.extend(s.issues.keys().map(|i| Route::Issue(*i))); l.extend(s.pages.keys().map(|i| Route::Page(*i))); l.extend(s.rooms.keys().map(|i| Route::Room(*i)));
    });
    l.extend(TABS.map(Route::Settings));
    l
}

#[test]
fn every_page_draws_at_every_size() {
    let (be, mut cx) = open(1);
    for r in places(&be, cx) {
        cx = go(&be, cx, r.clone());
        assert!(see(&be, cx, |be| be.route == r), "{r:?} opened");
        for (w, h) in [(760., 480.), (1024., 640.), (2560., 1440.), (1280., 820.)] { cx.simulate_resize(size(px(w), px(h))); cx.run_until_parked(); }
    }
    // And back through all of them, as far as it remembers.
    for _ in 0..60 { cx = keys(cx, "alt-left"); }
    assert!(!see(&be, cx, |be| be.can_go().0));
}

#[test]
fn every_look_draws_everywhere() {
    use std::sync::atomic::Ordering::Relaxed;
    let (be, mut cx) = open(5);
    for look in 0..5u8 {
        be.update_in(cx, |be, w, cx| { crate::settings::set_look(be, look, cx); crate::settings::set_scene(be, if look == 4 { 1 } else { 6 - look }, cx); crate::settings::set_theme(be, 1 + look % 2, w, cx); });
        assert!(see(&be, cx, |be| be.prefs.look == look) && crate::theme::LOOK.load(Relaxed) == look);
        assert!(look == 4 || crate::theme::mood() == 4 - look, "a sea of its own choosing");
        for r in [Route::Home, Route::Inbox, Route::All, Route::Cycles, Route::Settings(Tab::App)] { cx = go(&be, cx, r); }
    }
    be.update_in(cx, |be, w, cx| { crate::settings::set_look(be, 0, cx); crate::settings::set_scene(be, 0, cx); crate::settings::set_theme(be, 1, w, cx); });
    assert_eq!(crate::theme::mood(), 0);
}

#[test]
fn icons_move_only_while_touched() {
    let (be, mut cx) = open(6);
    let nav = point(px(60.), px(205.));
    cx.simulate_mouse_move(point(px(900.), px(700.)), None, Modifiers::default()); cx.run_until_parked();
    let before = crate::motion::moved();
    cx = rest(cx);
    assert_eq!(crate::motion::moved(), before, "nothing moves by itself");
    cx.simulate_mouse_move(nav, None, Modifiers::default()); cx.run_until_parked();
    assert!(crate::motion::moved() > before, "the icon under the mouse moves");
    // With less movement they stand still, also when pressed.
    be.update_in(cx, |be, _, cx| crate::settings::set_still(be, true, cx));
    cx.simulate_mouse_move(point(px(900.), px(700.)), None, Modifiers::default()); cx.run_until_parked();
    let before = crate::motion::moved();
    cx.simulate_mouse_move(nav, None, Modifiers::default()); cx.simulate_click(nav, Modifiers::default()); cx.run_until_parked();
    assert_eq!(crate::motion::moved(), before);
    be.update_in(cx, |be, _, cx| crate::settings::set_still(be, false, cx));
}

#[test]
fn a_wide_page_keeps_a_margin() {
    let (be, mut cx) = open(7);
    cx.simulate_resize(size(px(2400.), px(1200.)));
    for r in places(&be, cx) {
        cx = go(&be, cx, r.clone());
        let was = see(&be, cx, |be| be.prefs.wide);
        cx = keys(cx, "]");
        let now = see(&be, cx, |be| be.prefs.wide);
        // A canvas is as wide as the window, too.
        let board = matches!(r, Route::Page(p) if see(&be, cx, |be| be.s().pages[&p].kind == PageKind::Board));
        assert_eq!(now != was, !board && !matches!(r, Route::All | Route::View(_) | Route::Cycle(_) | Route::Room(_)), "{r:?}");
    }
}

#[test]
fn a_project_gets_another_icon() {
    let (be, mut cx) = open(8);
    let p = see(&be, cx, |be| *be.s().projects.keys().next().unwrap());
    let icon = |be: &Be| be.s().projects[&p].icon.to_string();
    cx = go(&be, cx, Route::Project(p));
    let was = see(&be, cx, icon);
    // The tile beside the name.
    cx.simulate_click(point(px(236. + 26. + 80. + 29.), px(48. + 26. + 29.)), Modifiers::default()); cx = rest(cx);
    assert!(see(&be, cx, |be| be.picker.is_some()), "the picker opens");
    cx = write(cx, "octopus"); cx = keys(cx, "enter");
    assert_ne!(see(&be, cx, icon), was); assert_eq!(see(&be, cx, icon), "🐙");
    // One of the group's own, too.
    let own = see(&be, cx, |be| be.s().emojis.keys().next().copied());
    if let Some(own) = own {
        let key = crate::emoji::own_key(own);
        assert!(key.len() <= 60, "the server takes it");
        be.update_in(cx, |be, w, cx| { let s = act::set("project", p, serde_json::json!({"icon": key})); be.quiet(s, w, cx); });
        for r in [Route::Projects, Route::All, Route::Home, Route::Project(p)] { cx = go(&be, cx, r); }
        assert_eq!(see(&be, cx, icon), key);
    }
}

#[test]
fn an_issue_from_the_keyboard() {
    let (be, mut cx) = open(2);
    let n = see(&be, cx, |be| be.s().issues.len());
    cx = keys(cx, "c");
    assert!(see(&be, cx, |be| be.draft.is_some()));
    cx = write(cx, "Đóng thêm một chiếc phao");
    cx = keys(cx, "tab");
    cx = write(cx, "Buộc bằng dây thừng");
    cx = keys(cx, "ctrl-enter");
    assert!(see(&be, cx, |be| be.draft.is_none() && be.s().issues.len() == n + 1));
    let i = named(&be, cx, "Đóng thêm một chiếc phao");
    assert_eq!(see(&be, cx, |be| be.s().descriptions.get(&i.id).and_then(|d| d.doc.as_deref().map(str::to_string))), Some("Buộc bằng dây thừng".into()));
    // Undo takes it back.
    cx = keys(cx, "ctrl-z");
    assert!(see(&be, cx, |be| be.s().issues.get(&i.id).is_none_or(|i| i.trashed_at.is_some())));
}

#[test]
fn a_draft_is_kept() {
    let (be, mut cx) = open(3);
    cx = keys(cx, "c");
    cx = write(cx, "Chưa xong");
    cx = keys(cx, "escape");
    assert!(see(&be, cx, |be| be.draft.is_none() && be.prefs.draft.is_some()));
    cx = keys(cx, "c");
    cx = keys(cx, "ctrl-enter");
    named(&be, cx, "Chưa xong");
    assert!(see(&be, cx, |be| be.prefs.draft.is_none()));
    // Nothing is made without a title.
    let n = see(&be, cx, |be| be.s().issues.len());
    cx = keys(cx, "c");
    cx = keys(cx, "ctrl-enter");
    assert!(see(&be, cx, |be| be.draft.is_some() && be.s().issues.len() == n));
}

#[test]
fn status_priority_and_people_by_key() {
    let (be, mut cx) = open(4);
    let i = named(&be, cx, "Cân lại giá cá ở cảng");
    cx = go(&be, cx, Route::Issue(i.id));
    cx = keys(cx, "s");
    cx = write(cx, "xong");
    cx = keys(cx, "enter");
    assert!(see(&be, cx, |be| be.s().kind_of(&be.s().issues[&i.id]) == StatusType::Done), "typed a part of the name and pressed enter");
    cx = keys(cx, "p 1");
    assert!(see(&be, cx, |be| be.s().issues[&i.id].priority) == 1 || see(&be, cx, |be| !be.menus.is_empty()));
    cx = keys(cx, "escape escape");
    cx = go(&be, cx, Route::Issue(i.id));
    let was = see(&be, cx, |be| be.s().issues[&i.id].assignee_id);
    cx = keys(cx, "i");
    let now = see(&be, cx, |be| (be.s().issues[&i.id].assignee_id, be.me()));
    assert!(now.0 != was || now.0 == now.1 || now.0.is_none());
    for _ in 0..6 { cx = keys(cx, "ctrl-z"); }
    assert_eq!(see(&be, cx, |be| be.s().issues[&i.id].status_id), i.status_id, "undone to where it was");
    assert_eq!(see(&be, cx, |be| be.s().issues[&i.id].assignee_id), i.assignee_id);
}

#[test]
fn searching_opens_what_it_found() {
    let (be, mut cx) = open(5);
    cx = keys(cx, "ctrl-k");
    cx = write(cx, "luoi keo");
    cx = keys(cx, "enter");
    let i = named(&be, cx, "Lưới kéo lên bị giật khi máy yếu");
    assert!(see(&be, cx, |be| be.route == Route::Issue(i.id)), "found without marks");
    cx = keys(cx, "ctrl-k");
    cx = write(cx, "zzzzqqq");
    cx = keys(cx, "enter down down enter escape");
    assert!(see(&be, cx, |be| be.menus.is_empty() && be.route == Route::Issue(i.id)));
}

#[test]
fn into_the_bin_and_back() {
    let (be, mut cx) = open(6);
    let i = named(&be, cx, "Quay video 30 giây");
    cx = go(&be, cx, Route::Issue(i.id));
    be.update_in(cx, |be, w, cx| crate::menu::trash(be, &[i.id], w, cx));
    cx = rest(cx);
    if see(&be, cx, |be| be.dialog.is_some()) { cx = keys(cx, "enter"); }
    assert!(see(&be, cx, |be| be.s().issues[&i.id].trashed_at.is_some()));
    cx = keys(cx, "ctrl-z");
    assert!(see(&be, cx, |be| be.s().issues[&i.id].trashed_at.is_none()));
}

#[test]
fn reactions_with_any_emoji() {
    let (be, cx) = open(7);
    let i = named(&be, cx, "Vẽ lại chiếc bè nhìn từ trên xuống");
    let me = see(&be, cx, |be| be.me()).unwrap();
    let own = see(&be, cx, |be| be.s().emojis.values().next().map(|e| crate::emoji::own_key(e.id))).unwrap();
    for k in ["🫶🏽", "👨‍👩‍👧‍👦", "🇻🇳", own.as_str()] {
        for on in [true, false, true] {
            be.update_in(cx, |be, w, cx| { let i = be.s().issues[&i.id].clone(); let s = act::react_issue(be.s(), &i, k); be.act(s, w, cx); });
            cx.run_until_parked();
            assert_eq!(see(&be, cx, |be| be.s().issues[&i.id].reactions.get(k).is_some_and(|l| l.contains(&me))), on, "{k}");
        }
    }
    let cx = go(&be, cx, Route::Issue(i.id));
    // The picker: search, move, choose.
    let i2 = i.id;
    be.update_in(cx, |be, w, cx| crate::emoji::open(be, crate::menu::Spot::Middle, true, w, cx, move |be, p, w, cx| { let i = be.s().issues[&i2].clone(); let s = act::react_issue(be.s(), &i, &p.key()); be.act(s, w, cx); }));
    let cx = write(rest(cx), "cá voi");
    let cx = keys(cx, "enter");
    assert!(see(&be, cx, |be| be.picker.is_none() && ["🐳", "🐋"].iter().any(|k| be.s().issues[&i2].reactions.contains_key(*k))));
}

#[test]
fn signing_in_checks_what_was_typed() {
    let (be, mut cx) = open_with(8, false);
    assert!(see(&be, cx, |be| be.door.is_some()));
    cx = keys(cx, "enter tab enter tab enter shift-tab escape");
    cx = write(cx, "không phải địa chỉ");
    cx = keys(cx, "enter ctrl-k c g a ?");
    assert!(see(&be, cx, |be| be.door.is_some() && be.draft.is_none() && be.menus.is_empty()), "nothing of the app opens before signing in");
}

#[test]
fn a_setup_link_opens_the_first_form() {
    use crate::auth::Step;
    let step = |be: &Entity<Be>, cx: &mut VisualTestContext| see(be, cx, |be| be.door.as_ref().map(|d| (d.step, d.busy, d.error.is_some())));
    let (be, mut cx) = open_with(9, false);
    // The link as the script prints it, pasted into the address. Port 9 has nobody listening.
    cx = write(cx, "http://localhost:9/setup#bi-mat"); cx = keys(cx, "enter");
    assert_eq!(step(&be, cx), Some((Step::Setup, false, false)));
    cx = keys(cx, "enter");
    assert_eq!(step(&be, cx), Some((Step::Setup, false, true)), "a group needs a name");
    // An address nobody answers says so, and the form stays.
    let (be, mut cx) = open_with(10, false);
    cx = write(cx, "http://localhost:9"); cx = keys(cx, "enter");
    for _ in 0..100 { if !step(&be, cx).unwrap().1 { break; } std::thread::sleep(Duration::from_millis(50)); cx = rest(cx); }
    assert_eq!(step(&be, cx), Some((Step::SignIn, false, true)));
}

#[test]
fn searching_takes_every_letter() {
    let (be, mut cx) = open(11);
    cx = keys(cx, "ctrl-k");
    // As keys, not as input, because the window sees keys first.
    for k in ["k", "e", "o", "space", "j", "l", "e", "n"] { cx = keys(cx, k); }
    let q = see(&be, cx, |be| be.menus.last().and_then(|m| m.field.clone())).expect("still open");
    assert_eq!(text(&q, cx), "keo jlen");
    cx = keys(cx, "escape");
    // In a list without a search field they move and choose.
    let i = named(&be, cx, "Cân lại giá cá ở cảng");
    cx = go(&be, cx, Route::Issue(i.id));
    cx = keys(cx, "s");
    let searches = see(&be, cx, |be| be.menus.last().is_some_and(|m| m.field.is_some()));
    if searches { cx = keys(cx, "k"); let q = see(&be, cx, |be| be.menus.last().and_then(|m| m.field.clone())).unwrap(); assert_eq!(text(&q, cx), "k"); }
}

// ---- documents
fn paged(be: &Entity<Be>, cx: &mut VisualTestContext, title: &str) -> Arc<Page> { see(be, cx, |be| be.s().pages.values().find(|p| &*p.title == title).cloned()).unwrap_or_else(|| panic!("no page {title}")) }
fn words_of(be: &Entity<Be>, cx: &mut VisualTestContext, id: Id) -> String { see(be, cx, |be| be.s().descriptions.get(&id).and_then(|d| d.doc.clone()).map_or(String::new(), |d| d.to_string())) }
fn desk(be: &Entity<Be>, cx: &mut VisualTestContext) -> Entity<Field> { see(be, cx, |be| be.paper.as_ref().and_then(|p| p.desk.as_ref()).map(|d| d.field.clone())).expect("the text is open") }

#[test]
fn a_document_from_the_keyboard() {
    let (be, mut cx) = open(31);
    cx = keys(cx, "g d");
    assert!(see(&be, cx, |be| be.route == Route::Docs));
    cx = keys(cx, "n");
    cx = write(cx, "Luật  câu cá");
    cx = keys(cx, "enter");
    let id = paged(&be, cx, "Luật câu cá").id;
    assert!(see(&be, cx, |be| be.route == Route::Page(id)));
    cx = write(cx, "Mỗi người một cần.");
    cx = keys(cx, "enter");
    cx = write(cx, "- Không kéo hộ");
    // Nothing is pressed to save it: leaving is enough, and so is a pause.
    cx.executor().advance_clock(Duration::from_millis(1000)); cx.run_until_parked();
    assert_eq!(words_of(&be, cx, id), "Mỗi người một cần.\n- Không kéo hộ");
    cx = keys(cx, "enter");
    cx = write(cx, "Trả cá nhỏ");
    cx = keys(cx, "alt-left");
    assert_eq!(words_of(&be, cx, id), "Mỗi người một cần.\n- Không kéo hộ\n- Trả cá nhỏ");
    // A page inside it, and then the whole into the bin and back.
    cx = go(&be, cx, Route::Page(id));
    cx = keys(cx, "n");
    cx = write(cx, "Cần câu");
    cx = keys(cx, "escape");
    let kid = paged(&be, cx, "Cần câu");
    assert_eq!(kid.parent_id, Some(id));
    cx = go(&be, cx, Route::Page(id));
    cx = keys(cx, "delete");
    assert!(see(&be, cx, |be| be.route == Route::Docs && be.s().pages[&id].trashed_at.is_some() && be.s().pages[&kid.id].trashed_at.is_some()));
    cx = keys(cx, "ctrl-z");
    assert!(see(&be, cx, |be| be.s().pages[&id].trashed_at.is_none() && be.s().pages[&kid.id].trashed_at.is_none()));
}
#[test]
fn a_press_opens_the_text_where_it_was_pressed() {
    let (be, mut cx) = open(32);
    let id = paged(&be, cx, "Tiệm cá trên bè").id;
    cx = go(&be, cx, Route::Page(id));
    // A press low on the page: past the heading, on one of the blocks. The cursor is on that line, not at the top.
    let mut seen = std::collections::BTreeSet::new();
    for y in (230..700).step_by(24) {
        cx.simulate_click(point(px(520.), px(y as f32)), Modifiers::default()); cx = rest(cx);
        if see(&be, cx, |be| be.route != Route::Page(id)) { cx = go(&be, cx, Route::Page(id)); continue; }
        if let Some(f) = see(&be, cx, |be| be.paper.as_ref().and_then(|p| p.desk.as_ref()).map(|d| d.field.clone())) { let l = f.read_with(cx, |f, _| f.text()[..f.cursor()].matches('\n').count()); seen.insert(l); } else { continue; }
        cx = keys(cx, "escape");
        assert!(see(&be, cx, |be| be.paper.as_ref().is_some_and(|p| p.desk.is_none())), "still open after a press at {y}, {:?}", see(&be, cx, |be| (be.menus.len(), be.picker.is_some(), be.dialog.is_some())));
    }
    assert!(seen.len() > 4, "{seen:?}");
}
#[test]
fn others_write_in_the_same_page() {
    use raftmates_core::engine::Notice;
    let (be, mut cx) = open(33);
    let id = paged(&be, cx, "Danh sách cá").id;
    cx = go(&be, cx, Route::Page(id));
    cx = keys(cx, "e");
    cx = keys(cx, "ctrl-end");
    cx = write(cx, " Cá chim");
    let f = desk(&be, cx);
    // Somebody else put a line on top, and it comes in while mine has not been sent yet.
    let text: String = "Vùng nông:\n\nCá cơm, cá đối.".into();
    be.update_in(cx, |be, _, cx| crate::doc::hear(be, &Notice::Text { page: id, version: 4, text, mine: None }, cx)); cx = rest(cx);
    assert_eq!(f.read_with(cx, |f, _| f.text().to_string()), "Vùng nông:\n\nCá cơm, cá đối. Cá chim");
    cx = write(cx, ", cá thu");
    assert_eq!(f.read_with(cx, |f, _| f.text().to_string()), "Vùng nông:\n\nCá cơm, cá đối. Cá chim, cá thu");
    // Undo takes back my words only.
    for _ in 0..4 { cx = keys(cx, "ctrl-z"); }
    assert_eq!(f.read_with(cx, |f, _| f.text().to_string()), "Vùng nông:\n\nCá cơm, cá đối.");
}
/// A very long page stays quick to read and to write in. Run by hand: `cargo test --profile fast long_page -- --ignored --nocapture`.
#[test] #[ignore]
fn long_page() {
    let (be, mut cx) = open(36);
    let id = paged(&be, cx, "Danh sách cá").id;
    let doc = (0..900).map(|n| format!("## Mục {n}\n\nMột đoạn **đậm** về con cá số {n}, viết đủ dài để xuống dòng ít nhất một lần trên màn hình rộng vừa phải.\n\n- một\n- hai\n")).collect::<String>();
    eprintln!("{} letters", doc.chars().count());
    be.update_in(cx, |be, _, cx| { let (mut p, _) = raftmates_core::pen::Pen::new(&be.e, id); p.write(&mut be.e, &doc); cx.notify(); });
    let time = |what: &str, cx: &mut VisualTestContext, n: u32, mut f: Box<dyn FnMut(&mut VisualTestContext)>| { let t = std::time::Instant::now(); for _ in 0..n { f(cx); cx.run_until_parked(); } eprintln!("{what}: {:.1} ms", t.elapsed().as_secs_f64() * 1000. / f64::from(n)); };
    let b = be.clone(); time("open", cx, 1, Box::new(move |cx| b.update_in(cx, |be, w, cx| be.go(Route::Page(id), w, cx))));
    time("read", cx, 10, Box::new(|cx| { cx.update(|w, _| w.refresh()); }));
    time("read, all of it measured", cx, 60, Box::new(|cx| { cx.update(|w, _| w.refresh()); }));
    time("wheel", cx, 10, Box::new(|cx| cx.simulate_event(ScrollWheelEvent { position: point(px(700.), px(400.)), delta: ScrollDelta::Pixels(point(px(0.), px(-300.))), ..Default::default() })));
    cx = keys(cx, "e");
    time("write", cx, 10, Box::new(|cx| cx.simulate_input("a")));
    time("wheel while writing", cx, 10, Box::new(|cx| cx.simulate_event(ScrollWheelEvent { position: point(px(700.), px(400.)), delta: ScrollDelta::Pixels(point(px(0.), px(-300.))), ..Default::default() })));
    time("move", cx, 10, Box::new(|cx| cx.simulate_keystrokes("down")));
}
#[test]
fn a_page_moves_and_is_found() {
    let (be, mut cx) = open(34);
    let (a, b) = (paged(&be, cx, "Bảng giá cá").id, paged(&be, cx, "Danh sách cá").id);
    be.update_in(cx, |be, w, cx| { let s = act::move_page(&be.e.store, a, Some(b), None, None).unwrap(); be.act(s, w, cx); }); cx = rest(cx);
    assert!(see(&be, cx, |be| be.s().pages[&a].parent_id == Some(b) && be.s().pages[&a].project_id.is_none()));
    // Never into itself or into what lies in it.
    assert!(see(&be, cx, |be| act::move_page(&be.e.store, b, Some(a), None, None).is_none()));
    cx = keys(cx, "ctrl-k");
    cx = write(cx, "bang gia");
    cx = keys(cx, "enter");
    assert!(see(&be, cx, |be| be.route == Route::Page(a)));
}

// ---- the chat
use raftmates_core::chat::{self as talk, Line};
use crate::chat;
use gpui::Focusable as _;
fn room(be: &Entity<Be>, cx: &mut VisualTestContext, name: &str) -> Id { see(be, cx, |be| be.s().rooms.values().find(|r| if name.is_empty() { r.kind == RoomKind::Dm } else { &*r.name == name }).map(|r| r.id)).unwrap_or_else(|| panic!("no room {name}")) }
fn lines(be: &Entity<Be>, cx: &mut VisualTestContext) -> Vec<Line> { see(be, cx, |be| be.talk.as_ref().unwrap().lines.to_vec()) }
/// What the last lines say.
fn heard(be: &Entity<Be>, cx: &mut VisualTestContext, n: usize) -> Vec<String> { let l = lines(be, cx); let v: Vec<String> = l.iter().filter_map(|l| match l { Line::Said { m, .. } => Some(m.body.to_string()), Line::Gone(k, _) => Some(format!("{k} gone")), _ => None }).collect(); v[v.len().saturating_sub(n)..].to_vec() }
fn say(be: &Entity<Be>, cx: &mut VisualTestContext) -> String { see(be, cx, |be| be.talk.as_ref().unwrap().say.clone()).read_with(cx, |f, _| f.text().to_string()) }
/// Somebody says something, as the server would tell of it. My own message that waits is taken in the same way.
fn hears(be: &Entity<Be>, cx: Cx, room: Id, who: &str, body: &str, more: serde_json::Value) -> (Cx, Id) {
    let id = more["id"].as_str().and_then(Id::parse).unwrap_or_else(Id::new);
    be.update_in(cx, |be, w, cx| {
        let s = be.s();
        let u = s.users.values().find(|u| &*u.handle == who).unwrap().id;
        let mut r = serde_json::to_value(&**s.rooms.get(&room).unwrap()).unwrap();
        let (n, at) = (r["n"].as_i64().unwrap() + 1, date::now());
        let mut m = serde_json::json!({"id": id, "roomId": room, "n": n, "userId": u, "body": body, "files": [], "createdAt": at, "reactions": {}});
        for (k, v) in more.as_object().into_iter().flatten() { m[k] = v.clone(); }
        (r["n"], r["lastAt"], r["last"]) = (n.into(), at.into(), serde_json::json!({"id": id, "n": n, "u": u, "text": body, "at": at}));
        let ch = [Change { m: "message".into(), id, v: Some(m) }, Change { m: "room".into(), id: room, v: Some(r) }];
        let q = be.e.store.cursor + 1;
        be.e.store.apply(q, &ch);
        chat::news(be, &ch, w, cx);
        cx.notify();
    });
    (rest(cx), id)
}
/// What the next frame does on a real screen.
fn look(be: &Entity<Be>, cx: &mut VisualTestContext) { be.update_in(cx, |be, w, cx| chat::read(be, w, cx)); }
fn wheel(cx: Cx, y: f32) -> Cx { cx.simulate_event(ScrollWheelEvent { position: point(px(760.), px(350.)), delta: ScrollDelta::Pixels(point(px(0.), px(y))), ..Default::default() }); rest(cx) }

#[test]
fn a_message_from_the_keyboard() {
    let (be, mut cx) = open(601);
    let (fun, idea) = (room(&be, cx, "Xàm xí"), room(&be, cx, "Ý tưởng"));
    cx = go(&be, cx, Route::Room(idea));
    // Ready to write from the first moment on. What is not sent waits in its room.
    cx = write(cx, "Chưa nghĩ x");
    assert_eq!(say(&be, cx), "Chưa nghĩ x");
    cx = keys(cx, "alt-down");
    assert!(see(&be, cx, |be| be.route != Route::Room(idea) && matches!(be.route, Route::Room(_))));
    cx = go(&be, cx, Route::Room(fun));
    assert_eq!(say(&be, cx), "");
    cx = go(&be, cx, Route::Room(idea));
    assert_eq!(say(&be, cx), "Chưa nghĩ x");
    cx = keys(cx, "ctrl-a backspace");
    cx = write(cx, "Một dòng");
    cx = keys(cx, "shift-enter");
    cx = write(cx, "hai dòng");
    cx = keys(cx, "enter");
    assert_eq!(heard(&be, cx, 1), ["Một dòng\nhai dòng"]);
    assert_eq!(say(&be, cx), "");
    assert!(see(&be, cx, |be| be.prefs.texts.is_empty()));
    // Nothing is no message.
    let n = lines(&be, cx).len();
    cx = keys(cx, "enter"); cx = write(cx, "   "); cx = keys(cx, "enter");
    assert_eq!(lines(&be, cx).len(), n);
    cx = keys(cx, "ctrl-a backspace");
    // It got its number. Up takes it back into the field, Escape leaves it alone, Enter changes it.
    let id = lines(&be, cx).last().and_then(Line::id).unwrap();
    let (c, _) = hears(&be, cx, idea, "dang", "Một dòng\nhai dòng", serde_json::json!({"id": id})); cx = c;
    cx = write(cx, "đang viết dở");
    cx = keys(cx, "ctrl-a backspace up");
    assert_eq!(say(&be, cx), "Một dòng\nhai dòng");
    cx = keys(cx, "escape");
    assert!(see(&be, cx, |be| be.talk.as_ref().unwrap().edit.is_none()));
    assert_eq!(say(&be, cx), "");
    cx = keys(cx, "up ctrl-a");
    cx = write(cx, "Một dòng thôi");
    cx = keys(cx, "enter");
    assert_eq!(heard(&be, cx, 1), ["Một dòng thôi"]);
    assert!(see(&be, cx, |be| be.s().messages[&id].edited_at.is_some()));
    // Emptied, it asks whether it should go.
    cx = keys(cx, "up ctrl-a backspace enter");
    assert!(see(&be, cx, |be| be.dialog.is_some()));
    cx = keys(cx, "enter");
    assert!(see(&be, cx, |be| be.dialog.is_none() && be.s().messages.get(&id).is_none_or(|m| m.deleted_at.is_some())));
    assert_eq!(heard(&be, cx, 1), ["1 gone"]);
    // Out of the field, then out of the room.
    cx = keys(cx, "escape escape");
    assert!(see(&be, cx, |be| be.route == Route::Chat && be.talk.is_none()));
}
#[test]
fn a_room_opens_where_reading_stopped() {
    let (be, mut cx) = open(602);
    cx.update(|w, _| w.activate_window());
    let id = room(&be, cx, "Chuyện dài");
    assert_eq!(see(&be, cx, |be| be.s().unread(id)), 688);
    // Only the end of it is here. The new part begins far before that, so it stands at the end and offers the way up.
    cx = go(&be, cx, Route::Room(id));
    assert!(see(&be, cx, |be| { let t = be.talk.as_ref().unwrap(); t.list.is_following_tail() && t.lines.len() > 60 && !t.lines.iter().any(|l| matches!(l, Line::New)) }));
    look(&be, cx);
    assert_eq!(see(&be, cx, |be| be.s().unread(id)), 0, "seen to the end");
    // Forty new ones come while I am elsewhere.
    cx = go(&be, cx, Route::Home);
    for i in 0..40 { let (c, _) = hears(&be, cx, id, "linh", &format!("mới {i}"), serde_json::json!({})); cx = c; }
    assert_eq!(see(&be, cx, |be| be.s().unread(id)), 40);
    cx = go(&be, cx, Route::Room(id));
    let (at, top) = see(&be, cx, |be| { let t = be.talk.as_ref().unwrap(); (t.lines.iter().position(|l| matches!(l, Line::New)).unwrap(), t.list.logical_scroll_top().item_ix) });
    assert_eq!(at, top, "it begins with the first new one");
    look(&be, cx);
    let n = see(&be, cx, |be| be.s().unread(id));
    assert!(n > 5 && n < 40, "only what the screen shows counts as read: {n}");
    // Someone writes while I read further up: nothing moves.
    let (c, _) = hears(&be, cx, id, "khoi", "đừng nhảy", serde_json::json!({})); cx = c;
    assert_eq!(see(&be, cx, |be| be.talk.as_ref().unwrap().list.logical_scroll_top().item_ix), at);
    cx = keys(cx, "escape end");
    look(&be, cx);
    assert_eq!(see(&be, cx, |be| (be.s().unread(id), be.talk.as_ref().unwrap().list.is_following_tail())), (0, true));
    // At the end it follows.
    let (c, _) = hears(&be, cx, id, "khoi", "theo nào", serde_json::json!({})); cx = c;
    look(&be, cx);
    assert_eq!(see(&be, cx, |be| (be.s().unread(id), be.talk.as_ref().unwrap().list.is_following_tail())), (0, true));
    for _ in 0..30 { cx = wheel(cx, 600.); }
    assert!(!see(&be, cx, |be| be.talk.as_ref().unwrap().list.is_following_tail()));
    // Back up again with something of my own.
    cx = keys(cx, "enter"); cx = write(cx, "Tới đây"); cx = keys(cx, "enter");
    assert!(see(&be, cx, |be| be.talk.as_ref().unwrap().list.is_following_tail()));
    assert_eq!(heard(&be, cx, 2), ["theo nào", "Tới đây"]);
}
#[test]
fn a_poll_from_the_keyboard() {
    let (be, mut cx) = open(603);
    let id = room(&be, cx, "Xàm xí");
    cx = go(&be, cx, Route::Room(id));
    cx = keys(cx, "escape p enter enter enter");
    assert!(see(&be, cx, |be| be.dialog.is_some()), "it takes a question and two choices");
    cx = keys(cx, "escape");
    assert!(see(&be, cx, |be| be.dialog.is_none()));
    // Back in the field where I was writing.
    cx = write(cx, "x"); cx = keys(cx, "backspace escape p");
    for (i, s) in ["Trưa nay ăn gì?", "Bún cá", "Bún cá", "Cơm tấm"].iter().enumerate() { if i > 0 { cx = keys(cx, "down"); } cx = write(cx, s); }
    cx = keys(cx, "ctrl-enter");
    assert!(see(&be, cx, |be| be.dialog.is_none()));
    let m = see(&be, cx, |be| talk::messages(be.s(), id).last().cloned()).unwrap();
    let p = m.poll.clone().expect("a poll");
    assert_eq!((&*p.q, p.opts.iter().map(|o| o.text.to_string()).collect::<Vec<_>>()), ("Trưa nay ăn gì?", vec!["Bún cá".into(), "Cơm tấm".into()]));
    // A vote, another one instead, and none.
    for (k, want) in [(0, vec![0]), (1, vec![1]), (1, vec![])] {
        let o = p.opts[k].id.clone();
        be.update_in(cx, |be, w, cx| { let m = be.s().messages[&m.id].clone(); let s = talk::vote(be.s(), &m, &o).unwrap(); be.quiet(s, w, cx); }); cx = rest(cx);
        let picks = see(&be, cx, |be| talk::picks(be.s(), be.s().messages[&m.id].poll.as_ref().unwrap()));
        assert_eq!(picks, want.into_iter().map(|i: usize| p.opts[i].id.clone()).collect::<Vec<_>>());
    }
}
#[test]
fn rooms_are_made_changed_and_put_away() {
    let (be, mut cx) = open(604);
    let n = see(&be, cx, |be| be.s().rooms.len());
    cx = keys(cx, "g r");
    assert!(see(&be, cx, |be| be.route == Route::Chat));
    cx = keys(cx, "n enter");
    assert!(see(&be, cx, |be| be.dialog.is_some()), "it needs a name");
    cx = write(cx, "Đặt cơm trưa");
    cx = keys(cx, "enter");
    // The form waits for the server before it closes.
    let id = room(&be, cx, "Đặt cơm trưa");
    assert_eq!(see(&be, cx, |be| be.s().rooms.len()), n + 1);
    be.update_in(cx, |be, w, cx| { be.close_dialog(w, cx); be.go(Route::Room(id), w, cx); }); cx = rest(cx);
    // An empty room says what it is for and lets me write.
    cx = write(cx, "Ai ăn gì nào"); cx = keys(cx, "enter");
    assert_eq!(heard(&be, cx, 5), ["Ai ăn gì nào"]);
    be.update_in(cx, |be, w, cx| { let r = be.s().rooms[&id].clone(); chat::room_form(be, Some(r), "", None, None, w, cx); }); cx = rest(cx);
    cx = keys(cx, "ctrl-a"); cx = write(cx, "Cơm trưa"); cx = keys(cx, "enter");
    assert_eq!(room(&be, cx, "Cơm trưa"), id);
    be.update_in(cx, |be, w, cx| be.close_dialog(w, cx)); cx = rest(cx);
    be.update_in(cx, |be, w, cx| be.quiet(talk::update_room(id, serde_json::json!({"archived": true})), w, cx)); cx = rest(cx);
    assert!(!see(&be, cx, |be| talk::rooms(be.s(), false).iter().any(|r| r.id == id)));
    // Notes to myself, and a person I never wrote to.
    for who in ["dang", "tram"] {
        be.update_in(cx, |be, w, cx| { let u = be.s().users.values().find(|u| &*u.handle == who).unwrap().id; chat::direct(be, u, w, cx); }); cx = rest(cx);
        cx = write(cx, who); cx = keys(cx, "enter");
        assert_eq!(heard(&be, cx, 5), [who]);
    }
    assert_eq!(see(&be, cx, |be| be.s().rooms.len()), n + 3);
}
#[test]
fn answers_pins_and_panels() {
    let (be, mut cx) = open(605);
    let id = room(&be, cx, "Ý tưởng");
    cx = go(&be, cx, Route::Room(id));
    let cat = see(&be, cx, |be| talk::messages(be.s(), id).iter().find(|m| m.body.starts_with("Mèo mà")).map(|m| m.id)).unwrap();
    be.update_in(cx, |be, w, cx| chat::reply_to(be, cat, w, cx)); cx = rest(cx);
    cx = write(cx, "Mèo biển mà"); cx = keys(cx, "enter");
    let m = see(&be, cx, |be| talk::messages(be.s(), id).last().cloned()).unwrap();
    assert!(m.reply_to == Some(cat) && m.quote.as_ref().is_some_and(|q| q.text.starts_with("Mèo mà")));
    assert!(see(&be, cx, |be| be.talk.as_ref().unwrap().reply.is_none()));
    for side in 0..4 {
        be.update_in(cx, |be, w, cx| match side { 0 => chat::panel(be, chat::Side::Pins, w, cx), 1 => chat::panel(be, chat::Side::Files(None), w, cx), 2 => chat::panel(be, chat::Side::Answers(cat), w, cx), _ => chat::panel(be, chat::Side::About, w, cx) }); cx = rest(cx);
        assert!(see(&be, cx, |be| be.talk.as_ref().unwrap().side.is_some()));
        cx = keys(cx, "enter escape");
        assert!(see(&be, cx, |be| be.talk.as_ref().unwrap().side.is_none()), "Escape closes the panel first");
    }
    cx = keys(cx, "ctrl-f"); cx = write(cx, "mèo");
    cx = keys(cx, "enter escape");
    assert!(see(&be, cx, |be| be.talk.as_ref().unwrap().side.is_none()));
    let say = see(&be, cx, |be| be.talk.as_ref().unwrap().say.clone());
    assert!(cx.update(|w, cx| say.focus_handle(cx).is_focused(w)), "back in the field");
}
/// A long room stays quick. Run by hand: `cargo test --profile fast long_room -- --ignored --nocapture`.
#[test] #[ignore]
fn long_room() {
    let (be, mut cx) = open(606);
    let id = room(&be, cx, "Chuyện dài");
    cx = go(&be, cx, Route::Room(id));
    for i in 0..140 { let (c, _) = hears(&be, cx, id, if i % 3 == 0 { "linh" } else { "khoi" }, &format!("tin **thứ** {i} với một câu đủ dài để xuống dòng trên màn hình rộng vừa phải, có @tên và https://example.com/{i} nữa"), serde_json::json!({"reactions": {"👍": []}})); cx = c; }
    eprintln!("{} lines", lines(&be, cx).len());
    let time = |what: &str, cx: &mut VisualTestContext, n: u32, mut f: Box<dyn FnMut(&mut VisualTestContext)>| { let t = std::time::Instant::now(); for _ in 0..n { f(cx); cx.run_until_parked(); } eprintln!("{what}: {:.2} ms", t.elapsed().as_secs_f64() * 1000. / f64::from(n)); };
    time("draw", cx, 20, Box::new(|cx| { cx.update(|w, _| w.refresh()); }));
    time("wheel", cx, 60, Box::new(|cx| cx.simulate_event(ScrollWheelEvent { position: point(px(760.), px(350.)), delta: ScrollDelta::Pixels(point(px(0.), px(120.))), ..Default::default() })));
    time("wheel back", cx, 60, Box::new(|cx| cx.simulate_event(ScrollWheelEvent { position: point(px(760.), px(350.)), delta: ScrollDelta::Pixels(point(px(0.), px(-120.))), ..Default::default() })));
    time("write", cx, 20, Box::new(|cx| cx.simulate_input("a")));
    let b = be.clone(); time("leave and come back", cx, 10, Box::new(move |cx| { b.update_in(cx, |be, w, cx| be.go(Route::Chat, w, cx)); cx.run_until_parked(); b.update_in(cx, |be, w, cx| be.go(Route::Room(id), w, cx)); }));
}

// ---- canvases
use raftmates_core::board::{Item as Lying, Key, What};
const SEA: &str = "Bản đồ đảo";
fn canvas(seed: u64) -> (Entity<Be>, Cx, Id) { let (be, cx) = open(seed); let id = paged(&be, cx, SEA).id; let cx = go(&be, cx, Route::Page(id)); (be, cx, id) }
fn lying(be: &Entity<Be>, cx: &mut VisualTestContext, id: Id) -> Vec<Lying> { see(be, cx, |be| { let mut v: Vec<Lying> = be.s().board(id).map_or(vec![], |b| b.items.values().map(|i| (**i).clone()).collect()); v.sort_by(|a, b| a.z.total_cmp(&b.z)); v }) }
fn thing(be: &Entity<Be>, cx: &mut VisualTestContext, id: Id, k: &str) -> Option<Lying> { lying(be, cx, id).into_iter().find(|i| i.i.as_str() == k) }
/// Where a place on the canvas is in the window.
fn spot(be: &Entity<Be>, cx: &mut VisualTestContext, x: f32, y: f32) -> Point<Pixels> { see(be, cx, |be| be.paper.as_ref().unwrap().easel.as_ref().unwrap().window_place(x, y)) }
fn chosen(be: &Entity<Be>, cx: &mut VisualTestContext) -> usize { see(be, cx, |be| be.paper.as_ref().unwrap().easel.as_ref().unwrap().sel.len()) }
fn press(be: &Entity<Be>, cx: Cx, x: f32, y: f32, m: Modifiers) -> Cx { let p = spot(be, cx, x, y); cx.simulate_mouse_move(p, None, m); cx.simulate_click(p, m); rest(cx) }
fn pull(be: &Entity<Be>, cx: Cx, a: (f32, f32), b: (f32, f32), m: Modifiers) -> Cx {
    let (p, q) = (spot(be, cx, a.0, a.1), spot(be, cx, b.0, b.1));
    cx.simulate_mouse_move(p, None, m); cx.simulate_mouse_down(p, MouseButton::Left, m);
    for k in 1..=5 { let t = k as f32 / 5.; cx.simulate_mouse_move(point(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t), Some(MouseButton::Left), m); cx.run_until_parked(); }
    cx.simulate_mouse_up(q, MouseButton::Left, m); rest(cx)
}
#[test]
fn a_canvas_is_drawn_in_every_look() {
    let (be, mut cx, _) = canvas(50);
    for look in 0..5 { for dark in [1, 2] { be.update_in(cx, |be, w, cx| { crate::theme::LOOK.store(look, std::sync::atomic::Ordering::Relaxed); crate::settings::set_theme(be, dark, w, cx); }); cx = rest(cx); } }
    for (w, h) in [(760., 480.), (2400., 1400.)] { cx.simulate_resize(size(px(w), px(h))); cx = rest(cx); }
    for k in ["1", "0", "-", "-", "-", "-", "-", "-", "-", "-", "-", "+", "1"] { cx = keys(cx, k); }
}
#[test]
fn notes_and_shapes_are_made_and_written_on() {
    let (be, mut cx, id) = canvas(51);
    let n = lying(&be, cx, id).len();
    cx = keys(cx, "n");
    cx = press(&be, cx, 200., 600., Modifiers::default());
    cx = write(cx, "Hỏi lại giá mồi");
    assert_eq!(lying(&be, cx, id).len(), n, "nothing is written down while I write");
    cx = keys(cx, "escape");
    let i = lying(&be, cx, id).pop().unwrap();
    assert_eq!((i.t, &*i.txt, i.w, i.x), (What::Note, "Hỏi lại giá mồi", 200., 100.));
    // It is one change, and one undo takes it back.
    cx = keys(cx, "ctrl-z"); assert_eq!(lying(&be, cx, id).len(), n);
    cx = keys(cx, "ctrl-shift-z"); assert_eq!(lying(&be, cx, id).len(), n + 1);
    // Drawn out to a size of its own, and Enter writes on it again.
    cx = keys(cx, "o"); cx = pull(&be, cx, (400., 520.), (640., 640.), Modifiers::default());
    cx = write(cx, "Hồ"); cx = keys(cx, "escape"); cx = keys(cx, "enter"); cx = write(cx, " nước ngọt"); cx = keys(cx, "ctrl-enter");
    let i = lying(&be, cx, id).pop().unwrap();
    assert_eq!((i.t, &*i.k, &*i.txt, i.w.round(), i.h.round()), (What::Shape, "oval", "Hồ nước ngọt", 240., 120.));
    // A long text makes a note grow, and words alone are as wide as they are.
    cx = keys(cx, "n"); cx = press(&be, cx, 860., 740., Modifiers::default()); cx = write(cx, &"dài ơi là dài ".repeat(60)); cx = keys(cx, "escape");
    assert!(lying(&be, cx, id).pop().unwrap().h > 230.);
    cx = keys(cx, "t"); cx = press(&be, cx, 500., 760., Modifiers::default()); cx = write(cx, "Chữ"); cx = keys(cx, "escape");
    let i = lying(&be, cx, id).pop().unwrap(); assert!(i.t == What::Text && i.w > 20. && i.w < 80., "{i:?}");
    // Words that were never written leave nothing.
    let n = lying(&be, cx, id).len();
    cx = keys(cx, "t"); cx = press(&be, cx, 600., 700., Modifiers::default()); cx = keys(cx, "escape");
    assert_eq!(lying(&be, cx, id).len(), n);
    // Emptied, they go.
    cx = press(&be, cx, 505., 760., Modifiers::default()); assert_eq!(chosen(&be, cx), 1); cx = keys(cx, "enter"); cx = keys(cx, "ctrl-a"); cx = keys(cx, "backspace"); cx = keys(cx, "escape");
    assert_eq!(lying(&be, cx, id).len(), n - 1);
}
#[test]
fn things_are_moved_sized_and_put_back() {
    let (be, mut cx, id) = canvas(52);
    let was = lying(&be, cx, id);
    let ctrl = Modifiers::control();
    cx = pull(&be, cx, (815., 125.), (865., 175.), ctrl);
    let i = thing(&be, cx, id, "shape1").unwrap(); assert_eq!((i.x, i.y), (770., 110.));
    // The line that holds it stays with it without being written again.
    assert_eq!(thing(&be, cx, id, "line02"), was.iter().find(|i| i.i.as_str() == "line02").cloned());
    cx = keys(cx, "right"); cx = keys(cx, "shift-down"); cx.executor().advance_clock(Duration::from_millis(600)); cx = rest(cx);
    let i = thing(&be, cx, id, "shape1").unwrap(); assert_eq!((i.x, i.y), (771., 120.));
    // By the lower right grip.
    cx = pull(&be, cx, (965., 254.), (1005., 284.), ctrl);
    let i = thing(&be, cx, id, "shape1").unwrap(); assert_eq!((i.x, i.y, i.w.round(), i.h.round()), (771., 120., 230., 160.));
    for _ in 0..3 { cx = keys(cx, "ctrl-z"); }
    assert_eq!(lying(&be, cx, id), was);
    // A frame takes along what lies in it, and its lines.
    cx = pull(&be, cx, (100., -10.), (150., 90.), ctrl);
    let (f, n, c) = (thing(&be, cx, id, "frame1").unwrap(), thing(&be, cx, id, "note01").unwrap(), thing(&be, cx, id, "shape1").unwrap());
    assert_eq!((f.x, f.y, n.x, n.y, c.x), (50., 100., 80., 140., 720.));
    cx = keys(cx, "ctrl-z"); assert_eq!(lying(&be, cx, id), was);
    // Locked things stay, and a group moves as one.
    cx = pull(&be, cx, (1090., 552.), (1190., 600.), ctrl); assert_eq!(thing(&be, cx, id, "lock01").unwrap().x, 1000.);
    cx = keys(cx, "escape");
    cx = pull(&be, cx, (1305., 400.), (1355., 400.), ctrl);
    assert_eq!((thing(&be, cx, id, "tri001").unwrap().x, thing(&be, cx, id, "hex001").unwrap().x, thing(&be, cx, id, "lock01").unwrap().x), (1270., 1270., 1000.));
    // With alt, a copy is pulled off.
    let n = lying(&be, cx, id).len();
    cx = pull(&be, cx, (430., 140.), (430., 540.), Modifiers { alt: true, control: true, ..Modifiers::default() });
    let l = lying(&be, cx, id); assert_eq!(l.len(), n + 1); assert_eq!((l[n].t, l[n].x, l[n].y), (What::Note, 330., 440.));
}
#[test]
fn lines_hold_on_and_let_go() {
    let (be, mut cx, id) = canvas(53);
    let n = lying(&be, cx, id).len();
    cx = keys(cx, "a"); cx = pull(&be, cx, (430., 140.), (815., 125.), Modifiers::default());
    let l = lying(&be, cx, id).pop().unwrap();
    assert_eq!((l.t, l.a.unwrap().0.as_str(), l.b.unwrap().0.as_str(), l.e), (What::Line, "note02", "shape1", 2));
    // Without what it held, it stays where it was.
    let at = see(&be, cx, |be| be.paper.as_ref().unwrap().easel.as_ref().unwrap().get(&l.i).unwrap().curve.unwrap());
    cx = keys(cx, "escape"); cx = press(&be, cx, 790., 100., Modifiers::default()); cx = keys(cx, "delete");
    let m = lying(&be, cx, id).into_iter().find(|i| i.i == l.i).unwrap();
    assert!(m.b.is_none() && m.a.is_some());
    let now = see(&be, cx, |be| be.paper.as_ref().unwrap().easel.as_ref().unwrap().get(&l.i).unwrap().curve.unwrap());
    assert!((now.b.x - at.b.x).abs() < 3. && (now.b.y - at.b.y).abs() < 3., "{now:?} {at:?}");
    cx = keys(cx, "ctrl-z"); assert_eq!(lying(&be, cx, id).len(), n + 1);
    // Tab puts the next one beside it, tied to it and ready to be written on.
    cx = press(&be, cx, 1090., 130., Modifiers::default()); cx = keys(cx, "tab"); cx = write(cx, "Chợ cá"); cx = keys(cx, "escape");
    let l = lying(&be, cx, id); let new = l.iter().find(|i| &*i.txt == "Chợ cá").unwrap();
    assert!(new.x > 1180. && l.iter().any(|x| x.t == What::Line && x.b.is_some_and(|b| b.0 == new.i) && x.a.is_some_and(|a| a.0.as_str() == "shape3")));
    assert!(!l.iter().any(|x| x.i != new.i && !matches!(x.t, What::Line | What::Pen) && x.rect().meets(&new.rect())), "it does not lie on another");
}
#[test]
fn drawing_wiping_and_copying() {
    let (be, mut cx, id) = canvas(54);
    let n = lying(&be, cx, id).len();
    cx = keys(cx, "p"); cx = pull(&be, cx, (100., 560.), (300., 700.), Modifiers::default()); cx = pull(&be, cx, (120., 760.), (420., 640.), Modifiers::default());
    let l = lying(&be, cx, id); assert_eq!(l.len(), n + 2, "the pen stays in my hand"); assert!(l[n].t == What::Pen && !l[n].p.is_empty() && (l[n].w - 200.).abs() < 3.);
    cx = keys(cx, "m"); cx = pull(&be, cx, (100., 760.), (290., 760.), Modifiers::default()); assert_eq!(&*lying(&be, cx, id)[n + 2].k, "mark");
    cx = keys(cx, "e"); cx = pull(&be, cx, (200., 520.), (200., 785.), Modifiers::default()); assert_eq!(lying(&be, cx, id).len(), n);
    cx = keys(cx, "ctrl-z"); assert_eq!(lying(&be, cx, id).len(), n + 3);
    // A round line held still at the end becomes a circle.
    cx = keys(cx, "p");
    let q = |k: i32| { let a = k as f32 / 40. * 6.2; (300. + a.cos() * 70., -140. + a.sin() * 70.) };
    let p0 = spot(&be, cx, q(0).0, q(0).1); cx.simulate_mouse_down(p0, MouseButton::Left, Modifiers::default());
    for k in 1..=40 { let p = spot(&be, cx, q(k).0, q(k).1); cx.simulate_mouse_move(p, Some(MouseButton::Left), Modifiers::default()); }
    cx.executor().advance_clock(Duration::from_millis(700)); cx = rest(cx);
    let p = spot(&be, cx, q(40).0, q(40).1); cx.simulate_mouse_up(p, MouseButton::Left, Modifiers::default()); cx = rest(cx);
    let i = lying(&be, cx, id).pop().unwrap(); assert_eq!((i.t, &*i.k), (What::Shape, "oval"));
    // Everything copied and pasted, with lines that hold the copies.
    cx = keys(cx, "v"); let n = lying(&be, cx, id).len();
    cx = keys(cx, "ctrl-a"); let k = chosen(&be, cx); assert_eq!(k, n - 1, "all but the locked one");
    cx = keys(cx, "ctrl-c"); cx = keys(cx, "ctrl-v");
    let l = lying(&be, cx, id); assert_eq!(l.len(), n + k);
    let names: std::collections::HashSet<Key> = l[n..].iter().map(|i| i.i).collect();
    for i in &l[n..] { for h in [i.a, i.b].into_iter().flatten() { assert!(names.contains(&h.0)); } }
    cx = keys(cx, "delete"); assert_eq!(lying(&be, cx, id).len(), n);
    // Words from elsewhere become a note, and a link to an issue its card.
    let (url, i) = see(&be, cx, |be| { let i = be.s().issues.values().next().unwrap().clone(); (format!("https://a.example.workers.dev/issue/{}", be.e.store.issue_key(&i)), i) });
    for (s, t) in [("Một ý từ chỗ khác".to_string(), What::Note), (url, What::Card)] { cx.write_to_clipboard(gpui::ClipboardItem::new_string(s)); cx = keys(cx, "ctrl-v"); assert_eq!(lying(&be, cx, id).pop().unwrap().t, t); }
    assert_eq!(lying(&be, cx, id).pop().unwrap().r, Some(i.id));
}
#[test]
fn notes_become_issues() {
    let (be, mut cx, id) = canvas(55);
    let n = see(&be, cx, |be| be.s().issues.len());
    cx = press(&be, cx, 130., 210., Modifiers::default()); assert_eq!(chosen(&be, cx), 1);
    be.update_in(cx, |be, w, cx| crate::board::to_issues(be, w, cx)); cx = rest(cx);
    assert_eq!(see(&be, cx, |be| be.s().issues.len()), n + 1);
    assert!(thing(&be, cx, id, "note01").is_none());
    let l = lying(&be, cx, id); let c = l.iter().filter(|i| i.t == What::Card).max_by(|a, b| a.i.as_str().len().cmp(&b.i.as_str().len())).unwrap();
    assert!(see(&be, cx, |be| c.r.and_then(|r| be.s().issues.get(&r).cloned())).is_some_and(|i| i.title.starts_with("Cá cơm đi theo đàn")));
    assert_eq!(l.iter().find(|i| i.i.as_str() == "line01").unwrap().a.unwrap().0, c.i, "the line holds the card now");
    cx = keys(cx, "ctrl-z"); assert!(thing(&be, cx, id, "note01").is_some() && see(&be, cx, |be| be.s().issues.values().filter(|i| i.trashed_at.is_none()).count()) <= n);
}
#[test]
fn a_canvas_can_only_be_looked_at_by_a_guest_and_in_the_trash() {
    let (be, mut cx, id) = canvas(56);
    let was = lying(&be, cx, id);
    be.update_in(cx, |be, w, cx| { let s = act::trash_page(&be.e.store, id).unwrap(); be.act(s, w, cx); }); cx = rest(cx);
    for k in ["n", "p", "ctrl-a", "delete", "ctrl-d", "right", "ctrl-v", "enter", "tab"] { cx = keys(cx, k); cx = pull(&be, cx, (815., 125.), (865., 175.), Modifiers::default()); }
    assert_eq!(lying(&be, cx, id), was);
}
/// Thousands of things. Run by hand: `cargo test --profile fast big_canvas -- --ignored --nocapture`.
#[test] #[ignore]
fn big_canvas() {
    let (be, mut cx, id) = canvas(57);
    let some = lying(&be, cx, id);
    let l: Vec<Lying> = (0..500).flat_map(|n| { let some = some.clone(); let new: std::collections::HashMap<Key, Key> = some.iter().map(|i| (i.i, Key::new())).collect(); some.into_iter().map(move |mut i| { i.i = new[&i.i]; i.x += (n % 25) as f32 * 1500.; i.y += (n / 25 + 1) as f32 * 700.; for h in [&mut i.a, &mut i.b] { if let Some(h) = h { h.0 = new[&h.0]; } } i }) }).collect();
    eprintln!("{} things", l.len());
    let t = std::time::Instant::now(); be.update_in(cx, |be, w, cx| { let s = act::draw(&be.e.store, id, &l, &[]).unwrap(); be.act(s, w, cx); }); eprintln!("put there: {:.1} ms", t.elapsed().as_secs_f32() * 1000.);
    let time = |what: &str, cx: &mut VisualTestContext, n: u32, mut f: Box<dyn FnMut(&mut VisualTestContext, u32)>| { let t = std::time::Instant::now(); let mut most = 0f32; for k in 0..n { let t = std::time::Instant::now(); f(cx, k); cx.run_until_parked(); most = most.max(t.elapsed().as_secs_f32() * 1000.); } eprintln!("{what}: {:.2} ms, at most {most:.1}", t.elapsed().as_secs_f32() * 1000. / n as f32); };
    let push = |cx: &mut VisualTestContext, x: f32, y: f32| cx.simulate_event(ScrollWheelEvent { position: point(px(700.), px(400.)), delta: ScrollDelta::Pixels(point(px(x), px(y))), ..Default::default() });
    time("first look", cx, 1, Box::new(move |cx, _| push(cx, 0., 0.)));
    for (what, k) in [("near, 100%", "0"), ("far, all of it", "1")] {
        cx = keys(cx, k); for _ in 0..40 { cx = rest(cx); }
        time(&format!("{what}: still"), cx, 40, Box::new(|cx, _| { cx.update(|w, _| w.refresh()); }));
        time(&format!("{what}: push"), cx, 60, Box::new(move |cx, k| push(cx, 13., if k % 40 < 20 { -11. } else { 11. })));
        time(&format!("{what}: point"), cx, 60, Box::new(|cx, k| cx.simulate_mouse_move(point(px(500. + k as f32 * 3.), px(300.)), None, Modifiers::default())));
    }
    time("wheel nearer", cx, 40, Box::new(|cx, _| cx.simulate_event(ScrollWheelEvent { position: point(px(700.), px(400.)), delta: ScrollDelta::Lines(point(0., 1.)), ..Default::default() })));
    cx = keys(cx, "1"); cx = keys(cx, "ctrl-a");
    let p = point(px(700.), px(420.));
    cx.simulate_mouse_down(p, MouseButton::Left, Modifiers::default());
    time("carry all of it", cx, 20, Box::new(move |cx, k| cx.simulate_mouse_move(point(p.x + px(k as f32 * 4. + 6.), p.y), Some(MouseButton::Left), Modifiers::default())));
    time("let go", cx, 1, Box::new(move |cx, _| cx.simulate_mouse_up(point(p.x + px(82.), p.y), MouseButton::Left, Modifiers::default())));
    time("undo", cx, 1, Box::new(|cx, _| cx.simulate_keystrokes("ctrl-z")));
}

// ---- the opening
#[test]
fn the_opening_ends_by_itself_and_at_any_key() {
    for key in [false, true] {
        let (be, mut cx) = open(35);
        let shell = cx.update(|w, _| w.root::<Shell>().flatten().unwrap());
        shell.update(cx, |s, cx| { s.splash = Some(crate::splash::Splash::new()); cx.notify(); }); cx.run_until_parked();
        if key { cx = keys(cx, "c"); assert!(see(&be, cx, |be| be.draft.is_none()), "the key only ends the opening"); }
        for _ in 0..80 { cx.executor().advance_clock(Duration::from_millis(100)); std::thread::sleep(Duration::from_millis(if key { 15 } else { 45 })); cx.update(|w, _| w.refresh()); cx.run_until_parked(); if shell.read_with(cx, |s, _| s.splash.is_none()) { break; } }
        assert!(shell.read_with(cx, |s, _| s.splash.is_none()), "it went away");
        cx = keys(cx, "g p");
        assert!(see(&be, cx, |be| be.route == Route::Projects));
    }
}

// ---- writing
fn field(kind: Kind, seed: u64) -> (Entity<Field>, Cx) {
    struct One(Entity<Field>);
    impl gpui::Render for One { fn render(&mut self, w: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement { use gpui::{ParentElement, Styled}; gpui::div().w(px(420.)).p(px(20.)).child(crate::field::boxed(&self.0, w, cx)) } }
    let cx = context(seed);
    cx.update(|cx| { cx.text_system().add_fonts(crate::fonts()).unwrap(); });
    let (one, cx) = cx.add_window_view(|w, cx| { let f = gpui::AppContext::new(cx, |cx| Field::new(kind, "", w, cx)); let h = f.read(cx).focus.clone(); w.focus(&h, cx); One(f) });
    let f = cx.update(|_, cx| one.read(cx).0.clone());
    (f, rest(cx))
}
fn text(f: &Entity<Field>, cx: &mut VisualTestContext) -> String { f.read_with(cx, |f, _| f.text().to_string()) }

#[test]
fn lists_go_on_by_themselves() {
    let (f, mut cx) = field(Kind::Markdown, 20);
    cx = write(cx, "- một"); cx = keys(cx, "enter"); cx = write(cx, "hai"); cx = keys(cx, "enter enter"); cx = write(cx, "ba");
    assert_eq!(text(&f, cx), "- một\n- hai\nba");
    cx = keys(cx, "ctrl-a backspace");
    cx = write(cx, "3. x"); cx = keys(cx, "enter"); cx = write(cx, "y");
    assert_eq!(text(&f, cx), "3. x\n4. y");
    cx = keys(cx, "ctrl-a backspace");
    cx = write(cx, "- [x] xong"); cx = keys(cx, "enter"); cx = write(cx, "nữa");
    assert_eq!(text(&f, cx), "- [x] xong\n- [ ] nữa");
    for _ in 0..40 { cx = keys(cx, "ctrl-z"); }
    assert_eq!(text(&f, cx), "");
    for _ in 0..40 { cx = keys(cx, "ctrl-shift-z"); }
    assert_eq!(text(&f, cx), "- [x] xong\n- [ ] nữa");
}

#[test]
fn letters_made_of_many_are_one() {
    let (f, mut cx) = field(Kind::Line, 21);
    let whole = "a👨‍👩‍👧‍👦é\u{0301}🇻🇳ệ👍🏽";
    f.update(cx, |f, cx| f.set(whole, cx));
    cx = keys(cx, "end");
    let mut n = 0;
    while !text(&f, cx).is_empty() { cx = keys(cx, "backspace"); n += 1; assert!(n < 20); }
    assert_eq!(n, 6, "one press for each thing seen");
    f.update(cx, |f, cx| f.set(whole, cx));
    cx = keys(cx, "home right right"); cx = write(cx, "|");
    assert_eq!(text(&f, cx), "a👨‍👩‍👧‍👦|é\u{0301}🇻🇳ệ👍🏽");
}

#[test]
fn names_are_removed_whole() {
    let (f, mut cx) = field(Kind::Markdown, 22);
    let who = format!("Chào @[Thùy Linh](user:{}) nhé", Id::new());
    f.update(cx, |f, cx| f.set(who.clone(), cx));
    cx = keys(cx, "end left left left left backspace");
    assert_eq!(text(&f, cx), "Chào  nhé");
    cx = keys(cx, "ctrl-z");
    assert_eq!(text(&f, cx), who);
    // The cursor never stands inside one.
    cx = keys(cx, "home");
    for _ in 0..40 { cx = keys(cx, "right"); }
    cx = keys(cx, "home right right right right right right"); cx = write(cx, "x");
    assert!(text(&f, cx).contains("](user:"), "{}", text(&f, cx));
    assert!(!text(&f, cx).contains("@[x"));
}

#[test]
fn composing_as_an_input_method_does() {
    let (f, cx) = field(Kind::Markdown, 23);
    let compose = |cx: &mut VisualTestContext, s: &str| f.update_in(cx, |f, w, cx| gpui::EntityInputHandler::replace_and_mark_text_in_range(f, None, s, None, w, cx));
    let commit = |cx: &mut VisualTestContext, s: &str| f.update_in(cx, |f, w, cx| gpui::EntityInputHandler::replace_text_in_range(f, None, s, w, cx));
    for s in ["t", "ti", "tiê", "tiên", "tiêng", "tiếng"] { compose(cx, s); cx.run_until_parked(); }
    commit(cx, "tiếng"); commit(cx, " ");
    for s in ["v", "vi", "viê", "việ", "việt"] { compose(cx, s); cx.run_until_parked(); }
    commit(cx, "việt");
    assert_eq!(text(&f, cx), "tiếng việt");
    // Given up in the middle.
    compose(cx, "x"); compose(cx, ""); cx.run_until_parked();
    assert_eq!(text(&f, cx), "tiếng việt");
}

#[test]
fn a_password_is_never_copied() {
    let (f, mut cx) = field(Kind::Secret, 24);
    cx = write(cx, "bí mật");
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("cũ".into()));
    cx = keys(cx, "ctrl-a ctrl-c ctrl-x");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()), Some("cũ".into()));
    assert_eq!(text(&f, cx), "bí mật");
}

/// Words of others come in at any moment, also while an input method is composing, and nothing breaks: the text is what both made of it.
#[test]
fn a_field_takes_the_words_of_others() {
    for seed in 1..40u64 {
        let (f, mut cx) = field(Kind::Text, seed);
        let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for _ in 0..40 {
            match d.n(6) {
                0 | 1 => { let w = *d.of(&WORDS); cx.simulate_input(w); }
                2 => { let k = *d.of(&["left", "right", "home", "ctrl-end", "shift-left", "enter", "backspace", "ctrl-z", "ctrl-shift-z", "escape"]); cx.simulate_keystrokes(k); }
                _ => {
                    let was = text(&f, cx);
                    let ends: Vec<usize> = was.char_indices().map(|x| x.0).chain([was.len()]).collect();
                    let (a, b) = (*d.of(&ends), *d.of(&ends));
                    let mut new = was.clone(); new.replace_range(a.min(b)..if d.n(2) == 0 { a.min(b) } else { a.max(b) }, *d.of(&["", "sóng", "\n\n- bè ", "ế"]));
                    f.update(cx, |f, cx| f.swap(&new, cx));
                    assert_eq!(text(&f, cx), new);
                }
            }
            cx.run_until_parked();
        }
        cx = rest(cx);
        for _ in 0..60 { cx.simulate_keystrokes("ctrl-z"); }
        for _ in 0..60 { cx.simulate_keystrokes("ctrl-shift-z"); }
    }
}
#[test]
fn my_cursor_and_my_undo_stay_with_my_words() {
    let (f, mut cx) = field(Kind::Text, 41);
    cx = write(cx, "một hai ba");
    f.update(cx, |f, cx| { f.caret("một hai".len(), cx); });
    cx = write(cx, " rưỡi");
    f.update(cx, |f, cx| f.swap("không một hai rưỡi ba bốn", cx));
    cx = write(cx, "!");
    assert_eq!(text(&f, cx), "không một hai rưỡi! ba bốn");
    cx = keys(cx, "ctrl-z ctrl-z");
    let t = text(&f, cx);
    assert!(t.starts_with("không một") && t.ends_with("bốn") && !t.contains("rưỡi"), "{t}");
}

// ---- anything at all, in any order
struct Dice(u64);
impl Dice {
    fn n(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n as u64) as usize }
    fn of<'a, T>(&mut self, l: &'a [T]) -> &'a T { &l[self.n(l.len())] }
    fn at(&mut self) -> Point<Pixels> { point(px(self.n(1280) as f32), px(self.n(820) as f32)) }
}
const KEYS: [&str; 74] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "1", "2", "3", "4", "/", "?", "[", "]", "space",
    "enter", "enter", "enter", "escape", "escape", "tab", "shift-tab", "up", "down", "down", "left", "right", "home", "end", "pageup", "pagedown", "backspace", "delete", "ctrl-backspace", "ctrl-enter", "ctrl-k", "ctrl-z", "ctrl-shift-z", "ctrl-a", "ctrl-c", "ctrl-x", "ctrl-v",
    "ctrl-b", "ctrl-i", "ctrl-e", "ctrl-u", "shift-up", "shift-down", "shift-left", "shift-right", "ctrl-left", "ctrl-right", "alt-left", "alt-right"];
const WORDS: [&str; 16] = ["xin chào", "@l", "#ca", ":cười", "/", "**đậm** ", "`mã`", "- [ ] việc", "\u{0301}", "👨‍👩‍👧‍👦", "日本語", "عربى", "https://example.com/a?b=c", "2027-01-31", "🇻🇳", "0"];

thread_local! { static ON_CANVAS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
fn play(seed: u64, steps: usize) {
    // Every other time with several spaces, going from one to another all the while.
    let begin = |seed: u64, many: bool| if many { let (h, _, _, cx) = fleet(seed); (h, cx) } else { open(seed) };
    let many = seed % 2 == 1;
    let (mut be, mut cx) = begin(seed, many);
    let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut told: Vec<String> = vec![];
    // What was done last is printed when it breaks, so the same can be done again.
    struct Tell(*const Vec<String>, u64);
    impl Drop for Tell { fn drop(&mut self) { if std::thread::panicking() { let l = unsafe { &*self.0 }; eprintln!("seed {} after {} steps, last: {:#?}", self.1, l.len(), &l[l.len().saturating_sub(12)..]); } } }
    let _tell = Tell(&told, seed);
    for _ in 0..steps {
        let what = d.n(100);
        if many {
            if d.n(12) == 0 { let id = *d.of(&["main", A, B]); told.push(format!("space {id}")); cx.update(|w, cx| { crate::spaces::switch(id, w, cx); }); }
            if d.n(25) == 0 && let Some(b) = space(cx, d.of(&[A, B])) && see(&b, cx, |b| b.e.phase == Phase::Ready && b.s().rooms.values().any(|r| &*r.name == "Xàm xí")) { told.push("word from a space".into()); cx = self::told(&b, cx, "alo").0; }
            cx.run_until_parked(); be = front(cx);
        }
        match what {
            0..=44 => { let k = *d.of(&KEYS); told.push(k.into()); cx.simulate_keystrokes(k); }
            45..=52 => { let w = *d.of(&WORDS); told.push(format!("type {w:?}")); cx.simulate_input(w); }
            53..=77 => { let p = d.at(); told.push(format!("click {p:?}")); cx.simulate_mouse_move(p, None, Modifiers::default()); cx.simulate_click(p, *d.of(&[Modifiers::default(), Modifiers::default(), Modifiers::shift(), Modifiers::control()])); }
            78..=82 => { let p = d.at(); told.push(format!("right click {p:?}")); cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default()); cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::default()); }
            83..=88 => {
                let (a, b) = (d.at(), d.at()); told.push(format!("drag {a:?} to {b:?}"));
                cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
                for k in 1..=4 { let t = k as f32 / 4.; cx.simulate_mouse_move(point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t), Some(MouseButton::Left), Modifiers::default()); }
                cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
            }
            89..=92 => { let p = d.at(); let y = d.n(900) as f32 - 450.; told.push(format!("wheel {y}")); cx.simulate_event(ScrollWheelEvent { position: p, delta: ScrollDelta::Pixels(point(px(0.), px(y))), ..Default::default() }); }
            93..=94 => { let (w, h) = (760 + d.n(1300), 480 + d.n(900)); told.push(format!("size {w} {h}")); cx.simulate_resize(size(px(w as f32), px(h as f32))); }
            95..=97 => { let l = places(&be, cx); let r = if ON_CANVAS.with(|c| c.get()) { Route::Page(see(&be, cx, |be| *be.s().pages.iter().filter(|p| p.1.kind == PageKind::Board).map(|p| p.0).min().unwrap())) } else { d.of(&l).clone() }; told.push(format!("go {r:?}")); be.update_in(cx, |be, w, cx| be.go(r, w, cx)); }
            _ => { told.push("wait".into()); cx.executor().advance_clock(Duration::from_millis(d.n(3000) as u64)); }
        }
        cx.run_until_parked();
        if many { be = front(cx); }
        // Signed out by a click on it: come back in.
        if see(&be, cx, |be| be.e.phase == Phase::Out) { told.push("signed out".into()); (be, cx) = begin(seed + told.len() as u64, many); }
        see(&be, cx, |be| { let s = be.s(); for i in s.issues.values() { assert!(s.statuses.contains_key(&i.status_id), "an issue without a status"); } });
    }
}
#[test] fn any_order_1() { for s in 100..104 { play(s, 500); } }
#[test] fn any_order_2() { for s in 200..204 { play(s, 500); } }
#[test] fn any_order_3() { for s in 300..304 { play(s, 500); } }
#[test] fn any_order_4() { for s in 400..404 { play(s, 500); } }
#[test] fn any_order_canvas() { ON_CANVAS.with(|c| c.set(true)); for s in 500..506 { play(s, 500); } }
#[test]
fn keys_for_agents() {
    let (be, mut cx) = open(41);
    cx = go(&be, cx, Route::Settings(Tab::Agents));
    let key = "rm_0123456789abcdefghijABCDEFGHIJ-_";
    for (w, h) in [(1280., 800.), (760., 520.)] {
        cx.simulate_resize(size(px(w), px(h)));
        for (l, fresh) in [(serde_json::json!([]), false), (serde_json::json!([{"id": "1mam8k7sjpy23a7460vtx1", "name": "Claude Code", "read": false, "createdAt": 1, "usedAt": null}, {"id": "1mam8k7sjpy23a7460vtx2", "name": "Một cái tên dài đúng bốn mươi chữ cái đó", "read": true, "createdAt": 1, "usedAt": 5}]), true)] {
            be.update_in(cx, |be, _, cx| { be.settings.agents = l.as_array().cloned(); be.settings.fresh = fresh.then(|| ("Claude Code".into(), key.into())); cx.notify(); });
            cx = rest(cx);
        }
    }
    let s = crate::settings::claude_code("https://a.example.workers.dev/mcp", key);
    assert_eq!(s, format!("claude mcp add --scope user --transport http raftmates https://a.example.workers.dev/mcp --header \"Authorization: Bearer {key}\""));
    // Leaving the page forgets the key.
    cx = go(&be, cx, Route::Home); cx = go(&be, cx, Route::Settings(Tab::Agents));
    assert!(see(&be, cx, |be| be.settings.fresh.is_none()));
}

/// For long runs by hand, with RAFTMATES_CANVAS=1 mostly on a canvas: RAFTMATES_PLAY=first,how many,steps cargo test --bin be -- --ignored long_play
#[test]
#[ignore]
fn long_play() { ON_CANVAS.with(|c| c.set(std::env::var("RAFTMATES_CANVAS").is_ok())); let v: Vec<u64> = std::env::var("RAFTMATES_PLAY").unwrap_or("1000,20,1000".into()).split(',').filter_map(|x| x.parse().ok()).collect(); for s in v[0]..v[0] + v[1] { play(s, v[2] as usize); } }

// ---- links
/// Puts a message of mine into a room.
fn speak(be: &Entity<Be>, cx: Cx, room: Id, body: &str) -> (Cx, Id) {
    let id = be.update_in(cx, |be, w, cx| { let (id, s) = raftmates_core::chat::send(be.s(), room, raftmates_core::chat::Said { body: body.into(), ..Default::default() }); be.act(s, w, cx); id });
    (rest(cx), id)
}
fn card(v: serde_json::Value) -> raftmates_core::link::Card { raftmates_core::link::Card::read(&v) }
#[test]
fn links_of_every_kind_are_drawn() {
    let (be, mut cx) = open(701);
    let r = room(&be, cx, "Xàm xí");
    cx = go(&be, cx, Route::Room(r));
    let urls: Vec<String> = brands::BRANDS.iter().map(|b| format!("https://{}/a-b/c", b.at[0])).chain(["https://nơi-lạ.vn/bài?x=1#y".into(), "http://a.vn".into(), "https://xn--ni-l-hoa.vn/%E1%BA%A3%zz".into(), format!("https://dai.vn/{}", "x".repeat(1500))]).collect();
    let long = "Một cái tên dài 🎣 ".repeat(30);
    // Nothing known, everything known, only some of it, and closed to us; one at a time and many together.
    for (n, v) in [None, Some(serde_json::json!({"title": long, "description": format!("{long}\n\n{long}"), "site": "Nơi nào đó", "by": long, "on": 1_700_000_000_000i64, "image": true, "icon": true, "big": true})), Some(serde_json::json!({"title": "Tên", "site": "", "image": true})), Some(serde_json::json!({"title": "", "closed": true}))].into_iter().enumerate() {
        be.update(cx, |be, _| for u in &urls { match &v { Some(v) => be.cards.put(u, card(v.clone())), None => be.cards.clear() } });
        for (k, some) in urls.chunks(24).enumerate() {
            if n == 0 { cx = speak(&be, cx, r, &some.join(if k % 2 == 0 { "\n" } else { " và " })).0; for u in some.iter().take(6) { cx = speak(&be, cx, r, &format!("xem {u} đi")).0; } }
        }
        for much in 0..3 { for look in [1, 2] {
            be.update_in(cx, |be, w, cx| { be.prefs.links = much; crate::settings::set_theme(be, look, w, cx); });
            cx.simulate_resize(size(px(if look == 1 { 760. } else { 1280. }), px(820.)));
            for y in [90000., -700., -700., -700., -1400., -2100., -2800., -90000.] { cx = wheel(cx, y); }
        } }
    }
    // In a description, a document and on a canvas too.
    let i = named(&be, cx, "Vẽ lại chiếc bè nhìn từ trên xuống").id;
    be.update_in(cx, |be, w, cx| { let s = act::comment(be.s(), i, &urls[..30].join("\n"), None).1; be.act(s, w, cx); }); cx = rest(cx);
    let _ = go(&be, cx, Route::Issue(i));
    let (be, mut cx, page) = canvas(702);
    let u = "https://x.com/a/status/1";
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!(" {u} ")));
    cx = keys(cx, "ctrl-v");
    let l = lying(&be, cx, page).pop().unwrap();
    assert_eq!((l.t, &*l.txt, l.w, l.h), (What::Note, u, 200., 168.));
    be.update(cx, |be, cx| { be.cards.put(u, card(serde_json::json!({"title": "Mai (@mai)", "description": long, "on": 1}))); cx.notify(); }); cx = rest(cx);
    assert!(crate::links::name_of(u).is_some_and(|n| n.starts_with("Mai (@mai): Một cái tên")));
    for k in ["1", "+", "+", "+", "-", "-", "-", "-", "-", "-", "-", "-", "1"] { cx = keys(cx, k); }
}
#[test]
fn a_preview_is_hidden_and_shown_again() {
    let (be, mut cx) = open(703);
    let r = room(&be, cx, "Xàm xí");
    cx = go(&be, cx, Route::Room(r));
    let u = "https://drive.google.com/file/d/1/view";
    let (c, id) = speak(&be, cx, r, &format!("bản đồ {u}\n\nhttps://x.com/a/status/2")); cx = c;
    let body = |cx: &mut VisualTestContext| see(&be, cx, |be| be.s().messages[&id].body.to_string());
    let menu = |cx: Cx, url: &str, of: &str| { be.update_in(cx, |be, w, cx| crate::links::card_menu(be, crate::menu::Spot::At(point(px(500.), px(300.))), url.into(), of.into(), w, cx)); rest(cx) };
    let mine = format!("m{id}");
    cx = menu(cx, u, &mine); cx = keys(cx, "up enter");
    assert_eq!(body(cx), format!("bản đồ <{u}>\n\nhttps://x.com/a/status/2"));
    cx = menu(cx, "https://x.com/a/status/2", &mine); cx = keys(cx, "up enter");
    assert_eq!(body(cx), format!("bản đồ <{u}>\n\n<https://x.com/a/status/2>"));
    let again = see(&be, cx, |be| crate::links::unhide(be, &mine).is_some());
    assert!(again);
    be.update_in(cx, |be, w, cx| { let (k, id, new) = crate::links::shown(be, &mine).unwrap(); crate::links::rewrite(be, k, id, &new, w, cx); }); cx = rest(cx);
    assert_eq!(body(cx), format!("bản đồ {u}\n\nhttps://x.com/a/status/2"));
    // Not in what somebody else wrote.
    let other = see(&be, cx, |be| be.s().messages.values().find(|m| m.user_id != be.me() && m.deleted_at.is_none()).unwrap().id);
    assert!(see(&be, cx, |be| crate::links::unhide(be, &format!("m{other}")).is_none()));
}

/// Puts a talk under an issue, as if it had come from the server.
fn said(be: &Entity<Be>, cx: Cx, l: serde_json::Value) -> Cx {
    be.update_in(cx, |be, _, cx| { let c: Vec<Change> = l.as_array().unwrap().iter().map(|v| serde_json::from_value(serde_json::json!({"m": "comment", "id": v["id"], "v": v})).unwrap()).collect(); let q = be.e.store.cursor + 1; let i = c[0].v.as_ref().and_then(|v| v["issueId"].as_str()).and_then(Id::parse).unwrap(); be.e.store.load_details(i, q, &c); cx.notify(); });
    rest(cx)
}
#[test]
fn going_back_finds_the_tab_and_the_place() {
    let (be, mut cx) = open(71);
    let p = see(&be, cx, |be| be.s().issues.values().filter_map(|i| i.project_id).next().unwrap());
    cx = go(&be, cx, Route::Project(p));
    assert_eq!(see(&be, cx, |be| be.tab), crate::projects::Tab::Overview);
    let at = see(&be, cx, |_| crate::ui::spot_of("t-issues")).expect("the tab").center();
    cx.simulate_click(at, Modifiers::none());
    cx = rest(cx);
    assert_eq!(see(&be, cx, |be| be.tab), crate::projects::Tab::Issues);
    let i = see(&be, cx, |be| be.s().issues.values().find(|i| i.project_id == Some(p)).unwrap().id);
    cx = go(&be, cx, Route::Issue(i));
    cx = keys(cx, "alt-left");
    assert!(see(&be, cx, |be| be.route == Route::Project(p) && be.tab == crate::projects::Tab::Issues), "back on the same tab");
    cx = keys(cx, "alt-right");
    assert!(see(&be, cx, |be| be.route == Route::Issue(i)));
    // Coming from elsewhere, a project still opens on the tab it was left on.
    cx = go(&be, cx, Route::Home);
    cx = go(&be, cx, Route::Project(p));
    assert_eq!(see(&be, cx, |be| be.tab), crate::projects::Tab::Issues);
}
#[test]
fn a_long_talk_folds_and_the_newest_word_is_found() {
    let (be, mut cx) = open(72);
    let i = see(&be, cx, |be| be.s().issues.values().next().unwrap().id);
    let (me, other) = see(&be, cx, |be| (be.me().unwrap(), *be.s().users.keys().find(|u| Some(**u) != be.me()).unwrap()));
    let ids: Vec<Id> = (0..30).map(|_| Id::new()).collect();
    let now = date::now() - 3_600_000;
    let of = |n: usize, parent: Option<Id>, body: String| serde_json::json!({"id": ids[n], "issueId": i, "userId": if n % 2 == 0 { me } else { other }, "parentId": parent, "body": body, "createdAt": now + n as i64 * 1000, "editedAt": null, "reactions": {}});
    let mut l: Vec<_> = (0..22).map(|n| of(n, None, format!("Lời số {n}\n\n{}", "một dòng nữa\n\n".repeat(n % 5)))).collect();
    l.extend((22..30).map(|n| of(n, Some(ids[20]), format!("Trả lời {n}"))));
    cx = said(&be, cx, l.into());
    cx = go(&be, cx, Route::Issue(i));
    let shown = |cx: &mut VisualTestContext, n: usize| { crate::ui::clear_spots(); be.update_in(cx, |_, _, cx| cx.notify()); cx.run_until_parked(); see(&be, cx, |_| crate::ui::spot_of(&format!("cmt-{}", ids[n]))) };
    assert!(shown(cx, 0).is_some() && shown(cx, 21).is_some() && shown(cx, 8).is_none(), "the middle waits");
    assert!(shown(cx, 22).is_none() && shown(cx, 29).is_some(), "only the last answers of a long talk");
    let in_view = |cx: &mut VisualTestContext, n: usize| { let b = shown(cx, n).expect("drawn"); let v = see(&be, cx, |be| be.scroll.bounds()); b.top() >= v.top() && b.top() < v.bottom() - px(20.) };
    assert!(!in_view(cx, 29));
    // To the newest, and to one that hides in the middle, and to an answer that hides.
    be.update_in(cx, |be, _, cx| crate::issue::aim_last(be, cx));
    cx = frames(cx);
    assert!(in_view(cx, 29), "the newest is in view");
    for n in [8, 23] { let id = ids[n]; be.update_in(cx, |be, _, cx| crate::issue::aim(be, id, cx)); cx = frames(cx); assert!(in_view(cx, n), "{n} is in view"); }
    // Settled: one line, for me too, until it is opened.
    let id = ids[20];
    be.update_in(cx, |be, w, cx| { let s = act::close_comment(&be.e.store, &be.s().comments[&id].clone(), true); be.act(s, w, cx); });
    cx = rest(cx);
    assert!(shown(cx, 20).is_some_and(|b| b.size.height < px(50.)) && shown(cx, 29).is_none());
    be.update_in(cx, |be, _, cx| crate::issue::aim(be, ids[29], cx));
    cx = frames(cx);
    assert!(in_view(cx, 29), "a settled talk opens for the one that is looked for");
    for story in [1, 2, 0] { for new in [true, false] { be.update_in(cx, |be, _, cx| { be.prefs.story = story; be.prefs.story_new = new; cx.notify(); }); cx = rest(cx); assert_eq!(shown(cx, 21).is_some(), story != 2); } }
}
#[test]
fn hands_of_every_colour_count_together() {
    let (be, mut cx) = open(73);
    let i = see(&be, cx, |be| be.s().issues.values().next().unwrap().id);
    let (me, us) = see(&be, cx, |be| (be.me().unwrap(), be.s().users.keys().copied().filter(|u| Some(*u) != be.me()).collect::<Vec<_>>()));
    see(&be, cx, |be| {
        let s = be.s();
        assert_eq!(crate::emoji::code_of(s, "👍🏿"), ":thumbs_up::skin-tone-6:");
        assert_eq!(crate::emoji::names(s, &[me], Some(me)), if t("a", "b") == "a" { "You" } else { "Bạn" });
        let two = crate::emoji::names(s, &[me, us[0], us[1]], Some(me));
        assert!(two.contains(&*s.users[&us[0]].name) && two.ends_with(t(" and you", " và bạn")) && two.matches(',').count() == 1, "{two}");
    });
    cx = go(&be, cx, Route::Issue(i));
    let id = Id::new();
    cx = said(&be, cx, serde_json::json!([{"id": id, "issueId": i, "userId": us[0], "parentId": null, "body": "Xong rồi", "createdAt": 5, "editedAt": null, "reactions": {"🙌🏿": [us[0]], "🙌": [us[1], me], "🎉": [us[0]]}}]));
    cx = rest(cx);
    assert!(see(&be, cx, |be| be.s().comments[&id].reactions.len() == 3));
}

// ---- calls
use crate::calls::{self, Pop, View};
use raftmates_core::engine::{Calling, Sits};
fn user(be: &Entity<Be>, cx: &mut VisualTestContext, n: usize) -> Id { see(be, cx, |be| { let me = be.me(); query::people(be.s(), false).into_iter().filter(|u| Some(u.id) != me).nth(n).unwrap().id }) }
/// The server says who sits in the call of this room: person, leg and what they have on.
fn seated(be: &Entity<Be>, cx: Cx, room: Id, at: i64, who: &[(Id, &str, &str)]) -> Cx {
    let who: Vec<Sits> = who.iter().map(|w| Sits { u: w.0, leg: w.1.into(), f: w.2.into() }).collect();
    be.update_in(cx, |be, w, cx| { be.e.calls.retain(|c| c.room != room); if let Some(f) = who.first() { let by = f.u; be.e.calls.push(Calling { room, at, by, who }); } calls::changed(be, w, cx); });
    rest(cx)
}
fn my_leg(be: &Entity<Be>, cx: &mut VisualTestContext) -> String { see(be, cx, |be| be.calls.now.as_ref().unwrap().leg.clone()) }
#[test]
fn a_call_rings_and_is_answered() {
    let (be, mut cx) = open(41);
    be.update_in(cx, |be, _, _| { be.e.net = raftmates_core::engine::Net::Online; });
    let (dm, me) = (room(&be, cx, ""), see(&be, cx, |be| be.me().unwrap()));
    let her = see(&be, cx, |be| talks::other(be.s(), &be.s().rooms[&dm]).unwrap().id);
    let now = date::now();
    // An old call doesn't ring, a new one does, and it stops when she gives up.
    cx = seated(&be, cx, dm, now - 90_000, &[(her, "her0", "")]);
    assert!(see(&be, cx, |be| be.calls.ring.is_none()));
    cx = seated(&be, cx, dm, now, &[]);
    cx = seated(&be, cx, dm, now, &[(her, "her1", "")]);
    assert!(see(&be, cx, |be| be.calls.ring.as_ref().is_some_and(|r| r.by == her)));
    cx = seated(&be, cx, dm, now, &[]);
    assert!(see(&be, cx, |be| be.calls.ring.is_none()));
    // The next one is answered from the keyboard.
    cx = seated(&be, cx, dm, now + 1, &[(her, "her2", "")]);
    cx = keys(cx, "ctrl-shift-enter");
    assert!(see(&be, cx, |be| be.calls.ring.is_none() && be.route == Route::Room(dm) && be.calls.now.as_ref().is_some_and(|n| n.room == dm)));
    let mine = my_leg(&be, cx);
    cx = seated(&be, cx, dm, now + 1, &[(her, "her2", "m"), (me, &mine, "")]);
    assert_eq!(see(&be, cx, |be| be.calls.now.as_ref().unwrap().mates.len()), 2);
    // Microphone, sound, hand: also while writing.
    cx = write(cx, "xin chào");
    cx = keys(cx, "ctrl-shift-m"); assert!(see(&be, cx, |be| be.calls.now.as_ref().unwrap().mute));
    cx = keys(cx, "ctrl-shift-d"); assert!(see(&be, cx, |be| { let n = be.calls.now.as_ref().unwrap(); n.mute && n.deaf }));
    // Listening again leaves the microphone as it was before.
    cx = keys(cx, "ctrl-shift-d"); assert!(see(&be, cx, |be| { let n = be.calls.now.as_ref().unwrap(); n.mute && !n.deaf }));
    cx = keys(cx, "ctrl-shift-d ctrl-shift-m"); assert!(see(&be, cx, |be| { let n = be.calls.now.as_ref().unwrap(); !n.mute && !n.deaf }));
    cx = keys(cx, "ctrl-shift-h"); assert!(see(&be, cx, |be| { let n = be.calls.now.as_ref().unwrap(); n.hand && n.everyone(me).iter().any(|m| m.leg == mine && m.has('h')) }));
    // It goes on elsewhere in the app, and the panel in the sidebar leads back.
    cx = go(&be, cx, Route::Home);
    assert!(see(&be, cx, |be| be.calls.now.is_some()));
    cx = keys(cx, "ctrl-shift-e");
    assert!(see(&be, cx, |be| be.calls.now.is_none()));
    // Not now.
    cx = seated(&be, cx, dm, now + 1, &[]);
    cx = seated(&be, cx, dm, now + 2, &[(her, "her3", "")]);
    cx = keys(cx, "ctrl-shift-backspace");
    assert!(see(&be, cx, |be| be.calls.ring.is_none() && be.calls.now.is_none()));
    // A second computer takes the call over.
    be.update_in(cx, |be, w, cx| calls::join(be, dm, w, cx)); cx = rest(cx);
    be.update_in(cx, |be, _, cx| calls::unseated(be, None, "moved", cx)); cx = rest(cx);
    assert!(see(&be, cx, |be| be.calls.now.is_none() && be.toasts.iter().any(|t| t.text.contains("máy khác"))));
    let _ = cx;
}
#[test]
fn a_call_draws_in_every_shape() {
    let (be, mut cx) = open(42);
    be.update_in(cx, |be, _, _| { be.e.net = raftmates_core::engine::Net::Online; });
    let r = room(&be, cx, "Xàm xí");
    let (me, now) = (see(&be, cx, |be| be.me().unwrap()), date::now() - 3_700_000);
    let l: Vec<Id> = (0..see(&be, cx, |be| query::people(be.s(), false).len() - 1)).map(|n| user(&be, cx, n)).collect();
    // Others talk: a line above the chat, and their names in the sidebar.
    cx = seated(&be, cx, r, now, &[(l[0], "a1", "s"), (l[1], "b1", "md")]);
    cx = go(&be, cx, Route::Room(r));
    let join = crate::ui::spot_of("t-more").unwrap();
    assert!(see(&be, cx, |be| calls::of_room(be, r).is_some() && be.calls.now.is_none()));
    let _ = join;
    be.update_in(cx, |be, w, cx| calls::join(be, r, w, cx)); cx = rest(cx);
    let mine = my_leg(&be, cx);
    let legs = ["a1", "b1", "c1", "d1", "e1", "f1", "g1", "h1", "i1", "j1", "k1"];
    for n in [1usize, 2, 4, 11] {
        let mut who: Vec<(Id, &str, &str)> = legs[..n].iter().enumerate().map(|(i, k)| (l[i % l.len()], *k, ["s", "md", "c", "h", "", "ms"][i % 6])).collect();
        who.push((me, &mine, ""));
        cx = seated(&be, cx, r, now, &who);
        assert_eq!(see(&be, cx, |be| be.calls.now.as_ref().unwrap().mates.len()), n + 1);
        for (w, h) in [(1280., 820.), (760., 480.), (1920., 1080.)] {
            cx.simulate_resize(size(px(w), px(h)));
            for v in [View::Half, View::Whole, View::Full] {
                be.update_in(cx, |be, w, cx| { calls::set_view(be, v, w, cx); if let Some(n) = &mut be.calls.now { n.speaking = ["a1".to_string()].into(); n.seen_by = ["b1".to_string()].into(); } cx.notify(); }); cx = rest(cx);
                for big in [None, Some(("a1".to_string(), raftmates_call::wire::Kind::Screen)), Some(("b1".to_string(), raftmates_call::wire::Kind::Camera))] { be.update_in(cx, |be, _, cx| { if let Some(n) = &mut be.calls.now { n.big = big; } cx.notify(); }); cx = rest(cx); }
            }
            be.update_in(cx, |be, w, cx| { calls::set_view(be, View::Half, w, cx); if let Some(n) = &mut be.calls.now { n.big = None; } cx.notify(); }); cx = rest(cx);
            for p in [Pop::React, Pop::Fun, Pop::Mate("a1".into())] { be.update_in(cx, |be, w, cx| calls::pop(be, p, "c-react".into(), w, cx)); cx = rest(cx); cx = keys(cx, "escape"); assert!(see(&be, cx, |be| be.calls.pop.is_none())); }
        }
    }
    cx.simulate_resize(size(px(1280.), px(820.)));
    // Looking at a screen: chosen by hand, along in the corner elsewhere, gone when it ends.
    be.update_in(cx, |be, _, cx| calls::open_screen(be, "a1", true, cx)); cx = go(&be, cx, Route::All);
    assert_eq!(see(&be, cx, |be| calls::floating(be).map(|f| f.0)), Some("a1".into()));
    cx = seated(&be, cx, r, now, &[(l[0], "a1", ""), (l[1], "b1", ""), (me, &mine, "")]);
    assert!(see(&be, cx, |be| calls::floating(be).is_none() && be.calls.now.as_ref().unwrap().open.is_empty()));
    // An emoji flies on the stage. Too many at once are held back.
    cx = go(&be, cx, Route::Room(r));
    for _ in 0..30 { be.update_in(cx, |be, _, cx| calls::react(be, "🎉", cx)); }
    cx.run_until_parked();
    let rain = see(&be, cx, |be| be.calls.rain.clone());
    let n = rain.read_with(cx, |r, _| r.count());
    assert!((1..=10).contains(&n), "{n}");
    // Louder or softer for me alone, and kept.
    be.update_in(cx, |be, _, cx| calls::volume(be, "a1", l[0], Some(0.4), None, cx));
    assert_eq!(see(&be, cx, |be| be.prefs.voice.heard[&l[0]]), (0.4, 1.));
    be.update_in(cx, |be, _, cx| calls::volume(be, "a1", l[0], Some(1.), None, cx));
    assert!(see(&be, cx, |be| be.prefs.voice.heard.is_empty()));
    be.update_in(cx, |be, _, cx| calls::leave(be, true, cx));
    cx = rest(cx);
    // The settings, with both ways to speak.
    for push in [false, true] { be.update_in(cx, |be, _, cx| { be.prefs.voice.o.mic.push = push; be.prefs.voice.o.mic.gate = push.then_some(-40.); cx.notify(); }); cx = go(&be, cx, Route::Settings(Tab::Voice)); cx = go(&be, cx, Route::Home); }
    let _ = cx;
}
#[test]
fn what_a_call_left_is_shown() {
    let (be, mut cx) = open(43);
    let r = room(&be, cx, "Xàm xí");
    let (me, her) = (see(&be, cx, |be| be.me().unwrap()), user(&be, cx, 0));
    let n = date::now();
    let (c2, a) = hears(&be, cx, r, "linh", "📞 Cuộc gọi 2 phút, 2 người", serde_json::json!({"call": {"at": n - 125_000, "end": n, "who": [me, her], "missed": false}})); cx = c2;
    let (c2, b) = hears(&be, cx, r, "linh", "📞 Cuộc gọi nhỡ", serde_json::json!({"call": {"at": n - 9000, "end": n, "who": [her], "missed": true}})); cx = c2;
    cx = go(&be, cx, Route::Room(r));
    assert!(see(&be, cx, |be| be.s().messages[&a].call.as_ref().is_some_and(|c| c.who.len() == 2 && !c.missed) && be.s().messages[&b].call.as_ref().is_some_and(|c| c.missed)));
    let _ = cx;
}

#[test]
fn an_app_is_chosen_to_share() {
    use raftmates_call::screen::{Badge, Source, What};
    let (be, mut cx) = open(44);
    be.update_in(cx, |be, _, _| { be.e.net = raftmates_core::engine::Net::Online; });
    let r = room(&be, cx, "Xàm xí");
    be.update_in(cx, |be, w, cx| calls::join(be, r, w, cx)); cx = rest(cx);
    let one = |id: &str, what, app: &str, name: &str| Source { id: id.into(), what, name: name.into(), app: app.into(), pid: (what == What::Window).then_some(4242), badge: (app == "Krita").then(|| Badge { size: 2, data: vec![200; 16] }), w: 1200, h: 800 };
    let l = vec![one("m:0", What::Screen, "", "DP-1"), one("w:1", What::Window, "Krita", "bè.kra"), one("w:2", What::Window, "", "Tên cửa sổ rất dài để xem nó có bị cắt gọn trong một dòng hay không"), one("m:1", What::Screen, "", "DP-2")];
    let show = |be: &mut Be, l: Vec<Source>, w: &mut gpui::Window, cx: &mut gpui::Context<Be>| { be.show(crate::dialogs::Dialog::Share(calls::Sharing::of(l)), cx); w.focus(&be.focus.clone(), cx); };
    let at = |be: &Entity<Be>, cx: &mut VisualTestContext| see(be, cx, |be| match &be.dialog { Some(crate::dialogs::Dialog::Share(s)) => s.at.clone(), _ => None });
    be.update_in(cx, |be, w, cx| show(be, l.clone(), w, cx)); cx = rest(cx);
    // Programs come first, and the keys walk through all of them.
    assert_eq!(at(&be, cx).as_deref(), Some("w:1"));
    for (k, want) in [("right", "w:2"), ("down", "m:0"), ("right", "m:1"), ("right", "m:1"), ("left", "m:0"), ("up", "w:2")] { cx = keys(cx, k); assert_eq!(at(&be, cx).as_deref(), Some(want)); }
    // Every size and both languages of the way there; also with nothing open, before anything is known, and where the system asks.
    for l in [l.clone(), l[..1].to_vec(), vec![], vec![one("ask:w", What::Window, "", ""), one("ask:m", What::Screen, "", "")]] {
        for (w, h) in [(1280., 820.), (760., 480.)] { cx.simulate_resize(size(px(w), px(h))); be.update_in(cx, |be, w, cx| show(be, l.clone(), w, cx)); cx = rest(cx); }
    }
    cx = keys(cx, "escape");
    assert!(see(&be, cx, |be| be.dialog.is_none() && be.calls.now.is_some()));
    // The one that was chosen goes out, with its own sound only.
    let s = see(&be, cx, |be| calls::share_of(&be.prefs.voice, &l[1]));
    assert_eq!((s.source.as_str(), s.program.map(|p| (p.pid, p.name))), ("w:1", Some((4242, "Krita".to_string()))));
    assert!(see(&be, cx, |be| calls::share_of(&be.prefs.voice, &l[0]).program.is_none()));
    be.update_in(cx, |be, w, cx| show(be, l.clone(), w, cx)); cx = rest(cx);
    cx = keys(cx, "enter");
    assert!(see(&be, cx, |be| be.dialog.is_none()));
    be.update_in(cx, |be, _, cx| calls::leave(be, true, cx));
    let _ = cx;
}

// ---- several spaces in one window
const A: &str = "aaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbb";
fn front(cx: &mut VisualTestContext) -> Entity<Be> { cx.update(|_, cx| crate::spaces::shell().unwrap().read(cx).be.clone()) }
fn space(cx: &mut VisualTestContext, id: &str) -> Option<Entity<Be>> { cx.update(|_, cx| crate::spaces::shell().unwrap().read(cx).fleet.l.iter().find(|b| b.id == id).and_then(|b| b.be.clone())) }
fn names(cx: &mut VisualTestContext) -> Vec<String> { cx.update(|_, cx| crate::spaces::shell().unwrap().read(cx).fleet.l.iter().map(|b| b.name.clone()).collect()) }
fn unread(cx: &mut VisualTestContext, i: usize) -> usize { cx.update(|_, cx| crate::spaces::shell().unwrap().read(cx).fleet.l[i].unread) }
fn switch(cx: Cx, id: &str) -> Cx { let id = id.to_string(); cx.update(|w, cx| { crate::spaces::switch(&id, w, cx); }); rest(cx) }
/// Home with two more spaces, each with data of its own and a name of its own.
fn fleet(seed: u64) -> (Entity<Be>, Entity<Be>, Entity<Be>, Cx) {
    let (home, cx) = open(seed);
    home.update(cx, |be, _| be.e.reach("https://a.vn"));
    let v = json!({"here": "main", "spaces": [{"id": A, "name": "Dự án riêng", "key": "DAR", "role": "owner", "people": 1, "locked": false}, {"id": B, "name": "Board games", "key": "BG", "role": "member", "people": 3, "locked": false}]});
    cx.update(|w, cx| crate::spaces::told(&v, w, cx));
    let mut l = vec![];
    for (id, name) in [(A, "Dự án riêng"), (B, "Board games")] {
        let me = see(&home, cx, |be| be.me().unwrap());
        cx.update(|w, cx| crate::spaces::settle_in(id, name, "X", &json!({"id": id, "me": me, "token": "t"}), w, cx)).unwrap();
        let be = space(cx, id).unwrap();
        be.update_in(cx, |be, w, cx| {
            let mut c: Cache = serde_json::from_str(include_str!("sample.json")).unwrap();
            c.me = me;
            be.e.store = Store::from_cache(c, vec![]);
            let was = std::mem::replace(&mut be.e.phase, Phase::Ready);
            be.e.step(act::set("workspace", Id::WS, json!({"name": name})));
            be.settle(was, w, cx);
            cx.notify();
        });
        l.push(be);
    }
    let cx = rest(cx);
    (home, l[0].clone(), l[1].clone(), cx)
}

#[test]
fn spaces_stand_side_by_side() {
    let (home, a, b, mut cx) = fleet(91);
    assert_eq!(names(cx)[1..], ["Dự án riêng", "Board games"]);
    assert!(front(cx) == home && see(&home, cx, |b| b.front && b.home) && !see(&a, cx, |b| b.front || b.home));
    // What is open in one stays open while I am in another, to the last letter.
    cx = keys(cx, "c"); cx = write(cx, "Dở dang");
    let i = see(&home, cx, |be| be.s().issues.values().next().unwrap().id);
    cx = keys(cx, "alt-2");
    assert!(front(cx) == a && see(&a, cx, |b| b.front && b.draft.is_none() && b.route == Route::Home));
    cx = keys(cx, "g a"); assert!(see(&a, cx, |b| b.route == Route::All) && see(&home, cx, |b| b.route == Route::Home));
    cx = keys(cx, "alt-3 g d"); assert!(front(cx) == b && see(&b, cx, |b| b.route == Route::Docs) && see(&a, cx, |b| b.route == Route::All));
    cx = keys(cx, "alt-9"); assert!(front(cx) == b, "there is no ninth");
    cx = keys(cx, "alt-1");
    assert!(front(cx) == home && home.read_with(cx, |be, cx| be.draft.as_ref().is_some_and(|d| d.title.read(cx).text() == "Dở dang")));
    cx = keys(cx, "escape");
    // Something done here is done here alone.
    be_title(&home, cx, i, "Đổi ở nhóm đầu");
    assert!(see(&home, cx, |b| &*b.s().issues[&i].title == "Đổi ở nhóm đầu") && see(&a, cx, |b| &*b.s().issues[&i].title != "Đổi ở nhóm đầu"));
    // Every page of every space draws, also right after coming from another.
    for id in [A, B, "main"] { cx = switch(cx, id); let be = front(cx); for r in [Route::Home, Route::Inbox, Route::Chat, Route::Settings(Tab::Me), Route::Settings(Tab::People), Route::Settings(Tab::Group)] { cx = go(&be, cx, r); } }
}
fn be_title(be: &Entity<Be>, cx: &mut VisualTestContext, i: Id, s: &str) { let s = s.to_string(); be.update_in(cx, |be, w, cx| be.act(act::set("issue", i, json!({"title": s})), w, cx)); cx.run_until_parked(); }

#[test]
fn keys_for_agents_are_made_in_one_place() {
    let (home, a, _, mut cx) = fleet(98);
    // Behind and in front, with keys from before and without.
    for l in [vec![], vec![json!({"id": "x", "name": "Máy", "read": false, "usedAt": null})]] {
        cx = switch(cx, A); cx = go(&a, cx, Route::Home); cx = go(&a, cx, Route::Settings(Tab::Agents));
        a.update_in(cx, |be, _, cx| { be.settings.agents = Some(l.clone()); cx.notify(); }); cx = rest(cx);
        a.update_in(cx, |_, w, cx| crate::spaces::home_to(Tab::Agents, w, cx)); cx = rest(cx);
        assert!(front(cx) == home && see(&home, cx, |b| b.route == Route::Settings(Tab::Agents)));
        home.update_in(cx, |be, _, cx| { be.settings.agents = Some(l.clone()); cx.notify(); }); cx = rest(cx);
    }
    let _ = cx;
}
#[test]
fn settings_are_shared_and_habits_are_not() {
    let (home, a, _, mut cx) = fleet(92);
    cx = switch(cx, A);
    a.update_in(cx, |be, w, cx| { crate::settings::set_theme(be, 2, w, cx); be.prefs.mute = true; be.prefs.recent = vec![Id::new()]; be.prefs.shut.insert("x".into()); be.save_prefs(); });
    cx = switch(cx, "main");
    assert!(see(&home, cx, |b| b.prefs.theme == 2 && b.prefs.mute && b.prefs.recent.is_empty() && b.prefs.shut.is_empty() && b.prefs.space.is_empty()));
    // On disk home's file reads as it always did, so an older app finds what it knows.
    let (root, dir) = (see(&home, cx, |b| b.e.dir().clone()), see(&a, cx, |b| b.e.dir().clone()));
    assert_eq!(dir, root.join("s").join(A));
    let p: Prefs = raftmates_core::disk::load(&root.join("prefs.json")).unwrap(); assert!(p.theme == 2 && p.mute && p.recent.is_empty());
    let p: Prefs = raftmates_core::disk::load(&dir.join("prefs.json")).unwrap(); assert!(p.recent.len() == 1 && p.shut.contains("x"));
    // One behind that writes down something of its own doesn't bring old settings back.
    home.update_in(cx, |be, _, _| { be.prefs.volume = 2; be.save_prefs(); });
    a.update_in(cx, |be, _, _| { be.prefs.shut.insert("y".into()); be.save_prefs(); });
    let p: Prefs = raftmates_core::disk::load(&root.join("prefs.json")).unwrap(); assert!(p.volume == 2 && !p.shut.contains("y"));
    // The space in front is the one to begin with next time, once it has a session.
    cx = switch(cx, A);
    let p: Prefs = raftmates_core::disk::load(&root.join("prefs.json")).unwrap(); assert_eq!(p.space, A);
    let s = dir.join("session.json"); for _ in 0..200 { if s.is_file() { break; } std::thread::sleep(Duration::from_millis(10)); }
    assert_eq!(crate::spaces::first(&root, &p), Some(dir));
    assert_eq!(crate::spaces::first(&root, &Prefs { space: "../../etc".into(), ..p }), None);
    let _ = cx;
}

#[test]
fn preferences_survive_close_reload_and_an_incompatible_field() {
    let (home, a, _, mut cx) = fleet(185);
    let original_lang = lang::lang();
    cx = switch(cx, A);
    a.update_in(cx, |be, w, cx| {
        crate::settings::set_english(be, true, w, cx);
        crate::settings::set_theme(be, 2, w, cx);
        crate::settings::set_look(be, 3, cx);
        crate::settings::set_still(be, true, cx);
        be.prefs.mute = true; be.prefs.volume = 1; be.prefs.slim = true; be.prefs.links = 2;
        be.prefs.texts.insert("draft".into(), "private".into());
        be.save_prefs();
    });
    let root = see(&home, cx, |be| be.e.dir().clone());
    // A stale background space cannot replace the current device preferences.
    home.update_in(cx, |be, _, _| { be.prefs.shut.insert("home".into()); be.save_prefs(); });
    a.update_in(cx, |be, w, cx| be.put_away(w, cx));
    let path = root.join("prefs.json");
    let current: Prefs = disk::load_preferences(&path);
    assert!(current.en && current.theme == 2 && current.look == 3 && current.calm && current.mute && current.slim && current.volume == 1 && current.links == 2);
    crate::spaces::begin(&root, &current);
    let reopened = crate::spaces::prefs_of(&root, A);
    assert!(reopened.en && reopened.theme == 2 && reopened.look == 3 && reopened.calm && reopened.mute && reopened.slim);
    let safe: Prefs = disk::load(&path.with_extension("last-good.json")).expect("recovery preferences");
    assert!(safe.en && safe.theme == 2 && safe.texts.is_empty() && safe.draft.is_none() && safe.server.is_empty());
    let mut bad = serde_json::to_value(&current).unwrap();
    bad["voice"] = json!("old incompatible voice setting");
    std::fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
    let repaired: Prefs = disk::load_preferences(&path);
    assert!(repaired.en && repaired.theme == 2 && repaired.look == 3 && repaired.mute);
    lang::set_lang(original_lang);
    crate::theme::CHOICE.store(1, std::sync::atomic::Ordering::Relaxed);
    crate::theme::LOOK.store(0, std::sync::atomic::Ordering::Relaxed);
    crate::theme::set_calm(false);
    let _ = cx;
}

/// Somebody else says something in a room of a space.
fn told(be: &Entity<Be>, cx: Cx, body: &str) -> (Cx, Id) {
    let r = room(be, cx, "Xàm xí");
    let who = see(be, cx, |be| be.s().users.values().find(|u| Some(u.id) != be.me()).unwrap().handle.to_string());
    let (cx, _) = hears(be, cx, r, &who, body, json!({}));
    (cx, r)
}
#[test]
fn news_from_a_space_behind() {
    let (home, a, _, mut cx) = fleet(93);
    cx.update(|w, _| w.activate_window()); cx = rest(cx);
    cx = keys(cx, "c"); cx = write(cx, "Đang gõ");
    let r = room(&a, cx, "Xàm xí"); a.update_in(cx, |be, _, cx| { let n = be.s().rooms[&r].n; be.e.read_to(r, n); cx.notify(); }); cx = rest(cx);
    let before = unread(cx, 1);
    let (c, room) = told(&a, cx, "có tin mới"); cx = c;
    assert_eq!(unread(cx, 1), before + 1);
    // It is said here, with the name of the space, and it does not take the keys away.
    assert!(see(&home, cx, |b| b.toasts.iter().any(|t| t.space.as_deref() == Some(A) && t.open == Some(room) && t.text.starts_with("Dự án riêng · "))), "{:?}", see(&home, cx, |b| b.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>()));
    assert!(see(&a, cx, |b| b.toasts.is_empty()));
    cx = write(cx, " tiếp"); assert!(home.read_with(cx, |be, cx| be.draft.as_ref().unwrap().title.read(cx).text() == "Đang gõ tiếp"));
    // And it leads there.
    cx = keys(cx, "escape");
    home.update_in(cx, |_, w, cx| crate::spaces::open_there(A.into(), room, None, w, cx)); cx = rest(cx);
    assert!(front(cx) == a && see(&a, cx, |b| b.route == Route::Room(room)));
    // While I read along there, nothing piles up.
    let (c, _) = told(&a, cx, "đang đọc đây"); cx = c; assert!(see(&a, cx, |b| b.toasts.is_empty()));
    let _ = cx;
}
#[test]
fn a_call_goes_on_while_i_look_elsewhere() {
    let (home, a, b, mut cx) = fleet(94);
    for x in [&home, &a, &b] { x.update(cx, |be, _| be.e.net = raftmates_core::engine::Net::Online); }
    let room = |be: &Entity<Be>, cx: &mut VisualTestContext| see(be, cx, |be| raftmates_core::chat::rooms(be.s(), false).into_iter().find(|r| r.kind == RoomKind::Room).unwrap().id);
    let (ra, rb) = (room(&a, cx), room(&b, cx));
    cx = switch(cx, A);
    a.update_in(cx, |be, w, cx| crate::calls::join(be, ra, w, cx)); cx = rest(cx);
    cx = switch(cx, "main");
    assert!(see(&a, cx, |b| b.calls.now.is_some()) && see(&home, cx, |b| b.calls.now.is_none()));
    // Its buttons stand in the sidebar here, and its keys work.
    assert!(cx.update(|_, _| crate::ui::spot_of("ws")).is_some());
    cx = keys(cx, "ctrl-shift-m"); assert!(see(&a, cx, |b| b.calls.now.as_ref().unwrap().mute));
    // One call at a time, whichever space it is in.
    cx = switch(cx, B);
    b.update_in(cx, |be, w, cx| crate::calls::join(be, rb, w, cx)); cx = rest(cx);
    assert!(see(&a, cx, |b| b.calls.now.is_none()) && see(&b, cx, |b| b.calls.now.is_some()));
    // Somebody calls in another space: it can be answered from here, and that leads there.
    let (dm, who) = see(&a, cx, |be| { let me = be.me(); let who = *be.s().users.keys().find(|u| Some(**u) != me).unwrap(); let (id, st) = raftmates_core::chat::direct(be.s(), who).unwrap(); ((id, st), who) });
    a.update_in(cx, |be, _, _| if let Some(s) = dm.1 { be.e.step(s); });
    let line = json!({"t": "calls", "pass": true, "calls": [{"room": dm.0, "at": date::now(), "by": who, "who": [{"u": who, "leg": "xxxxx", "f": ""}]}]}).to_string();
    a.update_in(cx, |be, w, cx| be.hear_line(line, w, cx)); cx = rest(cx);
    assert!(see(&a, cx, |b| b.calls.ring.is_some()));
    cx = keys(cx, "ctrl-shift-enter");
    assert!(front(cx) == a); assert!(see(&b, cx, |b| b.calls.now.is_none())); assert_eq!(see(&a, cx, |b| b.calls.now.as_ref().map(|n| n.room)), Some(dm.0), "{:?}", see(&a, cx, |b| (b.e.net, b.toasts.iter().map(|t| t.text.clone()).collect::<Vec<_>>(), b.s().rooms.contains_key(&dm.0))));
    a.update(cx, |be, cx| crate::calls::leave(be, true, cx)); let _ = rest(cx);
}
#[test]
fn a_space_that_is_gone_leaves_nothing() {
    let (home, a, _, mut cx) = fleet(95);
    let dir = see(&a, cx, |b| b.e.dir().clone());
    cx = switch(cx, A);
    // I was taken out while it was in front.
    let v = json!({"here": "main", "spaces": [{"id": B, "name": "Board games", "key": "BG", "role": "member", "people": 3, "locked": false}]});
    cx.update(|w, cx| crate::spaces::told(&v, w, cx)); cx = rest(cx);
    assert!(front(cx) == home && names(cx).len() == 2 && space(cx, A).is_none());
    assert!(see(&home, cx, |b| b.toasts.iter().any(|t| t.text.contains("Dự án riêng"))));
    drop(a); cx = rest(cx);
    for _ in 0..200 { if !dir.exists() { break; } std::thread::sleep(Duration::from_millis(10)); }
    assert!(!dir.exists(), "nothing of it stays on this computer");
    // A list that can't be read, or a strange id, changes nothing.
    for v in [json!({}), json!({"spaces": [{"id": B}, {"id": "../../x"}, {"id": 7}]})] { cx.update(|w, cx| crate::spaces::told(&v, w, cx)); } cx = rest(cx);
    assert_eq!(names(cx).len(), 2);
    // Signing out anywhere signs out everywhere.
    cx = switch(cx, B); let b = front(cx); let dir = see(&b, cx, |b| b.e.dir().clone());
    b.update_in(cx, |be, w, cx| crate::settings::sign_out(be, w, cx)); cx = rest(cx); cx = keys(cx, "enter"); drop(b); cx = rest(cx);
    assert!(front(cx) == home && names(cx).len() == 1 && see(&home, cx, |b| b.e.phase == Phase::Out && b.door.is_some()));
    for _ in 0..200 { if !dir.exists() { break; } std::thread::sleep(Duration::from_millis(10)); }
    assert!(!dir.exists());
}
#[test]
fn a_locked_space_asks_for_the_old_password() {
    let (home, a, _, mut cx) = fleet(96);
    let lock = |on: bool| json!({"spaces": [{"id": A, "name": "", "key": "", "role": "owner", "people": 0, "locked": on}, {"id": B, "name": "Board games", "key": "BG", "locked": false}]});
    cx.update(|w, cx| crate::spaces::told(&lock(true), w, cx));
    assert_eq!(names(cx)[1], "Dự án riêng", "its name is known from before");
    a.update_in(cx, |be, w, cx| { let was = be.e.phase; be.e.sign_out(); be.settle(was, w, cx); }); cx = rest(cx);
    assert!(front(cx) == home && see(&home, cx, |b| b.door.is_none()));
    cx = switch(cx, A);
    assert!(see(&a, cx, |b| b.door.as_ref().is_some_and(|d| d.step == crate::auth::Step::Locked)));
    cx = write(cx, "mật khẩu cũ"); cx = keys(cx, "enter");
    assert!(see(&a, cx, |b| b.door.as_ref().is_some_and(|d| !d.busy)), "home has no connection here, so it can be tried again");
    cx = keys(cx, "alt-1"); let _ = cx;
}
#[test]
fn making_one_and_going_in_by_a_link() {
    assert_eq!(["Board games", "Dự án riêng", "Game", "Đá", "2 bạn", "🎮", "a b c d e f"].map(crate::spaces::key_of), ["BG", "DAR", "GAM", "DA", "B", "RM", "ABCD"]);
    let (home, a, _, mut cx) = fleet(97);
    home.update_in(cx, crate::spaces::create); cx = rest(cx);
    cx = keys(cx, "enter");
    assert!(see(&home, cx, |b| matches!(&b.dialog, Some(crate::dialogs::Dialog::Form(f)) if f.error.is_some() && !f.busy)), "it needs a name");
    cx = keys(cx, "escape");
    // A link to something in another space of mine opens there. A stranger's server stays shut.
    let i = see(&a, cx, |b| { let s = b.s(); b.e.store.issue_key(s.issues.values().find(|i| i.trashed_at.is_none()).unwrap()) });
    home.update_in(cx, |be, w, cx| be.outside(&format!("raftmates://a.vn/s/{A}/issue/{i}"), w, cx)); cx = rest(cx);
    assert!(front(cx) == a && see(&a, cx, |b| matches!(b.route, Route::Issue(_))));
    a.update_in(cx, |be, w, cx| be.outside(&format!("raftmates://b.vn/s/{B}/issue/{i}"), w, cx)); cx = rest(cx);
    assert!(front(cx) == a && see(&a, cx, |b| b.toasts.iter().any(|t| t.bad)));
    let _ = cx;
}

#[test]
fn emoji_picker_hover_keeps_geometry() {
    use std::{cell::RefCell, rc::Rc};
    let (be, mut cx) = open(182);
    let original = lang::lang();
    for language in [lang::Lang::Vi, lang::Lang::En] {
        lang::set_lang(language);
        let short = crate::emoji::all().iter().filter(|e| !e.skin).min_by_key(|e| e.name().chars().count()).unwrap();
        let long = crate::emoji::all().iter().filter(|e| !e.skin).max_by_key(|e| e.name().chars().count()).unwrap();
        for (width, height) in [(1366., 768.), (760., 480.)] {
            cx.simulate_resize(size(px(width), px(height)));
            let selected = Rc::new(RefCell::new(None));
            let output = selected.clone();
            be.update_in(cx, |be, w, cx| {
                be.prefs.emoji = vec![short.c.into(), long.c.into()];
                crate::emoji::open(be, crate::menu::Spot::At(point(px(width - 30.), px(height - 40.))), true, w, cx, move |_, p, _, _| *output.borrow_mut() = Some(p.key()));
            });
            cx = rest(cx);
            let bounds = |label: &str| crate::ui::spot_of(label).unwrap_or_else(|| panic!("missing {label}"));
            let panel = bounds("emoji-picker-layout");
            let cells = [bounds("emoji-cell-1-0"), bounds("emoji-cell-1-1")];
            assert!(panel.size.width >= px(340.) && panel.size.width <= px(362.));
            for i in 0..16 {
                let cell = cells[i % 2];
                cx.simulate_mouse_move(cell.center(), None, Modifiers::default());
                cx = rest(cx);
                assert_eq!(bounds("emoji-picker-layout"), panel, "picker moved after hover {i} in {language:?}");
                assert_eq!(bounds("emoji-cell-1-0"), cells[0]);
                assert_eq!(bounds("emoji-cell-1-1"), cells[1]);
            }
            cx.simulate_click(cells[1].center(), Modifiers::default());
            cx = rest(cx);
            assert_eq!(selected.borrow().as_deref(), Some(long.c));
            assert!(see(&be, cx, |be| be.picker.is_none()));
        }
    }
    lang::set_lang(original);
}

#[test]
fn reaction_count_changes_keep_chip_geometry_and_paused_sync_is_visible() {
    let (be, mut cx) = open(183);
    let r = room(&be,cx,"Xàm xí");
    cx = go(&be,cx,Route::Room(r));
    let people = see(&be,cx,|be|be.s().users.keys().copied().collect::<Vec<_>>());
    assert!(people.len() >= 3);
    let (c,id)=hears(&be,cx,r,"dang","Reaction geometry audit",json!({"reactions":{"😂":[people[0]],"🎉":[people[1],people[2]]}}));
    cx=c;
    let original=lang::lang();
    for language in [lang::Lang::En,lang::Lang::Vi] {
        lang::set_lang(language);
        for (width,height) in [(1366.,768.),(760.,480.)] {
            cx.simulate_resize(size(px(width),px(height)));
            // Reset counts before each pass so that popularity reverses, without changing which chips exist.
            let set=|cx: Cx, count: usize| {
                be.update_in(cx,|be,_,cx| {
                    let mut m=serde_json::to_value(&*be.e.store.messages[&id]).unwrap();
                    m["reactions"]=json!({"😂":people[..count].to_vec(),"🎉":[people[1],people[2]]});
                    be.e.store.apply(be.e.store.cursor+1,&[Change{m:"message".into(),id,v:Some(m)}]);cx.notify();
                });
                rest(cx)
            };
            cx=set(cx,1);
            let bounds=|emoji:&str|crate::ui::spot_of(&format!("rx-m{id}-{emoji}")).expect("reaction chip rendered");
            let before=[bounds("😂"),bounds("🎉")];
            cx=set(cx,3);
            assert_eq!([bounds("😂"),bounds("🎉")],before,"count changes must not reorder or resize chips");
        }
    }
    lang::set_lang(original);
    cx=go(&be,cx,Route::Home);
    be.update_in(cx,|be,_,cx| {
        be.e.mutate(vec![raftmates_core::store::op("message.send",json!({"roomId":r,"body":"kept"}))],vec![]);
        be.e.store.pending[0].paused=true;cx.notify();
    });
    cx=rest(cx);
    let at=crate::ui::spot_of("retry-outbox").expect("paused sync has a retry control").center();
    assert!(see(&be,cx,|be|be.e.outbox_paused()));
    cx.simulate_click(at,Modifiers::default());cx=rest(cx);
    assert!(!see(&be,cx,|be|be.e.outbox_paused()));
    assert!(see(&be,cx,|be|be.e.unsent()>0),"retry never drops the local change");
}

/// Use real event dispatch and measured hitboxes, not direct route mutation for the click.
#[test]
fn breadcrumbs_are_not_window_drag_regions_and_keep_navigation_history() {
    let (be, mut cx) = open(186);
    let (issue, parent, project) = see(&be, cx, |b| {
        let i = b.s().issues.values().find(|i| i.parent_id.is_some() && i.project_id.is_some()).unwrap();
        (i.id, i.parent_id.unwrap(), i.project_id.unwrap())
    });
    let (page, page_parent) = see(&be, cx, |b| {
        let p = b.s().pages.values().find(|p| p.parent_id.is_some()).unwrap();
        (p.id, p.parent_id.unwrap())
    });
    let (project_page, page_project) = see(&be, cx, |b| {
        let p = b.s().pages.values().find(|p| p.project_id.is_some()).unwrap();
        (p.id, p.project_id.unwrap())
    });
    let original = lang::lang();
    let geometry = |cx: &mut VisualTestContext| cx.update(|w, _| (w.window_bounds(), w.is_maximized(), w.is_fullscreen()));
    let click = |cx: Cx, key: &str, count: usize, to: Route| {
        let crumb = crate::ui::spot_of(key).unwrap_or_else(|| panic!("missing crumb {key}"));
        let drag = crate::ui::spot_of("top-drag").expect("a separate drag strip");
        assert!(crumb.size.width >= px(12.) && crumb.size.height == px(26.), "{key}: {crumb:?}");
        assert!(crumb.right() <= drag.left(), "{key} overlaps the native drag strip");
        let before = geometry(cx);
        let presses = crate::shell::grip_presses();
        let p = crumb.center();
        cx.simulate_mouse_move(p, None, Modifiers::default());
        cx.simulate_event(gpui::MouseDownEvent { position: p, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: count, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position: p, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: count });
        let cx = rest(cx);
        assert_eq!(see(&be, cx, |b| b.route.clone()), to, "{key} is an ordinary click");
        assert_eq!(geometry(cx), before, "{key} must preserve the entire window geometry/state");
        assert_eq!(crate::shell::grip_presses(), presses, "{key} dispatched window drag/maximize");
        cx
    };
    for language in [lang::Lang::En, lang::Lang::Vi] {
        lang::set_lang(language);
        for (w,h) in [(760.,480.), (1024.,640.), (1366.,768.), (1920.,1080.)] {
            cx.simulate_resize(size(px(w),px(h)));
            cx = go(&be,cx,Route::Issue(issue));
            // One ordinary click and one click-count=2 event cover the native titlebar conflict.
            cx = click(cx,"cr-i",1,Route::Issue(parent));
            cx = keys(cx,"alt-left"); assert_eq!(see(&be,cx,|b|b.route.clone()),Route::Issue(issue));
            cx = keys(cx,"alt-right"); assert_eq!(see(&be,cx,|b|b.route.clone()),Route::Issue(parent));
            cx = go(&be,cx,Route::Issue(issue));
            cx = click(cx,"cr-i",2,Route::Issue(parent));
            cx = go(&be,cx,Route::Issue(issue));
            cx = click(cx,"cr-p",1,Route::Project(project));
            cx = go(&be,cx,Route::Page(page));
            cx = click(cx,&format!("cr-{page_parent}"),1,Route::Page(page_parent));
            cx = go(&be,cx,Route::Page(page));
            cx = click(cx,"cr-docs",2,Route::Docs);
            cx = go(&be,cx,Route::Page(project_page));
            cx = click(cx,"cr-proj",1,Route::Project(page_project));
        }
    }
    // A first grip press followed by navigation must not arm a double-click on the new page.
    cx = go(&be,cx,Route::Issue(issue));
    let at = crate::ui::spot_of("top-drag").unwrap().center();
    cx.simulate_mouse_move(at,None,Modifiers::default());
    cx.simulate_click(at,Modifiers::default());
    cx = go(&be,cx,Route::Issue(parent));
    assert!(crate::ui::spot_of("top-drag").unwrap().contains(&at), "same screen point is still inside the new drag strip");
    let presses = crate::shell::grip_presses();
    let before = geometry(cx);
    let second = |cx: Cx, p: Point<Pixels>| {
        cx.simulate_mouse_move(p,None,Modifiers::default());
        cx.simulate_event(gpui::MouseDownEvent { position: p, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 2, first_mouse: false });
        cx.simulate_event(gpui::MouseUpEvent { position: p, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: 2 });
        rest(cx)
    };
    cx = second(cx, at);
    assert_eq!(crate::shell::grip_presses(),presses);
    assert_eq!(geometry(cx),before);
    // A genuine double-click in the same blank drag space remains valid.
    cx.simulate_click(at,Modifiers::default());
    let first = crate::shell::grip_presses();
    cx = second(cx, at);
    assert_eq!(crate::shell::grip_presses(),first+1);
    // A real held-pointer movement, not a normal click, starts Linux's WM drag.
    #[cfg(not(windows))]
    {
        let n = crate::shell::grip_presses();
        cx.simulate_mouse_down(at,MouseButton::Left,Modifiers::default());
        assert_eq!(crate::shell::grip_presses(),n);
        let moved = point(at.x+px(12.),at.y);
        cx.simulate_mouse_move(moved,Some(MouseButton::Left),Modifiers::default());
        cx.simulate_mouse_up(moved,MouseButton::Left,Modifiers::default());
        assert_eq!(crate::shell::grip_presses(),n+1);
    }
    lang::set_lang(original);
    let _ = cx;
}
