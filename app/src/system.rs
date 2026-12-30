//! What the computer has to do with it: files, one window at a time, links, updates, and starting light.

use std::{io::{Read, Write}, net::{Ipv4Addr, TcpListener, TcpStream}, path::{Path, PathBuf}, sync::{Arc, atomic::Ordering::Relaxed}, time::Duration};

use raftmates_core::{disk, io::{self, Progress}, *};
use gpui::*;
use serde::Serialize;
use serde_json::Value;

use crate::app::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const ID: &str = "raftmates";

pub fn save<T: Serialize>(p: &Path, v: &T) { let _ = disk::save(p, v); }
/// Where a browser would put things.
pub fn downloads() -> PathBuf {
    let home = PathBuf::from(std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default());
    if !cfg!(windows) {
        let conf = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from).join("user-dirs.dirs");
        if let Some(d) = std::fs::read_to_string(conf).ok().and_then(|s| user_dir(&s, &home)).filter(|d| d.is_dir()) { return d; }
    }
    let d = home.join("Downloads");
    if d.is_dir() { d } else { home }
}
fn user_dir(s: &str, home: &Path) -> Option<PathBuf> {
    let v = s.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?.trim().trim_matches('"');
    Some(v.strip_prefix("$HOME").map_or_else(|| PathBuf::from(v), |r| home.join(r.trim_start_matches('/'))))
}
/// The system's window for choosing files.
pub fn choose(cx: &mut Context<Be>, w: &mut Window, many: bool, then: impl FnOnce(&mut Be, Vec<PathBuf>, &mut Window, &mut Context<Be>) + 'static) {
    let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: many, prompt: None });
    cx.spawn_in(w, async move |be, cx| {
        let r = rx.await;
        let _ = be.update_in(cx, |be, w, cx| match r {
            Ok(Ok(Some(l))) if !l.is_empty() => then(be, l, w, cx),
            Ok(Err(_)) => be.bad(t("The system could not show its file chooser. Drag the files into the window instead.", "Máy không mở được hộp chọn file. Bạn kéo file thả vào cửa sổ cũng được."), cx),
            _ => {}
        });
    }).detach();
}

// ---- a newer version
pub enum Get { Idle, Busy(u32), Bad(String) }
pub struct Newer { pub version: String, file: String, size: u64, digest: String, pub authenticated: bool, pub state: Get }
/// "1.10.0" is newer than "1.9.2". Malformed version numbers are not updates.
fn above(a: &str, b: &str) -> bool { raftmates_core::update::version(a).zip(raftmates_core::update::version(b)).is_some_and(|(a,b)|a>b) }
pub fn newer(v: &Value) -> Option<Newer> {
    let version = v["version"].as_str().filter(|x| above(x, VERSION))?;
    let platform = if cfg!(windows) { "windows" } else { "linux" };
    let f = &v[platform];
    let expected = raftmates_core::update::FILES.iter().find(|(k,_)|*k==platform)?.1;
    let (file, size) = (f["file"].as_str().filter(|x|*x==expected)?, f["size"].as_u64().filter(|n|(1..raftmates_core::update::MAX_INSTALLER).contains(n))?);
    let digest = f["sha256"].as_str().unwrap_or("").to_string();
    let authenticated = option_env!("RAFTMATES_UPDATE_PUBLIC_KEY_HEX").is_some_and(|key|raftmates_core::update::signed(v,key));
    Some(Newer { version: version.into(), file: file.into(), size, digest, authenticated, state: Get::Idle })
}
pub fn update(be: &mut Be, _: &ClickEvent, w: &mut Window, cx: &mut Context<Be>) {
    if be.media.busy() { return be.say(t("Files are still being sent. Try again in a moment.", "File đang được gửi, chờ xong rồi cập nhật nhé."), cx); }
    let Some(h) = be.e.http().cloned() else { return };
    let Some(n) = &mut be.newer else { return };
    if !n.authenticated {
        // The group server alone isn't a trusted source of executables. Old/unsigned releases remain available manually.
        cx.open_url("https://github.com/Quang-APP/Raftmates/releases");
        return be.say(t("Use the official release installer. This group update is not signed by the pinned release key.", "Hãy dùng bộ cài chính thức. Bản cập nhật của nhóm chưa có chữ ký từ khóa phát hành tin cậy."), cx);
    }
    n.state = Get::Busy(0);
    let (file, size, digest) = (n.file.clone(), n.size, n.digest.clone());
    let tell: Arc<Progress> = Arc::default();
    let t2 = tell.clone();
    let rx = io::run(move || -> Result<Ready, String> {
        let d = h.bytes(&format!("download/{file}"), size, &|n| t2.sent.store(n, Relaxed)).map_err(|e| e.text())?;
        if d.len() as u64 != size { return Err(t("The download was cut off. Try again.", "Bản tải về bị thiếu. Thử lại nhé.").into()); }
        if io::sha256_hex(&d) != digest.to_ascii_lowercase() { return Err(t("Installer checksum failed. Nothing was changed.", "Mã kiểm tra bộ cài không khớp. Không thay đổi gì.").into()); }
        prepare(&file, &d)
    });
    cx.spawn(async move |be, cx| loop {
        cx.background_executor().timer(Duration::from_millis(200)).await;
        let go = be.update(cx, |be, cx| { cx.notify(); match &mut be.newer { Some(Newer { state: Get::Busy(p), .. }) => { *p = (tell.sent.load(Relaxed) * 100 / size.max(1)).min(100) as u32; true } _ => false } });
        if !go.unwrap_or(false) { break; }
    }).detach();
    cx.spawn_in(w, async move |be, cx| {
        let r = rx.recv().await.unwrap_or(Err(String::new()));
        let _ = be.update_in(cx, |be, w, cx| match r {
            Ok(r) => { be.put_away(w, cx); if let Err(e) = r.start() { be.newer = None; be.bad(e, cx); return; } cx.quit(); }
            Err(e) => { if let Some(n) = &mut be.newer { n.state = Get::Bad(e); } cx.notify(); }
        });
    }).detach();
}
/// The new version is in place, or its installer is ready to run.
struct Ready { new: PathBuf, current: Option<PathBuf> }
impl Ready {
    fn start(self) -> Result<(), String> {
        let bad = || t("The new version could not be started. The previous version is kept.", "Không mở được bản mới. Bản trước vẫn được giữ.").to_string();
        if let Some(current) = self.current {
            // Keep one fallback binary on the same filesystem. Replace the current binary atomically.
            let old = current.with_extension("previous");
            let _ = std::fs::remove_file(&old);
            std::fs::hard_link(&current, &old).map_err(|_|bad())?;
            if std::fs::rename(&self.new,&current).is_err() { let _=std::fs::remove_file(&self.new); return Err(bad()); }
            if std::process::Command::new(&current).env("RAFTMATES_WAIT","1").spawn().is_err() { let _=std::fs::rename(&old,&current); return Err(bad()); }
            return Ok(());
        }
        std::process::Command::new(&self.new).args(["/S","/again"]).env("RAFTMATES_WAIT","1").spawn().map(|_|()).map_err(|_|bad())
    }
}
fn prepare(name: &str, d: &[u8]) -> Result<Ready, String> {
    let cant = |_: std::io::Error| t("The verified update could not be staged. Install it by hand from the official release.", "Không chuẩn bị được bản cập nhật đã xác minh. Hãy cài thủ công từ bản phát hành chính thức.").to_string();
    if cfg!(windows) {
        if name != "Raftmates-Setup.exe" || !d.starts_with(b"MZ") { return Err(cant(std::io::Error::other("installer"))); }
        let dir = std::env::temp_dir().join(format!("raftmates-install-{}", Id::new()));
        std::fs::create_dir(&dir).map_err(cant)?;
        let p=dir.join("Raftmates-Setup.exe"); disk::write(&p,d).map_err(cant)?;
        return Ok(Ready { new:p,current:None });
    }
    if name != "raftmates-linux-x86_64.tar.gz" { return Err(cant(std::io::Error::other("installer"))); }
    let me = std::env::current_exe().map_err(cant)?;
    let dir = me.parent().map(Path::to_path_buf).unwrap_or_default();
    let tmp = dir.join(format!(".raftmates-new-{}", Id::new()));
    let new = dir.join(format!(".raftmates-bin-{}", Id::new()));
    let made = (|| -> std::io::Result<()> {
        std::fs::create_dir(&tmp)?;
        let archive = tmp.join("a.tar.gz"); disk::write(&archive,d)?;
        let mut list=std::process::Command::new("tar").args(["-tzf"]).arg(&archive).stdout(std::process::Stdio::piped()).spawn()?;
        let mut names=Vec::new();
        list.stdout.take().ok_or_else(||std::io::Error::other("tar list stdout"))?.take(4097).read_to_end(&mut names)?;
        if names.len()>4096 { let _=list.kill(); let _=list.wait(); return Err(std::io::Error::other("archive member list")); }
        let status=list.wait()?;
        let members=String::from_utf8(names).map_err(std::io::Error::other)?;
        let allowed=["raftmates/","raftmates/raftmates","raftmates/install.sh","raftmates/raftmates.desktop","raftmates/raftmates.png","raftmates/licenses.txt","be/","be/be"];
        let mut seen=std::collections::HashSet::new();
        if !status.success() || !members.lines().all(|m|allowed.contains(&m) && seen.insert(m)) || !seen.contains("raftmates/raftmates") {
            return Err(std::io::Error::other("unexpected archive members"));
        }
        // Extract only the exact executable to stdout, never archive-provided paths, modes or symlinks.
        let mut tar=std::process::Command::new("tar").args(["-xOzf"]).arg(&archive).args(["--","raftmates/raftmates"]).stdout(std::process::Stdio::piped()).spawn()?;
        let mut bytes=Vec::new();
        tar.stdout.take().ok_or_else(||std::io::Error::other("tar stdout"))?.take((64<<20)+1).read_to_end(&mut bytes)?;
        if bytes.len()>64<<20 { let _=tar.kill(); let _=tar.wait(); return Err(std::io::Error::other("executable size")); }
        if !tar.wait()?.success() || bytes.len()<1<<20 || !bytes.starts_with(b"\x7fELF") { return Err(std::io::Error::other("executable")); }
        disk::write(&new,&bytes)?;
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&new,std::fs::Permissions::from_mode(0o755))?; }
        Ok(())
    })();
    let _=std::fs::remove_dir_all(&tmp);
    if let Err(e)=made { let _=std::fs::remove_file(&new); return Err(cant(e)); }
    Ok(Ready { new,current:Some(me) })
}

// ---- one window: a second start hands its link to the first and ends
pub struct Only { _lock: Option<std::fs::File>, pub links: Option<async_channel::Receiver<String>> }
/// `None` when the app runs already and has been told. `after` an update the old one is still closing.
pub fn only(dir: &Path, link: &str, after: bool) -> Option<Only> {
    let _ = std::fs::create_dir_all(dir);
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("lock")) else { return Some(Only { _lock: None, links: None }) };
    let port = dir.join("port");
    if f.try_lock().is_err() {
        // The old one must not be told anything: its answer would end the new one too.
        for i in 0..100 {
            if !(after && i < 80) && tell(&port, link).is_some() { return None; }
            if i >= 40 && !after { break; }
            std::thread::sleep(Duration::from_millis(100));
            if f.try_lock().is_ok() { return Some(listen(f, &port)); }
        }
        // Never let a second process load stale settings and overwrite the running copy.
        eprintln!("Raftmates is already running; close it before reopening or updating.");
        return None;
    }
    Some(listen(f, &port))
}
fn tell(port: &Path, link: &str) -> Option<()> {
    let s = std::fs::read_to_string(port).ok()?;
    let (n, key) = s.split_once(' ')?;
    let mut c = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, n.parse().ok()?).into(), Duration::from_millis(300)).ok()?;
    let _ = c.set_read_timeout(Some(Duration::from_millis(800)));
    c.write_all(format!("{key}\n{}\n", link.replace('\n', "")).as_bytes()).ok()?;
    let mut b = [0; 2];
    c.read_exact(&mut b).ok()?;
    (&b == b"ok").then_some(())
}
fn listen(f: std::fs::File, port: &Path) -> Only {
    let (tx, rx) = async_channel::unbounded();
    let p = port.to_path_buf();
    // Not worth waiting for at the start.
    std::thread::spawn(move || {
        let Ok(l) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) else { return };
        let key = format!("{}{}", Id::new(), Id::new());
        let Ok(at) = l.local_addr() else { return };
        // Only this person's programs can read the key, so no web page can send links here.
        if disk::write(&p, format!("{} {key}", at.port()).as_bytes()).is_err() { return; }
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let _ = c.set_read_timeout(Some(Duration::from_millis(500)));
            let (mut s, mut b) = (vec![], [0; 1024]);
            while s.iter().filter(|x| **x == b'\n').count() < 2 && s.len() < 4096 { match c.read(&mut b) { Ok(0) | Err(_) => break, Ok(n) => s.extend(&b[..n]) } }
            let s = String::from_utf8_lossy(&s).to_string();
            let mut it = s.lines();
            if it.next() != Some(key.as_str()) { continue; }
            let _ = c.write_all(b"ok");
            if tx.send_blocking(it.next().unwrap_or("").to_string()).is_err() { return; }
        }
    });
    Only { _lock: Some(f), links: Some(rx) }
}

// ---- starting light
/// Loads only the graphics drivers for the cards that are here. Left alone, Linux loads every driver there is, and with
/// them all of LLVM.
#[cfg(target_os = "linux")]
pub fn pick_drivers() {
    const KEYS: [&str; 4] = ["VK_LOADER_DRIVERS_SELECT", "VK_ICD_FILENAMES", "VK_DRIVER_FILES", "RAFTMATES_ALL_DRIVERS"];
    if KEYS.iter().any(|k| std::env::var_os(k).is_some()) { return; }
    let mut want = vec![];
    for e in std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        if !e.file_name().as_encoded_bytes().starts_with(b"renderD") { continue; }
        want.push(match std::fs::read_to_string(e.path().join("device/vendor")).unwrap_or_default().trim() {
            "0x10de" if Path::new("/proc/driver/nvidia/version").exists() => "*nvidia*",
            "0x10de" => "*nouveau*",
            "0x8086" => "*intel*",
            "0x1002" => "*radeon*,*amd*",
            // Something else, such as a virtual machine: look at everything.
            _ => return,
        });
    }
    // SAFETY: called before any other thread starts.
    if !want.is_empty() { unsafe { std::env::set_var(KEYS[0], want.join(",")) }; }
}
/// Once more with every driver, when none of the chosen ones could draw.
pub fn all_drivers() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("RAFTMATES_ALL_DRIVERS").is_none() && let Ok(p) = std::env::current_exe() {
        use std::os::unix::process::CommandExt;
        let _ = std::process::Command::new(p).args(std::env::args_os().skip(1)).env_remove("VK_LOADER_DRIVERS_SELECT").env("RAFTMATES_ALL_DRIVERS", "1").env("RAFTMATES_WAIT", "1").exec();
    }
}
/// An update brings only the program, so it puts its own icon where install.sh put the first one.
#[cfg(target_os = "linux")]
pub fn new_icon() {
    const ICON: &[u8] = include_bytes!("../packaging/raftmates.png");
    let Some(data) = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share"))) else { return };
    icon_in(&data.join("icons/hicolor"), ICON);
}
#[cfg(target_os = "linux")]
fn icon_in(icons: &Path, new: &[u8]) {
    let at = icons.join("256x256/apps/raftmates.png");
    // Only where it was installed before.
    if std::fs::read(&at).is_ok_and(|old| old != new) && std::fs::write(&at, new).is_ok() {
        let _ = std::fs::remove_file(icons.join("scalable/apps/raftmates.svg"));
        // A list of icons made here would hide those of other programs later. One that exists has to know the new one.
        if icons.join("icon-theme.cache").exists() { let _ = std::process::Command::new("gtk-update-icon-cache").arg("-qtf").arg(icons).stderr(std::process::Stdio::null()).status(); }
    }
}
/// Whether an update started this program. Asked once, and not passed on to what is opened from here.
pub fn after_update() -> bool {
    // Until 1.0.0 the app was called Bè, and that is what it said.
    let is = ["RAFTMATES_WAIT", "BE_WAIT"].iter().any(|k| std::env::var_os(k).is_some());
    // SAFETY: called before any other thread starts.
    if is { unsafe { std::env::remove_var("RAFTMATES_WAIT"); std::env::remove_var("BE_WAIT"); } }
    is
}
/// One heap for all threads, so freed memory is used again instead of lying around once for each of them.
pub fn tidy_heap() {
    #[cfg(target_os = "linux")]
    // SAFETY: called before any other thread starts.
    unsafe { libc::mallopt(libc::M_ARENA_MAX, 2); libc::mallopt(libc::M_TRIM_THRESHOLD, 256 << 10); libc::mallopt(libc::M_MMAP_THRESHOLD, 128 << 10); }
}
/// With `RAFTMATES_TRACE=1` tells how long the start takes.
pub fn trace(what: &str) {
    use std::{sync::OnceLock, time::Instant};
    static T: OnceLock<Option<Instant>> = OnceLock::new();
    if let Some(t) = T.get_or_init(|| std::env::var_os("RAFTMATES_TRACE").map(|_| Instant::now())) { eprintln!("{:7.1} ms  {what}", t.elapsed().as_secs_f64() * 1000.0); }
}
/// What went wrong is written down, so it can be found out later.
pub fn note_crashes(dir: PathBuf) {
    std::panic::set_hook(Box::new(move |p| {
        let s = format!("{} Raftmates {VERSION} {}\n{p}\n{}\n", date::moment(date::now()), std::env::consts::OS, std::backtrace::Backtrace::force_capture());
        eprintln!("{s}");
        let _ = std::fs::write(dir.join("crash.txt"), s);
    }));
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use super::*;
    use serde_json::json;
    #[test]
    fn versions() {
        assert!(above("1.10.0", "1.9.2") && above("2.0.0", "1.9.9") && !above("2.0", "1.9.9") && !above("1.0.0", "1.0.0") && !above("0.9", "1.0.0") && !above("x", "1.0.0"));
        let v = |f: &str, n: u64| newer(&json!({"version": "99.1.0", "windows": {"file": f, "size": n}, "linux": {"file": f, "size": n}}));
        let file = if cfg!(windows) { "Raftmates-Setup.exe" } else { "raftmates-linux-x86_64.tar.gz" };
        let next=v(file,9).unwrap();
        assert_eq!(next.version, "99.1.0"); assert!(!next.authenticated);
        for f in ["../x", "a/b", "", ".x", "a b", "https://x"] { assert!(v(f, 9).is_none(), "{f}"); }
        assert!(v("a", 0).is_none() && newer(&json!({"version": VERSION})).is_none() && newer(&json!({})).is_none());
    }
    #[test]
    fn the_downloads_folder() {
        let h = Path::new("/home/a");
        assert_eq!(user_dir("# x\nXDG_DESKTOP_DIR=\"$HOME/B\"\nXDG_DOWNLOAD_DIR=\"$HOME/Tải về\"\n", h).unwrap(), h.join("Tải về"));
        assert_eq!(user_dir("XDG_DOWNLOAD_DIR=\"/mnt/d\"", h).unwrap(), Path::new("/mnt/d"));
        assert!(user_dir("", h).is_none());
    }
    #[test]
    fn a_second_start_hands_over_its_link() {
        let d = std::env::temp_dir().join(format!("raftmates-only-{}", Id::new()));
        let a = only(&d, "", false).unwrap();
        for _ in 0..50 { if d.join("port").exists() { break; } std::thread::sleep(Duration::from_millis(20)); }
        assert!(only(&d, "raftmates://x.dev/issue/BE-1", false).is_none());
        assert_eq!(a.links.as_ref().unwrap().recv_blocking().unwrap(), "raftmates://x.dev/issue/BE-1");
        // Without the key nothing gets in.
        let n: u16 = std::fs::read_to_string(d.join("port")).unwrap().split(' ').next().unwrap().parse().unwrap();
        let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, n)).unwrap();
        c.write_all(b"wrong\nbe://evil\n").unwrap();
        let mut b = vec![];
        let _ = c.read_to_end(&mut b);
        assert!(b.is_empty() && a.links.as_ref().unwrap().is_empty());
        // After an update the new one waits for the old one instead of handing over.
        let seen = a.links.clone().unwrap();
        let old = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(400)); drop(a); });
        let a = only(&d, "", true).expect("the new one stays");
        old.join().unwrap();
        assert!(seen.is_empty());
        drop(a);
        assert!(only(&d, "", false).is_some(), "free again after the first one ended");
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn an_update_brings_its_icon() {
        let d = std::env::temp_dir().join(format!("raftmates-icon-{}", std::process::id()));
        let (png, svg) = (d.join("256x256/apps/raftmates.png"), d.join("scalable/apps/raftmates.svg"));
        for p in [&png, &svg] { std::fs::create_dir_all(p.parent().unwrap()).unwrap(); }
        super::icon_in(&d, b"new");
        assert!(!png.exists(), "nothing is put where it was not installed");
        std::fs::write(&png, b"old").unwrap(); std::fs::write(&svg, b"old").unwrap();
        super::icon_in(&d, b"new");
        assert!(std::fs::read(&png).unwrap() == b"new" && !svg.exists());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    #[cfg(target_os = "linux")]
    fn an_update_never_leaves_half_a_program() {
        // A broken archive must not touch the program that runs.
        let me = std::env::current_exe().unwrap();
        let was = std::fs::metadata(&me).unwrap().len();
        assert!(prepare("x.tar.gz", b"not an archive").is_err());
        assert_eq!(std::fs::metadata(&me).unwrap().len(), was);
        assert!(std::fs::read_dir(me.parent().unwrap()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".raftmates-new-")));
    }
}
