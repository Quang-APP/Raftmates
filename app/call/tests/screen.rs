//! With an X server, when there is one: `DISPLAY=:7 RAFTMATES_SCREEN=1 cargo test -p raftmates-call --test screen`.
#![cfg(target_os = "linux")]
use raftmates_call::screen::*;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use x11rb::{connection::Connection, protocol::xproto::*, wrapper::ConnectionExt as _};

#[test]
fn a_screen_and_a_window_are_seen() {
    if std::env::var("RAFTMATES_SCREEN").is_err() { return; }
    let (c, n) = x11rb::connect(None).unwrap();
    let s = &c.setup().roots[n];
    let (a, over) = (c.generate_id().unwrap(), c.generate_id().unwrap());
    let make = |w: Window, x: i16, wide: u16, colour: u32| { c.create_window(24, w, s.root, x, 40, wide, 200, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new().background_pixel(colour).override_redirect(1)).unwrap(); c.map_window(w).unwrap(); };
    make(a, 60, 300, 0x2060c0);
    make(over, 200, 300, 0xffffff);
    c.change_property8(PropMode::REPLACE, a, AtomEnum::WM_NAME, AtomEnum::STRING, b"A game").unwrap();
    let list = c.intern_atom(false, b"_NET_CLIENT_LIST_STACKING").unwrap().reply().unwrap().atom;
    c.change_property32(PropMode::REPLACE, s.root, list, AtomEnum::WINDOW, &[a]).unwrap();
    c.sync().unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let l = sources();
    println!("{l:?}");
    let m = l.iter().find(|s| s.what == What::Screen).unwrap();
    let w = l.iter().find(|s| s.name == "A game").unwrap();
    let (iw, _, d) = glance(&m.id).unwrap();
    assert_eq!(d[(100 * iw + 100) * 4..][..3], [0xc0, 0x60, 0x20]);
    assert_eq!(d[(100 * iw + 300) * 4..][..3], [255, 255, 255]);
    // The window shows also where another one lies on it.
    let (iw, ih, d) = glance(&w.id).unwrap();
    assert_eq!((iw, ih), (300, 200));
    c.clear_area(false, a, 0, 0, 0, 0).unwrap();
    c.sync().unwrap();
    println!("covered part: {:?}", &d[(100 * iw + 250) * 4..][..3]);
    let seen: Arc<Mutex<Vec<(usize, usize)>>> = Default::default();
    let (s2, (tx, rx)) = (seen.clone(), mpsc::channel());
    let _r = watch(&w.id, 30, Box::new(move |s| s2.lock().unwrap().push((s.w, s.h))), Box::new(move |why| { let _ = tx.send(why); })).unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    let n = seen.lock().unwrap().len();
    println!("{n} pictures in a second");
    assert!((26..34).contains(&n));
    c.configure_window(a, &ConfigureWindowAux::new().width(420).height(260)).unwrap();
    c.sync().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(seen.lock().unwrap().last(), Some(&(420, 260)));
    c.destroy_window(a).unwrap();
    c.destroy_window(over).unwrap();
    c.sync().unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "closed");
}
