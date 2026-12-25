//! The key to speak, which has to be noticed also while another program is in front, such as a game.

use crate::device::Running;

/// A key by the name the settings keep, with the numbers X11 and Windows know it by.
pub const KEYS: [(&str, u32, i32); 6] = [("ctrl-right", 0xffe4, 0xA3), ("alt-right", 0xffea, 0xA5), ("`", 0x60, 0xC0), ("f8", 0xffc5, 0x77), ("f9", 0xffc6, 0x78), ("capslock", 0xffe5, 0x14)];

struct End(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Drop for End { fn drop(&mut self) { self.0.store(true, std::sync::atomic::Ordering::Relaxed); } }

/// Tells whether the key is down, each time that changes. None where the system lets no program see the keys of others.
pub fn watch(key: &str, f: impl Fn(bool) + Send + 'static) -> Option<Running> {
    let k = *KEYS.iter().find(|k| k.0 == key)?;
    let mut down = look(k)?;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let end = End(stop.clone());
    std::thread::Builder::new().name("call-key".into()).spawn(move || {
        let mut was = false;
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            let Some(now) = down() else { break };
            if now != was { was = now; f(now); }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        if was { f(false); }
    }).ok()?;
    Some(Running(Box::new(end)))
}
type Look = Box<dyn FnMut() -> Option<bool> + Send>;
#[cfg(target_os = "linux")]
fn look(k: (&str, u32, i32)) -> Option<Look> {
    use x11rb::{connection::Connection, protocol::xproto::ConnectionExt};
    if crate::screen::on_wayland() { return None; }
    let (c, _) = x11rb::connect(None).ok()?;
    let (lo, hi) = (c.setup().min_keycode, c.setup().max_keycode);
    let m = c.get_keyboard_mapping(lo, hi - lo + 1).ok()?.reply().ok()?;
    let per = m.keysyms_per_keycode as usize;
    // On many layouts the right Alt key goes by another name.
    let also = if k.1 == 0xffea { 0xfe03 } else { k.1 };
    let codes: Vec<usize> = m.keysyms.chunks(per.max(1)).enumerate().filter(|(_, s)| s.first().is_some_and(|x| *x == k.1 || *x == also)).map(|(i, _)| i + lo as usize).collect();
    if codes.is_empty() { return None; }
    Some(Box::new(move || { let r = c.query_keymap().ok()?.reply().ok()?; Some(codes.iter().any(|c| r.keys[c / 8] >> (c % 8) & 1 == 1)) }))
}
#[cfg(windows)]
fn look(k: (&str, u32, i32)) -> Option<Look> { let v = k.2; Some(Box::new(move || Some(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(v) } as u16 & 0x8000 != 0))) }
#[cfg(not(any(windows, target_os = "linux")))]
fn look(_: (&str, u32, i32)) -> Option<Look> { None }
