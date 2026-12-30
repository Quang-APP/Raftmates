//! What is kept on this computer: the session, settings, a copy of the data, unsent changes, and pictures already seen.

use std::{
    fs, io::{self, Write as _},
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Serialize, de::DeserializeOwned};

/// `RAFTMATES_HOME` moves everything, for tests and for a second account on one computer.
pub fn home() -> PathBuf {
    if let Some(p) = std::env::var_os("RAFTMATES_HOME").filter(|p| !p.is_empty()) { return p.into(); }
    #[cfg(windows)]
    { std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("Raftmates") }
    #[cfg(not(windows))]
    { std::env::var_os("XDG_DATA_HOME").filter(|p| Path::new(p).is_absolute()).map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share"))).unwrap_or_else(std::env::temp_dir).join("raftmates") }
}

/// Where the app kept its things until 1.0.0, when it was called Bè. Nothing when the folder was chosen by hand.
pub fn old_home(new: &Path) -> Option<PathBuf> {
    if std::env::var_os("RAFTMATES_HOME").is_some_and(|p| !p.is_empty()) { return None; }
    Some(new.with_file_name(if cfg!(windows) { "Be" } else { "be" }))
}
/// Takes over what the app kept under its old name, so nobody has to sign in again and nothing unsent is lost.
/// While the old one runs its folder is left alone, for `wait` at most; then only the settings and the session are copied.
pub fn move_in(new: &Path, old: &Path, wait: std::time::Duration) {
    if new.exists() || !old.join("lock").is_file() || !old.join("prefs.json").is_file() && !old.join("session.json").is_file() { return; }
    let until = std::time::Instant::now() + wait;
    let free = loop {
        // Let go again at once: Windows does not rename a folder with an open file in it.
        if fs::OpenOptions::new().write(true).open(old.join("lock")).is_ok_and(|f| f.try_lock().is_ok()) { break true; }
        if std::time::Instant::now() >= until { break false; }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    if free { for _ in 0..20 { if fs::rename(old, new).is_ok() { return; } std::thread::sleep(std::time::Duration::from_millis(50)); } }
    for f in ["prefs.json", "session.json"] { if let Ok(d) = fs::read(old.join(f)) { let _ = write(&new.join(f), &d); } }
}

/// Either the old file or the new one is there, never half of one.
pub fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(d) = path.parent() { private_dir(d)?; }
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let r = (|| {
        let mut o = fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt as _; o.mode(0o600); }
        let mut f = o.open(&part)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        // Virus scanners on Windows can hold a file for a moment.
        for n in 0.. { match fs::rename(&part, path) { Err(e) if cfg!(windows) && n < 10 && e.kind() == io::ErrorKind::PermissionDenied => std::thread::sleep(std::time::Duration::from_millis(20)), r => return r } }
        Ok(())
    })();
    if r.is_err() { let _ = fs::remove_file(&part); }
    r
}
fn private_dir(d: &Path) -> io::Result<()> {
    if d.is_dir() { return Ok(()); }
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    { use std::os::unix::fs::DirBuilderExt as _; b.mode(0o700); }
    b.create(d)
}
pub fn save<T: Serialize>(path: &Path, v: &T) -> io::Result<()> { write(path, &serde_json::to_vec(v)?) }
/// A missing or damaged file reads as nothing; the damaged one is put aside.
pub fn load<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let data = fs::read(path).ok()?;
    match serde_json::from_slice(&data) { Ok(v) => Some(v), Err(_) => { let _ = fs::rename(path, path.with_extension("damaged")); None } }
}

/// Preferences are independent fields, not an account/cache snapshot. A legacy or malformed
/// field must not reset everything that is still valid. Never modify the original on read.
pub fn load_preferences<T: DeserializeOwned + Serialize + Default>(path: &Path) -> T {
    let backup = path.with_extension("last-good.json");
    let fallback: T = fs::read(&backup).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) => { if e.kind() != io::ErrorKind::NotFound { eprintln!("Raftmates: preferences could not be read: {e}"); } return fallback; }
    };
    if let Ok(p) = serde_json::from_slice(&data) { return p }
    eprintln!("Raftmates: recovering compatible preference fields");
    let Ok(serde_json::Value::Object(fields)) = serde_json::from_slice(&data) else { return fallback };
    let Ok(serde_json::Value::Object(mut kept)) = serde_json::to_value(&fallback) else { return fallback };
    // Slow path only on malformed/older files; the ordinary load is one JSON decode.
    for (k, v) in fields {
        if !kept.contains_key(&k) { continue; }
        let old = kept.insert(k.clone(), v).expect("known preference");
        if serde_json::from_value::<T>(serde_json::Value::Object(kept.clone())).is_err() { kept.insert(k, old); }
    }
    serde_json::from_value(serde_json::Value::Object(kept)).unwrap_or(fallback)
}
/// Write both the complete active state and a narrowly-scoped recovery copy. The caller
/// decides what is safe to retain in recovery; drafts and account records are not duplicated.
pub fn save_preferences(path: &Path, data: &[u8], recovery: Option<&[u8]>) -> io::Result<()> {
    write(path, data)?;
    if let Some(recovery) = recovery {
        let backup = path.with_extension("last-good.json");
        if fs::read(&backup).ok().as_deref() != Some(recovery) { write(&backup, recovery)?; }
    }
    Ok(())
}

type Job = (PathBuf, Box<dyn FnOnce() -> Option<Vec<u8>> + Send>);
/// One thread that writes files in the order they were handed over, so the window never waits for the disk.
pub struct Writer(Option<(std::sync::mpsc::Sender<Job>, std::thread::JoinHandle<()>)>);
impl Default for Writer { fn default() -> Self { Writer::new() } }
impl Writer {
    pub fn new() -> Writer {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let run = move || while let Ok(mut job) = rx.recv() {
            // Of several versions of one file only the last matters.
            let mut rest: std::collections::VecDeque<Job> = rx.try_iter().collect();
            loop {
                if !rest.iter().any(|r| r.0 == job.0) { match (job.1)() { Some(data) => { if let Err(e) = write(&job.0, &data) { eprintln!("be: {}: {e}", job.0.display()); } } None if job.0.is_dir() => { let _ = fs::remove_dir_all(&job.0); } None => { let _ = fs::remove_file(&job.0); } } }
                match rest.pop_front() { Some(n) => job = n, None => break }
            }
        };
        Writer(std::thread::Builder::new().name("raftmates-disk".into()).spawn(run).ok().map(|h| (tx, h)))
    }
    pub fn later(&self, p: PathBuf, f: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) { if let Some((tx, _)) = &self.0 { let _ = tx.send((p, Box::new(f))); } }
    pub fn save<T: Serialize>(&self, p: PathBuf, v: &T) { if let Ok(d) = serde_json::to_vec(v) { self.later(p, move || Some(d)); } }
    pub fn remove(&self, p: PathBuf) { self.later(p, || None); }
    pub fn finish(&mut self) { if let Some((tx, h)) = self.0.take() { drop(tx); let _ = h.join(); } }
}
impl Drop for Writer { fn drop(&mut self) { self.finish(); } }

/// The key to an account. On Windows it is locked to the Windows user, on Linux only the user may read the file.
#[cfg(windows)]
pub fn seal(data: &[u8]) -> Option<Vec<u8>> { dpapi(data, true) }
#[cfg(windows)]
pub fn unseal(data: &[u8]) -> Option<Vec<u8>> { dpapi(data, false) }
#[cfg(not(windows))]
pub fn seal(data: &[u8]) -> Option<Vec<u8>> { Some(data.into()) }
#[cfg(not(windows))]
pub fn unseal(data: &[u8]) -> Option<Vec<u8>> { Some(data.into()) }
#[cfg(windows)]
fn dpapi(data: &[u8], lock: bool) -> Option<Vec<u8>> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Blob { len: u32, data: *mut u8 }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(i: *const Blob, d: *const u16, e: *const Blob, r: *mut c_void, p: *mut c_void, f: u32, o: *mut Blob) -> i32;
        fn CryptUnprotectData(i: *const Blob, d: *mut *mut u16, e: *const Blob, r: *mut c_void, p: *mut c_void, f: u32, o: *mut Blob) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" { fn LocalFree(p: *mut c_void) -> *mut c_void; }
    let (i, mut o) = (Blob { len: data.len() as u32, data: data.as_ptr().cast_mut() }, Blob { len: 0, data: std::ptr::null_mut() });
    let null = std::ptr::null_mut();
    // SAFETY: the input outlives the call; the output is copied, then given back to Windows. 1 means: show no window.
    unsafe {
        let ok = if lock { CryptProtectData(&i, std::ptr::null(), std::ptr::null(), null, null, 1, &mut o) } else { CryptUnprotectData(&i, std::ptr::null_mut(), std::ptr::null(), null, null, 1, &mut o) };
        if ok == 0 || o.data.is_null() { return None; }
        let out = std::slice::from_raw_parts(o.data, o.len as usize).to_vec();
        LocalFree(o.data.cast());
        Some(out)
    }
}

/// Removes the pictures looked at longest ago until the rest fits.
pub fn trim(dir: &Path, max: u64) {
    let mut v: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| { let m = e.metadata().ok()?; m.is_file().then(|| (m.accessed().or(m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())) }).collect();
    let mut sum: u64 = v.iter().map(|x| x.1).sum();
    v.sort();
    for (_, n, p) in v { if sum <= max { break; } if fs::remove_file(p).is_ok() { sum -= n; } }
}

/// A name that can't leave its folder or upset any system.
pub fn safe_name(s: &str) -> String {
    let mut out: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) || ('\u{202a}'..='\u{202e}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c) { '_' } else { c }).collect();
    out = out.trim().trim_end_matches('.').trim().to_string();
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    if out.is_empty() || ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) { out.insert(0, '_'); }
    while out.len() > 180 { let (a, b) = out.rsplit_once('.').filter(|x| x.1.len() < 12).map_or((out.clone(), String::new()), |(a, b)| (a.into(), format!(".{b}"))); let mut a = a; a.pop(); out = a + &b; }
    out
}
/// `ảnh.png`, then `ảnh (2).png` when the first is taken.
pub fn free_path(dir: &Path, name: &str) -> PathBuf {
    let name = safe_name(name);
    let (stem, ext) = name.rsplit_once('.').filter(|x| !x.0.is_empty()).map_or((name.clone(), String::new()), |(a, b)| (a.into(), format!(".{b}")));
    (1..).map(|n| dir.join(if n == 1 { name.clone() } else { format!("{stem} ({n}){ext}") })).find(|p| !p.exists()).unwrap_or_else(|| dir.join(&name))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir() -> PathBuf { let d = std::env::temp_dir().join(format!("raftmates-disk-{}", crate::Id::new())); fs::create_dir_all(&d).unwrap(); d }
    #[test]
    fn files() {
        let d = dir();
        let p = d.join("sub/a.json");
        save(&p, &vec![1, 2]).unwrap();
        assert_eq!(load::<Vec<i32>>(&p), Some(vec![1, 2]));
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt as _; assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600); assert_eq!(fs::metadata(d.join("sub")).unwrap().permissions().mode() & 0o777, 0o700); }
        fs::write(&p, "{half").unwrap();
        assert_eq!(load::<Vec<i32>>(&p), None);
        assert!(!p.exists() && p.with_extension("damaged").exists());
        assert_eq!(unseal(&seal(b"key").unwrap()).as_deref(), Some(&b"key"[..]));
        assert_eq!(free_path(&d, "a.png"), d.join("a.png"));
        fs::write(d.join("a.png"), "x").unwrap();
        assert_eq!(free_path(&d, "a.png"), d.join("a (2).png"));
        for i in 0..5 { fs::write(d.join(format!("f{i}")), [0; 100]).unwrap(); }
        trim(&d, 250);
        assert!(fs::read_dir(&d).unwrap().flatten().filter(|e| e.path().is_file()).map(|e| e.metadata().unwrap().len()).sum::<u64>() <= 250);
        let _ = fs::remove_dir_all(d);
    }
    #[test]
    fn preferences_recover_fields_and_restart_without_resetting_good_values() {
        #[derive(serde::Serialize, serde::Deserialize, Default, Debug, PartialEq)]
        #[serde(default)]
        struct P { en: bool, theme: u8, sound: bool, draft: String }
        let d = dir(); let p = d.join("prefs.json");
        let active = P { en: true, theme: 2, sound: true, draft: "private draft".into() };
        let recovery = P { en: true, theme: 2, sound: true, draft: String::new() };
        save_preferences(&p, &serde_json::to_vec(&active).unwrap(), Some(&serde_json::to_vec(&recovery).unwrap())).unwrap();
        assert_eq!(load_preferences::<P>(&p), active);
        // One legacy incompatible field must not reset English or the other valid preferences.
        fs::write(&p, br#"{"en":false,"theme":"old dark enum","sound":true,"draft":"valid text"}"#).unwrap();
        assert_eq!(load_preferences::<P>(&p), P { en: false, theme: 2, sound: true, draft: "valid text".into() });
        assert!(p.exists()); // reads are non-destructive
        fs::write(&p, b"{truncated").unwrap();
        assert_eq!(load_preferences::<P>(&p), recovery);
        fs::remove_file(&p).unwrap();
        assert_eq!(load_preferences::<P>(&p), recovery);
        assert!(!fs::read_to_string(p.with_extension("last-good.json")).unwrap().contains("private draft"));
        // Failure is surfaced, not mistaken for a saved preference.
        fs::create_dir(&p).unwrap();
        assert!(save_preferences(&p, b"{}", Some(b"{}")).is_err());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn moving_in_from_the_old_name() {
        let d = dir(); let (old, new) = (d.join("be"), d.join("raftmates")); let short = std::time::Duration::from_millis(120);
        // Another program's folder of that name is not ours.
        fs::create_dir_all(&old).unwrap(); fs::write(old.join("prefs.json"), "{}").unwrap();
        move_in(&new, &old, short); assert!(!new.exists() && old.exists());
        for (f, s) in [("lock", ""), ("session.json", "s"), ("cache.json", "c")] { fs::write(old.join(f), s).unwrap(); }
        // Still running: only what is needed to be signed in comes along.
        let held = fs::OpenOptions::new().write(true).open(old.join("lock")).unwrap(); held.try_lock().unwrap();
        move_in(&new, &old, short);
        assert!(old.join("cache.json").exists() && !new.join("cache.json").exists()); assert_eq!(fs::read(new.join("session.json")).unwrap(), b"s");
        fs::remove_dir_all(&new).unwrap();
        // It ends while the new one waits: everything moves.
        let t = std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(150)); drop(held); });
        move_in(&new, &old, std::time::Duration::from_secs(5)); t.join().unwrap();
        assert!(!old.exists() && new.join("cache.json").exists() && new.join("session.json").exists());
        // Never twice.
        fs::create_dir_all(&old).unwrap(); fs::write(old.join("lock"), "").unwrap(); fs::write(old.join("session.json"), "other").unwrap();
        move_in(&new, &old, short); assert_eq!(fs::read(new.join("session.json")).unwrap(), b"s");
        let _ = fs::remove_dir_all(d);
    }
    #[test]
    fn names() {
        for (s, want) in [("../../etc/passwd", ".._.._etc_passwd"), ("a:b?.png", "a_b_.png"), ("CON.txt", "_CON.txt"), ("com1", "_com1"), ("  ", "_"), ("x. ", "x"), ("ảnh đẹp.jpg", "ảnh đẹp.jpg"), ("a\u{202e}gnp.exe", "a_gnp.exe")] { assert_eq!(safe_name(s), want); }
        let long = safe_name(&format!("{}.jpeg", "ế".repeat(200)));
        assert!(long.len() <= 180 && long.ends_with(".jpeg"));
    }
}
