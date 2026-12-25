//! Raftmates: issues, cycles and projects for a small group of friends.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app; mod auth;
mod board; mod calls; mod chat; mod create; mod cues; mod cycles; mod dialogs; mod doc; mod draw; mod emoji; mod field; mod home; mod icons; mod issue; mod issues; mod links;
mod lists; mod media; mod menu; mod motion; mod projects; mod raft; mod sea; mod settings; mod shell; mod sound; mod splash; mod stage; mod system; mod theme; mod ui; mod view;
#[cfg(test)]
mod tests;

use std::{borrow::Cow, cell::RefCell, sync::atomic::Ordering::Relaxed};

use raftmates_core::{disk, engine::Engine, lang};
use gpui::*;

use crate::{app::{Be, Prefs, Shell}, system::trace};

thread_local! { static BE: RefCell<Option<WeakEntity<Be>>> = const { RefCell::new(None) }; }
/// The app's state, for elements that are drawn without it at hand.
pub fn be() -> Option<WeakEntity<Be>> { BE.with(|b| b.borrow().clone()) }
pub fn set_be(b: WeakEntity<Be>) { BE.with(|x| *x.borrow_mut() = Some(b)); }

pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    macro_rules! f { ($($n:literal),+) => { vec![$(Cow::Borrowed(include_bytes!(concat!("../assets/fonts/", $n)).as_slice())),+] } }
    f!("BeBrands.ttf","BeDisplay.ttf","BeIcons.ttf","BeMono.ttf","BeSans-Bold.ttf","BeSans-Italic.ttf","BeSans-Medium.ttf","BeSans-Regular.ttf","BeSans-SemiBold.ttf")
}

fn main() {
    trace("start");
    let link = std::env::args().nth(1).unwrap_or_default();
    if link == "--version" { println!("Raftmates {}", system::VERSION); return; }
    #[cfg(target_os = "linux")]
    system::pick_drivers();
    system::tidy_heap();
    let after = system::after_update();
    let dir = disk::home();
    if let Some(old) = disk::old_home(&dir) { disk::move_in(&dir, &old, std::time::Duration::from_secs(if after { 8 } else { 1 })); }
    let Some(only) = system::only(&dir, &link, after) else { return };
    #[cfg(target_os = "linux")]
    if after { std::thread::spawn(system::new_icon); }
    system::note_crashes(dir.clone());
    let prefs: Prefs = disk::load(&dir.join("prefs.json")).unwrap_or_default();
    lang::set_lang(if prefs.en { lang::Lang::En } else { lang::Lang::Vi });
    theme::CHOICE.store(prefs.theme, Relaxed);
    theme::LOOK.store(prefs.look, Relaxed);
    theme::SCENE.store(prefs.scene, Relaxed);
    theme::set_calm(prefs.calm);
    trace("settings read");
    let (engine, news) = Engine::open(dir);
    trace("data read");
    gpui_platform::application().run(move |cx| {
        trace("connected to the screen");
        let _ = cx.text_system().add_fonts(fonts());
        cx.set_reduce_motion(prefs.calm);
        theme::set_dark(cx.window_appearance());
        let b = prefs.size.map(|(x, y, w, h, _)| Bounds::new(point(px(x), px(y)), size(px(w.max(760.)), px(h.max(480.))))).filter(|b| cx.displays().iter().any(|d| d.bounds().intersects(b))).unwrap_or_else(|| Bounds::centered(None, size(px(1280.), px(820.)), cx));
        let max = prefs.size.is_some_and(|s| s.4);
        let opened = cx.open_window(WindowOptions {
            window_bounds: Some(if max { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }),
            titlebar: Some(TitlebarOptions { title: Some("Raftmates".into()), appears_transparent: true, traffic_light_position: None }),
            app_id: Some(system::ID.into()), window_min_size: Some(size(px(760.), px(480.))), window_decorations: Some(WindowDecorations::Client), ..Default::default()
        }, move |w, cx| {
            trace("window made");
            // Not when a link is waiting to be opened.
            let opening = !prefs.no_splash && !prefs.calm && link.is_empty();
            let be = cx.new(|cx| Be::new(engine, news, prefs, w, cx));
            if opening { be.update(cx, |be, _| be.landed = false); }
            set_be(be.downgrade());
            let b2 = be.clone();
            w.on_window_should_close(cx, move |w, cx| { b2.update(cx, |be, cx| be.quit(w, cx)); false });
            if let Some(rx) = only.links.clone() {
                let b3 = be.downgrade();
                w.spawn(cx, async move |cx| { while let Ok(l) = rx.recv().await { let _ = b3.update_in(cx, |be, w, cx| { w.activate_window(); if !l.is_empty() { be.outside(&l, w, cx); } }); } }).detach();
            }
            if !link.is_empty() { be.update(cx, |be, cx| be.outside(&link, w, cx)); }
            w.on_next_frame(|_, _| trace("first picture"));
            cx.new(|cx| { cx.observe_window_appearance(w, |_, w, cx| { theme::set_dark(w.appearance()); cx.refresh_windows(); }).detach(); cx.observe_window_activation(w, |s: &mut Shell, w, cx| { let on = w.is_window_active(); if on { theme::stir(12); } else { gpui::art::rest(); } s.be.update(cx, |be, cx| { if on { be.e.wake(); } chat::front(be, on, w, cx); cx.notify(); }); }).detach(); let splash = opening.then(crate::splash::Splash::new); Shell { be, splash } })
        });
        cx.spawn(async move |cx| if let Err(e) = opened.await { system::all_drivers(); eprintln!("Raftmates: {e:#}"); cx.update(|cx| cx.quit()); }).detach();
        let _wake = cx.on_system_wake(|cx| { if let Some(b) = be() { let _ = b.update(cx, |be, cx| { be.e.wake(); cx.notify(); }); } });
        _wake.detach();
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
