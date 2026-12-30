//! Talking to the server over HTTPS. Every call runs on a thread of its own and answers through a channel, so the
//! window never waits.

use std::{
    io::Read,
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Duration,
};

use serde_json::{Map, Value};
use ureq::unversioned::{resolver::DefaultResolver, transport::{ConnectProxyConnector, Connector, TcpConnector}};

use crate::model::{CHUNK, Id};

#[derive(Clone, Debug, PartialEq)]
pub struct ApiError { pub status: u16, pub code: String, pub message: String, pub extra: Map<String, Value> }
impl ApiError {
    pub fn new(status: u16, code: &str) -> ApiError { ApiError { status, code: code.into(), message: String::new(), extra: Map::new() } }
    pub fn offline(&self) -> bool { self.status == 0 }
    /// Worth sending again later.
    pub fn passing(&self) -> bool { self.status == 0 || self.status >= 500 || self.status == 429 }
    pub fn text(&self) -> String { crate::lang::error(&self.code, &self.message) }
}
pub type Answer = Result<Value, ApiError>;
pub type Reply<T> = async_channel::Receiver<T>;

/// Runs work away from the window. The answer can be awaited, or waited for in a test.
pub fn run<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Reply<T> {
    let (tx, rx) = async_channel::bounded(1);
    let started = std::thread::Builder::new().name("raftmates-io".into()).stack_size(1 << 20).spawn(move || { let _ = tx.try_send(f()); });
    if started.is_err() { eprintln!("be: no thread could be started"); }
    rx
}

/// The address of a group: its server, checked, and `/s/<id>` behind it when it is one of the spaces there. Plain http is only for this computer.
pub fn server_url(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s.strip_prefix("raftmates://").or_else(|| s.strip_prefix("be://")).map_or_else(|| s.to_string(), |r| format!("{}://{r}", if local(r) { "http" } else { "https" }));
    let s = if s.contains("://") { s } else { format!("{}://{s}", if local(&s) { "http" } else { "https" }) };
    let (scheme, rest) = s.split_once("://")?;
    let host = rest.split(['/', '#', '?']).next()?.to_ascii_lowercase();
    let name = host.rsplit_once(':').map_or(host.as_str(), |(h, p)| if p.parse::<u16>().is_ok() { h } else { "" });
    let ok = !name.is_empty() && name.len() < 254 && name.split('.').all(|p| !p.is_empty() && p.len() < 64 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) && (name.contains('.') || local(name));
    (ok && (scheme == "https" || scheme == "http" && local(&host))).then(|| match space_in(&rest[host.len()..]) { Some(id) => format!("{scheme}://{host}/s/{id}"), None => format!("{scheme}://{host}") })
}
/// The id of a space at the beginning of a path.
fn space_in(path: &str) -> Option<&str> { path.strip_prefix("/s/")?.split(['/', '#', '?']).next().filter(|s| is_space(s)) }
pub fn is_space(s: &str) -> bool { s.len() == 16 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) }
/// The group a server began with.
pub const MAIN: &str = "main";
/// A group's address in two: the server, and which of the groups there.
pub fn split(url: &str) -> (&str, &str) { url.split_once("/s/").map_or((url, MAIN), |(h, s)| (h, s)) }
/// The address of another group on the same server.
pub fn beside(url: &str, space: &str) -> String { let h = split(url).0; if space == MAIN { h.into() } else { format!("{h}/s/{space}") } }
/// Where the questions about a group go.
pub fn api(url: &str) -> String { let (h, s) = split(url); if s == MAIN { format!("{h}/api") } else { format!("{h}/api/~{s}") } }
fn local(h: &str) -> bool { let h = h.split(['/', '#', '?', ':']).next().unwrap_or(""); h == "localhost" || h == "127.0.0.1" }

/// What a link asks for: `https://host/join#TOKEN`, `raftmates://host/issue/BE-12` and so on.
#[derive(Clone, Debug, PartialEq)]
pub enum Way { Join(String), Reset(String), Setup(String), Recover(String), Issue(String), Page(String), /** A room, and the number of a message in it. */ Room(String, Option<i64>), Home }
pub fn read_link(s: &str) -> Option<(String, Way)> {
    let url = server_url(s)?;
    let rest = s.trim().split_once("://").map_or(s.trim(), |x| x.1);
    let path = rest.split_once('/').map_or("", |x| x.1);
    let path = if split(&url).1 == MAIN { path } else { &path[18..] };
    let (path, token) = path.split_once('#').unwrap_or((path, ""));
    let token = token.trim();
    let good = (8..=100).contains(&token.len()) || path.trim_end_matches('/') == "setup" && !token.is_empty();
    let good = good && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let mut parts = path.trim_matches('/').split('/');
    let way = match (parts.next().unwrap_or(""), good) {
        ("join", true) => Way::Join(token.into()), ("reset", true) => Way::Reset(token.into()), ("setup", true) => Way::Setup(token.into()), ("recover", true) => Way::Recover(token.into()),
        ("issue", _) => Way::Issue(parts.next()?.into()),
        ("page", _) => Way::Page(parts.next()?.into()),
        ("chat", _) => Way::Room(parts.next()?.into(), parts.next().and_then(|n| n.parse().ok())),
        ("", _) => Way::Home,
        _ => return None,
    };
    Some((url, way))
}

#[derive(Clone)]
pub struct Http { agent: ureq::Agent, pub url: String, pub token: Option<String> }

impl Http {
    pub fn new(url: &str, token: Option<String>) -> Http {
        let way = ().chain(ConnectProxyConnector::default()).chain(TcpConnector::default()).chain(crate::tls::Secure);
        let config = ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).timeout_connect(Some(Duration::from_secs(12))).timeout_global(Some(Duration::from_secs(120))).timeout_recv_response(Some(Duration::from_secs(40)))
            .user_agent(format!("Raftmates/{} ({})", env!("CARGO_PKG_VERSION"), std::env::consts::OS)).build();
        Http { agent: ureq::Agent::with_parts(config, way, DefaultResolver::default()), url: url.into(), token }
    }
    /// Asks another site, without a word about who is asking. For `link::may_ask` only.
    pub fn outside(&self, url: &str) -> Answer {
        if !crate::link::may_ask(url) { return Err(ApiError::new(0, "server")); }
        let mut r = self.agent.get(url).config().timeout_global(Some(Duration::from_secs(12))).build().header("accept", "application/json").call().map_err(|_| ApiError::new(0, "network"))?;
        if r.status().as_u16() != 200 { return Err(ApiError::new(r.status().as_u16(), "server")); }
        let text = r.body_mut().with_config().limit(200_000).read_to_string().map_err(|_| ApiError::new(0, "network"))?;
        serde_json::from_str(&text).map_err(|_| ApiError::new(502, "server"))
    }
    fn read(&self, r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Answer {
        let mut r = r.map_err(|_| ApiError::new(0, "network"))?;
        let status = r.status().as_u16();
        let text = r.body_mut().with_config().limit(200_000_000).read_to_string().map_err(|_| ApiError::new(0, "network"))?;
        let v: Option<Value> = serde_json::from_str(&text).ok();
        if (200..300).contains(&status) { return v.ok_or_else(|| ApiError::new(502, "server")); }
        // Cloudflare's own pages are not JSON. 1015 and 1027 are its limits.
        let Some(Value::Object(mut m)) = v else { return Err(ApiError::new(status, if status == 429 || text.contains("1027") || text.contains("1015") { "quota" } else { "server" })) };
        let mut take = |k: &str| m.remove(k).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        let (code, message) = (take("error"), take("message"));
        Err(ApiError { status, code: if code.is_empty() { "server".into() } else { code }, message, extra: m })
    }
    fn auth<B>(&self, r: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> { match &self.token { Some(t) => r.header("authorization", format!("Bearer {t}")), None => r } }
    pub fn get(&self, path: &str) -> Answer { self.read(self.auth(self.agent.get(format!("{}/{path}", api(&self.url)))).call()) }
    pub fn delete(&self, path: &str) -> Answer { self.read(self.auth(self.agent.delete(format!("{}/{path}", api(&self.url)))).call()) }
    pub fn post(&self, path: &str, body: &Value) -> Answer { self.read(self.auth(self.agent.post(format!("{}/{path}", api(&self.url)))).content_type("application/json").send(body.to_string().as_bytes())) }

    /// Fetches bytes, for a picture or a file. `tell` hears how much has come.
    pub fn bytes(&self, path: &str, limit: u64, tell: &dyn Fn(u64)) -> Result<Vec<u8>, ApiError> {
        let mut r = self.auth(self.agent.get(match path.strip_prefix("api/") { Some(p) => format!("{}/{p}", api(&self.url)), None => format!("{}/{path}", split(&self.url).0) })).call().map_err(|_| ApiError::new(0, "network"))?;
        if r.status().as_u16() != 200 { let status = r.status().as_u16(); return Err(self.read(Ok(r)).err().unwrap_or(ApiError::new(status, "server"))); }
        let want = r.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
        if want.is_some_and(|w| w > limit) { return Err(ApiError::new(413, "too_large")); }
        let (mut out, mut part, mut body) = (Vec::with_capacity(want.unwrap_or(0).min(limit) as usize), vec![0; 64 << 10], r.body_mut().as_reader());
        loop {
            let n = body.read(&mut part).map_err(|_| ApiError::new(0, "network"))?;
            if n == 0 { break; }
            out.extend_from_slice(&part[..n]);
            if out.len() as u64 > limit { return Err(ApiError::new(413, "too_large")); }
            tell(out.len() as u64);
        }
        if want.is_some_and(|w| w != out.len() as u64) { return Err(ApiError::new(0, "network")); }
        Ok(out)
    }
    /// A file from the web page of the server, such as the news about a newer app.
    pub fn plain(&self, path: &str) -> Answer { self.read(self.agent.get(format!("{}/{path}", split(&self.url).0)).call()) }

    /// Sends a file in fixed-size pieces, resuming only verified equal chunks.
    pub fn upload(&self, id: Id, data: &[u8], meta: Map<String, Value>, progress: &Progress, query: &str) -> Answer {
        self.upload_reader(id, &mut std::io::Cursor::new(data), data.len() as u64, meta, progress, query)
    }
    pub fn upload_reader(&self, id: Id, data: &mut impl Read, size: u64, meta: Map<String, Value>, progress: &Progress, query: &str) -> Answer {
        let mut m = meta;
        m.insert("id".into(), Value::String(id.to_string()));
        m.insert("size".into(), Value::from(size));
        let m = Value::Object(m);
        let init = patient(progress, || self.post(&format!("files{query}"), &m));
        let (mut ready, mut hashes) = (false, HashMap::new());
        match init {
            Ok(v) if !v["resumed"].as_bool().unwrap_or(false) => {},
            Ok(_) | Err(ApiError { status: 409, .. }) => {
                let parts = patient(progress, || self.get(&format!("files/{id}/parts?hashes=1")))?;
                ready = parts["ready"].as_bool().unwrap_or(false);
                if let Some(parts) = parts["hashes"].as_array() { for p in parts {
                    if let (Some(n), Some(bytes), Some(hash)) = (p[0].as_u64(), p[1].as_u64(), p[2].as_str()) { hashes.insert(n, (bytes, hash.to_string())); }
                } }
                if ready && hashes.is_empty() { return Err(ApiError::new(409, "already")); }
            }
            Err(e) => return Err(e),
        }
        progress.total.store(size, Relaxed);
        progress.sent.store(0, Relaxed);
        let mut part = vec![0u8; CHUNK.min(size as usize)];
        let mut before = 0u64;
        let mut n = 0u64;
        while before < size {
            if progress.stop.load(Relaxed) { return Err(ApiError::new(0, "stopped")); }
            let len = (size - before).min(CHUNK as u64) as usize;
            let block = &mut part[..len];
            data.read_exact(block).map_err(|_| ApiError::new(400, "file_changed"))?;
            let same = hashes.get(&n).is_some_and(|(bytes, hash)| *bytes == len as u64 && sha256_hex(block) == *hash);
            if same {
                progress.sent.store(before + len as u64, Relaxed);
            } else {
                if ready { return Err(ApiError::new(409, "file_changed")); }
                patient(progress, || {
                    progress.sent.store(before, Relaxed);
                    let mut body = Counted { data: block, progress };
                    let r = self.auth(self.agent.put(format!("{}/files/{id}/{n}", api(&self.url)))).header("content-length", len.to_string()).header("content-type", "application/octet-stream").send(ureq::SendBody::from_reader(&mut body));
                    if progress.stop.load(Relaxed) { return Err(ApiError::new(0, "stopped")); }
                    self.read(r)
                })?;
            }
            before += len as u64;
            n += 1;
        }
        let mut extra = [0u8; 1];
        if data.read(&mut extra).map_err(|_| ApiError::new(400, "file_changed"))? != 0 || ready && hashes.len() != n as usize { return Err(ApiError::new(400, "file_changed")); }
        patient(progress, || self.post(&format!("files/{id}/done"), &Value::Object(Map::new())))
    }
}
fn patient(p: &Progress, f: impl Fn() -> Answer) -> Answer {
    for wait in [1, 2, 4, 8, 15, 30, 0] {
        if p.stop.load(Relaxed) { return Err(ApiError::new(0, "stopped")); }
        match f() {
            Err(e) if e.passing() && e.code != "quota" && e.code != "storage_full" && e.code != "stopped" && wait > 0 => { for _ in 0..wait * 5 { if p.stop.load(Relaxed) { break; } std::thread::sleep(Duration::from_millis(200)); } }
            r => return r,
        }
    }
    unreachable!("the last wait is 0")
}
/// How far an upload is. The window reads it while the thread writes it.
#[derive(Default)]
pub struct Progress { pub sent: AtomicU64, pub total: AtomicU64, pub stop: AtomicBool }
impl Progress { pub fn part(&self) -> f32 { let t = self.total.load(Relaxed); if t == 0 { 0.0 } else { self.sent.load(Relaxed) as f32 / t as f32 } } }
struct Counted<'a> { data: &'a [u8], progress: &'a Progress }
impl Read for Counted<'_> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        if self.progress.stop.load(Relaxed) { return Err(std::io::ErrorKind::ConnectionAborted.into()); }
        let n = self.data.len().min(b.len()).min(32 << 10);
        b[..n].copy_from_slice(&self.data[..n]);
        self.data = &self.data[n..];
        self.progress.sent.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

/// A portable checksum for uploads and verified release manifests.
pub fn sha256_hex(data: &[u8]) -> String { ring::digest::digest(&ring::digest::SHA256, data).as_ref().iter().map(|x| format!("{x:02x}")).collect() }
/// A value inside an address.
pub fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        for (s, want) in [("be.nhom.workers.dev", Some("https://be.nhom.workers.dev")), ("https://Be.Nhom.workers.dev/join#x", Some("https://be.nhom.workers.dev")), ("raftmates://a.vn/issue/BE-1", Some("https://a.vn")), ("localhost:8787", Some("http://localhost:8787")), ("raftmates://localhost:8787/x", Some("http://localhost:8787")), ("http://a.vn", None), ("https://", None), ("javascript:alert(1)", None), ("a b.vn", None), ("nhom", None), ("https://a..vn", None), ("https://user@a.vn", None), ("https://a.vn:99999", None), ("ftp://a.vn", None)] { assert_eq!(server_url(s).as_deref(), want, "{s}"); }
    }
    #[test]
    fn links() {
        let u = "https://a.vn".to_string();
        assert_eq!(read_link(" https://a.vn/join#abcDEF_-123 "), Some((u.clone(), Way::Join("abcDEF_-123".into()))));
        assert_eq!(read_link("be://a.vn/reset#abcDEF_-123"), Some((u.clone(), Way::Reset("abcDEF_-123".into()))), "the first name of the app");
        assert_eq!(read_link("raftmates://a.vn/reset#abcDEF_-123"), Some((u.clone(), Way::Reset("abcDEF_-123".into()))));
        assert_eq!(read_link("https://a.vn/issue/BE-12"), Some((u.clone(), Way::Issue("BE-12".into()))));
        assert_eq!(read_link("https://a.vn/chat/abc/12"), Some((u.clone(), Way::Room("abc".into(), Some(12)))));
        assert_eq!(read_link("raftmates://a.vn/chat/abc"), Some((u.clone(), Way::Room("abc".into(), None))));
        assert_eq!(read_link("a.vn"), Some((u, Way::Home)));
        assert_eq!(read_link("localhost:8787/setup#dev"), Some(("http://localhost:8787".into(), Way::Setup("dev".into()))));
        for s in ["https://a.vn/join", "https://a.vn/join#a b c d e f", "https://a.vn/xyz", "", "xin chào"] { assert_eq!(read_link(s), None, "{s}"); }
        let (id, s) = ("0123456789abcdef", "https://a.vn/s/0123456789abcdef".to_string());
        assert_eq!(read_link(&format!("raftmates://a.vn/s/{id}/join#abcDEF_-123")), Some((s.clone(), Way::Join("abcDEF_-123".into()))));
        assert_eq!(read_link(&format!("{s}/issue/BE-12")), Some((s.clone(), Way::Issue("BE-12".into()))));
        for x in ["", "/", "#", "/#x"] { assert_eq!(read_link(&format!("{s}{x}")), Some((s.clone(), Way::Home)), "{x}"); }
        assert_eq!(server_url(&format!("A.vn/s/{id}/chat/x")), Some(s.clone()));
        for x in ["https://a.vn/s/0123456789abcde", "https://a.vn/s/0123456789ABCDEF/join#abcDEF_-123", "https://a.vn/s/0123456789abcdef0/join#abcDEF_-123", "https://a.vn/s//join#abcDEF_-123"] { assert_eq!(read_link(x), None, "{x}"); }
        assert_eq!((split(&s), split("https://a.vn")), (("https://a.vn", id), ("https://a.vn", MAIN)));
        assert_eq!((api(&s), api("https://a.vn")), (format!("https://a.vn/api/~{id}"), "https://a.vn/api".into()));
        assert_eq!((beside(&s, MAIN), beside("https://a.vn", id), beside(&s, id)), ("https://a.vn".into(), s.clone(), s));
        assert_eq!(encode("a b/ế?"), "a%20b%2F%E1%BA%BF%3F");
    }
    #[test]
    fn no_server_is_a_calm_answer() {
        let e = Http::new("http://127.0.0.1:9", None).get("state").unwrap_err();
        assert!(e.offline() && e.passing());
        assert_eq!(run(|| 5).recv_blocking(), Ok(5));
    }
}
