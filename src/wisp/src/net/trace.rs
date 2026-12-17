//! Times how long other machines take to answer, and finds the machines along the way to a site, the way `traceroute` does:
//! by sending small packets that are only allowed to go one stop, two stops and so on, and seeing who sends them back.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr}; use std::time::{Duration, Instant};
#[derive(Clone, Debug, PartialEq)] pub struct Hop { pub n: u8, pub ip: Option<IpAddr>, pub ms: Option<f32>, pub end: bool }
pub struct Sock { s: i32, v6: bool, id: u16, to: IpAddr }
impl Drop for Sock { fn drop(&mut self) { unsafe { libc::close(self.s); } } }
fn sum(b: &[u8]) -> u16 { let mut s: u32 = b.chunks(2).map(|c| u32::from(c[0]) << 8 | u32::from(*c.get(1).unwrap_or(&0))).sum(); while s >> 16 != 0 { s = (s & 0xffff) + (s >> 16) } !s as u16 }
/// What came back: which of ours it answers, and whether the far end itself sent it.
pub fn judge(v6: bool, id: u16, b: &[u8]) -> Option<(u16, bool)> {
    let w = |b: &[u8], i: usize| b.get(i..i + 2).map(|x| u16::from_be_bytes([x[0], x[1]])); let b = if v6 { b } else { b.get((*b.first()? & 15) as usize * 4..)? };
    match (v6, *b.first()?) { (false, 0) | (true, 129) if w(b, 4)? == id => Some((w(b, 6)?, true)), (false, 11) | (false, 3) | (true, 3) | (true, 1) => { let q = b.get(8..)?; let (p, i) = if v6 { (*q.get(6)?, 40) } else { (*q.get(9)?, (*q.first()? & 15) as usize * 4) }; if p != if v6 { 58 } else { 1 } { return None } let q = q.get(i..)?; if w(q, 4)? == id { Some((w(q, 6)?, false)) } else { None } } _ => None }
}
impl Sock {
    pub fn new(to: IpAddr) -> Option<Sock> { use std::sync::atomic::*; static N: AtomicU16 = AtomicU16::new(1); let v6 = to.is_ipv6(); let s = unsafe { libc::socket(if v6 { libc::AF_INET6 } else { libc::AF_INET }, libc::SOCK_RAW | libc::SOCK_CLOEXEC, if v6 { 58 } else { 1 }) }; if s < 0 { return None } Some(Sock { s, v6, id: (std::process::id() as u16) << 6 ^ N.fetch_add(1, Ordering::Relaxed), to }) }
    pub fn send(&self, seq: u16, ttl: i32) -> bool { let mut b = [0u8; 40]; b[0] = if self.v6 { 128 } else { 8 }; b[4..6].copy_from_slice(&self.id.to_be_bytes()); b[6..8].copy_from_slice(&seq.to_be_bytes()); if !self.v6 { let c = sum(&b); b[2..4].copy_from_slice(&c.to_be_bytes()) }
        unsafe { let (l, o) = if self.v6 { (libc::IPPROTO_IPV6, libc::IPV6_UNICAST_HOPS) } else { (libc::IPPROTO_IP, libc::IP_TTL) }; libc::setsockopt(self.s, l, o, &ttl as *const _ as _, 4);
            match self.to { IpAddr::V4(a) => { let mut d: libc::sockaddr_in = std::mem::zeroed(); d.sin_family = libc::AF_INET as u16; d.sin_addr.s_addr = u32::from_ne_bytes(a.octets()); libc::sendto(self.s, b.as_ptr() as _, 40, 0, &d as *const _ as _, std::mem::size_of_val(&d) as u32) > 0 } IpAddr::V6(a) => { let mut d: libc::sockaddr_in6 = std::mem::zeroed(); d.sin6_family = libc::AF_INET6 as u16; d.sin6_addr.s6_addr = a.octets(); libc::sendto(self.s, b.as_ptr() as _, 40, 0, &d as *const _ as _, std::mem::size_of_val(&d) as u32) > 0 } } } }
    /// The next answer to one of ours: its number, who sent it, whether that's the far end, and when.
    pub fn recv(&self, wait: Duration) -> Option<(u16, IpAddr, bool, Instant)> { let end = Instant::now() + wait; loop { let left = end.saturating_duration_since(Instant::now()).as_millis() as i32; let mut p = libc::pollfd { fd: self.s, events: libc::POLLIN, revents: 0 }; if unsafe { libc::poll(&mut p, 1, left) } <= 0 { return None } let now = Instant::now(); let mut b = [0u8; 1500]; let mut f: libc::sockaddr_in6 = unsafe { std::mem::zeroed() }; let mut n = std::mem::size_of_val(&f) as u32; let k = unsafe { libc::recvfrom(self.s, b.as_mut_ptr() as _, 1500, libc::MSG_DONTWAIT, &mut f as *mut _ as _, &mut n) }; if k <= 0 { continue }
        let from: IpAddr = if self.v6 { Ipv6Addr::from(f.sin6_addr.s6_addr).into() } else { Ipv4Addr::from(unsafe { (*(&f as *const _ as *const libc::sockaddr_in)).sin_addr.s_addr }.to_ne_bytes()).into() }; if let Some((q, far)) = judge(self.v6, self.id, &b[..k as usize]) { return Some((q, from, far || from == self.to, now)) } } }
}
/// Ask a machine to answer several times. None for each time it didn't.
pub fn ping(to: IpAddr, n: u16, gap: Duration) -> Vec<Option<f32>> {
    let Some(s) = Sock::new(to) else { return vec![] }; let mut sent = vec![]; let mut got = vec![None; n as usize]; let mut take = |a: Option<(u16, IpAddr, bool, Instant)>, sent: &[Instant]| if let Some((q, _, true, t)) = a { if let (Some(g), Some(s)) = (got.get_mut(q as usize), sent.get(q as usize)) { if g.is_none() { *g = Some(t.duration_since(*s).as_secs_f32() * 1000.0) } } };
    for i in 0..n { sent.push(Instant::now()); s.send(i, 64); let end = Instant::now() + gap; while let Some(l) = end.checked_duration_since(Instant::now()) { take(s.recv(l), &sent) } } let end = Instant::now() + Duration::from_millis(900); while let Some(l) = end.checked_duration_since(Instant::now()) { let a = s.recv(l); let none = a.is_none(); take(a, &sent); if none { break } } got
}
pub const FAR: u8 = 30;
/// Every stop between here and there. `say` is given the list as it fills in; return false from it to give up.
pub fn route(to: IpAddr, say: &mut dyn FnMut(&[Hop]) -> bool) -> Vec<Hop> {
    let Some(s) = Sock::new(to) else { return vec![] }; let mut sent: Vec<Instant> = vec![]; let mut hops: Vec<Hop> = (1..=FAR).map(|n| Hop { n, ip: None, ms: None, end: false }).collect(); let mut last = FAR;
    let mut take = |a: Option<(u16, IpAddr, bool, Instant)>, sent: &[Instant], last: &mut u8| if let Some((q, ip, far, t)) = a { let n = (q % FAR as u16) as usize; if let Some(s) = sent.get(q as usize) { let ms = t.duration_since(*s).as_secs_f32() * 1000.0; let h = &mut hops[n]; h.ip.get_or_insert(ip); h.ms = Some(h.ms.map_or(ms, |m| m.min(ms))); if far { h.end = true; *last = (*last).min(h.n) } } };
    for _ in 0..3 { for n in 0..FAR { sent.push(Instant::now()); if n < last { s.send(sent.len() as u16 - 1, n as i32 + 1); let end = Instant::now() + Duration::from_millis(18); while let Some(l) = end.checked_duration_since(Instant::now()) { take(s.recv(l), &sent, &mut last) } } } let end = Instant::now() + Duration::from_millis(600); while let Some(l) = end.checked_duration_since(Instant::now()) { take(s.recv(l), &sent, &mut last) } if !say(&[]) { break } }
    let end = Instant::now() + Duration::from_millis(900); while let Some(l) = end.checked_duration_since(Instant::now()) { take(s.recv(l), &sent, &mut last) } hops.truncate(last as usize); if last == FAR { while hops.last().map_or(false, |h| h.ip.is_none()) { hops.pop(); } } hops
}
/// Nothing is faster than light in glass, about 100 km there and back each thousandth of a second, so a quick answer proves a machine is close.
pub fn at_most_km(ms: f32) -> u32 { let k = (ms * 100.0) as u32; if k < 100 { 100 } else if k < 1000 { k.div_ceil(50) * 50 } else { k.div_ceil(500) * 500 } }
#[cfg(test)]
mod tests { use super::*;
    #[test] fn trace_reads_answers() { let mut b = vec![0x45u8; 20]; b.extend_from_slice(&[0, 0, 0, 0, 0x12, 0x34, 0, 5]); assert_eq!(judge(false, 0x1234, &b), Some((5, true))); assert_eq!(judge(false, 1, &b), None); let mut t = vec![0x45u8; 20]; t.extend_from_slice(&[11, 0, 0, 0, 0, 0, 0, 0]); let mut q = vec![0u8; 20]; q[0] = 0x45; q[9] = 1; t.extend(q); t.extend_from_slice(&[8, 0, 0, 0, 0x12, 0x34, 0, 9]); assert_eq!(judge(false, 0x1234, &t), Some((9, false))); for n in 0..t.len() { judge(false, 0x1234, &t[..n]); judge(true, 0x1234, &t[..n]); } }
    #[test] fn trace_sums() { let mut b = vec![8u8, 0, 0, 0, 1, 2, 3, 4, 9]; let c = sum(&b).to_be_bytes(); b[2] = c[0]; b[3] = c[1]; assert_eq!(sum(&b), 0) }
    #[test] fn trace_distance() { assert_eq!(at_most_km(0.4), 100); assert_eq!(at_most_km(8.2), 850); assert_eq!(at_most_km(71.0), 7500) }
}
