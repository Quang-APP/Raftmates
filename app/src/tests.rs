//! The whole window, driven by keys and clicks as a person would, with the real layout and fonts but no screen.
//! It opens on made-up data (sample.json) and never touches the network.
use core::prelude::v1::test;
use std::{sync::Arc, time::Duration};

use raftmates_core::{engine::{Engine, Phase}, store::{Cache, Store}, *};
use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, ScrollDelta, ScrollWheelEvent, TestAppContext, TestDispatcher, VisualTestContext, point, px, size};

use crate::{app::{Be, Prefs, Route, Shell, Tab}, field::{Field, Kind}};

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
    let (mut e, rx) = Engine::open(dir);
    e.alone = true;
    if signed_in {
        let c: Cache = serde_json::from_str(include_str!("sample.json")).unwrap();
        e.store = Store::from_cache(c, vec![]);
        e.phase = Phase::Ready;
    }
    let (shell, cx) = cx.add_window_view(move |w, cx| {
        let be = gpui::AppContext::new(cx, |cx| Be::new(e, rx, Prefs { theme: 1, ..Prefs::default() }, w, cx));
        crate::set_be(be.downgrade());
        Shell { be, splash: None }
    });
    cx.simulate_resize(size(px(1280.), px(820.)));
    let be = cx.update(|_, cx| shell.read(cx).be.clone());
    (be, cx)
}
/// Lets everything that was started come to rest, animations included.
fn rest(cx: Cx) -> Cx { cx.run_until_parked(); cx.executor().advance_clock(Duration::from_millis(400)); cx.run_until_parked(); cx }
fn keys(cx: Cx, k: &str) -> Cx { cx.simulate_keystrokes(k); rest(cx) }
fn write(cx: Cx, s: &str) -> Cx { cx.simulate_input(s); rest(cx) }
fn go(be: &Entity<Be>, cx: Cx, r: Route) -> Cx { be.update_in(cx, |be, w, cx| be.go(r, w, cx)); rest(cx) }
fn see<R>(be: &Entity<Be>, cx: &mut VisualTestContext, f: impl FnOnce(&Be) -> R) -> R { be.read_with(cx, |be, _| f(be)) }
fn named(be: &Entity<Be>, cx: &mut VisualTestContext, title: &str) -> Arc<Issue> { see(be, cx, |be| be.s().issues.values().find(|i| &*i.title == title).cloned()).unwrap_or_else(|| panic!("no issue {title}")) }

const TABS: [Tab; 12] = [Tab::Me, Tab::App, Tab::People, Tab::Labels, Tab::Emoji, Tab::Steps, Tab::Templates, Tab::Group, Tab::Agents, Tab::Tools, Tab::Storage, Tab::Backup];
fn places(be: &Entity<Be>, cx: &mut VisualTestContext) -> Vec<Route> {
    let mut l = vec![Route::Home, Route::Inbox, Route::All, Route::Trash, Route::Cycles, Route::Projects, Route::Docs];
    see(be, cx, |be| {
        let s = be.s();
        l.extend(s.views.keys().map(|i| Route::View(*i))); l.extend(s.cycles.keys().map(|i| Route::Cycle(*i)));
        l.extend(s.projects.keys().map(|i| Route::Project(*i))); l.extend(s.issues.keys().map(|i| Route::Issue(*i))); l.extend(s.pages.keys().map(|i| Route::Page(*i)));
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
    // And back through all of them.
    for _ in 0..80 { cx = keys(cx, "alt-left"); }
    assert!(see(&be, cx, |be| be.route == Route::Home));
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
        assert_eq!(now != was, !matches!(r, Route::All | Route::View(_) | Route::Cycle(_)), "{r:?}");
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

fn play(seed: u64, steps: usize) {
    let (mut be, mut cx) = open(seed);
    let mut d = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut told: Vec<String> = vec![];
    // What was done last is printed when it breaks, so the same can be done again.
    struct Tell(*const Vec<String>, u64);
    impl Drop for Tell { fn drop(&mut self) { if std::thread::panicking() { let l = unsafe { &*self.0 }; eprintln!("seed {} after {} steps, last: {:#?}", self.1, l.len(), &l[l.len().saturating_sub(12)..]); } } }
    let _tell = Tell(&told, seed);
    for _ in 0..steps {
        let what = d.n(100);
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
            95..=97 => { let l = places(&be, cx); let r = d.of(&l).clone(); told.push(format!("go {r:?}")); be.update_in(cx, |be, w, cx| be.go(r, w, cx)); }
            _ => { told.push("wait".into()); cx.executor().advance_clock(Duration::from_millis(d.n(3000) as u64)); }
        }
        cx.run_until_parked();
        // Signed out by a click on it: come back in.
        if see(&be, cx, |be| be.e.phase == Phase::Out) { told.push("signed out".into()); (be, cx) = open(seed + told.len() as u64); }
        see(&be, cx, |be| { let s = be.s(); for i in s.issues.values() { assert!(s.statuses.contains_key(&i.status_id), "an issue without a status"); } });
    }
}
#[test] fn any_order_1() { for s in 100..104 { play(s, 500); } }
#[test] fn any_order_2() { for s in 200..204 { play(s, 500); } }
#[test] fn any_order_3() { for s in 300..304 { play(s, 500); } }
#[test] fn any_order_4() { for s in 400..404 { play(s, 500); } }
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

/// For long runs by hand: RAFTMATES_PLAY=first,how many,steps cargo test --bin be -- --ignored long_play
#[test]
#[ignore]
fn long_play() { let v: Vec<u64> = std::env::var("RAFTMATES_PLAY").unwrap_or("1000,20,1000".into()).split(',').filter_map(|x| x.parse().ok()).collect(); for s in v[0]..v[0] + v[1] { play(s, v[2] as usize); } }
