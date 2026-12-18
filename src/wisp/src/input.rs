//! Keyboards, mice, touchpads and touchscreens, read straight from the kernel (/dev/input).
use crate::ui::*;
use std::collections::HashMap;

#[derive(Default, Clone, Copy)]
struct Slot { on: bool, x: i32, y: i32, px: i32, py: i32, fresh: bool }
/// One trackpad, touchscreen, mouse or keyboard.
#[derive(Default)]
struct Dev { /** when the last one-finger tap ended, and whether a tap-and-drag is under way */ last_tap: f64, tapdrag: bool, fd: i32, name: String, pad: bool, clickpad: bool, mt: bool, ax: (i32, i32), ay: (i32, i32), /** units per millimetre */ res: (f32, f32), x: i32, y: i32, last: Option<(i32, i32)>, fresh: bool, acc: f32, wheel_hi: bool,
    slots: [Slot; 10], cur: usize, tool: usize, n: usize, t0: f64, moved: f32, maxf: usize, quiet: f64, frac: f32, swipe: f32, swiped: bool, rdown: bool, typed_over: bool }
pub struct Input { devs: HashMap<String, Dev>, watch: i32, seen: f64, pub pos: (f32, f32), shift: [bool; 2], ctrl: bool, alt: bool, altgr: bool, caps: bool, held: bool, last_click: (f64, i32, i32, u8), last_key: f64, rep: (i64, i64), /** devices with nothing for us, such as a lid switch */ dull: std::collections::HashSet<String>, /** when the hardware reported the oldest movement in this batch */ first: Option<(i64, i64)> }
fn now() -> f64 { unsafe { let mut t: libc::timespec = std::mem::zeroed(); libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t); t.tv_sec as f64 + t.tv_nsec as f64 / 1e9 } }
fn ior(nr: u32, len: u32) -> u32 { 2 << 30 | len << 16 | (b'E' as u32) << 8 | nr }
fn bits(fd: i32, nr: u32) -> [u8; 96] { let mut b = [0u8; 96]; unsafe { libc::ioctl(fd, ior(nr, 96) as _, b.as_mut_ptr()); } b }
fn has(b: &[u8], n: usize) -> bool { b[n / 8] >> (n % 8) & 1 == 1 }
/// (lowest, highest, units per mm) of one axis
fn abs(fd: i32, a: u32) -> (i32, i32, i32) { let mut v = [0i32; 6]; unsafe { libc::ioctl(fd, ior(0x40 + a, 24) as _, v.as_mut_ptr()); } (v[1], v[2].max(v[1] + 1), v[5]) }
/// Names of the pointing devices found, for the Settings page.
pub static FOUND: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
fn opt(k: &str, d: i64) -> i64 { crate::settings::num(k).unwrap_or(d) }

/// Several movements that arrived together count as one, so a busy page can't fall behind the pointer.
pub fn merge(v: Vec<Event>) -> Vec<Event> {
    let mut o: Vec<Event> = Vec::with_capacity(v.len());
    for e in v { match (o.last_mut(), &e) { (Some(Event::Move { x, y, drag }), Event::Move { x: a, y: b, drag: d }) if *drag == *d => { *x = *a; *y = *b } (Some(Event::Wheel { x, y, dy }), Event::Wheel { x: a, y: b, dy: d }) if (*x, *y) == (*a, *b) => *dy += *d, _ => o.push(e) } } o
}
/// After coming back, the full browser's window manager doesn't look at the keyboard again until something stirs, and so misses
/// the first key. Stir it with an empty report that presses nothing.
pub fn nudge() { std::thread::spawn(|| for ms in [350, 900] { std::thread::sleep(std::time::Duration::from_millis(ms)); for e in std::fs::read_dir("/dev/input").into_iter().flatten().flatten() { if !e.file_name().to_string_lossy().starts_with("event") { continue } use std::os::unix::fs::OpenOptionsExt; if let Ok(f) = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(e.path()) { use std::os::fd::AsRawFd; for (type_, code) in [(4u16, 4u16), (0, 0)] { let ev = libc::input_event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, type_, code, value: 0 }; unsafe { libc::write(f.as_raw_fd(), &ev as *const _ as _, std::mem::size_of_val(&ev)); } } } } }); }
impl Drop for Input { fn drop(&mut self) { unsafe { for d in self.devs.values() { libc::close(d.fd); } libc::close(self.watch); } } }
impl Input {
    pub fn new(w: i32, h: i32) -> Input {
        let _ = std::fs::create_dir_all("/dev/input");
        let watch = unsafe { let f = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC); libc::inotify_add_watch(f, c"/dev/input".as_ptr(), libc::IN_CREATE | libc::IN_ATTRIB | libc::IN_DELETE); f };
        let mut i = Input { devs: HashMap::new(), watch, seen: 0.0, pos: (w as f32 / 2.0, h as f32 / 2.0), shift: [false; 2], ctrl: false, alt: false, altgr: false, caps: false, held: false, last_click: (0.0, 0, 0, 0), last_key: 0.0, rep: (0, 0), dull: Default::default(), first: None }; i.scan(); i
    }
    fn scan(&mut self) {
        self.seen = now(); let Ok(r) = std::fs::read_dir("/dev/input") else { return }; let all: Vec<String> = r.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("event")).collect(); self.dull.retain(|n| all.contains(n));
        for n in all { if self.devs.contains_key(&n) || self.dull.contains(&n) { continue }
            let p = std::ffi::CString::new(format!("/dev/input/{n}")).unwrap(); let fd = unsafe { libc::open(p.as_ptr(), libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC) }; if fd < 0 { continue }
            let (ev, keys, rel, ab, props) = (bits(fd, 0x20), bits(fd, 0x21), bits(fd, 0x22), bits(fd, 0x23), bits(fd, 0x09)); let mt = has(&ab, 53) && has(&ab, 54) && has(&ab, 47); let pos = has(&ev, 3) && has(&ev, 1) && (has(&ab, 0) && has(&ab, 1) || mt);
            // a trackpad reports "tool finger" and isn't a screen you touch directly
            let pad = pos && has(&keys, 0x145) && !has(&props, 1);
            if !has(&ev, 1) && !has(&ev, 2) { unsafe { libc::close(fd); } self.dull.insert(n); continue } // remembered, because Linux can take tens of milliseconds over each close
            unsafe { libc::ioctl(fd, 0x40044590u32 as _, 1); } // take the device so keys don't also reach the text console
            let mut nm = [0u8; 128]; unsafe { libc::ioctl(fd, ior(0x06, 127) as _, nm.as_mut_ptr()); } let name = String::from_utf8_lossy(&nm).trim_end_matches('\0').trim().to_string();
            let (ax, ay) = if pos { if mt { (abs(fd, 53), abs(fd, 54)) } else { (abs(fd, 0), abs(fd, 1)) } } else { ((0, 0, 0), (0, 0, 0)) };
            // pads that don't say how big they are: assume 100 x 60 mm
            let res = (if ax.2 > 0 { ax.2 as f32 } else { (ax.1 - ax.0) as f32 / 100.0 }, if ay.2 > 0 { ay.2 as f32 } else { (ay.1 - ay.0) as f32 / 60.0 });
            self.devs.insert(n, Dev { fd, name, pad, clickpad: has(&props, 2), mt, ax: (ax.0, ax.1), ay: (ay.0, ay.1), res, wheel_hi: has(&ev, 2) && has(&rel, 11), ..Default::default() }); self.rep = (0, 0);
            let mouse = |d: &Dev| d.ax.1 > d.ax.0 || !d.pad && has(&bits(d.fd, 0x22), 0);
            *FOUND.lock().unwrap() = self.devs.values().filter(|d| mouse(d)).map(|d| format!("{}: {}", if d.pad { "Trackpad" } else if d.ax.1 > d.ax.0 { "Touch or tablet" } else { "Mouse" }, d.name)).collect();
        }
    }
    pub fn fds(&self) -> Vec<i32> { let mut v: Vec<i32> = self.devs.values().map(|d| d.fd).collect(); v.push(self.watch); v }
    /// Once a second: pick up devices whose arrival we missed, and apply changed repeat settings.
    /// How long ago the oldest movement just read really happened.
    pub fn late(&self) -> Option<std::time::Duration> { let f = self.first?; let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?; let us = n.as_micros() as i64 - f.0 * 1_000_000 - f.1; (0..2_000_000).contains(&us).then(|| std::time::Duration::from_micros(us as u64)) }
    pub fn tick(&mut self) {
        if now() - self.seen > 3.0 { self.scan() }
        let r = (opt("rep_delay", 400), opt("rep_rate", 30)); if r != self.rep { self.rep = r; let v = [r.0 as u32, (1000 / r.1.max(1)) as u32]; for d in self.devs.values() { unsafe { libc::ioctl(d.fd, 0x40084503u32 as _, v.as_ptr()); } } }
    }
    fn mv(&mut self, dx: f32, dy: f32, size: (i32, i32), out: &mut Vec<Event>) { self.pos.0 = (self.pos.0 + dx).clamp(0.0, size.0 as f32 - 1.0); self.pos.1 = (self.pos.1 + dy).clamp(0.0, size.1 as f32 - 1.0); self.push_move(out) }
    fn push_move(&self, out: &mut Vec<Event>) { let e = Event::Move { x: self.pos.0 as i32, y: self.pos.1 as i32, drag: self.held }; if let Some(l @ Event::Move { .. }) = out.last_mut() { *l = e } else { out.push(e) } }
    fn press(&mut self, down: bool, right: bool, out: &mut Vec<Event>) {
        let (x, y) = (self.pos.0 as i32, self.pos.1 as i32); if !right { self.held = down }
        if down { let t = now(); let l = self.last_click; let near = (l.1 - x).abs() < s(6) && (l.2 - y).abs() < s(6); let n = if t - l.0 < 0.45 && near && !right { l.3 % 3 + 1 } else { 1 }; self.last_click = (t, x, y, n); out.push(Event::Down { x, y, right, clicks: n, shift: self.shift[0] || self.shift[1] }) } else if !right { out.push(Event::Up { x, y }) }
    }
    fn wheel(&self, dy: f32, acc: &mut f32, out: &mut Vec<Event>) { *acc += dy; let t = acc.trunc(); if t != 0.0 { *acc -= t; out.push(Event::Wheel { x: self.pos.0 as i32, y: self.pos.1 as i32, dy: t as i32 }) } }
    fn tap_key(&self, code: u16, ctrl: bool, alt: bool, shift: bool, out: &mut Vec<Event>) { out.push(Event::Key(Key { code, ch: None, ctrl, shift, alt })) }
    /// One complete report from a trackpad.
    fn pad(&mut self, d: &mut Dev, size: (i32, i32), out: &mut Vec<Event>) {
        let t = now(); let n = d.slots.iter().filter(|q| q.on).count().max(if d.slots[0].on || d.mt { 0 } else { d.tool }).max(if d.slots.iter().any(|q| q.on) { d.tool } else { 0 });
        // movement of each finger since last time, in millimetres
        let mut big = (0f32, 0f32); let (mut sx, mut sy, mut k) = (0f32, 0f32, 0f32);
        for q in d.slots.iter_mut().filter(|q| q.on) { if !q.fresh { let v = ((q.x - q.px) as f32 / d.res.0, (q.y - q.py) as f32 / d.res.1); if v.0.hypot(v.1) > big.0.hypot(big.1) { big = v } sx += v.0; sy += v.1; k += 1.0 } q.fresh = false; q.px = q.x; q.py = q.y }
        if n != d.n {
            // tap, then touch again straight away and slide: holds the button down, like other laptops ("tap and drag")
            if d.n == 0 && n == 1 && t - d.last_tap < 0.3 && !self.held && opt("pad_drag", 1) == 1 { self.press(true, false, out); d.tapdrag = true }
            if n == 0 && d.tapdrag { d.tapdrag = false; self.press(false, false, out); d.n = 0; d.last_tap = 0.0; return }
            if d.n == 0 { d.t0 = t; d.moved = 0.0; d.maxf = 0; d.swipe = 0.0; d.swiped = false; d.frac = 0.0; d.typed_over = opt("pad_typing", 1) == 1 && t - self.last_key < 0.4 }
            if n < d.n { d.quiet = t + 0.08 } // fingers never lift at quite the same moment
            if n == 0 && t - d.t0 < 0.25 && d.moved < 1.5 && !self.held && !d.typed_over && opt("pad_tap", 1) == 1 { match d.maxf { 1 => { self.press(true, false, out); self.press(false, false, out); d.last_tap = t } 2 => { self.press(true, true, out); self.press(false, true, out) } _ => {} } }
            d.n = n; d.maxf = d.maxf.max(n); return
        }
        if n == 0 || d.typed_over || t < d.quiet { return } d.moved += big.0.hypot(big.1);
        let ppm = size.0 as f32 / 110.0; // pixels for each millimetre of finger travel
        if n >= 3 && !self.held && opt("pad_swipe", 1) == 1 { if k > 0.0 && !d.swiped { d.swipe += sx / k; d.frac += sy / k; if d.swipe.abs() > 14.0 && d.swipe.abs() > d.frac.abs() { d.swiped = true; self.tap_key(key::TAB, false, true, d.swipe > 0.0, out) } else if d.frac < -14.0 { d.swiped = true; self.tap_key(125, false, false, false, out) } } }
        else if n == 2 && !self.held { if k > 0.0 { let dir = if opt("pad_natural", 1) == 1 { -1.0 } else { 1.0 }; let mut f = d.frac; self.wheel(sy / k * ppm * dir * 1.15 * [0.5, 0.75, 1.0, 1.5, 2.2][(opt("scroll", 3) - 1).clamp(0, 4) as usize], &mut f, out); d.frac = f } }
        else if big != (0.0, 0.0) && (d.moved > 0.4 || self.held) { let gain = ppm * (0.75 + (big.0.hypot(big.1) * 1.4).min(1.9)) * [0.5, 0.75, 1.0, 1.35, 1.8][(opt("ptr", 3) - 1).clamp(0, 4) as usize]; self.mv(big.0 * gain, big.1 * gain, size, out) }
    }
    pub fn read(&mut self, size: (i32, i32)) -> Vec<Event> {
        let mut out = vec![]; let mut b = [0u8; 4096];
        if unsafe { libc::read(self.watch, b.as_mut_ptr() as _, 4096) } > 0 { self.dull.clear(); self.scan() } self.first = None;
        let names: Vec<String> = self.devs.keys().cloned().collect(); let left_handed = opt("lefty", 0) == 1; let notch = sf(66.0) * [0.5, 0.75, 1.0, 1.5, 2.2][(opt("scroll", 3) - 1).clamp(0, 4) as usize] * if opt("mouse_natural", 0) == 1 { -1.0 } else { 1.0 };
        for n in names {
            let Some(mut d) = self.devs.remove(&n) else { continue }; let mut gone = false; let mut rel = (0f32, 0f32);
            loop {
                let mut ev = [libc::input_event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, type_: 0, code: 0, value: 0 }; 64];
                let r = unsafe { libc::read(d.fd, ev.as_mut_ptr() as _, std::mem::size_of_val(&ev)) };
                if r <= 0 { if r < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENODEV) { gone = true } break }
                for e in &ev[..r as usize / std::mem::size_of::<libc::input_event>()] { if self.first.is_none() && matches!(e.type_, 2 | 3) { self.first = Some((e.time.tv_sec as i64, e.time.tv_usec as i64)) } match (e.type_, e.code, e.value) {
                    (1, 0x110 | 0x111, v) => { if v != 0 { let corner = d.pad && d.clickpad && d.slots.iter().filter(|q| q.on).all(|q| q.y > d.ay.1 - (d.ay.1 - d.ay.0) / 5 && q.x > d.ax.0 + (d.ax.1 - d.ax.0) * 3 / 5) && d.slots.iter().any(|q| q.on); d.rdown = ((e.code == 0x111) != left_handed && !d.pad) || d.pad && (e.code == 0x111 || d.n == 2 || corner) } self.press(v != 0, d.rdown, &mut out) }
                    (1, 0x113, 1) | (1, 0x116, 1) => self.tap_key(key::LEFT, false, true, false, &mut out), (1, 0x114, 1) | (1, 0x115, 1) => self.tap_key(key::RIGHT, false, true, false, &mut out),
                    (1, c @ (0x145 | 0x14d | 0x14e | 0x14f | 0x148), v) => { let k = match c { 0x145 => 1, 0x14d => 2, 0x14e => 3, 0x14f => 4, _ => 5 }; if v != 0 { d.tool = k } else if d.tool == k { d.tool = 0 } }
                    (1, 0x14a, v) => if d.pad { if !d.mt { d.slots[0].on = v != 0; d.slots[0].fresh = true } } else if v != 0 { d.fresh = true } else { d.fresh = false; self.press(false, false, &mut out) },
                    (1, c, v) if c < 0x100 || c > 0x15f => self.keydown(c, v, &mut out),
                    (2, 0, v) => rel.0 += v as f32, (2, 1, v) => rel.1 += v as f32,
                    (2, 8, v) if !d.wheel_hi => out.push(Event::Wheel { x: self.pos.0 as i32, y: self.pos.1 as i32, dy: (-v as f32 * notch) as i32 }), (2, 11, v) => { let mut a = d.acc; self.wheel(-v as f32 * notch / 120.0, &mut a, &mut out); d.acc = a }
                    (3, 47, v) => d.cur = v.clamp(0, 9) as usize, (3, 57, v) => { let q = &mut d.slots[d.cur]; q.on = v >= 0; q.fresh = true }
                    (3, 53, v) => { d.slots[d.cur].x = v; d.x = v } (3, 54, v) => { d.slots[d.cur].y = v; d.y = v }
                    (3, 0, v) => { if !d.mt { d.slots[0].x = v; d.x = v } } (3, 1, v) => { if !d.mt { d.slots[0].y = v; d.y = v } }
                    (0, 0, _) => {
                        if rel != (0.0, 0.0) { let sp = rel.0.hypot(rel.1); let g = sf(1.0) * if sp > 12.0 { 1.8 } else if sp > 5.0 { 1.35 } else { 1.0 } * [0.5, 0.75, 1.0, 1.35, 1.8][(opt("ptr", 3) - 1).clamp(0, 4) as usize]; self.mv(rel.0 * g, rel.1 * g, size, &mut out); rel = (0.0, 0.0) }
                        if d.pad { self.pad(&mut d, size, &mut out) }
                        else if d.ax.1 > d.ax.0 { let p = ((d.x - d.ax.0) as f32 * (size.0 - 1) as f32 / (d.ax.1 - d.ax.0) as f32, (d.y - d.ay.0) as f32 * (size.1 - 1) as f32 / (d.ay.1 - d.ay.0) as f32); if p != self.pos && d.last != Some((d.x, d.y)) { self.pos = p; d.last = Some((d.x, d.y)); self.push_move(&mut out) } if std::mem::take(&mut d.fresh) { self.press(true, false, &mut out) } }
                    }
                    _ => {}
                } }
            }
            if gone { unsafe { libc::close(d.fd); } } else { self.devs.insert(n, d); }
        }
        out
    }
    fn keydown(&mut self, c: u16, v: i32, out: &mut Vec<Event>) {
        let d = v != 0; if d && !matches!(c, 29 | 42 | 54 | 56 | 97 | 100 | 125) { self.last_key = now() } let c = if c == 58 { match opt("caps", 0) { 1 => 29, 2 => 1, _ => 58 } } else { c };
        match c { 42 => return self.shift[0] = d, 54 => return self.shift[1] = d, 29 | 97 => return self.ctrl = d, 56 => return self.alt = d, 100 => return self.altgr = d, 58 => { if v == 1 { self.caps = !self.caps; for x in self.devs.values() { let e = libc::input_event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, type_: 0x11, code: 1, value: self.caps as i32 }; unsafe { libc::write(x.fd, &e as *const _ as _, std::mem::size_of_val(&e)); } } } return } _ => {} }
        if !d { out.push(Event::KeyUp(if c == 96 { key::ENTER } else { c })); return } let shift = self.shift[0] || self.shift[1];
        let us = crate::settings::num("keyboard") == Some(1); let ch = keymap(c, shift, self.altgr && !us, us).map(|ch| if self.caps && ch.is_alphabetic() { if shift { ch.to_lowercase().next().unwrap() } else { ch.to_uppercase().next().unwrap() } } else { ch });
        let code = if c == 96 { key::ENTER } else { c };
        out.push(Event::Key(Key { code, ch, ctrl: self.ctrl, shift, alt: self.alt }))
    }
}
/// Key code to character, for UK and US keyboards.
pub fn keymap(c: u16, shift: bool, altgr: bool, us: bool) -> Option<char> {
    let row = |a: &str, b: &str, i: u16| if shift { b.chars().nth(i as usize) } else { a.chars().nth(i as usize) };
    if altgr { let l = match c { 5 => '€', 18 => 'é', 22 => 'ú', 23 => 'í', 24 => 'ó', 30 => 'á', 41 => '¦', _ => '\0' }; if l != '\0' { return Some(if shift { l.to_uppercase().next().unwrap() } else { l }) } }
    match c {
        2..=13 => if us { row("1234567890-=", "!@#$%^&*()_+", c - 2) } else { row("1234567890-=", "!\"£$%^&*()_+", c - 2) },
        16..=27 => row("qwertyuiop[]", "QWERTYUIOP{}", c - 16), 30..=38 => row("asdfghjkl", "ASDFGHJKL", c - 30),
        39 => Some(if shift { ':' } else { ';' }), 40 => Some(match (us, shift) { (true, true) => '"', (false, true) => '@', _ => '\'' }), 41 => Some(match (us, shift) { (true, true) => '~', (false, true) => '¬', _ => '`' }),
        43 => Some(match (us, shift) { (true, true) => '|', (true, false) => '\\', (false, true) => '~', _ => '#' }), 86 => Some(match (us, shift) { (true, true) => '>', (true, false) => '<', (false, true) => '|', _ => '\\' }),
        44..=53 => row("zxcvbnm,./", "ZXCVBNM<>?", c - 44), 57 => Some(' '),
        55 => Some('*'), 74 => Some('-'), 78 => Some('+'), 98 => Some('/'), 71..=73 => row("789", "789", c - 71), 75..=77 => row("456", "456", c - 75), 79..=83 => row("1230.", "1230.", c - 79), _ => None,
    }
}
