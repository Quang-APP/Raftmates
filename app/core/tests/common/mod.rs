//! The real server, run by Cloudflare's own local runtime, and people who use it.
#![allow(dead_code)]
use std::{io::{BufRead, BufReader}, path::PathBuf, process::{Child, Command, Stdio}, time::{Duration, Instant}};

use async_channel::Receiver;
use raftmates_core::{Id, engine::{Engine, Event, Notice}, io::Http};
use serde_json::{Value, json};

pub struct Server { pub url: String, child: Child }
impl Server {
    pub fn start() -> Server { Server::at(0, None) }
    /// With a folder the data stays, so the server can be stopped and started again.
    pub fn at(port: u16, dir: Option<&std::path::Path>) -> Server {
        let mut c = Command::new("node");
        c.arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../../server/tests/serve.mjs")).arg(port.to_string());
        if let Some(d) = dir { c.arg(d); }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("node runs");
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
        assert!(url.starts_with("http"), "the server did not start");
        Server { url: url.trim().into(), child }
    }
    pub fn port(&self) -> u16 { self.url.rsplit(':').next().unwrap().parse().unwrap() }
    pub fn stop(&mut self) { drop(self.child.stdin.take()); let _ = self.child.wait(); }
}
impl Drop for Server { fn drop(&mut self) { self.stop(); } }

pub const PASS: &str = "con-thuyen-xanh-42";
pub struct Me { pub e: Engine, pub rx: Receiver<Event>, pub notices: Vec<Notice>, pub dir: PathBuf }
pub fn dir() -> PathBuf { std::env::temp_dir().join(format!("raftmates-test-{}", Id::new())) }
impl Me {
    pub fn open(dir: PathBuf) -> Me { let (mut e, rx) = Engine::open(dir.clone()); e.start(); Me { e, rx, notices: vec![], dir } }
    pub fn setup(url: &str) -> Me {
        let v = Http::new(url, None).post("setup", &json!({"key": "test-setup-key", "workspace": "Nhóm Bè", "issueKey": "BE", "name": "An", "handle": "an", "password": PASS, "tz": "Asia/Ho_Chi_Minh", "lang": "vi"})).unwrap();
        Me::with(url, &v)
    }
    pub fn with(url: &str, answer: &Value) -> Me { let mut m = Me::open(dir()); m.e.signed_in(url, answer).unwrap(); m.until("ready", |m| m.e.phase == raftmates_core::engine::Phase::Ready && m.e.net == raftmates_core::engine::Net::Online); m }
    pub fn invite(&mut self, name: &str, handle: &str, role: &str) -> Me {
        let h = self.e.http().unwrap().clone();
        let t = h.post("invites", &json!({"role": role})).unwrap()["token"].clone();
        let v = Http::new(&h.url, None).post("join", &json!({"token": t, "name": name, "handle": handle, "password": PASS})).unwrap();
        Me::with(&h.url, &v)
    }
    /// Runs the app's own loop until something is true.
    #[track_caller]
    pub fn until(&mut self, what: &str, ok: impl Fn(&Me) -> bool) {
        let t = Instant::now();
        while !ok(self) {
            assert!(t.elapsed() < Duration::from_secs(20), "waited too long: {what}; net {:?}, phase {:?}, unsent {}, notices {:?}", self.e.net, self.e.phase, self.e.unsent(), self.notices);
            while let Ok(ev) = self.rx.try_recv() { let n = self.e.handle(ev); self.notices.extend(n); }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    pub fn settle(&mut self) { self.until("all sent", |m| m.e.unsent() == 0); }
    pub fn pump(&mut self, ms: u64) { let t = Instant::now(); while t.elapsed() < Duration::from_millis(ms) { while let Ok(ev) = self.rx.try_recv() { let n = self.e.handle(ev); self.notices.extend(n); } std::thread::sleep(Duration::from_millis(5)); } }
    pub fn said(&self) -> Vec<String> { self.notices.iter().filter_map(|n| if let Notice::Say { text, .. } = n { Some(text.clone()) } else { None }).collect() }
}
