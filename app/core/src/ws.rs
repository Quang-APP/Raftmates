//! The live connection. One thread sleeps until the network or the window has something to say, so a quiet app uses no
//! processor time at all.

use std::{
    collections::VecDeque,
    io::{self, ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}},
    time::{Duration, Instant},
};

use polling::{Event, Events, Poller};
use tungstenite::{Message, WebSocket, client::IntoClientRequest};

enum Wire { Plain(TcpStream), Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>) }
impl Wire { fn tcp(&self) -> &TcpStream { match self { Wire::Plain(s) => s, Wire::Tls(s) => &s.sock } } }
impl Read for Wire { fn read(&mut self, b: &mut [u8]) -> io::Result<usize> { match self { Wire::Plain(s) => s.read(b), Wire::Tls(s) => s.read(b) } } }
impl Write for Wire {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { match self { Wire::Plain(s) => s.write(b), Wire::Tls(s) => s.write(b) } }
    fn flush(&mut self) -> io::Result<()> { match self { Wire::Plain(s) => s.flush(), Wire::Tls(s) => s.flush() } }
}

pub enum News { Open, Text(String), /** Packets of a call, handed on by the server. */ Bytes(Vec<u8>), /** The code the server gave, 0 when the line just broke. */ Closed(u16) }
struct Shared { poller: Poller, out: Mutex<Vec<String>>, fast: Mutex<VecDeque<(Instant, Vec<u8>)>>, stop: AtomicBool }
/// A call's packets that could not leave for this long are worthless.
const STALE: Duration = Duration::from_millis(600);
/// Dropping this closes the connection.
pub struct Socket(Arc<Shared>);
impl Socket {
    pub fn send(&self, s: String) { self.0.out.lock().unwrap_or_else(|e| e.into_inner()).push(s); let _ = self.0.poller.notify(); }
    /// Packets of a call: what waits too long is thrown away instead of holding up what is newer.
    pub fn send_fast(&self, b: Vec<u8>) { let mut q = self.0.fast.lock().unwrap_or_else(|e| e.into_inner()); q.push_back((Instant::now(), b)); while q.len() > 60 { q.pop_front(); } drop(q); let _ = self.0.poller.notify(); }
    pub fn open(url: &str, token: &str, tell: impl Fn(News) + Send + 'static) -> io::Result<Socket> {
        let s = Arc::new(Shared { poller: Poller::new()?, out: Mutex::default(), fast: Mutex::default(), stop: AtomicBool::new(false) });
        let (me, url, token) = (s.clone(), url.to_string(), token.to_string());
        std::thread::Builder::new().name("raftmates-live".into()).stack_size(1 << 20).spawn(move || {
            let code = match connect(&url, &token) { Ok(ws) => { tell(News::Open); live(ws, &me, &tell).unwrap_or(0) } Err(_) => 0 };
            if !me.stop.load(Relaxed) { tell(News::Closed(code)); }
        })?;
        Ok(Socket(s))
    }
}
impl Drop for Socket { fn drop(&mut self) { self.0.stop.store(true, Relaxed); let _ = self.0.poller.notify(); } }

const PING: Duration = Duration::from_secs(40);
const PATIENCE: Duration = Duration::from_secs(12);

fn connect(url: &str, token: &str) -> io::Result<WebSocket<Wire>> {
    let bad = |e: &str| io::Error::other(e.to_string());
    let (scheme, host) = crate::io::split(url).0.split_once("://").ok_or_else(|| bad("address"))?;
    let tls = scheme == "https";
    let (name, port) = host.rsplit_once(':').and_then(|(h, p)| Some((h, p.parse().ok()?))).unwrap_or((host, if tls { 443 } else { 80 }));
    let mut last = bad("no address");
    let mut tcp = None;
    for a in (name, port).to_socket_addrs()? { match TcpStream::connect_timeout(&a, Duration::from_secs(8)) { Ok(s) => { tcp = Some(s); break; } Err(e) => last = e } }
    let tcp = tcp.ok_or(last)?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(PATIENCE))?;
    tcp.set_write_timeout(Some(PATIENCE))?;
    let wire = if tls {
        Wire::Tls(Box::new(rustls::StreamOwned::new(crate::tls::client(name).ok_or_else(|| bad("name"))?, tcp)))
    } else { Wire::Plain(tcp) };
    let mut req = format!("{}://{}/ws", if tls { "wss" } else { "ws" }, crate::io::api(url).split_once("://").map_or("", |x| x.1)).into_client_request().map_err(|_| bad("request"))?;
    req.headers_mut().insert("authorization", format!("Bearer {token}").parse().map_err(|_| bad("token"))?);
    let config = tungstenite::protocol::WebSocketConfig::default().max_message_size(Some(64 << 20)).max_frame_size(Some(64 << 20));
    let (ws, _) = tungstenite::client::client_with_config(req, wire, Some(config)).map_err(|_| bad("handshake"))?;
    ws.get_ref().tcp().set_nonblocking(true)?;
    Ok(ws)
}

fn live(mut ws: WebSocket<Wire>, me: &Shared, tell: &dyn Fn(News)) -> Option<u16> {
    // SAFETY: the stream is taken out of the poller below, before it is dropped.
    unsafe { me.poller.add(ws.get_ref().tcp(), Event::readable(1)).ok()? };
    let r = turn(&mut ws, me, tell);
    let _ = me.poller.delete(ws.get_ref().tcp());
    if me.stop.load(Relaxed) { let _ = ws.close(None); let _ = ws.flush(); }
    r
}
fn turn(ws: &mut WebSocket<Wire>, me: &Shared, tell: &dyn Fn(News)) -> Option<u16> {
    let blocked = |e: &tungstenite::Error| matches!(e, tungstenite::Error::Io(e) if e.kind() == ErrorKind::WouldBlock);
    let (mut events, mut heard, mut asked) = (Events::new(), Instant::now(), None::<Instant>);
    let mut full = false;
    loop {
        // Everything that has arrived, also what the encryption layer still holds.
        loop {
            match ws.read() {
                Ok(m) => {
                    (heard, asked) = (Instant::now(), None);
                    match m { Message::Text(t) if t.as_str() != "pong" => tell(News::Text(t.as_str().to_string())), Message::Binary(b) => tell(News::Bytes(b.into())), Message::Close(c) => return Some(c.map_or(0, |c| u16::from(c.code))), _ => {} }
                }
                Err(e) if blocked(&e) => break,
                Err(_) => return None,
            }
        }
        if me.stop.load(Relaxed) { return None; }
        for s in std::mem::take(&mut *me.out.lock().unwrap_or_else(|e| e.into_inner())) { match ws.write(Message::text(s)) { Ok(()) => {} Err(e) if blocked(&e) => {} Err(_) => return None } }
        // A silent line gets one question; no answer means it is dead.
        if asked.is_some_and(|a| a.elapsed() > PATIENCE) { return None; }
        if asked.is_none() && heard.elapsed() >= PING { asked = Some(Instant::now()); if let Err(e) = ws.write(Message::text("ping")) && !blocked(&e) { return None; } }
        full = full && match ws.flush() { Ok(()) => false, Err(e) if blocked(&e) => true, Err(_) => return None };
        // One bundle at a time, and only onto a line that has carried away everything before it.
        while !full {
            let next = { let mut q = me.fast.lock().unwrap_or_else(|e| e.into_inner()); while q.front().is_some_and(|x| x.0.elapsed() > STALE) { q.pop_front(); } q.pop_front() };
            let done = next.is_none();
            if let Some((_, b)) = next { match ws.write(Message::binary(b)) { Ok(()) => {} Err(e) if blocked(&e) => {} Err(_) => return None } }
            full = match ws.flush() { Ok(()) => false, Err(e) if blocked(&e) => true, Err(_) => return None };
            if done { break; }
        }
        let wait = asked.map_or_else(|| PING.saturating_sub(heard.elapsed()), |a| PATIENCE.saturating_sub(a.elapsed())) + Duration::from_millis(50);
        events.clear();
        me.poller.modify(ws.get_ref().tcp(), if full { Event::all(1) } else { Event::readable(1) }).ok()?;
        me.poller.wait(&mut events, Some(wait)).ok()?;
    }
}
