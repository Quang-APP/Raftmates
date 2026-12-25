//! Screens on Wayland: the system asks what may be seen, and PipeWire brings the pictures. Its library is loaded only when somebody shares.

use super::{Over, See, Source, Still, What};
use crate::device::Running;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}, mpsc};
use std::time::{Duration, Instant};

/// Nobody may look at the windows of others here. But the question can be put for only one kind, and not every desktop offers both.
pub fn sources() -> Vec<Source> {
    use ashpd::desktop::screencast::{Screencast, SourceType};
    static KINDS: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    let (window, screen) = *KINDS.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("call-portal".into()).spawn(move || { let _ = tx.send(async_io::block_on(async { Screencast::new().await?.available_source_types().await })); });
        match rx.recv_timeout(Duration::from_millis(1500)) { Ok(Ok(k)) if !k.is_empty() => (k.contains(SourceType::Window), k.contains(SourceType::Monitor)), _ => (true, true) }
    });
    let one = |id: &str, what| Source { id: id.into(), what, name: String::new(), app: String::new(), pid: None, badge: None, w: 0, h: 0 };
    let mut v = vec![];
    if window { v.push(one("ask:w", What::Window)); }
    if screen { v.push(one("ask:m", What::Screen)); }
    v
}
pub fn watch(id: &str, fps: u32, see: See, over: Over) -> Result<Running, String> {
    let window = id == "ask:w";
    let (tx, rx) = mpsc::channel::<Result<(), String>>();
    let stop = Arc::new(AtomicBool::new(false));
    let end = End(stop.clone());
    // The question may stay open for as long as the person likes, so this waits on a thread of its own.
    std::thread::Builder::new().name("call-portal".into()).spawn(move || {
        async_io::block_on(async move {
            use ashpd::desktop::{PersistMode, screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType}};
            let ask = async {
                let p = Screencast::new().await?;
                let s = p.create_session(Default::default()).await?;
                p.select_sources(&s, SelectSourcesOptions::default().set_cursor_mode(CursorMode::Embedded).set_sources(ashpd::enumflags2::BitFlags::from(if window { SourceType::Window } else { SourceType::Monitor })).set_multiple(false).set_persist_mode(PersistMode::DoNot)).await?.response()?;
                let r = p.start(&s, None, Default::default()).await?.response()?;
                let n = r.streams().first().map(|s| s.pipe_wire_node_id());
                let fd = p.open_pipe_wire_remote(&s, Default::default()).await?;
                Ok::<_, ashpd::Error>((s, n, fd))
            };
            let (session, node, fd) = match ask.await { Ok((s, Some(n), fd)) => (s, n, fd), Ok(_) => { let _ = tx.send(Err("cancelled".into())); return } Err(e) => { let _ = tx.send(Err(if matches!(e, ashpd::Error::Response(_)) { "cancelled".into() } else { e.to_string() })); return } };
            let ended = Arc::new(AtomicBool::new(false));
            match Stream::open(fd, node, fps, see, ended.clone()) {
                Err(e) => { let _ = tx.send(Err(e)); }
                Ok(_stream) => {
                    let _ = tx.send(Ok(()));
                    while !stop.load(Relaxed) && !ended.load(Relaxed) { async_io::Timer::after(Duration::from_millis(100)).await; }
                    if !stop.load(Relaxed) { over("closed".into()); }
                }
            }
            let _ = session.close().await;
        });
    }).map_err(|e| e.to_string())?;
    rx.recv().map_err(|_| "the system did not answer".to_string())??;
    Ok(Running(Box::new(end)))
}
struct End(Arc<AtomicBool>);
impl Drop for End { fn drop(&mut self) { self.0.store(true, Relaxed); } }

// ---- PipeWire, as far as it is needed here
type P = *mut c_void;
#[repr(C)]
struct Events { version: u32, destroy: Option<unsafe extern "C" fn(P)>, state: Option<unsafe extern "C" fn(P, c_int, c_int, *const c_char)>, control: P, io: P, param: Option<unsafe extern "C" fn(P, u32, *const u32)>, add: P, remove: P, process: Option<unsafe extern "C" fn(P)>, drained: P, command: P, trigger: P }
#[repr(C)]
struct Chunk { offset: u32, size: u32, stride: i32, flags: i32 }
#[repr(C)]
struct Data { kind: u32, flags: u32, fd: i64, from: u32, most: u32, data: *mut u8, chunk: *mut Chunk }
#[repr(C)]
struct Buffer { metas: u32, datas: u32, meta: P, data: *mut Data }
#[repr(C)]
struct Held { buffer: *mut Buffer }
macro_rules! lib { ($($n:ident: $t:ty = $s:literal;)*) => {
    struct Lib { $($n: $t,)* }
    impl Lib { fn load() -> Result<Lib, String> { unsafe {
        let l = libc::dlopen(c"libpipewire-0.3.so.0".as_ptr(), libc::RTLD_NOW);
        if l.is_null() { return Err("PipeWire is missing, which sharing a screen on Wayland needs".into()); }
        Ok(Lib { $($n: { let p = libc::dlsym(l, $s.as_ptr()); if p.is_null() { return Err("PipeWire is too old".into()); } std::mem::transmute::<P, $t>(p) },)* })
    } } }
} }
lib! {
    init: unsafe extern "C" fn(P, P) = c"pw_init";
    loop_new: unsafe extern "C" fn(*const c_char, P) -> P = c"pw_thread_loop_new";
    loop_get: unsafe extern "C" fn(P) -> P = c"pw_thread_loop_get_loop";
    loop_start: unsafe extern "C" fn(P) -> c_int = c"pw_thread_loop_start";
    loop_stop: unsafe extern "C" fn(P) = c"pw_thread_loop_stop";
    loop_free: unsafe extern "C" fn(P) = c"pw_thread_loop_destroy";
    context: unsafe extern "C" fn(P, P, usize) -> P = c"pw_context_new";
    context_free: unsafe extern "C" fn(P) = c"pw_context_destroy";
    connect: unsafe extern "C" fn(P, c_int, P, usize) -> P = c"pw_context_connect_fd";
    disconnect: unsafe extern "C" fn(P) -> c_int = c"pw_core_disconnect";
    props: unsafe extern "C" fn(*const c_char) -> P = c"pw_properties_new_string";
    stream: unsafe extern "C" fn(P, *const c_char, P) -> P = c"pw_stream_new";
    stream_free: unsafe extern "C" fn(P) = c"pw_stream_destroy";
    listen: unsafe extern "C" fn(P, P, *const Events, P) = c"pw_stream_add_listener";
    begin: unsafe extern "C" fn(P, c_int, u32, c_int, *const *const u32, u32) -> c_int = c"pw_stream_connect";
    update: unsafe extern "C" fn(P, *const *const u32, u32) -> c_int = c"pw_stream_update_params";
    take: unsafe extern "C" fn(P) -> *mut Held = c"pw_stream_dequeue_buffer";
    give: unsafe extern "C" fn(P, *mut Held) -> c_int = c"pw_stream_queue_buffer";
}
struct Inner { lib: Lib, stream: P, see: See, w: usize, h: usize, swap: bool, step: Duration, next: Instant, turned: Vec<u8>, ended: Arc<AtomicBool> }
struct Stream { round: P, ctx: P, core: P, inner: *mut Inner, hook: Box<[u64; 8]>, events: Box<Events> }

/// The system's own way to write down what is wanted: a list of (key, value), each with its size and kind.
fn pod(kind: u32, id: u32, props: &[(u32, Vec<u32>)]) -> Vec<u32> {
    let mut b = vec![kind, id];
    for (k, v) in props { b.extend([*k, 0]); b.extend(v); if b.len() % 2 == 1 { b.push(0); } }
    let mut o = vec![b.len() as u32 * 4, 15];
    o.extend(b);
    o
}
fn id(v: u32) -> Vec<u32> { vec![4, 3, v] }
fn choice(how: u32, size: u32, kind: u32, v: &[u32]) -> Vec<u32> { let mut o = vec![16 + v.len() as u32 * 4, 19, how, 0, size, kind]; o.extend(v); o }
/// Reads a value back: only plain ones, as the answer has them.
fn read(p: *const u32, key: u32) -> Option<Vec<u32>> {
    unsafe {
        if p.is_null() { return None; }
        let (n, kind) = (*p as usize / 4, *p.add(1));
        if kind != 15 { return None; }
        let b = std::slice::from_raw_parts(p.add(2), n);
        let mut at = 2;
        while at + 4 <= n {
            let (k, size) = (b[at], b[at + 2] as usize / 4);
            let v = b.get(at + 4..at + 4 + size)?;
            // One value may still be wrapped as a choice of one.
            if k == key { return Some(if b[at + 3] == 19 { v.get(4..)?.to_vec() } else { v.to_vec() }); }
            at += 4 + size + size % 2;
        }
        None
    }
}
unsafe extern "C" fn on_state(d: P, _: c_int, now: c_int, _: *const c_char) { let i = unsafe { &mut *(d as *mut Inner) }; if now <= 0 && !i.stream.is_null() { i.ended.store(true, Relaxed); } }
unsafe extern "C" fn on_param(d: P, what: u32, p: *const u32) {
    let i = unsafe { &mut *(d as *mut Inner) };
    if what != 4 || p.is_null() { return; }
    if let Some(s) = read(p, 0x20003) && s.len() >= 2 { i.w = s[0] as usize; i.h = s[1] as usize; }
    i.swap = read(p, 0x20001).is_some_and(|f| matches!(f.first(), Some(7 | 11)));
    // Plain memory only; pictures that stay on the graphics card would need its driver.
    let b = pod(0x40004, 5, &[(6, choice(4, 4, 4, &[1 << 1 | 1 << 2]))]);
    unsafe { (i.lib.update)(i.stream, &b.as_ptr(), 1); }
}
unsafe extern "C" fn on_process(d: P) {
    unsafe {
        let i = &mut *(d as *mut Inner);
        // Only the newest counts.
        let mut b = (i.lib.take)(i.stream);
        if b.is_null() { return; }
        loop { let n = (i.lib.take)(i.stream); if n.is_null() { break; } (i.lib.give)(i.stream, b); b = n; }
        let now = Instant::now();
        let x = &*(*b).buffer;
        if x.datas > 0 && !x.data.is_null() && now + Duration::from_millis(3) >= i.next {
            let v = &*x.data;
            if !v.data.is_null() && !v.chunk.is_null() && i.w > 0 && i.h > 0 {
                let c = &*v.chunk;
                let stride = if c.stride > 0 { c.stride as usize } else { i.w * 4 };
                let need = stride * (i.h - 1) + i.w * 4;
                if c.size > 0 && c.flags & 1 == 0 && stride >= i.w * 4 && c.offset as usize + need <= v.most as usize {
                    i.next = (i.next + i.step).max(now);
                    let s = std::slice::from_raw_parts(v.data.add(c.offset as usize), need);
                    if i.swap { i.turned.resize(need, 0); for (o, p) in i.turned.chunks_exact_mut(4).zip(s.chunks_exact(4)) { o.copy_from_slice(&[p[2], p[1], p[0], p[3]]); } (i.see)(Still { data: &i.turned, stride, w: i.w, h: i.h }); }
                    else { (i.see)(Still { data: s, stride, w: i.w, h: i.h }); }
                }
            }
        }
        (i.lib.give)(i.stream, b);
    }
}
impl Stream {
    fn open(fd: OwnedFd, node: u32, fps: u32, see: See, ended: Arc<AtomicBool>) -> Result<Stream, String> {
        let lib = Lib::load()?;
        unsafe {
            (lib.init)(std::ptr::null_mut(), std::ptr::null_mut());
            let name: &CStr = c"raftmates-screen";
            let round = (lib.loop_new)(name.as_ptr(), std::ptr::null_mut());
            if round.is_null() { return Err("PipeWire did not start".into()); }
            let ctx = (lib.context)((lib.loop_get)(round), std::ptr::null_mut(), 0);
            let core = if ctx.is_null() { ctx } else { (lib.connect)(ctx, fd.into_raw_fd(), std::ptr::null_mut(), 0) };
            if core.is_null() { if !ctx.is_null() { (lib.context_free)(ctx); } (lib.loop_free)(round); return Err("PipeWire did not answer".into()); }
            let props = (lib.props)(c"media.type=Video media.category=Capture media.role=Screen".as_ptr());
            let s = (lib.stream)(core, name.as_ptr(), props);
            let inner = Box::into_raw(Box::new(Inner { lib, stream: std::ptr::null_mut(), see, w: 0, h: 0, swap: false, step: Duration::from_secs_f64(1.0 / fps.max(1) as f64), next: Instant::now(), turned: vec![], ended }));
            let i = &mut *inner;
            let n = std::ptr::null_mut();
            let me = Stream { round, ctx, core, inner, hook: Box::new([0; 8]), events: Box::new(Events { version: 0, destroy: None, state: Some(on_state), control: n, io: n, param: Some(on_param), add: n, remove: n, process: Some(on_process), drained: n, command: n, trigger: n }) };
            if s.is_null() { return Err("PipeWire has no room for this".into()); }
            (i.lib.listen)(s, me.hook.as_ptr() as P, &*me.events, inner as P);
            let f = pod(0x40003, 3, &[
                (1, id(2)), (2, id(1)), (0x20001, choice(3, 4, 3, &[8, 8, 12, 7, 11])), (0x20003, choice(1, 8, 10, &[1920, 1080, 1, 1, 8192, 8192])), (0x20004, choice(1, 8, 11, &[fps, 1, 0, 1, 240, 1])),
            ]);
            let r = (i.lib.begin)(s, 0, node, 1 | 4, &f.as_ptr(), 1);
            if r < 0 { i.stream = s; return Err("the screen can't be read".into()); }
            i.stream = s;
            (i.lib.loop_start)(round);
            Ok(me)
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let i = Box::from_raw(self.inner);
            (i.lib.loop_stop)(self.round);
            if !i.stream.is_null() { (i.lib.stream_free)(i.stream); }
            (i.lib.disconnect)(self.core);
            (i.lib.context_free)(self.ctx);
            (i.lib.loop_free)(self.round);
        }
        let _ = (&self.hook, &self.events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// With PipeWire and a made-up camera: `RAFTMATES_PIPEWIRE=<node>`.
    #[test]
    fn pictures_come_through_pipewire() {
        let Some(node) = std::env::var("RAFTMATES_PIPEWIRE").ok().and_then(|n| n.parse().ok()) else { return };
        let s = std::os::unix::net::UnixStream::connect(format!("{}/pipewire-0", std::env::var("XDG_RUNTIME_DIR").unwrap())).unwrap();
        let (tx, rx) = mpsc::channel();
        let ended = Arc::new(AtomicBool::new(false));
        let st = Stream::open(s.into(), node, 30, Box::new(move |s| { let m = s.h / 2 * s.stride + s.w / 14 * 4; let _ = tx.send((s.w, s.h, s.stride, [s.data[m], s.data[m + 1], s.data[m + 2]])); }), ended.clone()).unwrap();
        let mut n = 0;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(3) { if let Ok(x) = rx.recv_timeout(Duration::from_millis(500)) { if n == 0 { println!("{x:?}"); } n += 1; } }
        println!("{n} pictures in three seconds");
        drop(st);
        assert!(n > 45);
    }
}
