//! Pictures on screen, files on their way up and down.

use std::{cell::RefCell, collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicU64, Ordering::Relaxed}}, time::Instant};

use raftmates_core::{act, disk, io::{self, ApiError, Http, Progress}, md, shrink, *};
use gpui::{prelude::*, *};
use serde_json::json;

use crate::{app::*, field::Field, icons::Icon, theme::*, ui::*};

/// What is kept in memory at most, and on disk.
const HOLD: usize = 36 << 20;
const HARD: usize = 96 << 20;
static CACHE_EPOCH: AtomicU64 = AtomicU64::new(0);
const DISK: u64 = 400 << 20;

struct Pic { img: Option<Arc<RenderImage>>, bytes: usize, used: Instant }
#[derive(Default)]
struct Shelf { pics: HashMap<String, Pic>, want: Vec<String>, going: Vec<String>, soft: HashMap<Id, Option<Arc<RenderImage>>> }
thread_local! { static OLD: RefCell<Vec<String>> = const { RefCell::new(vec![]) }; static SHELF: RefCell<Shelf> = RefCell::default(); }

fn look(key: String) -> Option<Arc<RenderImage>> {
    SHELF.with(|s| {
        let s = &mut *s.borrow_mut();
        if let Some(p) = s.pics.get_mut(&key) { p.used = Instant::now(); return p.img.clone(); }
        if !s.want.contains(&key) && !s.going.contains(&key) { s.want.push(key); }
        None
    })
}
/// A small picture, such as someone's face.
pub fn picture(id: Id) -> Option<Arc<RenderImage>> { look(format!("s{id}")) }
/// A picture at the size it has inside a text.
pub fn inline(id: Id) -> Option<Arc<RenderImage>> { look(format!("m{id}")) }
/// The whole picture.
pub fn full(id: Id) -> Option<Arc<RenderImage>> { look(format!("l{id}")) }
pub fn web(url: &str) -> Option<Arc<RenderImage>> { look(format!("p{url}")) }
/// The small icon of the site behind a link.
pub fn site_icon(url: &str) -> Option<Arc<RenderImage>> { look(format!("i{url}")) }
/// Forgets the pictures of a link, here and on disk, because there may be new ones.
pub fn drop_web(url: &str) { for k in ["p", "i"] { SHELF.with(|s| s.borrow_mut().pics.remove(&format!("{k}{url}"))); OLD.with(|o| o.borrow_mut().push(format!("{k}{url}"))); } }
/// A picture as large as it has to be, given in pixels of the screen. Until that size is there, another one stands in.
pub fn sized(id: Id, wide: f32, f: Option<&FileMeta>) -> Option<Arc<RenderImage>> {
    let small = f.and_then(|f| f.thumb_id).unwrap_or(id);
    let key = if wide <= 100. { format!("s{small}") } else if wide <= 380. { format!("q{small}") } else if wide <= 1200. { format!("m{id}") } else { format!("l{id}") };
    if let Some(i) = look(key) { return Some(i); }
    let any = SHELF.with(|s| { let s = s.borrow(); ["m", "q", "s", "l"].iter().find_map(|k| s.pics.get(&format!("{k}{}", if matches!(*k, "s" | "q") { small } else { id }))?.img.clone()) });
    any.or_else(|| f.and_then(soft))
}
/// `true` once it is known that there is no such picture.
pub fn missing(key: &str) -> bool { SHELF.with(|s| s.borrow().pics.get(key).is_some_and(|p| p.img.is_none())) }
/// The soft colours that stand in until a picture is there.
fn soft(f: &FileMeta) -> Option<Arc<RenderImage>> {
    let h = f.hash.as_ref()?;
    SHELF.with(|s| { let mut s=s.borrow_mut(); if s.soft.len()>=512 && !s.soft.contains_key(&f.id) { s.soft.clear(); } s.soft.entry(f.id).or_insert_with(|| shrink::soft(h).map(|i| Arc::new(RenderImage::new(vec![image::Frame::new(i)])))).clone() })
}
pub fn to_image(v: Vec<(image::RgbaImage, u32)>) -> RenderImage { RenderImage::new(v.into_iter().map(|(i, ms)| image::Frame::from_parts(i, 0, 0, image::Delay::from_numer_denom_ms(ms, 1))).collect::<Vec<_>>()) }

/// Where a picture lies on disk. One icon does for all links to the same part of a site.
fn web_file(dir: &Path, key: &str) -> PathBuf {
    let (kind, rest) = key.split_at(1);
    let sum = |s: &str| format!("{:x}", s.bytes().fold(7u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64)));
    dir.join("files").join(match kind {
        "p" => format!("p-{}-{}", text::slug(rest, 40), sum(rest)),
        "i" => { let s = format!("{} {}", link::site(rest), link::brand(rest).map_or("", |b| b.name)); format!("i-{}-{}", text::slug(&s, 40), sum(&s)) }
        _ => rest.to_string(),
    })
}
fn fetch(h: Option<Http>, dir: &Path, key: &str, epoch: u64) -> Result<Vec<(image::RgbaImage, u32)>, bool> {
    if CACHE_EPOCH.load(Relaxed) != epoch { return Err(true); }
    let (kind, rest) = key.split_at(1);
    let max = match kind { "s" => 96, "q" => 360, "m" => 1100, "p" => 900, "i" => 64, _ => 2560 };
    let file = web_file(dir, key);
    let data = match std::fs::read(&file) {
        Ok(d) if !d.is_empty() => d,
        _ => {
            let Some(h) = h else { return Err(false) };
            let path = if kind == "p" || kind == "i" { format!("api/preview/image?u={}{}", io::encode(rest), if kind == "i" { "&icon=1" } else { "" }) } else { format!("api/files/{rest}") };
            let d = h.bytes(&path, MAX_FILE, &|_| {}).map_err(|e: ApiError| e.passing())?;
            if CACHE_EPOCH.load(Relaxed) != epoch { return Err(true); }
            let _ = disk::write(&file, &d);
            if CACHE_EPOCH.load(Relaxed) != epoch { let _=std::fs::remove_file(&file); return Err(true); }
            d
        }
    };
    shrink::frames(&data, max).ok_or(false)
}
/// Starts what the last drawing asked for, and lets go of what was not looked at for long.
pub fn pump(be: &mut Be, window: &mut Window, cx: &mut Context<Be>) {
    let (jobs, old) = SHELF.with(|s| {
        let s = &mut *s.borrow_mut();
        let n = 4usize.saturating_sub(s.going.len()).min(s.want.len());
        let jobs: Vec<String> = s.want.drain(..n).collect();
        s.going.extend(jobs.iter().cloned());
        let mut total: usize = s.pics.values().map(|p| p.bytes).sum();
        let mut old = vec![];
        while total > HOLD {
            let Some(k) = s.pics.iter().filter(|p| p.1.img.is_some() && p.1.used.elapsed().as_secs() > 3).min_by_key(|p| p.1.used).map(|p| p.0.clone()) else { break };
            if let Some(p) = s.pics.remove(&k) { total -= p.bytes; old.extend(p.img); }
        }
        (jobs, old)
    });
    for i in old { cx.drop_image(i, Some(window)); }
    for k in OLD.with(|o| std::mem::take(&mut *o.borrow_mut())) { let _ = std::fs::remove_file(web_file(be.e.dir(), &k)); }
    for key in jobs {
        let (h, dir, k, epoch) = (be.e.http().cloned().filter(|_| !be.e.alone), be.e.dir().clone(), key.clone(), CACHE_EPOCH.load(Relaxed));
        let rx = io::run(move || fetch(h, &dir, &k, epoch));
        cx.spawn(async move |be, cx| {
            let r = rx.recv().await.unwrap_or(Err(true));
            let _ = be.update(cx, |be, cx| {
                if CACHE_EPOCH.load(Relaxed) != epoch { return; }
                let dropped = SHELF.with(|s| {
                    let s = &mut *s.borrow_mut();
                    s.going.retain(|x| *x != key);
                    let pic = |img: Option<RenderImage>, bytes| Pic { img: img.map(Arc::new), bytes, used: Instant::now() };
                    let mut dropped = vec![];
                    match r {
                        Ok(mut v) => {
                            let mut total: usize = s.pics.values().map(|p|p.bytes).sum();
                            let mut n: usize=v.iter().map(|f|f.0.len()).sum();
                            // Keep a static preview under memory pressure instead of retaining hundreds of animation frames.
                            if total.saturating_add(n)>HARD && v.len()>1 { v.truncate(1); n=v[0].0.len(); }
                            while total.saturating_add(n)>HARD {
                                let Some(old)=s.pics.iter().filter(|(_,p)|p.img.is_some()).min_by_key(|(_,p)|p.used).map(|(k,_)|k.clone()) else {break};
                                if let Some(p)=s.pics.remove(&old) { total=total.saturating_sub(p.bytes); dropped.extend(p.img); }
                            }
                            if n<=HARD { s.pics.insert(key.clone(),pic(Some(to_image(v)),n)); }
                        }
                        Err(false) => { s.pics.insert(key.clone(), pic(None, 0)); }
                        // No connection: ask again a little later.
                        Err(true) => {}
                    }
                    dropped
                });
                for img in dropped { cx.drop_image(img,None); }
                be.media.loads += 1;
                if be.media.loads % 60 == 0 { let d = be.e.dir().join("files"); std::thread::spawn(move || disk::trim(&d, DISK)); }
                cx.notify();
            });
        }).detach();
    }
}
/// After a sign-out nothing of the group stays in memory.
pub fn forget() { CACHE_EPOCH.fetch_add(1,Relaxed); SHELF.with(|s| *s.borrow_mut() = Shelf::default()); }

// ---- sending
#[derive(Clone, PartialEq)]
pub enum Stage { Queued, Prepare, Send, Bad(String) }
pub struct Job { pub id: Id, thumb: Id, pub name: String, pub stage: Stage, pub tell: Arc<Progress>, pub issue: Option<Id>, /** The room it is written for. */ pub room: Option<Id>, from: From, into: Option<WeakEntity<Field>>, draft: bool, /** Where on a canvas it is to lie. */ spot: Option<board::P> }
#[derive(Clone)]
pub enum From { Path(PathBuf), Data(String, Arc<Vec<u8>>) }
#[derive(Default)]
pub struct Media { pub jobs: Vec<Job>, running: HashSet<Id>, video: Option<Id>, loads: usize, pub opening: HashMap<Id, Arc<Progress>> }
const MEDIA_SLOTS: usize = 2;
const MAX_QUEUED: usize = 40;
static VIDEO_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
impl Media {
    pub fn busy(&self) -> bool { !self.running.is_empty() || self.jobs.iter().any(|j| !matches!(j.stage, Stage::Bad(_))) }
    pub fn cancel_all(&mut self) { for j in &self.jobs { j.tell.stop.store(true,Relaxed); } for p in self.opening.values() { p.stop.store(true,Relaxed); } self.jobs.clear(); self.opening.clear(); }
    fn next(&self) -> Option<Id> {
        if self.running.len() >= MEDIA_SLOTS { return None; }
        self.jobs.iter().find(|j| j.stage == Stage::Queued && (self.video.is_none() || shrink::kind_of(&j.name) != FileKind::Video)).map(|j| j.id)
    }
}

/// How large a picture stands: as wide as a page, as in a talk, or as one of many.
#[derive(Clone, Copy, PartialEq)]
pub enum Fit { Page, Talk, Tile, Small }
/// Files and pictures of a paste or a drop.
pub fn from_clipboard(c: &ClipboardItem) -> Vec<From> {
    c.entries().iter().flat_map(|e| match e {
        ClipboardEntry::ExternalPaths(p) => p.paths().iter().cloned().map(From::Path).collect(),
        ClipboardEntry::Image(i) => { let ext = match i.format { ImageFormat::Jpeg => "jpg", ImageFormat::Webp => "webp", ImageFormat::Gif => "gif", ImageFormat::Bmp => "bmp", _ => "png" }; vec![From::Data(format!("{}.{ext}", t("picture", "ảnh")), Arc::new(i.bytes.clone()))] }
        ClipboardEntry::String(_) => vec![],
    }).collect()
}
impl Be {
    /// Sends files. With `into` they are put into that text when they are there; with `issue` they belong to it.
    pub fn send_files(&mut self, l: Vec<From>, issue: Option<Id>, into: Option<Entity<Field>>, draft: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can() { return self.bad(t("You can look, but not change things. Ask an admin for a member seat.", "Bạn chỉ có quyền xem. Hãy nhờ quản trị đổi vai trò nếu cần."), cx); }
        if l.len() > 20 { self.bad(t("Twenty files at a time, please.", "Mỗi lần tối đa hai mươi file nhé."), cx); }
        let room = MAX_QUEUED.saturating_sub(self.media.jobs.len());
        if l.len().min(20) > room { self.bad(t("The upload queue is full. Wait for a file to finish.", "Hàng đợi gửi file đã đầy. Chờ một file hoàn thành nhé."), cx); }
        for f in l.into_iter().take(20.min(room)) {
            let name = match &f { From::Path(p) => p.file_name().map_or("file".into(), |n| n.to_string_lossy().to_string()), From::Data(n, _) => n.clone() };
            self.media.jobs.push(Job { id: Id::new(), thumb:Id::new(), name, stage: Stage::Queued, tell: Arc::default(), issue, room: None, from: f, into: into.as_ref().map(|e| e.downgrade()), draft, spot: None });
        }
        self.start_jobs(window, cx);
    }
    /// Sends files that go into a message. The server ties them to the room once the message is there.
    pub fn send_to_room(&mut self, l: Vec<From>, room: Id, into: Entity<Field>, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.media.jobs.len();
        self.send_files(l, None, Some(into), false, window, cx);
        for j in self.media.jobs.iter_mut().skip(n) { j.room = Some(room); }
    }
    /// Sends a picture that is to lie on a canvas.
    pub fn send_to_canvas(&mut self, f: From, page: Id, at: board::P, window: &mut Window, cx: &mut Context<Self>) {
        let name = match &f { From::Path(p) => p.file_name().map_or("file".into(), |n| n.to_string_lossy().to_string()), From::Data(n, _) => n.clone() };
        let id = Id::new();
        if self.media.jobs.len() >= MAX_QUEUED { return self.bad(t("The upload queue is full.", "Hàng đợi gửi file đã đầy."), cx); }
        self.media.jobs.push(Job { id, thumb:Id::new(), name, stage: Stage::Queued, tell: Arc::default(), issue: Some(page), room: None, from: f, into: None, draft: false, spot: Some(at) });
        self.start_jobs(window, cx);
    }
    fn start_jobs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.e.http().is_none() { return; }
        while let Some(id) = self.media.next() { self.run_job(id, window, cx); }
        cx.notify();
    }
    fn run_job(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.e.http().cloned() else { return };
        let Some(j) = self.media.jobs.iter_mut().find(|j| j.id == id) else { return };
        self.media.running.insert(id);
        if shrink::kind_of(&j.name) == FileKind::Video { self.media.video = Some(id); }
        (j.stage, j.tell) = (Stage::Prepare, Arc::default());
        let (tell, from, name, issue, dir, thumb_id) = (j.tell.clone(), j.from.clone(), j.name.clone(), j.issue, self.e.dir().clone(), j.thumb);
        let (tx, step) = async_channel::bounded::<()>(1);
        let rx = io::run(move || -> Result<serde_json::Value, String> {
            // Files that don't require decoding/transcoding take a single CHUNK-sized buffer.
            let kind = shrink::kind_of(&name);
            if let From::Path(p) = &from && !matches!(kind, FileKind::Image | FileKind::Video) {
                let bad = || t("This file can't be read", "Không đọc được file này").to_string();
                let mut input = std::fs::File::open(p).map_err(|_| bad())?;
                let size = input.metadata().map_err(|_| bad())?.len();
                if size == 0 || size > MAX_FILE { return Err(t("Choose a non-empty file no larger than 60 MB.", "Chọn file không rỗng, tối đa 60 MB.").into()); }
                let mut m = serde_json::Map::new(); m.insert("name".into(), json!(name)); m.insert("kind".into(), json!(kind)); m.insert("originalSize".into(), json!(size));
                if let Some(i) = issue { m.insert("issueId".into(), json!(i)); }
                let _ = tx.try_send(());
                return h.upload_reader(id, &mut input, size, m, &tell, "").map_err(|e| if e.code == "stopped" { String::new() } else { e.text() });
            }
            // At most one video encode across all open spaces, with cancel while waiting.
            let gate = if kind == FileKind::Video {
                Some(loop { if tell.stop.load(Relaxed) { return Err(String::new()); } match VIDEO_GATE.try_lock() { Ok(g) => break g, Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(), Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)) } })
            } else { None };
            let r = match from { From::Path(p) => shrink::file(&p, &tell)?, From::Data(n, d) => shrink::picture(d.to_vec(), &n) };
            drop(gate);
            if tell.stop.load(Relaxed) { return Err(String::new()); }
            tell.sent.store(0, Relaxed);
            let _ = tx.try_send(());
            let thumb = match &r.thumb { Some(b) => { let t = thumb_id; let quiet = Progress::default(); let mut m = serde_json::Map::new(); m.insert("name".into(), json!("thumb")); m.insert("kind".into(), json!("thumb")); h.upload(t, b, m, &quiet, "").map_err(|e| e.text())?; if tell.stop.load(Relaxed) { return Err(String::new()); } let _ = disk::write(&dir.join("files").join(t.to_string()), b); Some(t) } None => None };
            let mut m = r.meta(thumb);
            if let Some(i) = issue { m.insert("issueId".into(), json!(i)); }
            let v = h.upload(id, &r.data, m, &tell, "").map_err(|e| if e.code == "stopped" { String::new() } else { e.text() })?;
            if !tell.stop.load(Relaxed) && r.kind == FileKind::Image && r.data.len() < 8 << 20 { let _ = std::fs::create_dir_all(dir.join("files")); let _ = disk::write(&dir.join("files").join(id.to_string()), &r.data); }
            Ok(v)
        });
        cx.spawn(async move |be, cx| { if step.recv().await.is_ok() { let _ = be.update(cx, |be, cx| { if let Some(j) = be.media.jobs.iter_mut().find(|j| j.id == id) { j.stage = Stage::Send; } cx.notify(); }); } }).detach();
        // The bar moves while the thread works.
        cx.spawn(async move |be, cx| loop { cx.background_executor().timer(std::time::Duration::from_millis(120)).await; let go = be.update(cx, |be, cx| { cx.notify(); be.media.jobs.iter().any(|j| j.id == id && !matches!(j.stage, Stage::Bad(_))) }); if !go.unwrap_or(false) { break; } }).detach();
        cx.spawn_in(window, async move |be, cx| {
            let r = rx.recv().await.unwrap_or(Err(String::new()));
            let _ = be.update_in(cx, |be, w, cx| {
                be.media.running.remove(&id);
                if be.media.video == Some(id) { be.media.video = None; }
                let Some(n) = be.media.jobs.iter().position(|j| j.id == id) else { be.start_jobs(w, cx); return };
                match r {
                    Ok(v) => {
                        let j = be.media.jobs.remove(n);
                        let f = be.e.learn_file(&v);
                        let name = f.as_ref().map_or(j.name.clone(), |f| f.name.to_string());
                        if let Some(e) = j.into.and_then(|e| e.upgrade()) { e.update(cx, |e, cx| e.insert_block(&md::file_token(&name, id), w, cx)); }
                        else if let (Some(at), Some(page)) = (j.spot, j.issue) { crate::board::picture(be, page, id, at, w, cx); }
                        else if j.draft && let Some(d) = &mut be.draft { d.files.push(id); }
                    }
                    Err(e) if e.is_empty() => { be.media.jobs.remove(n); }
                    Err(e) => be.media.jobs[n].stage = Stage::Bad(e),
                }
                be.start_jobs(w, cx);
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
    pub fn jobs_view(&self, issue: Option<Id>, draft: bool, cx: &mut Context<Self>) -> Option<Div> { self.jobs_list(self.media.jobs.iter().filter(|j| if draft { j.draft } else { j.issue == issue && !j.draft && j.room.is_none() }).collect(), cx) }
    pub fn jobs_of_room(&self, room: Id, cx: &mut Context<Self>) -> Option<Div> { self.jobs_list(self.media.jobs.iter().filter(|j| j.room == Some(room)).collect(), cx) }
    fn jobs_list(&self, l: Vec<&Job>, cx: &mut Context<Self>) -> Option<Div> {
        let c = th();
        if l.is_empty() { return None; }
        Some(col().gap(px(5.)).children(l.into_iter().map(|j| {
            let id = j.id;
            let p = j.tell.part();
            let (words, bad) = match &j.stage { Stage::Queued => (t("Queued", "Đang chờ").into(), false), Stage::Prepare => (if p > 0. { t(format!("Shrinking {:.0}%", p * 100.), format!("Đang nén {:.0}%", p * 100.)) } else { t("Getting it ready", "Đang chuẩn bị").into() }, false), Stage::Send => (format!("{:.0}%", p * 100.), false), Stage::Bad(e) => (e.clone(), true) };
            col().gap(px(6.)).px(px(11.)).py(px(8.)).rounded(px(9.)).border_1().border_color(if bad { c.bad } else { c.line }).bg(c.bg2)
                .child(row().gap(px(8.)).child(div().text_color(if bad { c.bad } else { c.ink3 }).child(ic(if bad { Icon::WARNING_CIRCLE } else { Icon::UPLOAD_SIMPLE }, 15.))).child(line(j.name.clone()).flex_1()).child(div().flex_none().max_w(relative(0.6)).text_size(px(12.)).text_color(if bad { c.bad } else { c.ink3 }).child(words))
                    .when(bad, |d| d.child(icon_btn(crate::issues::id2("again", id), Icon::ARROW_CLOCKWISE, t("Try again", "Thử lại"), "").on_click(cx.listener(move |be, _, w, cx| { if let Some(j) = be.media.jobs.iter_mut().find(|j| j.id == id) { j.stage = Stage::Queued; } be.start_jobs(w, cx); }))))
                    .child(icon_btn(crate::issues::id2("jx", id), Icon::X, t("Stop", "Dừng"), "").on_click(cx.listener(move |be, _, w, cx| { if let Some(j) = be.media.jobs.iter().find(|j| j.id == id) { j.tell.stop.store(true, Relaxed); } be.media.jobs.retain(|j| j.id != id); be.start_jobs(w, cx); cx.notify(); }))))
                .when(!bad && j.stage != Stage::Queued, |d| d.child(div().h(px(3.)).rounded_full().bg(c.bg3).child(div().h_full().rounded_full().bg(c.water).w(relative(p.clamp(0.02, 1.))))))
        })))
    }

    // ---- opening and saving
    /// Shows a picture large, and hands everything else to the program that knows it.
    pub fn open_file(&mut self, id: Id, gallery: Vec<Id>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.s().files.get(&id).cloned() else { return };
        if f.kind == FileKind::Image { self.menus.clear(); let at = gallery.iter().position(|x| *x == id).unwrap_or(0); self.dialog = Some(crate::dialogs::Dialog::Picture { list: if gallery.is_empty() { vec![id] } else { gallery }, at, zoom: false }); window.focus(&self.focus.clone(), cx); return cx.notify(); }
        let to = self.e.dir().join("open").join(id.to_string()).join(disk::safe_name(&f.name));
        // A program someone sent is saved, never started.
        if risky(&f.name) { return self.save_file(id, window, cx); }
        self.get_file(id, to, window, cx, |_, p, _, cx| cx.open_with_system(&p));
    }
    pub fn save_file(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.s().files.get(&id).cloned() else { return };
        let to = disk::free_path(&crate::system::downloads(), &disk::safe_name(&f.name));
        self.get_file(id, to, window, cx, |be, p, _, cx| { be.got = Some(p.clone()); let n = p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string()); be.say(t(format!("Saved {n} to Downloads"), format!("Đã lưu {n} vào Downloads")), cx); cx.reveal_path(&p); });
    }
    fn get_file(&mut self, id: Id, to: PathBuf, window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Be, PathBuf, &mut Window, &mut Context<Be>) + 'static) {
        if to.is_file() { return then(self, to, window, cx); }
        if self.media.opening.contains_key(&id) { return; }
        let (Some(h), have) = (self.e.http().cloned(), self.e.dir().join("files").join(id.to_string())) else { return };
        let tell: Arc<Progress> = Arc::default();
        tell.total.store(self.s().files.get(&id).map_or(1, |f| f.size.max(1) as u64), Relaxed);
        self.media.opening.insert(id, tell.clone());
        let t2 = to.clone();
        let rx = io::run(move || -> Result<(), String> {
            let d = match std::fs::read(&have) { Ok(d) if !d.is_empty() => d, _ => h.bytes(&format!("api/files/{id}"), MAX_FILE + 1, &|n| tell.sent.store(n, Relaxed)).map_err(|e| e.text())? };
            if tell.stop.load(Relaxed) { return Err(String::new()); }
            std::fs::create_dir_all(t2.parent().unwrap_or(&t2)).and_then(|_| std::fs::write(&t2, &d)).map_err(|_| t("The file could not be saved on this computer", "Không lưu được file vào máy này").to_string())
        });
        cx.spawn(async move |be, cx| loop { cx.background_executor().timer(std::time::Duration::from_millis(150)).await; if !be.update(cx, |be, cx| { cx.notify(); be.media.opening.contains_key(&id) }).unwrap_or(false) { break; } }).detach();
        cx.spawn_in(window, async move |be, cx| { let r = rx.recv().await.unwrap_or(Err(String::new())); let _ = be.update_in(cx, |be, w, cx| { if be.media.opening.remove(&id).is_none() { return; } match r { Ok(()) => then(be, to, w, cx), Err(e) if !e.is_empty() => be.bad(e, cx), Err(_) => {} } cx.notify(); }); }).detach();
    }
    /// A file inside a text or a list of files.
    pub fn file_view(&self, id: Id, name: &str, gallery: &[Id], fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let c = th();
        let f = self.s().files.get(&id).cloned();
        let name = f.as_ref().map_or(name.to_string(), |f| f.name.to_string());
        let gone = f.as_ref().is_some_and(|f| f.deleted_at.is_some());
        let list = gallery.to_vec();
        if let Some(f) = f.as_ref().filter(|_| !gone) && matches!(f.kind, FileKind::Image | FileKind::Video) && (f.kind == FileKind::Image || f.thumb_id.is_some()) {
            let pic = f.thumb_id.unwrap_or(f.id);
            let (w, h) = (f.width.unwrap_or(640.) as f32, f.height.unwrap_or(400.) as f32);
            let small = matches!(fit, Fit::Tile | Fit::Small);
            let (mw, mh) = match fit { Fit::Page => (640., 440.), Fit::Talk => (420., 320.), Fit::Tile => (150., 104.), Fit::Small => (94., 82.) };
            let k = (mw / w).min(mh / h).min(1.);
            let (w, h) = if small { (mw, mh) } else { ((w * k).max(40.), (h * k).max(28.)) };
            if !missing(&format!("m{pic}")) {
                let img_now = inline(pic);
                let ready = img_now.is_some();
                let clip = f.kind == FileKind::Video;
                let going = self.media.opening.get(&id).map(|p| p.part());
                return div().id(crate::issues::id2("pic", id)).group("pic").relative().flex_none().w(px(w)).h(px(h)).max_w_full().rounded(px(10.)).overflow_hidden().bg(c.bg3).cursor_pointer().border_1().border_color(c.line)
                    .when_some(img_now.or_else(|| soft(f)), |d, i| d.child(img(i).size_full().rounded(px(9.)).object_fit(if small { ObjectFit::Cover } else if ready { ObjectFit::Contain } else { ObjectFit::Fill })))
                    .when(clip, |d| d.child(div().absolute().inset_0().flex().items_center().justify_center().child(row().justify_center().size(px(if small { 34. } else { 58. })).rounded_full().bg(rgba(0x06100fff).opacity(0.62)).text_color(white()).child(match going { Some(p) => div().text_size(px(12.)).child(format!("{:.0}%", p * 100.)).into_any_element(), None => ic(Icon::PLAY_FILL, if small { 15. } else { 24. }).into_any_element() }))).when_some(f.duration, |d, s| d.child(div().absolute().right(px(7.)).bottom(px(7.)).px(px(6.)).rounded(px(5.)).bg(rgba(0x06100fff).opacity(0.7)).text_color(white()).text_size(px(11.5)).child(format!("{}:{:02}", s as i64 / 60, s as i64 % 60)))))
                    .on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.open_file(id, list.clone(), w, cx); })).into_any_element();
            }
        }
        let i = match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() { "pdf" => Icon::FILE_PDF, "zip" | "rar" | "7z" | "gz" => Icon::FILE_ZIP, _ => match f.as_ref().map(|f| f.kind) { Some(FileKind::Audio) => Icon::FILE_AUDIO, Some(FileKind::Video) => Icon::VIDEO_CAMERA, Some(FileKind::Image) => Icon::IMAGE, _ => Icon::FILE } };
        let side = if gone { t("Deleted", "Đã xóa").to_string() } else if let Some(p) = self.media.opening.get(&id) { format!("{:.0}%", p.part() * 100.) } else { f.as_ref().map_or(String::new(), |f| lang::size(f.size)) };
        row().id(crate::issues::id2("file", id)).flex_none().max_w(px(360.)).gap(px(9.)).h(px(40.)).px(px(11.)).rounded(px(9.)).border_1().border_color(c.line).bg(c.bg2).when(gone, |d| d.opacity(0.55)).when(!gone && f.is_some(), |d| d.cursor_pointer().hover(move |s| s.border_color(c.line2)).on_click(cx.listener(move |be, _, w, cx| { cx.stop_propagation(); be.open_file(id, vec![], w, cx); })))
            .child(div().text_color(c.water).child(ic(i, 18.))).child(line(name)).child(div().flex_none().text_size(px(12.)).text_color(c.ink3).child(side)).into_any_element()
    }
    pub fn delete_file(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) { if let Some(f) = self.s().files.get(&id).cloned() { let n = f.name.to_string(); crate::dialogs::confirm(self, t("Delete this file?", "Xóa file này?"), t(format!("{n} will be gone for everyone."), format!("{n} sẽ mất với cả nhóm.")), t("Delete", "Xóa"), window, cx, move |be, w, cx| { let s = act::delete_file(&be.e.store, &f); be.act(s, w, cx); }); } }
}
fn risky(n: &str) -> bool { ["exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "hta", "lnk", "reg", "jar", "sh", "desktop", "appimage", "run", "deb", "rpm", "py", "url", "cpl", "msc", "pif", "chm", "xll", "docm", "xlsm", "iso", "img", "vhd"].contains(&n.rsplit('.').next().unwrap_or("").to_lowercase().as_str()) || !n.contains('.') }
#[cfg(test)]
mod tests { #[test] fn programs_are_never_started() { for n in ["a.EXE", "b.lnk", "noext", "run.sh", "x.pdf.exe"] { assert!(super::risky(n), "{n}"); } for n in ["a.pdf", "b.mp4", "c.docx", "d.png"] { assert!(!super::risky(n), "{n}"); } } }

#[cfg(test)]
mod audit_tests {
    use core::prelude::v1::test;
    use super::*;
    fn queued(name: &str) -> Job { Job { id: Id::new(),thumb: Id::new(),name:name.into(),stage:Stage::Queued,tell:Arc::default(),issue:None,room:None,from:From::Data(name.into(),Arc::new(vec![])),into:None,draft:false,spot:None } }
    #[test]
    fn upload_queue_has_two_slots_and_does_not_start_two_videos() {
        let mut m=Media::default();
        m.jobs=vec![queued("a.mp4"),queued("b.mp4"),queued("doc.txt"),queued("photo.png")];
        let first=m.jobs[0].id;let second=m.jobs[1].id;let doc=m.jobs[2].id;
        assert_eq!(m.next(),Some(first));
        m.running.insert(first);m.video=Some(first);m.jobs[0].stage=Stage::Prepare;
        assert_eq!(m.next(),Some(doc));
        m.running.insert(doc);m.jobs[2].stage=Stage::Send;
        assert_eq!(m.next(),None);
        m.running.remove(&first);m.video=None;m.jobs.remove(0);
        assert_eq!(m.next(),Some(second));
        m.cancel_all();
        assert!(m.jobs.is_empty());
    }
}
