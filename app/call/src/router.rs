//! Asks the router at home to let others in on our ports, for the length of a call. Only done when no direct way was found without it.
//! Two old and simple questions that most routers understand: NAT-PMP (RFC 6886) and UPnP's WANIPConnection.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// So long the router keeps a door open when nobody asks again. After a crash it closes by itself.
const LEASE: u32 = 3600;

/// Doors in the router; they are closed when this is dropped.
pub struct Doors(#[allow(dead_code)] mpsc::Sender<()>);

/// Opens doors for these sockets on a thread of its own and tells the outside address of each.
pub fn open(ours: Vec<SocketAddr>, told: impl Fn(SocketAddr, SocketAddr) + Send + 'static) -> Doors {
    let (tx, rx) = mpsc::channel::<()>();
    let _ = std::thread::Builder::new().name("call-router".into()).spawn(move || {
        let ours: Vec<SocketAddrV4> = ours.into_iter().filter_map(|a| match a { SocketAddr::V4(a) if a.ip().is_private() => Some(a), _ => None }).collect();
        if ours.is_empty() { return; }
        let gates = gateways();
        let mut open: Vec<(Way, SocketAddrV4, u16)> = vec![];
        for a in &ours {
            let Some((way, out)) = ask(*a, &gates) else { continue };
            open.push((way, *a, out.port()));
            told(SocketAddr::V4(out), SocketAddr::V4(*a));
        }
        // Asked again before the time is up, until the call ends.
        while !open.is_empty() && let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(Duration::from_secs(LEASE as u64 * 3 / 4)) { for (w, a, port) in &open { w.map(*a, *port, LEASE); } }
        for (w, a, port) in &open { w.map(*a, *port, 0); }
    });
    Doors(tx)
}
/// An address that the whole world can reach. Behind a provider's own shared address a door at home leads nowhere.
fn public(a: Ipv4Addr) -> bool { let o = a.octets(); !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_multicast() || a.is_broadcast() || o[0] == 0 || o[0] == 100 && o[1] & 0xc0 == 64) }

enum Way { Pmp(SocketAddrV4), Upnp { at: SocketAddr, path: String, kind: String } }

fn ask(a: SocketAddrV4, gates: &[Ipv4Addr]) -> Option<(Way, SocketAddrV4)> {
    // Both at once, since most routers know only one of them and say nothing to the other.
    let near = |g: &&Ipv4Addr| g.octets()[..2] == a.ip().octets()[..2];
    let (tx, rx) = mpsc::channel();
    let mut n = 1;
    for g in gates.iter().filter(near).copied() {
        n += 1;
        let tx = tx.clone();
        std::thread::spawn(move || { let w = Way::Pmp(SocketAddrV4::new(g, 5351)); let r = w.outside(*a.ip()).and_then(|ip| w.map(a, a.port(), LEASE).map(|p| (w, SocketAddrV4::new(ip, p)))); let _ = tx.send(r); });
    }
    std::thread::spawn(move || { let r = search(*a.ip()).into_iter().find_map(|(from, url)| through(from, &url, a)); let _ = tx.send(r); });
    let (w, out) = (0..n).find_map(|_| rx.recv_timeout(Duration::from_secs(12)).ok().flatten())?;
    // The other way of asking may have opened a second door. The same door under both names is one, and stays.
    std::thread::spawn(move || while let Ok(r) = rx.recv() { if let Some((w, o)) = r && o.port() != out.port() { w.map(a, o.port(), 0); } });
    Some((w, out))
}
fn through(from: IpAddr, url: &str, a: SocketAddrV4) -> Option<(Way, SocketAddrV4)> {
    let w = describe(from, url)?;
    let ip = w.outside(*a.ip())?;
    // The same door may be taken by another computer at home.
    [a.port(), a.port() ^ 0x2a5, 20_000 + a.port() / 4].into_iter().find_map(|p| w.map(a, p, LEASE)).map(|p| (w, SocketAddrV4::new(ip, p)))
}

impl Way {
    /// The router's address as the world sees it, when that is one the world can reach.
    fn outside(&self, me: Ipv4Addr) -> Option<Ipv4Addr> {
        match self {
            Way::Pmp(g) => { let r = pmp(*g, me, &[0, 0], 12)?; Some(Ipv4Addr::new(r[8], r[9], r[10], r[11])) }
            Way::Upnp { .. } => { let r = self.soap("GetExternalIPAddress", "")?; between(&r, "NewExternalIPAddress")?.trim().parse().ok() }
        }.filter(|a| public(*a))
    }
    /// Opens the door `port` to `a`, or closes it when `secs` is 0. The answer is the door that was opened.
    fn map(&self, a: SocketAddrV4, port: u16, secs: u32) -> Option<u16> {
        match self {
            Way::Pmp(g) => {
                let mut q = vec![0u8, 1, 0, 0];
                q.extend(a.port().to_be_bytes());
                q.extend(if secs == 0 { 0 } else { port }.to_be_bytes());
                q.extend(secs.to_be_bytes());
                let r = pmp(*g, *a.ip(), &q, 16)?;
                (r[8..10] == a.port().to_be_bytes()).then(|| u16::from_be_bytes([r[10], r[11]])).filter(|p| *p != 0)
            }
            Way::Upnp { .. } => {
                let door = format!("<NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>UDP</NewProtocol>");
                if secs == 0 { self.soap("DeletePortMapping", &door)?; return Some(port); }
                self.soap("AddPortMapping", &format!("{door}<NewInternalPort>{}</NewInternalPort><NewInternalClient>{}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>Raftmates</NewPortMappingDescription><NewLeaseDuration>{secs}</NewLeaseDuration>", a.port(), a.ip())).map(|_| port)
            }
        }
    }
    fn soap(&self, act: &str, args: &str) -> Option<String> {
        let Way::Upnp { at, path, kind } = self else { return None };
        let body = format!("<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{act} xmlns:u=\"{kind}\">{args}</u:{act}></s:Body></s:Envelope>\r\n");
        http(*at, &format!("POST {path} HTTP/1.1\r\nHost: {at}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{kind}#{act}\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()))
    }
}

/// One NAT-PMP question, asked again a few times since it may get lost.
fn pmp(gate: SocketAddrV4, me: Ipv4Addr, q: &[u8], long: usize) -> Option<Vec<u8>> {
    let s = UdpSocket::bind((me, 0)).ok()?;
    s.connect(gate).ok()?;
    let mut b = [0u8; 64];
    for wait in [250, 500, 1000] {
        s.send(q).ok()?;
        let end = Instant::now() + Duration::from_millis(wait);
        while let Some(t) = end.checked_duration_since(Instant::now()).filter(|t| !t.is_zero()) {
            s.set_read_timeout(Some(t)).ok()?;
            match s.recv(&mut b) {
                Ok(n) if n >= long && b[0] == 0 && b[1] == q[1] | 128 => return (b[2..4] == [0, 0]).then(|| b[..n].to_vec()),
                // Somebody answers, but not this.
                Ok(n) if n >= 4 && b[2..4] != [0, 0] => return None,
                Ok(_) => {}
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => break,
                Err(_) => return None,
            }
        }
    }
    None
}

/// Calls out at home for a router that speaks UPnP: who answered, and where it describes itself.
fn search(me: Ipv4Addr) -> Vec<(IpAddr, String)> {
    let mut out: Vec<(IpAddr, String)> = vec![];
    let Ok(s) = UdpSocket::bind((me, 0)) else { return out };
    let _ = s.set_multicast_ttl_v4(2);
    let mut b = [0u8; 2048];
    for _ in 0..2 {
        for st in ["urn:schemas-upnp-org:device:InternetGatewayDevice:1", "urn:schemas-upnp-org:device:InternetGatewayDevice:2"] {
            let _ = s.send_to(format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {st}\r\n\r\n").as_bytes(), "239.255.255.250:1900");
        }
        let end = Instant::now() + Duration::from_millis(1300);
        while let Some(t) = end.checked_duration_since(Instant::now()).filter(|t| !t.is_zero()) {
            let _ = s.set_read_timeout(Some(t));
            let Ok((n, from)) = s.recv_from(&mut b) else { break };
            let words = String::from_utf8_lossy(&b[..n]).into_owned();
            if let Some(url) = words.lines().find_map(|l| { let (k, v) = l.split_once(':')?; k.trim().eq_ignore_ascii_case("location").then(|| v.trim().to_string()) }) && !out.iter().any(|x| x.1 == url) && out.len() < 4 { out.push((from.ip(), url)); }
        }
        if !out.is_empty() { break; }
    }
    out
}
/// Reads a router's description of itself. Only the one that answered is ever talked to, whatever its answer points at.
fn describe(from: IpAddr, url: &str) -> Option<Way> {
    let (host, path) = place(url)?;
    let at: SocketAddr = if host.contains(':') { host.parse().ok()? } else { SocketAddr::new(host.parse().ok()?, 80) };
    if at.ip() != from { return None; }
    let d = http(at, &format!("GET {path} HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\n\r\n"))?;
    let kinds = ["urn:schemas-upnp-org:service:WANIPConnection:2", "urn:schemas-upnp-org:service:WANIPConnection:1", "urn:schemas-upnp-org:service:WANPPPConnection:1"];
    d.split("<service>").skip(1).find_map(|s| {
        let kind = between(s, "serviceType")?.trim();
        if !kinds.contains(&kind) { return None; }
        let c = between(s, "controlURL")?.trim();
        let path = match place(c) { Some((_, p)) => p, None if c.starts_with('/') => c.into(), None => format!("/{c}") };
        // It goes into a line of its own in what is sent.
        (!path.contains(char::is_whitespace)).then(|| Way::Upnp { at, path, kind: kind.into() })
    })
}
/// `http://host:port/path` as host and path.
fn place(url: &str) -> Option<(String, String)> {
    let r = url.strip_prefix("http://")?;
    let (h, p) = r.find('/').map_or((r, "/"), |i| r.split_at(i));
    (!url.contains(char::is_whitespace)).then(|| (h.into(), p.into()))
}
fn between<'a>(s: &'a str, tag: &str) -> Option<&'a str> { let a = s.split_once(&format!("<{tag}>"))?.1; Some(a.split_once(&format!("</{tag}>"))?.0) }
/// The body of a good answer.
fn http(at: SocketAddr, q: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&at, Duration::from_millis(1500)).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(2500))).ok()?;
    s.set_write_timeout(Some(Duration::from_millis(1500))).ok()?;
    s.write_all(q.as_bytes()).ok()?;
    let (mut b, mut part, end) = (vec![], [0u8; 4096], Instant::now() + Duration::from_secs(4));
    // Some routers don't hang up although they were asked to: what is there counts.
    while b.len() < 300_000 && Instant::now() < end { match s.read(&mut part) { Ok(0) | Err(_) => break, Ok(n) => b.extend_from_slice(&part[..n]) } if done(&b) { break; } }
    let t = String::from_utf8_lossy(&b).into_owned();
    let (head, body) = t.split_once("\r\n\r\n")?;
    (head.split(' ').nth(1)? == "200").then(|| body.to_string())
}
fn done(b: &[u8]) -> bool {
    let t = String::from_utf8_lossy(b);
    let Some((head, body)) = t.split_once("\r\n\r\n") else { return false };
    head.lines().find_map(|l| { let (k, v) = l.split_once(':')?; k.eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok()).flatten() }).is_some_and(|n| body.len() >= n)
}

#[cfg(unix)]
fn gateways() -> Vec<Ipv4Addr> { std::fs::read_to_string("/proc/net/route").map(|t| routes(&t)).unwrap_or_default() }
#[cfg(any(unix, test))]
fn routes(t: &str) -> Vec<Ipv4Addr> {
    let mut v: Vec<Ipv4Addr> = t.lines().skip(1).filter_map(|l| { let f: Vec<&str> = l.split_whitespace().collect(); (f.get(1) == Some(&"00000000")).then(|| u32::from_str_radix(f.get(2)?, 16).ok()).flatten() }).filter(|g| *g != 0).map(|g| Ipv4Addr::from(g.to_le_bytes())).collect();
    v.dedup();
    v.truncate(3);
    v
}
#[cfg(windows)]
fn gateways() -> Vec<Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::*;
    let mut out = vec![];
    unsafe {
        let mut n = 64u32 << 10;
        let mut b = vec![0u64; n as usize / 8];
        if GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER, None, Some(b.as_mut_ptr() as _), &mut n) != 0 { return out; }
        let mut at = b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = at.as_ref() {
            at = a.Next;
            if a.OperStatus != IfOperStatusUp { continue; }
            let mut g = a.FirstGatewayAddress;
            while let Some(x) = g.as_ref() {
                g = x.Next;
                if let Some(s) = x.Address.lpSockaddr.as_ref() && s.sa_family == AF_INET { let ip = Ipv4Addr::from(u32::from_be((*(x.Address.lpSockaddr as *const SOCKADDR_IN)).sin_addr.S_un.S_addr)); if !out.contains(&ip) { out.push(ip); } }
            }
        }
    }
    out.truncate(3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[test]
    fn a_upnp_router_opens_and_closes_a_door() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<String>>> = Default::default();
        let s2 = seen.clone();
        std::thread::spawn(move || for c in l.incoming() {
            let mut c = c.unwrap();
            let mut b = [0u8; 4096];
            let mut q = String::new();
            // Head and body may come in two pieces.
            while let Ok(n) = c.read(&mut b) { q += &String::from_utf8_lossy(&b[..n]); if n == 0 || q.starts_with("GET") || q.contains("</s:Envelope>") { break; } }
            s2.lock().unwrap().push(q.clone());
            let (code, body) = if q.starts_with("GET /desc.xml") { (200, "<root><service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3</controlURL></service><service>\n<serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service></root>".to_string()) }
                else if q.contains("#GetExternalIPAddress") { (200, "<x><NewExternalIPAddress>93.184.216.34</NewExternalIPAddress></x>".into()) }
                else if q.contains("<NewExternalPort>40000<") && q.contains("#Add") { (500, "<errorCode>718</errorCode>".into()) }
                else { (200, "<ok/>".into()) };
            let _ = c.write_all(format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
        });
        let me: SocketAddrV4 = "192.168.1.5:40000".parse().unwrap();
        // Whoever answers can't send us elsewhere.
        assert!(describe("192.168.1.1".parse().unwrap(), &format!("http://{at}/desc.xml")).is_none());
        let (w, out) = through(at.ip(), &format!("http://{at}/desc.xml"), me).unwrap();
        assert_eq!(out, "93.184.216.34:40677".parse().unwrap());
        w.map(me, out.port(), 0).unwrap();
        let s = seen.lock().unwrap();
        assert!(s.iter().any(|q| q.starts_with("POST /ctl/IPConn") && q.contains("#AddPortMapping") && q.contains("<NewExternalPort>40677<") && q.contains("<NewInternalPort>40000<") && q.contains("<NewInternalClient>192.168.1.5<")));
        assert!(s.last().unwrap().contains("#DeletePortMapping") && s.last().unwrap().contains("40677"));
    }
    #[test]
    fn a_nat_pmp_router_opens_a_door() {
        let r = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(at) = r.local_addr().unwrap() else { unreachable!() };
        std::thread::spawn(move || {
            let mut b = [0u8; 64];
            let mut first = true;
            while let Ok((n, from)) = r.recv_from(&mut b) {
                // The first question gets lost.
                if std::mem::take(&mut first) { continue; }
                let a = if n == 2 { vec![0, 128, 0, 0, 0, 0, 0, 9, 93, 184, 216, 34] } else { let mut a = vec![0, 129, 0, 0, 0, 0, 0, 9]; a.extend(&b[4..6]); a.extend(4321u16.to_be_bytes()); a.extend(&b[8..12]); a };
                let _ = r.send_to(&a, from);
            }
        });
        let w = Way::Pmp(at);
        assert_eq!(w.outside(Ipv4Addr::LOCALHOST), Some("93.184.216.34".parse().unwrap()));
        assert_eq!(w.map("127.0.0.1:5555".parse().unwrap(), 5555, LEASE), Some(4321));
    }
    #[test]
    fn shared_addresses_are_no_use() {
        for a in ["10.0.0.1", "100.64.3.4", "100.127.0.1", "192.168.1.1", "0.0.0.0", "127.0.0.1"] { assert!(!public(a.parse().unwrap()), "{a}"); }
        for a in ["100.128.0.1", "113.161.1.1", "1.1.1.1"] { assert!(public(a.parse().unwrap()), "{a}"); }
        assert_eq!(routes("Iface\tDestination\tGateway\nwlan0\t00000000\t0101A8C0\t0003\nwlan0\t0001A8C0\t00000000\t0001\n"), ["192.168.1.1".parse::<Ipv4Addr>().unwrap()]);
        assert_eq!(place("http://192.168.1.1:5000/a/b.xml"), Some(("192.168.1.1:5000".into(), "/a/b.xml".into())));
    }
}
