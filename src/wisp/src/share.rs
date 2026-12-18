//! "Send files": moves files between Wisp and a phone or another PC on the same network. Wisp shows a QR code, the other
//! device opens the page behind it. The little web server only exists while this window is open, every address on it
//! starts with a random code, and it can only hand over files that were ticked and only save into Documents.
use crate::{files, gfx::*, ui::*}; use std::io::{Read, Write}; use std::net::{IpAddr, TcpListener, TcpStream}; use std::path::{Path, PathBuf}; use std::time::{Duration, Instant};
use std::sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed}};

const PAGE: &str = include_str!("share.html");
/// No look-alikes such as 0/o and 1/l, because the code may be typed by hand.
const LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
#[derive(Clone)] struct Offer { id: u32, path: PathBuf, name: String, size: u64 }
#[derive(Clone)] struct Got { path: PathBuf, name: String, size: u64 }
#[derive(Default)] struct Now { offers: Vec<Offer>, got: Vec<Got>, /** files arriving: number, name, done, total */ coming: Vec<(u32, String, u64, u64)>, line: String, last: Option<Instant> }
struct Hub { code: String, port: u16, stop: AtomicBool, guesses: AtomicU32, busy: AtomicUsize, next: AtomicU32, /** how many times another device has reached us */ calls: AtomicU32, now: Mutex<Now> }

fn code() -> Option<String> { use ring::rand::SecureRandom; let r = ring::rand::SystemRandom::new(); let mut o = String::new(); while o.len() < 6 { let mut b = [0u8; 16]; r.fill(&mut b).ok()?; for x in b { if (x as usize) < 256 / LETTERS.len() * LETTERS.len() && o.len() < 6 { o.push(LETTERS[x as usize % LETTERS.len()] as char) } } } Some(o) }
/// This PC's address on the network. (Nothing is sent: it only asks Linux which way it would go.)
fn address() -> Option<IpAddr> { if let Ok(a) = std::env::var("WISP_ADDR") { return a.parse().ok() } if crate::hot::on().is_some() { return crate::hot::ADDR.parse().ok() } let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?; s.connect("192.0.2.1:9").ok()?; s.local_addr().ok().map(|a| a.ip()).filter(|a| !a.is_loopback() && !a.is_unspecified()) }
/// A name that came from another device, made safe to use for a file on the stick.
pub fn safe_name(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or(""); let n: String = n.chars().map(|c| if c.is_control() || ":*?\"<>|".contains(c) { '_' } else { c }).filter(|c| !matches!(*c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect();
    let n = n.trim_matches(|c: char| c == '.' || c == ' ').trim_start_matches('~'); let (a, e) = match n.rfind('.') { Some(i) if i > 0 && n.len() - i <= 12 => n.split_at(i), _ => (n, "") };
    let mut a: String = a.to_string(); while a.len() > 150 { a.pop(); } let a = a.trim_end(); let dev = a.split('.').next().unwrap_or("").to_uppercase(); let dos = matches!(dev.as_str(), "CON" | "PRN" | "AUX" | "NUL") || dev.len() == 4 && (dev.starts_with("COM") || dev.starts_with("LPT")) && dev.ends_with(|c: char| c.is_ascii_digit());
    if a.is_empty() { format!("File from another device{e}") } else if dos { format!("_{a}{e}") } else { format!("{a}{e}") }
}
fn unescape(s: &str) -> String { url::form_urlencoded::parse(format!("x={}", s.replace('+', "%2B")).as_bytes()).next().map(|p| p.1.to_string()).unwrap_or_default() }
fn json(s: &str) -> String { let mut o = String::from("\""); for c in s.chars() { match c { '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), c if (c as u32) < 32 => o.push_str(&format!("\\u{:04x}", c as u32)), c => o.push(c) } } o.push('"'); o }
fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
fn room(d: &Path) -> u64 { use std::os::unix::ffi::OsStrExt; let mut s: libc::statvfs = unsafe { std::mem::zeroed() }; let Ok(p) = std::ffi::CString::new(d.as_os_str().as_bytes()) else { return 0 }; if unsafe { libc::statvfs(p.as_ptr(), &mut s) } == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 } }

fn reply(c: &mut TcpStream, code: &str, kind: &str, more: &str, len: u64) -> std::io::Result<()> { c.write_all(format!("HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; form-action 'none'; base-uri 'none'\r\n{more}\r\n").as_bytes()) }
fn say(c: &mut TcpStream, code: &str, t: &str) { let _ = reply(c, code, "text/plain; charset=utf-8", "", t.len() as u64).and_then(|_| c.write_all(t.as_bytes())); }
impl Hub {
    fn open() -> Result<Arc<Hub>, String> {
        let l = TcpListener::bind("0.0.0.0:8080").or_else(|_| TcpListener::bind("0.0.0.0:0")).map_err(|e| e.to_string())?; l.set_nonblocking(true).map_err(|e| e.to_string())?;
        let h = Arc::new(Hub { code: code().ok_or("no random numbers available")?, port: l.local_addr().map_err(|e| e.to_string())?.port(), stop: AtomicBool::new(false), guesses: AtomicU32::new(0), busy: AtomicUsize::new(0), next: AtomicU32::new(1), calls: AtomicU32::new(0), now: Mutex::new(Now { last: Some(Instant::now()), ..Default::default() }) }); let me = h.clone();
        std::thread::Builder::new().stack_size(128 << 10).spawn(move || { use std::os::fd::AsRawFd;
            while !me.stop.load(Relaxed) { let mut p = libc::pollfd { fd: l.as_raw_fd(), events: libc::POLLIN, revents: 0 }; unsafe { libc::poll(&mut p, 1, 500); }
                let Ok((mut c, _)) = l.accept() else { continue }; if me.calls.fetch_add(1, Relaxed) == 0 { wake() } let _ = c.set_nonblocking(false); let _ = c.set_read_timeout(Some(Duration::from_secs(20))); let _ = c.set_write_timeout(Some(Duration::from_secs(30)));
                if me.busy.fetch_add(1, Relaxed) >= 16 { me.busy.fetch_sub(1, Relaxed); say(&mut c, "503 Busy", "Wisp is busy, try again in a moment."); continue }
                let h = me.clone(); if std::thread::Builder::new().stack_size(256 << 10).spawn(move || { h.serve(&mut c); let _ = c.shutdown(std::net::Shutdown::Write); let _ = c.set_read_timeout(Some(Duration::from_millis(500))); let t = Instant::now(); let mut b = [0u8; 16384]; while t.elapsed().as_secs() < 3 { if !matches!(c.read(&mut b), Ok(n) if n > 0) { break } } h.busy.fetch_sub(1, Relaxed); }).is_err() { me.busy.fetch_sub(1, Relaxed); } }
        }).map_err(|e| e.to_string())?; Ok(h)
    }
    fn off(&self) -> bool { self.stop.load(Relaxed) }
    fn end(&self, why: &str) { self.stop.store(true, Relaxed); self.now.lock().unwrap().line = why.into(); wake() }
    /// Answer one request.
    fn serve(&self, c: &mut TcpStream) {
        let mut h: Vec<u8> = vec![]; let mut b = [0u8; 4096]; let t = Instant::now(); let cut = loop { if let Some(i) = h.windows(4).position(|w| w == b"\r\n\r\n") { break i } if h.len() > 16384 || t.elapsed().as_secs() > 20 || self.off() { return } match c.read(&mut b) { Ok(n) if n > 0 => h.extend_from_slice(&b[..n]), _ => return } };
        let rest = h.split_off(cut + 4); let head = String::from_utf8_lossy(&h).to_string(); let mut l = head.lines(); let mut w = l.next().unwrap_or("").split(' '); let (how, at) = (w.next().unwrap_or(""), w.next().unwrap_or("").to_string());
        let field = |k: &str| head.lines().skip(1).filter_map(|l| l.split_once(':')).find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim().to_string()); let (path, ask) = at.split_once('?').unwrap_or((&at, "")); let path = path.trim_matches('/'); let (first, what) = path.split_once('/').unwrap_or((path, "")); let get = how == "GET";
        if first.is_empty() && get { let _ = reply(c, "200 OK", "text/html; charset=utf-8", "", PAGE.len() as u64).and_then(|_| c.write_all(PAGE.as_bytes())); return }
        if first != self.code { if first.len() == 6 && self.guesses.fetch_add(1, Relaxed) >= 30 { self.end("Stopped, because something on this network kept guessing the code.") } return say(c, "404 Not Found", "That code isn't right, or the Send files window was closed and opened again. Check the code Wisp is showing.") }
        self.now.lock().unwrap().last = Some(Instant::now());
        match what {
            "" if get => { let _ = reply(c, "200 OK", "text/html; charset=utf-8", "", PAGE.len() as u64).and_then(|_| c.write_all(PAGE.as_bytes())); }
            "list" if get => { let t = format!("[{}]", self.now.lock().unwrap().offers.iter().map(|o| format!("{{\"id\":{},\"name\":{},\"size\":{}}}", o.id, json(&o.name), o.size)).collect::<Vec<_>>().join(",")); let _ = reply(c, "200 OK", "application/json", "", t.len() as u64).and_then(|_| c.write_all(t.as_bytes())); }
            "put" if how == "PUT" => { let n: Option<u64> = field("content-length").and_then(|v| v.parse().ok()); let name = safe_name(&unescape(ask.split('&').find_map(|p| p.strip_prefix("name=")).unwrap_or(""))); let Some(n) = n else { return say(c, "411 Length Required", "the size of the file wasn't given") };
                if field("expect").map_or(false, |v| v.eq_ignore_ascii_case("100-continue")) { let _ = c.write_all(b"HTTP/1.1 100 Continue\r\n\r\n"); }
                let id = self.next.fetch_add(1, Relaxed); self.now.lock().unwrap().coming.push((id, name.clone(), 0, n)); wake(); let r = self.take(c, rest, id, &name, n);
                { let mut s = self.now.lock().unwrap(); s.coming.retain(|x| x.0 != id); s.last = Some(Instant::now()); match &r { Ok(p) => { let name = p.file_name().unwrap_or_default().to_string_lossy().to_string(); s.line.clear(); s.got.insert(0, Got { path: p.clone(), name, size: n }) } Err(e) => s.line = format!("“{name}” didn't arrive: {e}.") } } wake();
                match r { Ok(_) => say(c, "200 OK", "ok"), Err(e) => say(c, "507 Not Saved", &e) } }
            w if get && w.starts_with("get/") => { let o = w[4..].parse().ok().and_then(|id: u32| self.now.lock().unwrap().offers.iter().find(|o| o.id == id).cloned()); let Some(o) = o else { return say(c, "404 Not Found", "That file isn't being offered any more.") }; let Ok(mut f) = std::fs::File::open(&o.path) else { return say(c, "404 Not Found", "That file has been moved or deleted.") }; let n = f.metadata().map_or(0, |m| m.len());
                let plain: String = o.name.chars().map(|c| if c.is_ascii() && !c.is_control() && c != '"' && c != '\\' { c } else { '_' }).collect(); if reply(c, "200 OK", "application/octet-stream", &format!("Content-Disposition: attachment; filename=\"{plain}\"; filename*=UTF-8''{}\r\n", encode(&o.name)), n).is_err() { return }
                let mut b = vec![0; 128 << 10]; let mut left = n; while left > 0 && !self.off() { let m = (left.min(b.len() as u64)) as usize; match f.read(&mut b[..m]) { Ok(k) if k > 0 => { if c.write_all(&b[..k]).is_err() { break } left -= k as u64; self.now.lock().unwrap().last = Some(Instant::now()) } _ => break } } }
            _ => say(c, "404 Not Found", "There's nothing here."),
        }
    }
    /// Save a file that's arriving. It only gets its real name once all of it is safely on the stick.
    fn take(&self, c: &mut TcpStream, rest: Vec<u8>, id: u32, name: &str, n: u64) -> Result<PathBuf, String> {
        let d = files::home().join("Documents"); let nice = |e: std::io::Error| match e.raw_os_error() { Some(libc::ENOSPC) => "Wisp's storage is full".to_string(), Some(libc::EROFS) => "Wisp's storage is read-only".into(), _ => "Wisp couldn't save it".into() };
        if files::away() { return Err("Wisp's storage is unplugged".into()) } if n >= u32::MAX as u64 { return Err("Wisp's Documents can't hold a file of 4 GB or more".into()) } let wait: u64 = self.now.lock().unwrap().coming.iter().filter(|x| x.0 != id).map(|x| x.3 - x.2.min(x.3)).sum(); if room(&d) < n + wait + (4 << 20) { return Err("there isn't enough room on Wisp".into()) }
        let tmp = d.join(format!("~arriving-{}-{id}.tmp", std::process::id())); let r = (|| {
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(nice)?; let mut have = rest.len().min(n as usize) as u64; f.write_all(&rest[..have as usize]).map_err(nice)?; let mut b = vec![0; 256 << 10]; let mut shown = Instant::now(); let mut synced = have;
            while have < n { if self.off() { return Err("the Send files window was closed".into()) } let m = (n - have).min(b.len() as u64) as usize; let k = match c.read(&mut b[..m]) { Ok(k) if k > 0 => k, _ => return Err("the connection was lost".to_string()) }; f.write_all(&b[..k]).map_err(nice)?; have += k as u64;
                // Keep pace with a slow stick, so the progress shown is real and other saving isn't held up behind it.
                if have - synced >= 8 << 20 { f.sync_data().map_err(nice)?; synced = have } if shown.elapsed().as_millis() > 250 { shown = Instant::now(); let mut s = self.now.lock().unwrap(); s.last = Some(shown); if let Some(x) = s.coming.iter_mut().find(|x| x.0 == id) { x.2 = have } drop(s); wake() } }
            f.sync_all().map_err(nice)?; drop(f); static ONE: Mutex<()> = Mutex::new(()); let _g = ONE.lock().unwrap_or_else(|e| e.into_inner()); let to = files::free_name(&d, name); std::fs::rename(&tmp, &to).map_err(nice)?; if let Ok(d) = std::fs::File::open(&d) { let _ = d.sync_all(); } Ok(to)
        })(); if r.is_err() { let _ = std::fs::remove_file(&tmp); } r
    }
    fn offer(&self, p: &Path, on: bool) { let mut s = self.now.lock().unwrap(); s.offers.retain(|o| o.path != p); if on { if let Ok(m) = std::fs::metadata(p) { if m.is_file() { let o = Offer { id: self.next.fetch_add(1, Relaxed), path: p.into(), name: p.file_name().unwrap_or_default().to_string_lossy().to_string(), size: m.len() }; s.offers.push(o) } } } }
}
/// Left over if the power went while a file was arriving.
pub fn sweep() { for e in std::fs::read_dir(files::home().join("Documents")).into_iter().flatten().flatten() { let n = e.file_name().to_string_lossy().to_string(); if n.starts_with("~arriving-") && n.ends_with(".tmp") { let _ = std::fs::remove_file(e.path()); } } }

#[derive(Clone, Copy, PartialEq)] enum Act { Tick(usize), Open(usize), Again, Net, Files }
pub struct Share { hub: Result<Arc<Hub>, String>, rows: Vec<files::Entry>, /** offered from somewhere other than Documents */ extra: Vec<PathBuf>, hits: Hits<Act>, scroll: i32, qr: Option<(String, qrcodegen::QrCode)>, addr: Option<IpAddr>, said: usize, since: Instant, read: Instant }
impl Share {
    pub fn new(p: Option<PathBuf>) -> Share { sweep(); let mut s = Share { hub: Hub::open(), rows: vec![], extra: vec![], hits: Hits::default(), scroll: 0, qr: None, addr: address(), said: 0, since: Instant::now(), read: Instant::now() }; if let Some(p) = p { s.add(p) } s.load(); s }
    /// Offer a file straight away (from Files or the Terminal).
    pub fn add(&mut self, p: PathBuf) { if let Ok(h) = &self.hub { h.offer(&p, true) } if p.parent() != Some(&files::home().join("Documents")) && !self.extra.contains(&p) { self.extra.push(p) } self.load() }
    fn load(&mut self) { let mut v: Vec<_> = files::list(&files::home().join("Documents")).into_iter().filter(|e| !e.dir).collect(); v.sort_by(|a, b| b.time.cmp(&a.time)); let mut x: Vec<_> = self.extra.iter().filter_map(|p| { let m = std::fs::metadata(p).ok()?; Some(files::Entry { name: p.file_name()?.to_string_lossy().into(), path: p.clone(), dir: false, size: m.len(), time: 0 }) }).collect(); x.extend(v); self.rows = x;
        if let Ok(h) = &self.hub { h.now.lock().unwrap().offers.retain(|o| self.rows.iter().any(|r| r.path == o.path)) } }
    fn url(&self) -> Option<String> { let h = self.hub.as_ref().ok()?; Some(format!("http://{}:{}/{}", self.addr?, h.port, h.code)) }
}
impl Drop for Share { fn drop(&mut self) { if let Ok(h) = &self.hub { h.stop.store(true, Relaxed) } } }
impl App for Share {
    fn title(&self) -> String { "Send files".into() }
    fn icon(&self) -> Icon { Icon::Up }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        self.hits.clear(); cx.cursor = Cursor::Arrow; c.fill(a, col::paper()); let wide = a.w > s(720); let lw = if wide { s(330) } else { (a.w * 2 / 5).max(s(200)) }; let left = Rect::new(a.x, a.y, lw, a.h); c.fill(left, col::bg()); let x = left.x + s(24); let w = lw - s(48); let mut y = a.y + s(40);
        let para = |c: &mut Canvas, y: &mut i32, t: &str, f: Font, k: u32, w: i32, x: i32| { let mut l = String::new(); for q in t.split(' ') { let n = if l.is_empty() { q.to_string() } else { format!("{l} {q}") }; if width(&n, f) > w as f32 && !l.is_empty() { c.text(x as f32, *y as f32, &l, f, k); *y += (f.size * 1.4) as i32; l = q.into() } else { l = n } } c.text(x as f32, *y as f32, &l, f, k); *y += (f.size * 1.4) as i32 };
        c.text(x as f32, y as f32, "Send files", ui(21.0).b(), col::ink()); y += s(30); let off = self.hub.as_ref().map_or(Some(String::new()), |h| h.off().then(|| h.now.lock().unwrap().line.clone()));
        let chip = |me: &mut Hits<Act>, c: &mut Canvas, y: i32, t: &str, act: Act| { let r = Rect::new(x, y, width(t, ui(14.0)) as i32 + s(30), s(36)); button(c, cx, r, t, true); me.add(r, act) };
        if let Err(e) = &self.hub { para(c, &mut y, &format!("This couldn't start: {e}."), ui(14.0), col::soft(), w, x); chip(&mut self.hits, c, y, "Try again", Act::Again) }
        else if let Some(why) = off { para(c, &mut y, &why, ui(14.0), col::soft(), w, x); chip(&mut self.hits, c, y, "Start again", Act::Again) }
        else if let Some(u) = self.url() {
            para(c, &mut y, "Scan this with your phone's camera. It must be on the same Wi-Fi as Wisp.", ui(14.0), col::soft(), w, x); y += s(2);
            if self.qr.as_ref().map_or(true, |q| q.0 != u) { self.qr = qrcodegen::QrCode::encode_text(&u, qrcodegen::QrCodeEcc::Medium).ok().map(|q| (u.clone(), q)) }
            if let Some((_, q)) = &self.qr { let n = q.size(); let px = ((w.min(a.y + a.h - y - s(250))) / (n + 8)).max(2); let side = px * (n + 8); c.round(Rect::new(x, y, side, side), s(8), 0xffffffff); for j in 0..n { for i in 0..n { if q.get_module(i, j) { c.fill(Rect::new(x + (i + 4) * px, y + (j + 4) * px, px, px), 0xff000000) } } } y += side + s(24); }
            let h = self.hub.as_ref().unwrap(); para(c, &mut y, "Or on another PC, open this in a browser:", ui(13.0), col::soft(), w, x); c.text_fit(x as f32, y as f32 + sf(2.0), &format!("{}:{}", self.addr.unwrap(), h.port), ui(17.0).b(), col::ink(), w as f32); y += s(26); let z = c.text(x as f32, y as f32 + sf(2.0), "and type the code  ", ui(13.0), col::soft()); let _ = z; c.text(x as f32 + width("and type the code  ", ui(13.0)), y as f32 + sf(2.0), &h.code, ui(17.0).b(), col::ink()); y += s(30);
            if h.calls.load(Relaxed) > 0 { para(c, &mut y, "Connected. Another device has opened the page.", ui(13.0).b(), col::acc(), w, x) }
            else if self.since.elapsed().as_secs() > 20 { para(c, &mut y, "Nothing has reached Wisp yet. If the phone's page won't load:", ui(13.0).b(), col::ink(), w, x); for t in ["1. Check the phone is on the same Wi-Fi as Wisp, with any VPN off.", "2. Guest, work and some home Wi-Fi keeps devices apart. Turn on the phone's hotspot and join that from Wisp.", "3. The address must start with http, not https."] { para(c, &mut y, t, ui(12.5), col::soft(), w, x) } }
            else { para(c, &mut y, "This only works while this window is open.", ui(12.5), col::faint(), w, x) }
        } else { para(c, &mut y, "Wisp isn't connected to a network. Join the same Wi-Fi as your phone, or turn on your phone's hotspot and join that.", ui(14.0), col::soft(), w, x); chip(&mut self.hits, c, y, "Choose Wi-Fi", Act::Net) }
        // the right side: what's arrived, then what's on offer
        let x = left.x + lw + s(24); let w = a.w - lw - s(48); let mut y = a.y + s(40); let (got, coming, offers, line) = self.hub.as_ref().map(|h| { let n = h.now.lock().unwrap(); (n.got.clone(), n.coming.clone(), n.offers.iter().map(|o| o.path.clone()).collect::<Vec<_>>(), if h.off() { String::new() } else { n.line.clone() }) }).unwrap_or_default(); let f = ui(14.0); let rh = s(36);
        if !got.is_empty() || !coming.is_empty() || !line.is_empty() {
            c.text(x as f32, y as f32, "Arrived", ui(16.0).b(), col::ink()); { let t = "Show in Files"; let r = Rect::new(x + w - width(t, ui(13.0)) as i32 - s(20), y - s(20), width(t, ui(13.0)) as i32 + s(20), s(28)); if cx.over(r) { c.round(r, s(6), col::hover()) } c.text(r.x as f32 + sf(10.0), mid(r, ui(13.0)), t, ui(13.0), col::acc()); self.hits.add(r, Act::Files) } y += s(12);
            if !line.is_empty() { y += s(14); para(c, &mut y, &line, ui(13.5), col::soft(), w, x); y -= s(8) }
            for (_, n, d, t) in coming.iter().take(4) { let p = *d as f32 / (*t).max(1) as f32; let r = Rect::new(x, y, w, rh); c.text_fit(r.x as f32, mid(r, f), n, f, col::ink(), w as f32 - sf(150.0)); let q = if d >= t { "Saving…".into() } else { format!("{:.0}% of {}", p * 100.0, files::human(*t)) }; c.text(r.x as f32 + w as f32 - width(&q, ui(13.0)), mid(r, ui(13.0)), &q, ui(13.0), col::soft()); c.fill(Rect::new(x, y + rh - s(4), w, s(3)), col::line()); c.fill(Rect::new(x, y + rh - s(4), (w as f32 * p.min(1.0)) as i32, s(3)), col::acc()); y += rh }
            let most = (((a.h / 3) / rh).max(1) as usize).min(6); for (i, g) in got.iter().take(most).enumerate() { let r = Rect::new(x - s(8), y, w + s(16), rh); if cx.over(r) { c.round(r, s(6), col::hover()) } icon(c, files::kind(&g.name), Rect::new(x, r.y + s(10), s(16), s(16)), col::acc()); c.text_fit(x as f32 + sf(26.0), mid(r, f), &g.name, f, col::ink(), w as f32 - sf(130.0)); let t = files::human(g.size); c.text(x as f32 + w as f32 - width(&t, ui(13.0)), mid(r, ui(13.0)), &t, ui(13.0), col::soft()); self.hits.add(r, Act::Open(i)); y += rh }
            if got.len() > most { c.text(x as f32, y as f32 + sf(16.0), &format!("and {} more in Documents", got.len() - most), ui(13.0), col::soft()); y += s(24) } y += s(36);
        }
        c.text(x as f32, y as f32, "Tick what the other device can download", ui(16.0).b(), col::ink()); y += s(12); let body = Rect::new(x - s(8), y, w + s(16), a.y + a.h - y); self.scroll = self.scroll.clamp(0, (self.rows.len() as i32 * rh + s(12) - body.h).max(0)); let old = c.push_clip(body);
        if self.rows.is_empty() { c.text_fit(x as f32, y as f32 + sf(24.0), "Documents is empty. Files sent to Wisp will land there.", f, col::soft(), w as f32); }
        for (i, e) in self.rows.iter().enumerate() { let r = Rect::new(body.x, y + i as i32 * rh - self.scroll, body.w, rh); if r.inter(body).empty() { continue } let on = offers.contains(&e.path); if cx.over(r) && cx.over(body) { c.round(r, s(6), col::hover()) }
            let k = Rect::new(x, r.y + s(9), s(18), s(18)); if on { c.round(k, s(4), col::acc()); let (kx, ky, kw) = (k.x as f32, k.y as f32, k.w as f32); c.line(kx + kw * 0.22, ky + kw * 0.52, kx + kw * 0.42, ky + kw * 0.72, sf(2.0), col::on_acc()); c.line(kx + kw * 0.42, ky + kw * 0.72, kx + kw * 0.78, ky + kw * 0.3, sf(2.0), col::on_acc()) } else { c.boxed(k, s(4), s(1).max(1), col::soft(), col::paper()) }
            c.text_fit(x as f32 + sf(30.0), mid(r, f), &e.name, f, col::ink(), w as f32 - sf(130.0)); let t = files::human(e.size); c.text(x as f32 + w as f32 - width(&t, ui(13.0)), mid(r, ui(13.0)), &t, ui(13.0), col::soft()); self.hits.add(r.inter(body), Act::Tick(i)) }
        c.clip = old;
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, right: false, .. } => { match self.hits.at(x, y) {
                Some(Act::Tick(i)) => if let (Ok(h), Some(r)) = (&self.hub, self.rows.get(i)) { let on = h.now.lock().unwrap().offers.iter().any(|o| o.path == r.path); h.offer(&r.path, !on) },
                Some(Act::Open(i)) => if let Some(g) = self.hub.as_ref().ok().and_then(|h| h.now.lock().unwrap().got.get(i).cloned()) { cx.cmds.push(Cmd::File(g.path)) },
                Some(Act::Again) => { let keep: Vec<PathBuf> = self.hub.as_ref().map(|h| h.now.lock().unwrap().offers.iter().map(|o| o.path.clone()).collect()).unwrap_or_default(); self.hub = Hub::open(); self.said = 0; self.since = Instant::now(); if let Ok(h) = &self.hub { for p in keep { h.offer(&p, true) } } }
                Some(Act::Net) => cx.cmds.push(Cmd::SetPage(1)), Some(Act::Files) => cx.cmds.push(Cmd::Files), None => return false } true }
            Event::Move { x, y, .. } => self.hits.hover(x, y), Event::Wheel { dy, .. } => { self.scroll += dy; true } Event::Tick => { if self.read.elapsed().as_secs() >= 4 { self.read = Instant::now(); self.load() } true } _ => false,
        }
    }
    fn hand(&mut self, p: PathBuf) { self.add(p) }
    /// About once a second, even behind other windows.
    fn background(&mut self, cx: &mut Cx) {
        crate::power::busy(); // a napping Wi-Fi card can miss a phone that's trying to connect
        let a = address(); if a != self.addr { self.addr = a } let Ok(h) = &self.hub else { return }; if h.off() { return } let (n, name, idle) = { let s = h.now.lock().unwrap(); (s.got.len(), s.got.first().map(|g| g.name.clone()), s.coming.is_empty() && s.last.map_or(false, |t| t.elapsed().as_secs() > 1800)) };
        if n > self.said { cx.toast(if n - self.said == 1 { format!("“{}” arrived. It's in Documents.", name.unwrap_or_default()) } else { format!("{} files arrived. They're in Documents.", n - self.said) }); self.said = n } if idle { h.end("Stopped, because nothing had used it for half an hour.") }
    }
}
#[cfg(test)]
mod tests { use super::*;
    #[test] fn names_are_made_safe() { for (a, b) in [("../../etc/passwd", "passwd"), ("C:\\x\\My file.docx", "My file.docx"), ("..", "File from another device"), ("", "File from another device"), (".bashrc", "bashrc"), ("~saving-1.tmp", "saving-1.tmp"), ("a:b?.txt", "a_b_.txt"), ("con.txt", "_con.txt"), ("photo\u{202e}gpj.exe", "photogpj.exe"), ("a\nb.png", "a_b.png"), ("Résumé – été.docx", "Résumé – été.docx")] { assert_eq!(safe_name(a), b, "{a:?}") } let l = safe_name(&format!("{}.jpeg", "é".repeat(300))); assert!(l.len() < 170 && l.ends_with(".jpeg")) }
    #[test] fn codes_differ() { let a = code().unwrap(); assert!(a.len() == 6 && a.bytes().all(|b| LETTERS.contains(&b)) && a != code().unwrap()) }
    #[test] fn plus_signs_survive() { assert_eq!(unescape("a+b%20c%26.txt"), "a+b c&.txt") }
}
