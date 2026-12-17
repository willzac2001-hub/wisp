//! Notes where this PC's connections go: which site, which app, and whether it was encrypted. Linux hands over only the first
//! packet or two of each new connection, so it costs next to nothing. The notes stay in memory, for an hour at most, and are
//! never written down. They can be turned off or cleared in the Network window.
use super::{dns, hello::{self, Sni}, who}; use std::collections::HashMap; use std::net::{IpAddr, Ipv4Addr, Ipv6Addr}; use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex}; use std::time::{Duration, Instant};

#[derive(Clone, Debug)] pub struct Seen { pub name: String, pub app: String, pub ips: Vec<IpAddr>, pub port: u16, pub times: u32, pub first: Instant, pub last: Instant, /** None: not known */ pub lock: Option<bool>, pub open: bool, /** an address with no name of its own */ pub bare: bool, /** this PC's end of its latest connections */ ends: Vec<u16> }
static NOTES: Mutex<Vec<Seen>> = Mutex::new(vec![]); static NAMES: Mutex<Option<HashMap<IpAddr, (String, Instant)>>> = Mutex::new(None); static FAKE: Mutex<Option<String>> = Mutex::new(None); pub static WORKS: AtomicBool = AtomicBool::new(false);
pub fn on() -> bool { crate::settings::num("net_notes") != Some(0) }
pub fn clear() { NOTES.lock().unwrap().clear(); *NAMES.lock().unwrap() = None }
/// Something on the network pretended to be the router just now. Said once.
pub fn alarm() -> Option<String> { FAKE.lock().unwrap().take() }
const KEEP: Duration = Duration::from_secs(3600);

// ------------------------------------------------------------ what Linux should hand over
/// A tiny program in the kernel's own filter language, with names for places to jump to.
struct Asm(Vec<(u16, &'static str, &'static str, u32)>, HashMap<&'static str, usize>);
impl Asm { fn op(&mut self, c: u16, k: u32) { self.0.push((c, "", "", k)) } fn iff(&mut self, c: u16, k: u32, y: &'static str, n: &'static str) { self.0.push((c, y, n, k)) } fn at(&mut self, l: &'static str) { self.1.insert(l, self.0.len()); }
    fn done(self) -> Vec<libc::sock_filter> { let g = |i: usize, l: &str| if l.is_empty() { 0 } else { u8::try_from(self.1[l] - i - 1).unwrap() }; self.0.iter().enumerate().map(|(i, o)| libc::sock_filter { code: o.0, jt: g(i, o.1), jf: g(i, o.2), k: o.3 }).collect() } }
fn filter() -> Vec<libc::sock_filter> {
    const LDB: u16 = 0x30; const LDH: u16 = 0x28; const XB: u16 = 0x50; const XH: u16 = 0x48; const JEQ: u16 = 0x15; const JSET: u16 = 0x45; const AND: u16 = 0x54; const AUX: u32 = 0xffff_f000; let mut a = Asm(vec![], HashMap::new());
    a.op(LDH, AUX); a.iff(JEQ, 0x0800, "v4", ""); a.iff(JEQ, 0x86dd, "v6", ""); a.iff(JEQ, 0x0806, "", "no"); a.op(LDH, 6); a.iff(JEQ, 2, "yes", "no"); // who-has answers
    a.at("v4"); a.op(LDH, 6); a.iff(JSET, 0x1fff, "no", ""); a.op(0xb1, 0); a.op(LDB, 9); a.iff(JEQ, 17, "udp", ""); a.iff(JEQ, 6, "tcp", "no");
    a.at("v6"); a.op(0x01, 40); a.op(LDB, 6); a.iff(JEQ, 17, "udp", ""); a.iff(JEQ, 6, "tcp", "no");
    a.at("udp"); a.op(XH, 0); a.iff(JEQ, 53, "yes", ""); a.op(XH, 2); a.iff(JEQ, 443, "", "no"); a.op(LDB, AUX + 4); a.iff(JEQ, 4, "", "no"); a.op(XB, 8); a.op(AND, 0xf0); a.iff(JEQ, 0xc0, "yes", "no"); // names being answered, and QUIC's first packets
    a.at("tcp"); a.op(LDB, AUX + 4); a.iff(JEQ, 4, "", "no"); a.op(XB, 13); a.op(AND, 0x12); a.iff(JEQ, 2, "yes", ""); a.op(XH, 2); a.iff(JEQ, 443, "web", ""); a.iff(JEQ, 80, "web", "no"); // a new connection
    a.at("web"); a.op(XB, 13); a.iff(JSET, 8, "yes", ""); a.op(XB, 12); a.op(0x74, 4); a.op(0x64, 2); a.op(0x0c, 0); a.op(0x07, 0); a.op(XB, 0); a.iff(JEQ, 22, "yes", "no"); // the rest of a request, or the start of a secure one
    a.at("yes"); a.op(0x06, 8192); a.at("no"); a.op(0x06, 0); a.done()
}
fn open() -> Option<i32> { unsafe {
    let s = libc::socket(libc::AF_PACKET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0); if s < 0 { return None } let f = filter(); let p = libc::sock_fprog { len: f.len() as u16, filter: f.as_ptr() as _ }; let mut a: libc::sockaddr_ll = std::mem::zeroed(); a.sll_family = libc::AF_PACKET as u16; a.sll_protocol = (libc::ETH_P_ALL as u16).to_be();
    if libc::setsockopt(s, libc::SOL_SOCKET, libc::SO_ATTACH_FILTER, &p as *const _ as _, std::mem::size_of_val(&p) as u32) != 0 || libc::bind(s, &a as *const _ as _, std::mem::size_of_val(&a) as u32) != 0 { libc::close(s); return None } Some(s) } }

// ------------------------------------------------------------ taking a packet apart
#[derive(Debug, PartialEq)] pub struct Pkt<'a> { pub udp: bool, pub from: IpAddr, pub to: IpAddr, pub sport: u16, pub dport: u16, pub syn: bool, pub seq: u32, pub data: &'a [u8] }
pub fn parse(v6: bool, b: &[u8]) -> Option<Pkt<'_>> {
    let (from, to, p, i): (IpAddr, IpAddr, u8, usize) = if v6 { let g = |i: usize| Some(Ipv6Addr::from(<[u8; 16]>::try_from(b.get(i..i + 16)?).ok()?)); (g(8)?.into(), g(24)?.into(), *b.get(6)?, 40) } else { let g = |i: usize| Some(Ipv4Addr::from(<[u8; 4]>::try_from(b.get(i..i + 4)?).ok()?)); (g(12)?.into(), g(16)?.into(), *b.get(9)?, (b[0] & 15) as usize * 4) };
    let total = if v6 { 40 + u16::from_be_bytes([b[4], b[5]]) as usize } else { u16::from_be_bytes([b[2], b[3]]) as usize }; let t = b.get(i..if total > i && total < b.len() { total } else { b.len() })?; let w = |i: usize| t.get(i..i + 2).map(|x| u16::from_be_bytes([x[0], x[1]])); let (sport, dport) = (w(0)?, w(2)?);
    if p == 17 { Some(Pkt { udp: true, from, to, sport, dport, syn: false, seq: 0, data: t.get(8..)? }) } else { let o = (t.get(12)? >> 4) as usize * 4; Some(Pkt { udp: false, from, to, sport, dport, syn: t.get(13)? & 0x12 == 2, seq: u32::from_be_bytes(t[4..8].try_into().ok()?), data: t.get(o..).unwrap_or(&[]) }) }
}

// ------------------------------------------------------------ which app
/// Every connection Linux knows of: this PC's port, the other end, whether it's open, the user and its number.
pub fn table() -> Vec<(bool, u16, IpAddr, u16, u8, u32, u64)> {
    let ip = |h: &str| -> Option<(IpAddr, u16)> { let (a, p) = h.split_once(':')?; let w: Vec<u32> = (0..a.len() / 8).filter_map(|i| u32::from_str_radix(&a[i * 8..i * 8 + 8], 16).ok()).collect(); let p = u16::from_str_radix(p, 16).ok()?; Some((if w.len() == 1 { Ipv4Addr::from(w[0].to_ne_bytes()).into() } else if w.len() == 4 { let mut o = [0u8; 16]; for (i, x) in w.iter().enumerate() { o[i * 4..i * 4 + 4].copy_from_slice(&x.to_ne_bytes()) } let v = Ipv6Addr::from(o); v.to_ipv4_mapped().map_or(v.into(), |m| m.into()) } else { return None }, p)) };
    let mut v = vec![]; for (f, udp) in [("tcp", false), ("tcp6", false), ("udp", true), ("udp6", true)] { for l in std::fs::read_to_string(format!("/proc/net/{f}")).unwrap_or_default().lines().skip(1) { let w: Vec<&str> = l.split_whitespace().collect(); if w.len() < 10 { continue } if let (Some(a), Some(b)) = (ip(w[1]), ip(w[2])) { v.push((udp, a.1, b.0, b.1, u8::from_str_radix(w[3], 16).unwrap_or(0), w[7].parse().unwrap_or(0), w[9].parse().unwrap_or(0))) } } } v
}
/// The programs holding these connections, by the connection's number.
pub fn holders(want: &[u64]) -> HashMap<u64, i32> {
    let mut o = HashMap::new(); if want.is_empty() { return o } let want: std::collections::HashSet<u64> = want.iter().copied().collect();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() { let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue }; for f in std::fs::read_dir(e.path().join("fd")).into_iter().flatten().flatten() { if let Some(n) = std::fs::read_link(f.path()).ok().and_then(|l| l.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.parse::<u64>().ok()) { if want.contains(&n) { o.entry(n).or_insert(pid); } } } if o.len() == want.len() { break } } o
}
pub fn app(pid: i32) -> String {
    let rd = |p: i32, f: &str| std::fs::read(format!("/proc/{p}/{f}")).map(|b| String::from_utf8_lossy(&b).replace('\0', " ")).unwrap_or_default(); let n = rd(pid, "comm").trim().to_string();
    match n.as_str() { "wisp" => return "Wisp".into(), "node" => return "Stremio".into(), "ntpd" => return "Wisp's clock".into(), "wget" | "nc" | "ping" | "telnet" | "nslookup" => return format!("Terminal ({n})"), _ => {} } if n.to_lowercase().contains("moonlight") { return "Moonlight".into() }
    if n.starts_with("chrom") { let mut p = pid; for _ in 0..6 { let c = rd(p, "cmdline"); if c.contains("--app=https://web.stremio") { return "Stremio".into() } p = rd(p, "stat").rsplit(") ").next().and_then(|s| s.split(' ').nth(1)?.parse().ok()).unwrap_or(0); if p < 2 { break } } return "Full browser".into() } if n.is_empty() { "Another program".into() } else { n }
}

// ------------------------------------------------------------ the notes
struct Wait { at: Instant, udp: bool, lport: u16, ip: IpAddr, port: u16, name: Option<String>, lock: Option<bool>, app: Option<String>, tries: u8 }
fn name_of(ip: IpAddr) -> Option<String> { NAMES.lock().unwrap().as_ref()?.get(&ip).map(|n| n.0.clone()) }
/// Cloudflare's stand-in for a name that was hidden.
const HIDDEN: &str = "cloudflare-ech.com";
fn secure(port: u16) -> Option<bool> { match port { 443 | 465 | 563 | 636 | 853 | 989 | 990 | 993 | 995 | 22 | 8443 | 47984 => Some(true), 80 | 21 | 23 | 25 | 110 | 143 | 8080 => Some(false), _ => None } }
fn note(w: Wait) {
    let app = w.app.unwrap_or_else(|| UNKNOWN.into()); let named = w.name.or_else(|| name_of(w.ip)); let bare = named.is_none(); let peer = app == "Stremio" && bare && !who::near(w.ip); let name = if peer { PEERS.into() } else { named.unwrap_or_else(|| w.ip.to_string()) }; let lock = w.lock.or(secure(w.port)); let now = Instant::now(); let mut v = NOTES.lock().unwrap();
    v.retain(|s| now.duration_since(s.last) < KEEP); if let Some(s) = v.iter_mut().find(|s| s.name == name && s.lock == lock && (s.app == app || app == UNKNOWN || s.app == UNKNOWN)) { if s.app == UNKNOWN { s.app = app } s.times += 1; s.last = w.at; if s.ends.len() >= 16 { s.ends.remove(0); } s.ends.push(w.lport); if !s.ips.contains(&w.ip) { if s.ips.len() >= 12 { s.ips.remove(0); } s.ips.push(w.ip) } } else { if v.len() >= 400 { let i = (0..v.len()).min_by_key(|i| v[*i].last).unwrap(); v.remove(i); } v.push(Seen { name, app, ips: vec![w.ip], port: w.port, times: 1, first: w.at, last: w.at, lock, open: false, bare: bare || peer, ends: vec![w.lport] }) }
}
/// For connections that closed before Wisp could see whose they were.
const UNKNOWN: &str = "Unknown app";
pub const PEERS: &str = "Other people sharing the same video";
/// Everything noted, newest first, with what's open right now marked.
pub fn seen() -> Vec<Seen> { let t = table(); let open: std::collections::HashSet<(u16, IpAddr)> = t.iter().filter(|r| r.4 == 1 && r.3 != 0).map(|r| (r.1, r.2)).collect(); let live = |s: &Seen| s.ips.iter().any(|i| s.ends.iter().any(|e| open.contains(&(*e, *i)))); let mut v = NOTES.lock().unwrap().clone(); v.retain(|s| s.last.elapsed() < KEEP || live(s)); for s in &mut v { s.open = live(s) } v.sort_by(|a, b| b.last.cmp(&a.last)); v }
/// Doors on this PC that are open to others on the network: the port, and which app opened it.
pub fn doors() -> Vec<(u16, String)> {
    let mut v = vec![]; for (f, udp) in [("tcp", false), ("tcp6", false), ("udp", true), ("udp6", true)] { for l in std::fs::read_to_string(format!("/proc/net/{f}")).unwrap_or_default().lines().skip(1) { let w: Vec<&str> = l.split_whitespace().collect(); if w.len() < 10 { continue } let (a, p) = w[1].split_once(':').unwrap_or(("", "")); let p = u16::from_str_radix(p, 16).unwrap_or(0); let here = a.ends_with("7F") && a.len() == 8 || a == "00000000000000000000000001000000" || a == "0000000000000000FFFF00000100007F"; if here || p == 68 || p == 546 || (!udp && w[3] != "0A") || (udp && (w[3] != "07" || !w[2].ends_with(":0000") || p > 32767)) { continue } v.push((p, w[9].parse::<u64>().unwrap_or(0))) } }
    let h = holders(&v.iter().map(|x| x.1).collect::<Vec<_>>()); let mut o: Vec<(u16, String)> = v.into_iter().map(|(p, i)| (p, h.get(&i).map_or("a part of Linux".into(), |p| app(*p)))).collect(); o.sort(); o.dedup(); o
}
pub fn gateway() -> Option<(Ipv4Addr, String)> { std::fs::read_to_string("/proc/net/route").ok()?.lines().skip(1).filter_map(|l| { let w: Vec<&str> = l.split_whitespace().collect(); if w.get(1)? != &"00000000" { return None } Some((w.get(6)?.parse::<u32>().ok()?, Ipv4Addr::from(u32::from_str_radix(w.get(2)?, 16).ok()?.to_ne_bytes()), w[0].to_string())) }).min_by_key(|x| x.0).map(|x| (x.1, x.2)) }
/// The hardware address each neighbour has told this PC.
pub fn neighbours() -> Vec<(Ipv4Addr, String, String)> { std::fs::read_to_string("/proc/net/arp").unwrap_or_default().lines().skip(1).filter_map(|l| { let w: Vec<&str> = l.split_whitespace().collect(); if *w.get(3)? == "00:00:00:00:00:00" { return None } Some((w[0].parse().ok()?, w[3].into(), w.get(5)?.to_string())) }).collect() }
pub fn mac(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(":") }

pub fn start() { let _ = std::thread::Builder::new().name("notes".into()).stack_size(512 << 10).spawn(|| { while !on() { std::thread::sleep(Duration::from_secs(5)) } if let Some(s) = open() { WORKS.store(true, Relaxed); run(s) } }); }
fn run(s: i32) {
    let mut b = vec![0u8; 8192]; let mut wait: Vec<Wait> = vec![]; let mut part: HashMap<u16, (u32, Vec<u8>, Instant)> = HashMap::new(); let mut pieces = hello::Pieces::default(); let mut router: Option<(Ipv4Addr, String, String)> = None;
    loop {
        let mut p = libc::pollfd { fd: s, events: libc::POLLIN, revents: 0 }; unsafe { libc::poll(&mut p, 1, if wait.is_empty() { 60_000 } else if wait.iter().any(|w| w.app.is_none() && w.tries == 0) { 4 } else { 150 }) }; let mut from: libc::sockaddr_ll = unsafe { std::mem::zeroed() }; let mut n = std::mem::size_of_val(&from) as u32;
        let k = if p.revents != 0 { unsafe { libc::recvfrom(s, b.as_mut_ptr() as _, b.len(), libc::MSG_DONTWAIT, &mut from as *mut _ as _, &mut n) } } else { -1 };
        if k > 0 && on() { let d = &b[..k as usize]; let proto = u16::from_be(from.sll_protocol);
            if proto == 0x0806 { // a neighbour says which hardware address goes with which internet address
                if d.len() >= 28 && from.sll_pkttype != 4 { let (m, a) = (mac(&d[8..14]), Ipv4Addr::new(d[14], d[15], d[16], d[17])); if let Some((g, dev)) = gateway() { if a == g { let dev = format!("{dev} {}", std::fs::read_to_string(format!("/sys/class/net/{dev}/carrier_changes")).unwrap_or_default().trim()); /* a new connection can have a new router */ let known = match &router { Some((i, v, m)) if *i == g && *v == dev => Some(m.clone()), _ => None }; match known { Some(o) if o != m => { *FAKE.lock().unwrap() = Some("Something on this network just claimed to be the router. Open Network, Safety to check.".into()); super::check::FAKED.lock().unwrap().push((o, m.clone())) } _ => {} } router = Some((g, dev, m)) } } }
            } else if let Some(q) = parse(proto == 0x86dd, d) {
                if q.udp && q.sport == 53 { if let Some(m) = dns::read(q.data).filter(|m| m.reply) { if !m.name.ends_with(".arpa") && !m.name.ends_with("cymru.com") { let mut g = NAMES.lock().unwrap(); let g = g.get_or_insert_default(); if g.len() > 4000 { g.retain(|_, v| v.1.elapsed() < Duration::from_secs(600)) } for i in dns::ips(&m) { g.insert(i, (m.name.clone(), Instant::now())); } } } }
                else if !q.to.is_loopback() { let at = wait.iter().position(|w| w.udp == q.udp && w.lport == q.sport && w.ip == q.to && w.port == q.dport); let i = match at { Some(i) => Some(i), None if q.syn || q.udp => { if wait.len() > 300 { wait.remove(0); } wait.push(Wait { at: Instant::now(), udp: q.udp, lport: q.sport, ip: q.to, port: q.dport, name: None, lock: None, app: None, tries: 0 }); Some(wait.len() - 1) } _ => None };
                    if let Some(i) = i { if q.udp { if let Sni::Name(n) = pieces.add(q.sport, q.data) { wait[i].name = Some(n); } wait[i].lock = Some(true) }
                        else if let Some(h) = hello::http(q.data) { wait[i].name = Some(h); wait[i].lock = Some(false) }
                        else if !q.data.is_empty() && wait[i].name.is_none() { if q.data[0] == 22 && !part.contains_key(&q.sport) { part.insert(q.sport, (q.seq.wrapping_add(q.data.len() as u32), q.data.to_vec(), Instant::now())); } else if let Some(e) = part.get_mut(&q.sport) { if e.0 == q.seq { e.0 = q.seq.wrapping_add(q.data.len() as u32); e.1.extend_from_slice(q.data) } } if let Some(e) = part.get(&q.sport) { match hello::tcp(&e.1) { Sni::Name(n) => { if n != HIDDEN { wait[i].name = Some(n) } wait[i].lock = Some(true); part.remove(&q.sport); } Sni::None => { part.remove(&q.sport); } Sni::More => wait[i].lock = Some(true) } } } } } }
        }
        // Which app it was, while the connection still exists, and then a line in the notes.
        if wait.iter().any(|w| w.app.is_none() && w.tries < 3 && w.at.elapsed().as_millis() as u64 > 250 * w.tries as u64) && (p.revents == 0 || wait.iter().any(|w| w.tries == 0 && w.at.elapsed().as_millis() > 30)) { let t = table(); let find = |w: &Wait| t.iter().find(|r| r.0 == w.udp && r.1 == w.lport && (r.2 == w.ip || r.2.is_unspecified()) && r.6 != 0).map(|r| r.6); let ino: Vec<Option<u64>> = wait.iter().map(|w| if w.app.is_none() { find(w) } else { None }).collect(); let h = holders(&ino.iter().flatten().copied().collect::<Vec<_>>()); for (w, i) in wait.iter_mut().zip(ino) { if w.app.is_none() { w.tries += 1; w.app = i.and_then(|i| h.get(&i)).map(|p| app(*p)) } } }
        let mut i = 0; while i < wait.len() { if wait[i].at.elapsed() > Duration::from_millis(1500) { let w = wait.remove(i); if on() { note(w) } } else { i += 1 } } part.retain(|_, v| v.2.elapsed().as_secs() < 10);
    }
}
#[cfg(test)]
mod tests { use super::*;
    /// Runs the kernel's filter language the way Linux does, for the instructions used here.
    fn run_filter(f: &[libc::sock_filter], p: &[u8], proto: u32, out: bool) -> u32 { let (mut a, mut x, mut i) = (0u32, 0u32, 0usize); loop { let o = &f[i]; i += 1; let g = |at: u32, n: u32| p.get(at as usize..(at + n) as usize).map(|b| b.iter().fold(0u32, |v, c| v << 8 | *c as u32)); macro_rules! ld { ($at:expr, $n:expr) => { match g($at, $n) { Some(v) => a = v, None => return 0 } } }
        match o.code { 0x28 | 0x30 if o.k == 0xffff_f000 => a = proto, 0x30 if o.k == 0xffff_f004 => a = if out { 4 } else { 0 }, 0x28 => ld!(o.k, 2), 0x30 => ld!(o.k, 1), 0x48 => ld!(x + o.k, 2), 0x50 => ld!(x + o.k, 1), 0x01 => x = o.k, 0xb1 => x = (p[o.k as usize] & 15) as u32 * 4, 0x07 => x = a, 0x0c => a += x, 0x54 => a &= o.k, 0x74 => a >>= o.k, 0x64 => a <<= o.k, 0x15 => i += if a == o.k { o.jt } else { o.jf } as usize, 0x45 => i += if a & o.k != 0 { o.jt } else { o.jf } as usize, 0x06 => return o.k, c => panic!("{c:x}") } } }
    fn v4(proto: u8, s: u16, d: u16, flags: u8, data: &[u8]) -> Vec<u8> { let n = if proto == 6 { 32 } else { 8 }; let mut b = vec![0x45, 0]; b.extend_from_slice(&((20 + n + data.len()) as u16).to_be_bytes()); b.extend_from_slice(&[0, 0, 0x40, 0, 64, proto, 0, 0, 192, 168, 0, 9, 1, 2, 3, 4]); let mut t = vec![0u8; n]; t[..2].copy_from_slice(&s.to_be_bytes()); t[2..4].copy_from_slice(&d.to_be_bytes()); if proto == 6 { t[7] = 5; t[12] = 0x80; t[13] = flags } b.extend(t); b.extend_from_slice(data); b }
    #[test] fn watch_filter_takes_only_first_packets() { let f = filter(); let go = |b: &[u8], out| run_filter(&f, b, 0x800, out) > 0; assert!(go(&v4(6, 5000, 8883, 2, &[]), true)); assert!(!go(&v4(6, 5000, 443, 0x12, &[]), false)); assert!(go(&v4(6, 5000, 443, 0x10, &[22, 3, 1]), true)); assert!(!go(&v4(6, 5000, 443, 0x10, &[23, 3, 3]), true)); assert!(go(&v4(6, 5000, 443, 0x18, &[1, 2]), true)); assert!(!go(&v4(6, 443, 5000, 0x18, &[22, 3]), false)); assert!(!go(&v4(6, 5000, 22, 0x18, &[22, 3]), true)); assert!(go(&v4(17, 53, 5000, 0, &[1]), false)); assert!(go(&v4(17, 5000, 443, 0, &[0xc3, 0]), true)); assert!(!go(&v4(17, 5000, 443, 0, &[0x43, 0]), true)); assert!(!go(&v4(1, 0, 0, 0, &[]), true));
        let mut arp = vec![0u8; 28]; arp[7] = 2; assert!(run_filter(&f, &arp, 0x806, false) > 0); arp[7] = 1; assert_eq!(run_filter(&f, &arp, 0x806, false), 0); let mut six = vec![0u8; 40]; six[6] = 6; six.extend_from_slice(&v4(6, 5000, 443, 2, &[])[20..]); assert!(run_filter(&f, &six, 0x86dd, true) > 0) }
    #[test] fn watch_joins_up_notes() { clear(); let w = |app: Option<&str>| Wait { at: Instant::now(), udp: false, lport: 9, ip: "9.9.9.9".parse().unwrap(), port: 443, name: Some("a.example".into()), lock: None, app: app.map(|a| a.into()), tries: 3 }; for a in [None, Some("Full browser"), None, Some("Terminal (wget)")] { note(w(a)) } let v: Vec<_> = NOTES.lock().unwrap().iter().map(|s| (s.app.clone(), s.times, s.lock)).collect(); assert_eq!(v, [("Full browser".into(), 3, Some(true)), ("Terminal (wget)".into(), 1, Some(true))]); clear() }
    #[test] fn watch_reads_packets() { let b = v4(6, 5000, 443, 2, b"hi"); let p = parse(false, &b).unwrap(); assert_eq!((p.to, p.sport, p.dport, p.syn, p.data), ("1.2.3.4".parse().unwrap(), 5000, 443, true, &b"hi"[..])); for n in 1..b.len() { parse(false, &b[..n]); } let u = v4(17, 53, 9, 0, b"abc"); assert_eq!(parse(false, &u).unwrap().data, b"abc") }
}
