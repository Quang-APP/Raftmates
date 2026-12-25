//! Screens and windows of X11, read through shared memory.

use super::{Over, See, Source, Still, What};
use crate::device::Running;
use std::sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}};
use std::time::{Duration, Instant};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::composite::{self, ConnectionExt as _};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shm::{self, ConnectionExt as _};
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;

type E<T> = Result<T, Box<dyn std::error::Error>>;
fn open() -> E<(RustConnection, Window)> { let (c, n) = x11rb::connect(None)?; let r = c.setup().roots[n].root; Ok((c, r)) }
fn atom(c: &RustConnection, n: &str) -> E<Atom> { Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom) }

pub fn sources() -> E<Vec<Source>> {
    let (c, root) = open()?;
    let mut v = vec![];
    for (n, m) in c.randr_get_monitors(root, true)?.reply()?.monitors.iter().enumerate() {
        let name = c.get_atom_name(m.name)?.reply().map(|a| String::from_utf8_lossy(&a.name).into_owned()).unwrap_or_default();
        v.push(Source { id: format!("m:{n}"), what: What::Screen, name, w: m.width as usize, h: m.height as usize });
    }
    if v.is_empty() { let g = c.get_geometry(root)?.reply()?; v.push(Source { id: "m:0".into(), what: What::Screen, name: String::new(), w: g.width as usize, h: g.height as usize }); }
    let (list, name, utf8, pid, kind, normal) = (atom(&c, "_NET_CLIENT_LIST_STACKING")?, atom(&c, "_NET_WM_NAME")?, atom(&c, "UTF8_STRING")?, atom(&c, "_NET_WM_PID")?, atom(&c, "_NET_WM_WINDOW_TYPE")?, atom(&c, "_NET_WM_WINDOW_TYPE_NORMAL")?);
    let l = c.get_property(false, root, list, AtomEnum::WINDOW, 0, 4096)?.reply()?;
    for w in l.value32().into_iter().flatten().collect::<Vec<_>>().into_iter().rev() {
        let one = || -> E<Option<Source>> {
            // Showing this very window would be a picture in a picture without end.
            if c.get_property(false, w, pid, AtomEnum::CARDINAL, 0, 1)?.reply()?.value32().and_then(|mut v| v.next()) == Some(std::process::id()) { return Ok(None); }
            if c.get_window_attributes(w)?.reply()?.map_state != MapState::VIEWABLE { return Ok(None); }
            let t = c.get_property(false, w, kind, AtomEnum::ATOM, 0, 8)?.reply()?;
            if t.value32().is_some_and(|mut v| { let l: Vec<_> = v.by_ref().collect(); !l.is_empty() && !l.contains(&normal) }) { return Ok(None); }
            let g = c.get_geometry(w)?.reply()?;
            if g.width < 80 || g.height < 60 { return Ok(None); }
            let mut n = c.get_property(false, w, name, utf8, 0, 1024)?.reply()?.value;
            if n.is_empty() { n = c.get_property(false, w, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 1024)?.reply()?.value; }
            if n.is_empty() { return Ok(None); }
            Ok(Some(Source { id: format!("w:{w}"), what: What::Window, name: String::from_utf8_lossy(&n).into_owned(), w: g.width as usize, h: g.height as usize }))
        };
        // A window may close while it is asked.
        if let Ok(Some(s)) = one() { v.push(s); }
    }
    Ok(v)
}

/// Memory that the X server writes straight into.
struct Shared { seg: shm::Seg, at: *mut u8, len: usize }
struct Eye { c: RustConnection, root: Window, win: Option<Window>, pix: Pixmap, area: (i16, i16, u16, u16), mem: Option<Shared>, slow: Vec<u8>, cursor: bool, shm: bool }
unsafe impl Send for Eye {}
impl Eye {
    fn new(id: &str) -> E<Eye> {
        let (c, root) = open()?;
        let shm = c.extension_information(shm::X11_EXTENSION_NAME)?.is_some() && c.shm_query_version()?.reply().is_ok_and(|v| (v.major_version, v.minor_version) >= (1, 2));
        let cursor = c.xfixes_query_version(4, 0)?.reply().is_ok();
        let mut e = Eye { c, root, win: None, pix: 0, area: (0, 0, 0, 0), mem: None, slow: vec![], cursor, shm };
        match id.split_once(':') {
            Some(("m", n)) => {
                let l = e.c.randr_get_monitors(root, true)?.reply()?.monitors;
                e.area = match l.get(n.parse::<usize>()?) { Some(m) => (m.x, m.y, m.width, m.height), None => { let g = e.c.get_geometry(root)?.reply()?; (0, 0, g.width, g.height) } };
            }
            Some(("w", w)) => {
                let w: Window = w.parse()?;
                e.c.composite_query_version(0, 4)?.reply()?;
                // Then the window has a picture of its own, also where others lie on top of it.
                e.c.composite_redirect_window(w, composite::Redirect::AUTOMATIC)?.check()?;
                e.win = Some(w);
                e.size()?;
            }
            _ => return Err("no such source".into()),
        }
        Ok(e)
    }
    /// Follows a window that changed its size.
    fn size(&mut self) -> E<()> {
        let Some(w) = self.win else { return Ok(()) };
        if self.c.get_window_attributes(w)?.reply()?.map_state != MapState::VIEWABLE { return Err("hidden".into()); }
        let g = self.c.get_geometry(w)?.reply()?;
        if self.pix == 0 || (g.width, g.height) != (self.area.2, self.area.3) {
            if self.pix != 0 { self.c.free_pixmap(self.pix)?; }
            self.pix = self.c.generate_id()?;
            self.c.composite_name_window_pixmap(w, self.pix)?.check()?;
            self.area = (0, 0, g.width, g.height);
        }
        Ok(())
    }
    fn look(&mut self) -> E<Still<'_>> {
        self.size()?;
        let (x, y, w, h) = self.area;
        let from = if self.win.is_some() { self.pix } else { self.root };
        let len = w as usize * h as usize * 4;
        if self.shm && self.mem.as_ref().is_none_or(|m| m.len < len) { self.forget(); self.mem = self.share(len).ok(); self.shm = self.mem.is_some(); }
        let data: &mut [u8] = match &self.mem {
            Some(m) => { self.c.shm_get_image(from, x, y, w, h, !0, ImageFormat::Z_PIXMAP.into(), m.seg, 0)?.reply()?; unsafe { std::slice::from_raw_parts_mut(m.at, len) } }
            None => { self.slow = self.c.get_image(ImageFormat::Z_PIXMAP, from, x, y, w, h, !0)?.reply()?.data; if self.slow.len() < len { return Err("this screen has too few colours".into()); } &mut self.slow }
        };
        if self.cursor && let Ok(p) = self.c.xfixes_get_cursor_image()?.reply() {
            let (mut ox, mut oy) = (p.x as i32 - p.xhot as i32 - x as i32, p.y as i32 - p.yhot as i32 - y as i32);
            if let Some(win) = self.win { let t = self.c.translate_coordinates(self.root, win, p.x, p.y)?.reply()?; ox = t.dst_x as i32 - p.xhot as i32; oy = t.dst_y as i32 - p.yhot as i32; }
            for cy in 0..p.height as i32 { for cx in 0..p.width as i32 {
                let (px, py) = (ox + cx, oy + cy);
                if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 { continue; }
                let s = p.cursor_image[(cy * p.width as i32 + cx) as usize].to_le_bytes();
                let d = &mut data[(py as usize * w as usize + px as usize) * 4..][..3];
                for (d, s) in d.iter_mut().zip(s) { *d = (s as u32 + *d as u32 * (255 - (p.cursor_image[(cy * p.width as i32 + cx) as usize] >> 24)) / 255).min(255) as u8; }
            } }
        }
        Ok(Still { data, stride: w as usize * 4, w: w as usize, h: h as usize })
    }
    fn share(&self, len: usize) -> E<Shared> {
        let seg = self.c.generate_id()?;
        let r = self.c.shm_create_segment(seg, len as u32, false)?.reply()?;
        use std::os::fd::AsRawFd;
        let at = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, r.shm_fd.as_raw_fd(), 0) };
        if at == libc::MAP_FAILED { return Err("no memory to share".into()); }
        Ok(Shared { seg, at: at as *mut u8, len })
    }
    fn forget(&mut self) { if let Some(m) = self.mem.take() { let _ = self.c.shm_detach(m.seg); unsafe { libc::munmap(m.at.cast(), m.len); } } }
}
impl Drop for Eye { fn drop(&mut self) { self.forget(); } }

struct End(Arc<AtomicBool>);
impl Drop for End { fn drop(&mut self) { self.0.store(true, Relaxed); } }
pub fn watch(id: &str, fps: u32, mut see: See, over: Over) -> Result<Running, String> {
    let mut e = Eye::new(id).map_err(|e| e.to_string())?;
    e.look().map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let end = End(stop.clone());
    std::thread::Builder::new().name("call-screen".into()).spawn(move || {
        let step = Duration::from_secs_f64(1.0 / fps.max(1) as f64);
        let (mut next, mut bad) = (Instant::now(), 0);
        while !stop.load(Relaxed) {
            match e.look() {
                Ok(s) => { bad = 0; see(s); }
                // Put away for a while, or closed for good?
                Err(x) => {
                    bad += 1;
                    if x.to_string() == "hidden" { std::thread::sleep(Duration::from_millis(250)); }
                    else if bad > 20 || e.win.is_some_and(|w| e.c.get_window_attributes(w).ok().is_none_or(|r| r.reply().is_err())) { if !stop.load(Relaxed) { over("closed".into()); } return; }
                    else { if e.pix != 0 { e.pix = 0; } std::thread::sleep(Duration::from_millis(50)); }
                }
            }
            next = (next + step).max(Instant::now());
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
    }).map_err(|e| e.to_string())?;
    Ok(Running(Box::new(end)))
}
pub fn glance(id: &str) -> E<(usize, usize, Vec<u8>)> { let mut e = Eye::new(id)?; e.cursor = false; let s = e.look()?; Ok((s.w, s.h, s.data[..s.w * s.h * 4].to_vec())) }
