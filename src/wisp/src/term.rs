//! "Terminal": runs a command-line shell in a window. Understands the usual screen codes, so top, vi and less work.
use crate::gfx::*; use crate::ui::*;
use std::collections::VecDeque; use std::fs::File; use std::io::{Read, Write}; use std::os::fd::{AsRawFd, FromRawFd}; use std::sync::mpsc::*;

#[derive(Clone, Copy, PartialEq)] struct Cell { c: char, fg: u32, bg: u32, b: bool, u: bool, inv: bool }
const BLANK: Cell = Cell { c: ' ', fg: 0, bg: 0, b: false, u: false, inv: false }; // colour 0 = the theme's own
enum St { Text, Esc, Csi(String), Osc(String), Skip }
/// The screen contents and the code that interprets what programs print.
pub struct Grid { w: usize, h: usize, rows: Vec<Vec<Cell>>, back: VecDeque<Vec<Cell>>, other: Option<(Vec<Vec<Cell>>, usize, usize)>, x: usize, y: usize, pen: Cell, top: usize, bot: usize, saved: (usize, usize, Cell), st: St, u8buf: Vec<u8>, app_keys: bool, bracket: bool, cursor: bool, reply: Vec<u8> }
fn palette(n: u32) -> u32 {
    const B: [u32; 16] = [0x3b464b, 0xd9534a, 0x4fae5b, 0xd6a33a, 0x4a8fe0, 0xb66ad6, 0x37a9b0, 0xc9d3d5, 0x7b8b91, 0xff7a6e, 0x7bd987, 0xffcb5c, 0x7db4ff, 0xdb97f5, 0x6cd9de, 0xffffff];
    0xff000000 | match n { 0..=15 => B[n as usize], 16..=231 => { let n = n - 16; let f = |v: u32| if v == 0 { 0 } else { 55 + v * 40 }; f(n / 36) << 16 | f(n / 6 % 6) << 8 | f(n % 6) } _ => { let v = 8 + (n.min(255) - 232) * 10; v << 16 | v << 8 | v } }
}
impl Grid {
    pub fn new(w: usize, h: usize) -> Grid { Grid { w, h, rows: vec![vec![BLANK; w]; h], back: VecDeque::new(), other: None, x: 0, y: 0, pen: BLANK, top: 0, bot: h - 1, saved: (0, 0, BLANK), st: St::Text, u8buf: vec![], app_keys: false, bracket: false, cursor: true, reply: vec![] } }
    fn resize(&mut self, w: usize, h: usize) {
        if (w, h) == (self.w, self.h) { return }
        while self.rows.len() > h { if self.y + 1 >= self.rows.len() || self.y >= h { let r = self.rows.remove(0); if self.other.is_none() { self.back.push_back(r) } self.y = self.y.saturating_sub(1) } else { self.rows.pop(); } }
        self.rows.resize(h, vec![BLANK; w]); for r in &mut self.rows { r.resize(w, BLANK) } if let Some(o) = &mut self.other { o.0.resize(h, vec![BLANK; w]); for r in &mut o.0 { r.resize(w, BLANK) } o.1 = o.1.min(w - 1); o.2 = o.2.min(h - 1) }
        self.w = w; self.h = h; self.top = 0; self.bot = h - 1; self.x = self.x.min(w); self.y = self.y.min(h - 1)
    }
    fn blank(&self) -> Cell { Cell { bg: self.pen.bg, ..BLANK } }
    fn up(&mut self, n: usize) { for _ in 0..n.min(self.h) { let r = self.rows.remove(self.top); if self.top == 0 && self.other.is_none() { self.back.push_back(r); if self.back.len() > 5000 { self.back.pop_front(); } } let b = vec![self.blank(); self.w]; self.rows.insert(self.bot, b) } }
    fn down(&mut self, n: usize) { for _ in 0..n.min(self.h) { self.rows.remove(self.bot); let b = vec![self.blank(); self.w]; self.rows.insert(self.top, b) } }
    fn newline(&mut self) { if self.y == self.bot { self.up(1) } else if self.y + 1 < self.h { self.y += 1 } }
    pub fn feed(&mut self, d: &[u8]) {
        for &b in d {
            if b >= 0x80 && matches!(self.st, St::Text) { self.u8buf.push(b); match std::str::from_utf8(&self.u8buf) { Ok(s) => { let c = s.chars().next().unwrap(); self.u8buf.clear(); self.put(c) } Err(e) => if e.error_len().is_some() || self.u8buf.len() > 4 { self.u8buf.clear(); self.put('\u{fffd}') } } continue }
            self.u8buf.clear();
            match &mut self.st {
                St::Text => match b { 27 => self.st = St::Esc, 10..=12 => self.newline(), 13 => self.x = 0, 8 => self.x = self.x.min(self.w).saturating_sub(1), 9 => self.x = ((self.x / 8 + 1) * 8).min(self.w - 1), 32..=126 => self.put(b as char), _ => {} },
                St::Esc => { self.st = St::Text; match b { b'[' => self.st = St::Csi(String::new()), b']' | b'P' | b'_' | b'^' => self.st = St::Osc(String::new()), b'(' | b')' | b'*' | b'+' | b'#' => self.st = St::Skip, b'7' => self.saved = (self.x, self.y, self.pen), b'8' => (self.x, self.y, self.pen) = (self.saved.0.min(self.w), self.saved.1.min(self.h - 1), self.saved.2), b'M' => if self.y == self.top { self.down(1) } else { self.y = self.y.saturating_sub(1) }, b'D' => self.newline(), b'E' => { self.x = 0; self.newline() } b'c' => { let (w, h) = (self.w, self.h); let k = std::mem::take(&mut self.back); *self = Grid::new(w, h); self.back = k } _ => {} } }
                St::Skip => self.st = St::Text,
                St::Osc(s) => { if b == 7 { self.st = St::Text } else if b == 27 { self.st = St::Skip } else if s.len() < 500 { s.push(b as char) } }
                St::Csi(s) => if (0x40..=0x7e).contains(&b) { let s = std::mem::take(s); self.st = St::Text; self.csi(&s, b) } else if b == 27 { self.st = St::Esc } else if s.len() < 100 { s.push(b as char) } else { self.st = St::Text },
            }
        }
    }
    fn put(&mut self, c: char) { if advance(c, Font::new(MONO, 10.0)) == 0.0 { return } if self.x >= self.w { self.x = 0; self.newline() } let (x, y) = (self.x, self.y); self.rows[y][x] = Cell { c, ..self.pen }; self.x += 1 }
    fn csi(&mut self, s: &str, f: u8) {
        let private = s.starts_with(['?', '>', '=']); let a: Vec<usize> = s.trim_start_matches(['?', '>', '=']).split([';', ':']).map(|v| v.trim_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(0)).collect(); let n = |i: usize, d: usize| a.get(i).copied().filter(|v| *v > 0).unwrap_or(d).min(9999); let (w, h) = (self.w, self.h); let b = self.blank(); let x = self.x.min(w - 1);
        match f {
            b'A' => self.y = self.y.saturating_sub(n(0, 1)).max(if self.y >= self.top { self.top } else { 0 }), b'B' | b'e' => self.y = (self.y + n(0, 1)).min(if self.y <= self.bot { self.bot } else { h - 1 }), b'C' | b'a' => self.x = (x + n(0, 1)).min(w - 1), b'D' => self.x = x.saturating_sub(n(0, 1)), b'E' => { self.x = 0; self.y = (self.y + n(0, 1)).min(h - 1) } b'F' => { self.x = 0; self.y = self.y.saturating_sub(n(0, 1)) }
            b'G' | b'`' => self.x = (n(0, 1) - 1).min(w - 1), b'd' => self.y = (n(0, 1) - 1).min(h - 1), b'H' | b'f' => { self.y = (n(0, 1) - 1).min(h - 1); self.x = (n(1, 1) - 1).min(w - 1) }
            b'J' => { let y = self.y; match a[0] { 0 => { self.rows[y][x..].fill(b); for r in &mut self.rows[y + 1..] { r.fill(b) } } 1 => { self.rows[y][..=x].fill(b); for r in &mut self.rows[..y] { r.fill(b) } } k => { for r in &mut self.rows { r.fill(b) } if k == 3 { self.back.clear() } } } }
            b'K' => { let r = &mut self.rows[self.y]; match a[0] { 0 => r[x..].fill(b), 1 => r[..=x].fill(b), _ => r.fill(b) } }
            b'L' | b'M' if self.y >= self.top && self.y <= self.bot => { for _ in 0..n(0, 1).min(h) { if f == b'L' { self.rows.remove(self.bot); self.rows.insert(self.y, vec![b; w]) } else { self.rows.remove(self.y); self.rows.insert(self.bot, vec![b; w]) } } }
            b'P' => { let r = &mut self.rows[self.y]; let k = n(0, 1).min(w - x); r.drain(x..x + k); r.resize(w, b) } b'@' => { let r = &mut self.rows[self.y]; for _ in 0..n(0, 1).min(w - x) { r.insert(x, b) } r.truncate(w) } b'X' => { let k = n(0, 1).min(w - x); self.rows[self.y][x..x + k].fill(b) }
            b'S' => self.up(n(0, 1)), b'T' => self.down(n(0, 1)), b'r' if !private => { let (t, z) = (n(0, 1) - 1, n(1, h).min(h) - 1); if t < z { self.top = t; self.bot = z; self.x = 0; self.y = 0 } }
            b's' => self.saved = (self.x, self.y, self.pen), b'u' if !private => (self.x, self.y) = (self.saved.0.min(w), self.saved.1.min(h - 1)), b'n' if a[0] == 6 => self.reply.extend(format!("\x1b[{};{}R", self.y + 1, x + 1).bytes()), b'c' if !private => self.reply.extend(b"\x1b[?6c"),
            b'h' | b'l' if private => { let on = f == b'h'; for m in a { match m { 1 => self.app_keys = on, 25 => self.cursor = on, 2004 => self.bracket = on, 47 | 1047 | 1049 => if on && self.other.is_none() { let r = std::mem::replace(&mut self.rows, vec![vec![BLANK; w]; h]); self.other = Some((r, self.x, self.y)) } else if !on { if let Some((r, x, y)) = self.other.take() { self.rows = r; self.x = x; self.y = y; self.top = 0; self.bot = h - 1 } }, _ => {} } } }
            b'm' if !private => { let mut i = 0; while i < a.len() { match a[i] { 0 => self.pen = BLANK, 1 => self.pen.b = true, 4 => self.pen.u = true, 7 => self.pen.inv = true, 22 => self.pen.b = false, 24 => self.pen.u = false, 27 => self.pen.inv = false, v @ 30..=37 => self.pen.fg = palette(v as u32 - 30), v @ 90..=97 => self.pen.fg = palette(v as u32 - 82), v @ 40..=47 => self.pen.bg = palette(v as u32 - 40), v @ 100..=107 => self.pen.bg = palette(v as u32 - 92), 39 => self.pen.fg = 0, 49 => self.pen.bg = 0,
                v @ (38 | 48) => { let q = if a.get(i + 1) == Some(&5) { let q = palette(*a.get(i + 2).unwrap_or(&7) as u32); i += 2; q } else { let g = |j: usize| *a.get(i + j).unwrap_or(&0) as u32 & 255; let q = 0xff000000 | g(2) << 16 | g(3) << 8 | g(4); i += 4; q }; if v == 38 { self.pen.fg = q } else { self.pen.bg = q } } _ => {} } i += 1 } }
            _ => {}
        }
    }
    pub fn text(&self) -> String { self.rows.iter().map(|r| r.iter().map(|c| c.c).collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n") }
}

pub struct Term { g: Grid, pty: Option<File>, pid: i32, rx: Receiver<Vec<u8>>, note: Option<String>, scroll: usize, view: Rect, size: f32, sel: Option<((usize, usize), (usize, usize))>, drag: bool, name: String, /** keep the window when the program ends, and note how it ended */ stay: bool, pub ended: Option<i32>, code: std::sync::Arc<std::sync::atomic::AtomicI32> }
impl Term {
    /// Run a command as part of another window, which stays when it ends.
    pub fn command(args: &[String], env: &[(String, String)]) -> Term { let mut t = Term::open_with(Start::Cmd(args, env)); t.stay = true; t }
    /// Everything printed so far, as plain text.
    pub fn said(&self) -> String { let n = self.g.back.len() + self.g.rows.len(); (n.saturating_sub(400)..n).filter_map(|i| self.line(i)).map(|l| l.iter().map(|c| c.c).collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n").trim_end().to_string() }
    /// Something that makes sure it's gone, for later.
    pub fn killer(&self) -> impl FnOnce() + Send + 'static { let (p, live) = (self.pid, self.pty.is_some()); move || if p > 0 && live { unsafe { libc::kill(-p, libc::SIGKILL); } } }
    pub fn stop(&self, hard: bool) { if self.pid > 0 && self.pty.is_some() { unsafe { libc::kill(-self.pid, if hard { libc::SIGKILL } else { libc::SIGTERM }); } } }
    pub fn new() -> Term { Term::open_with(Start::Shell) }
    /// Run one program in a window of its own.
    pub fn program(p: &std::path::Path) -> Term { let mut t = Term::open_with(Start::Prog(p)); t.name = p.file_stem().unwrap_or_default().to_string_lossy().into(); t }
    fn open_with(prog: Start) -> Term {
        let (tx, rx) = sync_channel(64); let mut t = Term { g: Grid::new(80, 24), pty: None, pid: 0, rx, note: None, scroll: 0, view: Rect::default(), size: 15.0, sel: None, drag: false, name: "Terminal".into(), stay: false, ended: None, code: Default::default() }; let code = t.code.clone();
        match start(prog) { Ok((f, pid)) => { if let Ok(mut r) = f.try_clone() { let _ = std::thread::Builder::new().stack_size(256 << 10).spawn(move || { let mut b = vec![0u8; 16384]; loop { match r.read(&mut b) { Ok(n) if n > 0 => { if tx.send(b[..n].to_vec()).is_err() { break } wake() } Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {} _ => break } } let mut st = 0; unsafe { libc::waitpid(pid, &mut st, 0); } code.store(if libc::WIFEXITED(st) { libc::WEXITSTATUS(st) } else { 128 + libc::WTERMSIG(st) }, std::sync::atomic::Ordering::SeqCst); drop(tx); wake() }); } t.pty = Some(f); t.pid = pid } Err(e) => t.note = Some(format!("The command line couldn't start: {e}")) } t
    }
    fn send(&mut self, b: &[u8]) { if let Some(p) = &mut self.pty { let _ = p.write_all(b); } }
    fn font(&self) -> Font { Font::new(MONO, sf(self.size)) }
    fn cell(&self) -> (f32, f32) { let f = self.font(); (advance('M', f), (f.size * 1.28).round()) }
    fn at(&self, x: i32, y: i32) -> (usize, usize) { let (w, h) = self.cell(); let r = ((y - self.view.y).max(0) as f32 / h) as usize; (self.g.back.len() - self.scroll + r.min(self.g.h - 1), (((x - self.view.x).max(0) as f32 / w + 0.5) as usize).min(self.g.w)) }
    fn line(&self, i: usize) -> Option<&Vec<Cell>> { let n = self.g.back.len(); if i < n { self.g.back.get(i) } else { self.g.rows.get(i - n) } }
    fn copied(&self) -> String { let Some((a, b)) = self.sel.map(|(a, b)| (a.min(b), a.max(b))).filter(|(a, b)| a != b) else { return String::new() }; (a.0..=b.0).filter_map(|i| self.line(i).map(|l| { let s = if i == a.0 { a.1 } else { 0 }; let e = if i == b.0 { b.1 } else { l.len() }; l[s.min(l.len())..e.min(l.len()).max(s.min(l.len()))].iter().map(|c| c.c).collect::<String>().trim_end().to_string() })).collect::<Vec<_>>().join("\n") }
}
impl Drop for Term { fn drop(&mut self) { if self.pid > 0 && self.pty.is_some() { unsafe { libc::kill(-self.pid, libc::SIGHUP); } } } }
enum Start<'a> { Shell, Prog(&'a std::path::Path), Cmd(&'a [String], &'a [(String, String)]) }
fn start(prog: Start) -> std::io::Result<(File, i32)> { unsafe {
    use std::os::unix::process::CommandExt; let bad = || std::io::Error::last_os_error();
    let m = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC); if m < 0 { return Err(bad()) } let mf = File::from_raw_fd(m); if libc::grantpt(m) < 0 || libc::unlockpt(m) < 0 { return Err(bad()) }
    let mut n = [0 as libc::c_char; 64]; if libc::ptsname_r(m, n.as_mut_ptr(), 64) != 0 { return Err(bad()) } let s = libc::open(n.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC); if s < 0 { return Err(bad()) } let sf = File::from_raw_fd(s);
    let shell = std::env::var("WISP_SHELL").unwrap_or("/bin/sh".into()); let mut c = std::process::Command::new(if let Start::Cmd(a, _) = &prog { a[0].clone() } else { shell });
    if let Start::Cmd(a, e) = &prog { c.args(&a[1..]); for (k, v) in e.iter() { c.env(k, v); } } else if let Start::Prog(p) = prog { c.args(["-c", "cd \"${1%/*}\"; \"$1\"; r=$?; [ $r = 0 ] || printf '\\n[It stopped with code %s]' $r; printf '\\n[Finished. Press Enter to close.]'; read x", "app"]).arg(p); } else { c.arg("-i"); } c.env("TERM", "xterm-256color").env("ENV", std::env::var("WISP_SHRC").unwrap_or("/etc/shrc".into())).env("HOME", crate::files::home()).env("WISP_SOCK", crate::ctl::path()).current_dir(Some(crate::files::places()[0].path.clone()).filter(|p| p.is_dir()).unwrap_or("/".into())).stdin(sf.try_clone()?).stdout(sf.try_clone()?).stderr(sf);
    c.pre_exec(|| { libc::setsid(); libc::ioctl(0, libc::TIOCSCTTY as _, 0); for s in [libc::SIGINT, libc::SIGPIPE, libc::SIGCHLD, libc::SIGHUP, libc::SIGQUIT] { libc::signal(s, libc::SIG_DFL); } Ok(()) });
    let ch = c.spawn()?; Ok((mf, ch.id() as i32))
} }
impl App for Term {
    fn title(&self) -> String { self.name.clone() }
    fn icon(&self) -> Icon { Icon::Term }
    fn raw_keys(&self) -> bool { true }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        let dark = crate::theme::dark(); let (bg, fg) = if dark { (col::bg(), col::ink()) } else { (0xff14222a, 0xffdde7e9) }; c.fill(a, bg); self.view = Rect::new(a.x + s(10), a.y + s(8), a.w - s(20), a.h - s(12)); cx.cursor = Cursor::Text;
        if let Some(n) = &self.note { c.text(self.view.x as f32, a.y as f32 + sf(30.0), n, ui(14.0), fg); return }
        let (cw, ch) = self.cell(); let f = self.font(); let (w, h) = (((self.view.w as f32 / cw) as usize).clamp(10, 500), ((self.view.h as f32 / ch) as usize).clamp(3, 300));
        if (w, h) != (self.g.w, self.g.h) { self.g.resize(w, h); if let Some(p) = &self.pty { let z = libc::winsize { ws_row: h as u16, ws_col: w as u16, ws_xpixel: 0, ws_ypixel: 0 }; unsafe { libc::ioctl(p.as_raw_fd(), libc::TIOCSWINSZ as _, &z); } } }
        self.scroll = self.scroll.min(self.g.back.len()); let first = self.g.back.len() - self.scroll; let sel = self.sel.map(|(a, b)| (a.min(b), a.max(b)));
        for r in 0..h { let Some(l) = self.line(first + r) else { break }; let y = self.view.y as f32 + r as f32 * ch; let base = y + f.size * 0.98;
            for (i, q) in l.iter().enumerate().take(w) { let x = self.view.x as f32 + i as f32 * cw; let (mut k, mut b) = (if q.fg == 0 { fg } else { q.fg }, if q.bg == 0 { bg } else { q.bg }); if q.inv { std::mem::swap(&mut k, &mut b) } if b != bg { let x1 = (x + cw).round() as i32; c.fill(Rect::new(x.round() as i32, y as i32, x1 - x.round() as i32, ch as i32), b) }
                if q.c > ' ' { c.glyph(x, base, q.c, if q.b { f.b() } else { f }, k); } if q.u { c.fill(Rect::new(x as i32, (base + sf(2.0)) as i32, cw.ceil() as i32, s(1)), k) } }
            if let Some((p, q)) = sel { let i = first + r; if p != q && i >= p.0 && i <= q.0 { let x0 = if i == p.0 { p.1 } else { 0 }; let x1 = if i == q.0 { q.1 } else { w }; if x1 > x0 { c.fill(Rect::new(self.view.x + (x0 as f32 * cw) as i32, y as i32, ((x1 - x0) as f32 * cw) as i32, ch as i32), 0x664a8fc0) } } } }
        if self.g.cursor && self.scroll == 0 { let (x, y) = (self.view.x as f32 + self.g.x.min(w - 1) as f32 * cw, self.view.y as f32 + self.g.y as f32 * ch); c.fill(Rect::new(x as i32, y as i32, cw.ceil() as i32, ch as i32), if cx.blink { 0xb0000000 | col::bar_acc() & 0xffffff } else { 0x40000000 | col::bar_acc() & 0xffffff }) }
        if self.scroll > 0 { let t = format!("{} lines up", self.scroll); let f = ui(12.0); let tw = width(&t, f) as i32 + s(16); let r = Rect::new(a.x + a.w - tw - s(10), a.y + s(8), tw, s(22)); c.round(r, s(11), col::bar_hi()); c.text(r.x as f32 + sf(8.0), mid(r, f), &t, f, col::bar_txt()); }
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        match e {
            Event::KeyUp(_) => false,
            Event::Tick => { let mut n = 0; loop { match self.rx.try_recv() { Ok(d) => { n += d.len(); let was = self.g.back.len(); self.g.feed(&d); if self.scroll > 0 { self.scroll += self.g.back.len() - was.min(self.g.back.len()) } if n > 512 << 10 { wake(); break } } Err(TryRecvError::Empty) => break, Err(TryRecvError::Disconnected) => { if self.pty.take().is_some() { if self.stay { self.ended = Some(self.code.load(std::sync::atomic::Ordering::SeqCst)); n += 1 } else { cx.cmds.push(Cmd::ForceClose) } } break } } } let r = std::mem::take(&mut self.g.reply); if !r.is_empty() { self.send(&r) } n > 0 }
            Event::Wheel { dy, .. } => { let n = (dy.abs() / s(22)).max(1) as usize; if self.g.other.is_some() { for _ in 0..n { self.send(if dy < 0 { b"\x1b[A" } else { b"\x1b[B" }) } } else { self.scroll = if dy < 0 { (self.scroll + n).min(self.g.back.len()) } else { self.scroll.saturating_sub(n) } } true }
            Event::Down { x, y, right, clicks, .. } => { if right { let t = self.copied(); if t.is_empty() { self.paste(cx) } else { cx.clip = t; cx.toast("Copied"); self.sel = None } return true } let p = self.at(x, y); self.sel = Some((p, p)); self.drag = true; if clicks == 2 { if let Some(l) = self.line(p.0) { let ok = |i: usize| l.get(i).map_or(false, |c| c.c > ' '); let (mut a, mut b) = (p.1, p.1); while a > 0 && ok(a - 1) { a -= 1 } while ok(b) { b += 1 } self.sel = Some(((p.0, a), (p.0, b))); self.drag = false } } true }
            Event::Move { x, y, drag } => { if drag && self.drag { let p = self.at(x, y); if let Some(s) = &mut self.sel { if s.1 != p { s.1 = p; return true } } } false }
            Event::Up { .. } => { self.drag = false; false }
            Event::Key(k) => {
                if k.ctrl && k.shift { match k.ch.map(|c| c.to_ascii_lowercase()) { Some('c') => { let t = self.copied(); if !t.is_empty() { cx.clip = t; cx.toast("Copied") } return true } Some('v') => { self.paste(cx); return true } _ => {} } }
                if k.ctrl && !k.alt { match k.ch { Some('=') | Some('+') => { self.size = (self.size + 1.0).min(32.0); return true } Some('-') => { self.size = (self.size - 1.0).max(8.0); return true } _ => {} } }
                if k.shift && k.code == key::PGUP { self.scroll = (self.scroll + self.g.h / 2).min(self.g.back.len()); return true } if k.shift && k.code == key::PGDN { self.scroll = self.scroll.saturating_sub(self.g.h / 2); return true }
                let ap = self.g.app_keys; let arrow = |c: char| if k.ctrl { format!("\x1b[1;5{c}") } else if ap { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
                let o = match k.code { key::ENTER => "\r".into(), key::BACK => "\x7f".into(), key::TAB => if k.shift { "\x1b[Z".into() } else { "\t".into() }, key::ESC => "\x1b".into(), key::UP => arrow('A'), key::DOWN => arrow('B'), key::RIGHT => arrow('C'), key::LEFT => arrow('D'), key::HOME => arrow('H'), key::END => arrow('F'), key::PGUP => "\x1b[5~".into(), key::PGDN => "\x1b[6~".into(), key::DEL => "\x1b[3~".into(), 110 => "\x1b[2~".into(), c @ 59..=62 => format!("\x1bO{}", (b'P' + (c - 59) as u8) as char), c @ 63..=68 => format!("\x1b[{}~", [15, 17, 18, 19, 20, 21][(c - 63) as usize]),
                    _ => match k.ch { Some(c) if k.ctrl && !k.alt => { let b = c.to_ascii_lowercase() as u32; match c { 'a'..='z' | 'A'..='Z' => ((b as u8 & 31) as char).to_string(), ' ' | '2' | '@' => "\0".into(), '[' | '3' => "\x1b".into(), '\\' | '4' => "\x1c".into(), ']' | '5' => "\x1d".into(), '/' | '_' => "\x1f".into(), _ => return false } } Some(c) => if k.alt && !k.ctrl { format!("\x1b{c}") } else { c.to_string() }, None => return false } };
                self.scroll = 0; self.sel = None; self.send(o.as_bytes()); false
            }
        }
    }
}
impl Term { fn paste(&mut self, cx: &Cx) { let t = cx.clip.replace("\r\n", "\n").replace('\n', "\r").replace('\x1b', ""); let t = if self.g.bracket { format!("\x1b[200~{t}\x1b[201~") } else { t }; self.scroll = 0; self.send(t.as_bytes()) } }
