//! The sockets of a call: one for each address of this computer, and what the outside sees of them.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// Public helpers that only answer "this is how you look from outside". No sound and no picture ever goes there.
pub const STUN: [&str; 2] = ["stun.cloudflare.com:3478", "stun.l.google.com:19302"];

pub struct Got { pub from: SocketAddr, pub at: SocketAddr, pub data: Vec<u8> }

pub struct Net {
    socks: Vec<(SocketAddr, Arc<UdpSocket>)>,
    stop: Arc<AtomicBool>,
    asks: HashMap<[u8; 12], (usize, usize)>,
    servers: Vec<Vec<SocketAddr>>,
    tries: u32,
    next: Option<Instant>,
    /// Our address as each helper saw it: (socket, helper, address).
    pub seen: Vec<(usize, usize, SocketAddr)>,
}

impl Net {
    pub fn open(own: bool, got: impl Fn(Got) + Send + Clone + 'static) -> Net {
        let stop = Arc::new(AtomicBool::new(false));
        let ips = if own { vec![IpAddr::V4(Ipv4Addr::LOCALHOST)] } else { addresses() };
        let mut socks = vec![];
        for ip in ips {
            let Ok(s) = UdpSocket::bind((ip, 0)) else { continue };
            let Ok(at) = s.local_addr() else { continue };
            room(&s);
            let _ = s.set_read_timeout(Some(Duration::from_millis(400)));
            let s = Arc::new(s);
            let (r, stop, got) = (s.clone(), stop.clone(), got.clone());
            let _ = std::thread::Builder::new().name("call-net".into()).stack_size(256 << 10).spawn(move || {
                let mut b = [0u8; 2048];
                while !stop.load(Ordering::Relaxed) {
                    // Windows reports a port nobody listens on as an error of the next read; only silence is the usual case.
                    match r.recv_from(&mut b) { Ok((n, from)) => got(Got { from, at, data: b[..n].to_vec() }), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {} Err(_) => std::thread::sleep(Duration::from_millis(5)) }
                }
            });
            socks.push((at, s));
        }
        Net { socks, stop, asks: HashMap::new(), servers: vec![], tries: 0, next: None, seen: vec![] }
    }
    pub fn local(&self) -> impl Iterator<Item = SocketAddr> + '_ { self.socks.iter().map(|s| s.0) }
    pub fn send(&self, from: SocketAddr, to: SocketAddr, data: &[u8]) {
        if let Some((_, s)) = self.socks.iter().find(|s| s.0 == from) { let _ = s.send_to(data, to); }
    }
    /// The helpers' addresses, looked up elsewhere since that can take a while.
    pub fn helpers(&mut self, servers: Vec<Vec<SocketAddr>>, now: Instant) { self.servers = servers; self.tries = 0; self.next = Some(now); }
    pub fn due(&self) -> Option<Instant> { self.next }
    pub fn tick(&mut self, now: Instant) {
        if self.next.is_none_or(|t| t > now) { return; }
        for i in 0..self.socks.len() {
            for (k, addrs) in self.servers.iter().enumerate() {
                if self.seen.iter().any(|s| s.0 == i && s.1 == k) { continue; }
                let (at, sock) = &self.socks[i];
                let Some(to) = addrs.iter().find(|a| a.is_ipv4() == at.is_ipv4()) else { continue };
                let mut id = [0u8; 12];
                let _ = getrandom::fill(&mut id);
                self.asks.insert(id, (i, k));
                let _ = sock.send_to(&ask(id), to);
            }
        }
        self.tries += 1;
        self.next = (self.tries < 5).then(|| now + Duration::from_millis(250 << self.tries.min(3)));
    }
    /// Takes an answer of a helper. `Some` when it was one; inside, the new outside address and the socket it belongs to.
    pub fn answer(&mut self, data: &[u8]) -> Option<Option<(SocketAddr, SocketAddr)>> {
        if data.len() < 20 || data[0] != 1 || data[1] != 1 { return None; }
        let id: [u8; 12] = data[8..20].try_into().ok()?;
        let (i, k) = self.asks.remove(&id)?;
        let Some(out) = mapped(data) else { return Some(None) };
        if self.seen.iter().any(|s| s.0 == i && s.1 == k) { return Some(None); }
        let new = !self.seen.iter().any(|s| s.0 == i && s.2 == out);
        self.seen.push((i, k, out));
        Some((new && out != self.socks[i].0).then_some((out, self.socks[i].0)))
    }
    /// The network gives every destination another outside address: then two such computers can't find each other without a third.
    pub fn strict(&self) -> bool { self.seen.iter().any(|a| self.seen.iter().any(|b| a.0 == b.0 && a.1 != b.1 && a.2 != b.2)) }
}
impl Drop for Net { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

/// Looks the helpers up on a thread of its own.
pub fn look(names: Vec<String>, done: impl FnOnce(Vec<Vec<SocketAddr>>) + Send + 'static) {
    let _ = std::thread::Builder::new().name("call-dns".into()).spawn(move || done(names.iter().map(|n| n.to_socket_addrs().map(|a| a.collect()).unwrap_or_default()).collect()));
}

fn ask(id: [u8; 12]) -> [u8; 20] {
    let mut b = [0u8; 20];
    b[1] = 1;
    b[4..8].copy_from_slice(&0x2112_A442u32.to_be_bytes());
    b[8..].copy_from_slice(&id);
    b
}
/// The address out of a helper's answer.
fn mapped(d: &[u8]) -> Option<SocketAddr> {
    let mut at = 20;
    let mut plain = None;
    while at + 4 <= d.len() {
        let (t, n) = (u16::from_be_bytes([d[at], d[at + 1]]), u16::from_be_bytes([d[at + 2], d[at + 3]]) as usize);
        let v = d.get(at + 4..at + 4 + n)?;
        if (t == 0x20 || t == 1) && n >= 8 {
            let x = t == 0x20;
            let port = u16::from_be_bytes([v[2], v[3]]) ^ if x { 0x2112 } else { 0 };
            let ip = match v[1] {
                1 => { let a = u32::from_be_bytes(v[4..8].try_into().ok()?) ^ if x { 0x2112_A442 } else { 0 }; IpAddr::V4(Ipv4Addr::from(a)) }
                2 if n >= 20 => {
                    let mut a: [u8; 16] = v[4..20].try_into().ok()?;
                    if x { for (a, k) in a.iter_mut().zip(&d[4..20]) { *a ^= k; } }
                    IpAddr::V6(Ipv6Addr::from(a))
                }
                _ => return None,
            };
            if x { return Some(SocketAddr::new(ip, port)); }
            plain = Some(SocketAddr::new(ip, port));
        }
        at += 4 + n.div_ceil(4) * 4;
    }
    plain
}

/// The address a third computer stands in for: made from the leg's name, so both sides reach the same one without asking.
pub fn stand_in(leg: &str) -> SocketAddr {
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for b in leg.bytes() { h ^= b as u128; h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b); }
    let mut b = h.to_be_bytes();
    b[0] = 0xfd;
    b[1] = 0x72;
    SocketAddr::new(IpAddr::V6(Ipv6Addr::from(b)), 7)
}

/// Whether an address is worth telling others.
fn fit(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => !a.is_loopback() && !a.is_unspecified() && !a.is_link_local() && !a.is_multicast(),
        // Only addresses that can be reached from elsewhere: 2000::/3 and private fc00::/7.
        IpAddr::V6(a) => { let s = a.segments()[0]; s & 0xe000 == 0x2000 || s & 0xfe00 == 0xfc00 }
    }
}
/// The addresses of this computer, the one that leads outside first.
fn addresses() -> Vec<IpAddr> {
    let way = |bind: &str, to: &str| UdpSocket::bind(bind).and_then(|s| { s.connect(to)?; s.local_addr() }).ok().map(|a| a.ip()).filter(|a| fit(*a));
    let mut v: Vec<IpAddr> = [way("0.0.0.0:0", "1.1.1.1:9"), way("[::]:0", "[2606:4700:4700::1111]:9")].into_iter().flatten().collect();
    for ip in cards() { if fit(ip) && !v.contains(&ip) { v.push(ip); } }
    // Some systems hand out a pile of short-lived IPv6 addresses; two are enough.
    let mut six = 0;
    v.retain(|a| a.is_ipv4() || { six += 1; six <= 2 });
    v.truncate(6);
    v
}
#[cfg(unix)]
fn cards() -> Vec<IpAddr> {
    let mut out = vec![];
    unsafe {
        let mut head = std::ptr::null_mut();
        if libc::getifaddrs(&mut head) != 0 { return out; }
        let mut at = head;
        while let Some(i) = at.as_ref() {
            at = i.ifa_next;
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy();
            if i.ifa_addr.is_null() || i.ifa_flags & libc::IFF_UP as u32 == 0 || ["docker", "br-", "veth", "virbr", "podman", "lxc"].iter().any(|p| name.starts_with(p)) { continue; }
            match (*i.ifa_addr).sa_family as i32 {
                libc::AF_INET => out.push(IpAddr::V4(Ipv4Addr::from(u32::from_be((*(i.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr)))),
                libc::AF_INET6 => out.push(IpAddr::V6(Ipv6Addr::from((*(i.ifa_addr as *const libc::sockaddr_in6)).sin6_addr.s6_addr))),
                _ => {}
            }
        }
        libc::freeifaddrs(head);
    }
    out
}
#[cfg(windows)]
fn cards() -> Vec<IpAddr> {
    use windows::Win32::NetworkManagement::IpHelper::*;
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::*;
    let mut out = vec![];
    unsafe {
        let mut n = 32u32 << 10;
        let mut b = vec![0u64; n as usize / 8];
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        if GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(b.as_mut_ptr() as _), &mut n) != 0 {
            b = vec![0u64; n as usize / 8 + 1];
            if GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(b.as_mut_ptr() as _), &mut n) != 0 { return out; }
        }
        let mut at = b.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = at.as_ref() {
            at = a.Next;
            // The switches that Hyper-V, WSL and Docker put in lead nowhere for others.
            let name = a.FriendlyName.to_string().unwrap_or_default();
            if a.OperStatus != IfOperStatusUp || name.starts_with("vEthernet") { continue; }
            let mut u = a.FirstUnicastAddress;
            while let Some(x) = u.as_ref() {
                u = x.Next;
                let Some(s) = x.Address.lpSockaddr.as_ref() else { continue };
                match s.sa_family {
                    AF_INET => out.push(IpAddr::V4(Ipv4Addr::from(u32::from_be((*(x.Address.lpSockaddr as *const SOCKADDR_IN)).sin_addr.S_un.S_addr)))),
                    AF_INET6 => out.push(IpAddr::V6(Ipv6Addr::from((*(x.Address.lpSockaddr as *const SOCKADDR_IN6)).sin6_addr.u.Byte))),
                    _ => {}
                }
            }
        }
    }
    out
}
/// Room for a whole picture's packets, so that a busy moment loses none.
fn room(s: &UdpSocket) {
    #[cfg(unix)]
    unsafe {
        use std::os::fd::AsRawFd;
        let n: libc::c_int = 2 << 20;
        for o in [libc::SO_RCVBUF, libc::SO_SNDBUF] { libc::setsockopt(s.as_raw_fd(), libc::SOL_SOCKET, o, &n as *const _ as _, 4); }
    }
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::AsRawSocket;
        use windows::Win32::Networking::WinSock::*;
        let n = (2i32 << 20).to_ne_bytes();
        for o in [SO_RCVBUF, SO_SNDBUF] { setsockopt(SOCKET(s.as_raw_socket() as usize), SOL_SOCKET, o, Some(&n)); }
    }
}

/// A line made worse on purpose, to try calls on it.
#[derive(Clone, Copy, Default, Debug)]
pub struct Rough { pub loss: f32, pub delay: Duration, pub jitter: Duration, pub kbps: u32 }
pub struct Late { rough: Rough, free: Instant, out: mpsc::Sender<(Instant, SocketAddr, SocketAddr, Vec<u8>)>, seed: u32 }
impl Late {
    pub fn new(rough: Rough, net: &Net) -> Late {
        let (out, rx) = mpsc::channel::<(Instant, SocketAddr, SocketAddr, Vec<u8>)>();
        let socks = net.socks.clone();
        std::thread::spawn(move || {
            let mut wait: std::collections::BTreeMap<(Instant, u64), (SocketAddr, SocketAddr, Vec<u8>)> = Default::default();
            let mut n = 0;
            loop {
                let t = wait.keys().next().map_or(Duration::from_secs(9), |k| k.0.saturating_duration_since(Instant::now()));
                match rx.recv_timeout(t) { Ok((at, a, b, d)) => { n += 1; wait.insert((at, n), (a, b, d)); } Err(mpsc::RecvTimeoutError::Disconnected) => return, _ => {} }
                let now = Instant::now();
                while let Some(k) = wait.keys().next().copied().filter(|k| k.0 <= now) { let (a, b, d) = wait.remove(&k).unwrap(); if let Some((_, s)) = socks.iter().find(|s| s.0 == a) { let _ = s.send_to(&d, b); } }
            }
        });
        Late { rough, free: Instant::now(), out, seed: 7 }
    }
    fn dice(&mut self) -> f32 { self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5; self.seed as f32 / u32::MAX as f32 }
    pub fn send(&mut self, from: SocketAddr, to: SocketAddr, data: &[u8]) {
        let now = Instant::now();
        if self.dice() < self.rough.loss { return; }
        let mut at = now;
        if self.rough.kbps > 0 {
            self.free = self.free.max(now) + Duration::from_secs_f64(data.len() as f64 * 8.0 / self.rough.kbps as f64 / 1000.0);
            // A home router holds about a third of a second and then throws away.
            if self.free > now + Duration::from_millis(350) { self.free -= Duration::from_secs_f64(data.len() as f64 * 8.0 / self.rough.kbps as f64 / 1000.0); return; }
            at = self.free;
        }
        let j = self.dice();
        at += self.rough.delay + self.rough.jitter.mul_f32(j);
        let _ = self.out.send((at, from, to, data.to_vec()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_helpers_answer_gives_the_outside_address() {
        // The sample answers of RFC 5769.
        let v4 = [1u8, 1, 0, 12, 0x21, 0x12, 0xa4, 0x42, 0xb7, 0xe7, 0xa7, 1, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae, 0, 0x20, 0, 8, 0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43];
        assert_eq!(mapped(&v4), Some("192.0.2.1:32853".parse().unwrap()));
        let v6 = [1u8, 1, 0, 24, 0x21, 0x12, 0xa4, 0x42, 0xb7, 0xe7, 0xa7, 1, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae, 0, 0x20, 0, 20, 0, 2, 0xa1, 0x47, 1, 0x13, 0xa9, 0xfa, 0xa5, 0xd3, 0xf1, 0x79, 0xbc, 0x25, 0xf4, 0xb5, 0xbe, 0xd2, 0xb9, 0xd9];
        assert_eq!(mapped(&v6), Some("[2001:db8:1234:5678:11:2233:4455:6677]:32853".parse().unwrap()));
        assert_eq!(mapped(&v4[..24]), None);
    }
    #[test]
    fn stand_ins_differ_and_stay() {
        assert_eq!(stand_in("ab12"), stand_in("ab12"));
        assert_ne!(stand_in("ab12"), stand_in("ab13"));
        assert!(fit("192.168.1.4".parse().unwrap()) && !fit("127.0.0.1".parse().unwrap()) && !fit("fe80::1".parse().unwrap()) && fit("2405:4800::1".parse().unwrap()));
    }
}
