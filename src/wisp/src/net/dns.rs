//! A very small DNS client and reader: looks up names, and reads the answers other programs get.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket}; use std::time::{Duration, Instant};
pub const A: u16 = 1; pub const PTR: u16 = 12; pub const TXT: u16 = 16; pub const AAAA: u16 = 28;
#[derive(Clone, Debug, PartialEq)] pub enum Data { Ip(IpAddr), Text(String), Other }
#[derive(Clone, Debug, Default)] pub struct Msg { pub id: u16, pub reply: bool, /** 0 fine, 3 no such name */ pub code: u8, pub name: String, pub kind: u16, pub got: Vec<Data> }

/// Read a name, following the pointers that shorten it. Returns it and where the next thing starts.
fn name(b: &[u8], mut i: usize) -> Option<(String, usize)> {
    let mut o = String::new(); let mut end = None; for _ in 0..128 { let n = *b.get(i)? as usize;
        if n == 0 { return Some((o, end.unwrap_or(i + 1))) } if n & 0xc0 == 0xc0 { let j = (n & 0x3f) << 8 | *b.get(i + 1)? as usize; end.get_or_insert(i + 2); if j >= i { return None } i = j; continue } if n > 63 || o.len() > 255 { return None }
        if !o.is_empty() { o.push('.') } o.extend(b.get(i + 1..i + 1 + n)?.iter().map(|c| if c.is_ascii_graphic() { c.to_ascii_lowercase() as char } else { '?' })); i += 1 + n } None
}
pub fn read(b: &[u8]) -> Option<Msg> {
    let w = |i: usize| b.get(i..i + 2).map(|x| u16::from_be_bytes([x[0], x[1]])); if w(4)? != 1 { return None } let (n, i) = name(b, 12)?; let mut m = Msg { id: w(0)?, reply: b[2] & 0x80 != 0, code: b[3] & 15, name: n, kind: w(i)?, got: vec![] }; let mut i = i + 4;
    for _ in 0..w(6)?.min(64) { let Some((_, j)) = name(b, i) else { break }; let (Some(t), Some(len)) = (w(j), w(j + 8)) else { break }; let Some(d) = b.get(j + 10..j + 10 + len as usize) else { break };
        m.got.push(match (t, d.len()) { (A, 4) => Data::Ip(Ipv4Addr::new(d[0], d[1], d[2], d[3]).into()), (AAAA, 16) => Data::Ip(Ipv6Addr::from(<[u8; 16]>::try_from(d).unwrap()).into()), (PTR, _) => Data::Text(name(b, j + 10)?.0), (TXT, n) if n > 0 => { let mut o = vec![]; let mut k = 0; while k < n { let l = d[k] as usize; o.extend_from_slice(d.get(k + 1..k + 1 + l).unwrap_or(&[])); k += 1 + l } Data::Text(String::from_utf8_lossy(&o).into()) } _ => Data::Other }); i = j + 10 + len as usize } Some(m)
}
pub fn ask(id: u16, n: &str, kind: u16) -> Vec<u8> { let mut o = vec![]; for w in [id, 0x0100, 1, 0, 0, 0] { o.extend_from_slice(&w.to_be_bytes()) } for p in n.split('.').filter(|p| !p.is_empty()) { let p = &p.as_bytes()[..p.len().min(63)]; o.push(p.len() as u8); o.extend_from_slice(p) } o.push(0); o.extend_from_slice(&kind.to_be_bytes()); o.extend_from_slice(&[0, 1]); o }
/// The machines this PC asks, usually the router.
pub fn servers() -> Vec<IpAddr> { std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default().lines().filter_map(|l| l.strip_prefix("nameserver")).filter_map(|l| l.trim().split('%').next()?.parse().ok()).collect() }
pub fn lookup_at(server: IpAddr, n: &str, kind: u16, wait: Duration) -> Option<Msg> {
    let s = UdpSocket::bind(if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?; s.connect(SocketAddr::new(server, 53)).ok()?; let mut r = [0u8; 2]; let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut r); let id = u16::from_be_bytes(r); let q = ask(id, n, kind);
    for _ in 0..2 { s.send(&q).ok()?; let end = Instant::now() + wait; let mut b = [0u8; 4096]; while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| d.as_millis() > 0) { s.set_read_timeout(Some(left)).ok()?; let Ok(k) = s.recv(&mut b) else { break }; if let Some(m) = read(&b[..k]) { if m.id == id && m.reply && m.name.eq_ignore_ascii_case(n) { return Some(m) } } } } None
}
pub fn lookup(n: &str, kind: u16) -> Option<Msg> { servers().into_iter().take(3).find_map(|s| lookup_at(s, n, kind, Duration::from_millis(1500))) }
pub fn text(n: &str, kind: u16) -> Option<String> { lookup(n, kind)?.got.into_iter().find_map(|d| if let Data::Text(t) = d { Some(t) } else { None }) }
pub fn ips(m: &Msg) -> Vec<IpAddr> { m.got.iter().filter_map(|d| if let Data::Ip(i) = d { Some(*i) } else { None }).collect() }
/// An address written backwards, the way DNS wants it.
pub fn backwards(ip: IpAddr) -> String { match ip { IpAddr::V4(a) => { let o = a.octets(); format!("{}.{}.{}.{}", o[3], o[2], o[1], o[0]) } IpAddr::V6(a) => a.octets().iter().rev().flat_map(|b| [b & 15, b >> 4]).map(|n| format!("{n:x}")).collect::<Vec<_>>().join(".") } }
/// The name a machine was given by its owner.
pub fn called(ip: IpAddr) -> Option<String> { text(&format!("{}.{}", backwards(ip), if ip.is_ipv4() { "in-addr.arpa" } else { "ip6.arpa" }), PTR) }
#[cfg(test)]
mod tests { use super::*;
    #[test] fn dns_reads_answers() { let mut b = ask(7, "www.Example.com", A); assert_eq!(read(&b).unwrap().name, "www.example.com"); b[2] |= 0x80; b[7] = 2; b.extend_from_slice(&[0xc0, 12, 0, 5, 0, 1, 0, 0, 0, 9, 0, 4, 1, b'a', 0xc0, 16]); b.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 93, 184, 216, 34]); let m = read(&b).unwrap(); assert_eq!(ips(&m), vec!["93.184.216.34".parse::<IpAddr>().unwrap()]); assert!(m.reply);
        for n in 0..b.len() { read(&b[..n]); } let mut l = ask(1, "a.b", A); l[12] = 0xc0; l[13] = 12; assert!(read(&l).is_none()) }
    #[test] fn dns_backwards() { assert_eq!(backwards("1.2.3.4".parse().unwrap()), "4.3.2.1"); assert!(backwards("2001:db8::1".parse().unwrap()).starts_with("1.0.0.0.")); assert!(backwards("2001:db8::1".parse().unwrap()).ends_with("8.b.d.0.1.0.0.2")) }
}
