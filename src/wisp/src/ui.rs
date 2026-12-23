//! Shared bits for every app: events, keys, colours, text fields and buttons.
use crate::gfx::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

// Display scale in hundredths (100 = normal, 200 = high-resolution screens).
pub static SCALE: AtomicU32 = AtomicU32::new(100);
pub fn s(v: i32) -> i32 { (v * SCALE.load(Relaxed) as i32 + 50) / 100 }
pub fn sf(v: f32) -> f32 { v * SCALE.load(Relaxed) as f32 / 100.0 }

pub(crate) use crate::theme as col;
pub fn ui(sz: f32) -> Font { Font::new(SANS, sf(sz)) }

/// Linux key codes we refer to by name.
pub mod key {
    pub const ESC: u16 = 1; pub const BACK: u16 = 14; pub const TAB: u16 = 15; pub const ENTER: u16 = 28; pub const HOME: u16 = 102; pub const UP: u16 = 103; pub const PGUP: u16 = 104;
    pub const LEFT: u16 = 105; pub const RIGHT: u16 = 106; pub const END: u16 = 107; pub const DOWN: u16 = 108; pub const PGDN: u16 = 109; pub const DEL: u16 = 111;
    pub const F5: u16 = 63; pub const F4: u16 = 62;
}
#[derive(Clone, Copy, Debug)]
pub struct Key { pub code: u16, pub ch: Option<char>, pub ctrl: bool, pub shift: bool, pub alt: bool }
impl Key { pub fn is(&self, c: char) -> bool { self.ctrl && !self.alt && self.ch.map_or(false, |x| x.to_ascii_lowercase() == c) } }
#[derive(Clone, Copy, Debug)]
pub enum Event { Key(Key), /** a key was let go (its Linux code) */ KeyUp(u16), Down { x: i32, y: i32, right: bool, clicks: u8, shift: bool }, Move { x: i32, y: i32, drag: bool }, Up { x: i32, y: i32 }, Wheel { x: i32, y: i32, dy: i32 }, Tick }

pub type Rich = Vec<Vec<(char, crate::docx::Props)>>;
pub enum Cmd { /** the Flathub apps window */ Flathub, /** the offline map */ Maps, /** the code editor, with a file and a line of it */ Code(Option<PathBuf>, usize), /** run a Python app in a window */ Py(PathBuf), /** the Network window: 0 where it goes, 1 safety, 2 Wi-Fi */ Net(u8), /** the Rescue a PC window */ Rescue, /** the Apps window */ Store, /** one of the built-in games */ Game(usize), /** the Send files window, with a file to offer */ Share(Option<PathBuf>), /** the full browser, at an address */ Full(String), SetPage(usize), /** restart into the BIOS settings */ Firmware, Term, Perf(u8), Theme(usize), File(PathBuf), NewDoc, Web(String), /** an HTML app, shown without the browser's buttons */ AppPage(PathBuf), Program(PathBuf), Files, Settings, Toast(String), Close, ForceClose, PowerOff, Reboot, Dirty }
/// Wakes the main loop from a background thread.
static WAKE: AtomicI32 = AtomicI32::new(-1);
pub fn set_wake(fd: i32) { WAKE.store(fd, Relaxed) }
/// Wake the main loop again after a while (for timers in web pages).
pub fn wake_in(ms: u64) {
    use std::sync::{Condvar, Mutex, OnceLock}; use std::time::{Duration, Instant}; static S: OnceLock<(Mutex<Option<Instant>>, Condvar)> = OnceLock::new();
    let s = S.get_or_init(|| { std::thread::spawn(|| { while S.get().is_none() { std::thread::yield_now() } let (m, c) = S.get().unwrap(); let mut g = m.lock().unwrap(); loop { match *g { None => g = c.wait(g).unwrap(), Some(t) => { let n = Instant::now(); if n >= t { *g = None; wake() } else { g = c.wait_timeout(g, t - n).unwrap().0 } } } } }); (Mutex::new(None), Condvar::new()) });
    let t = Instant::now() + Duration::from_millis(ms); let mut g = s.0.lock().unwrap(); if g.map_or(true, |o| t < o) { *g = Some(t); s.1.notify_one() }
}
pub fn wake() { let fd = WAKE.load(Relaxed); if fd >= 0 { unsafe { libc::write(fd, b"x".as_ptr() as _, 1); } } }

pub struct Cx { pub clip: String, pub rich: Option<(String, usize, Rich)>, pub cmds: Vec<Cmd>, pub mouse: (i32, i32), pub cursor: Cursor, pub blink: bool }
impl Cx { pub fn toast(&mut self, t: impl Into<String>) { self.cmds.push(Cmd::Toast(t.into())) } pub fn over(&self, r: Rect) -> bool { r.has(self.mouse.0, self.mouse.1) } }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor { Arrow, Text, Hand, /** resizing: left and right, up and down, and both ways across */ Wide, Tall, Back, Slash }

pub trait App {
    fn title(&self) -> String;
    fn icon(&self) -> Icon;
    fn draw(&mut self, c: &mut Canvas, area: Rect, cx: &mut Cx);
    /// Returns true if the screen should be redrawn.
    fn event(&mut self, e: Event, area: Rect, cx: &mut Cx) -> bool;
    /// Asked before closing; return false to keep the window (e.g. to show "save changes?").
    fn closing(&mut self, _cx: &mut Cx) -> bool { true }
    /// Given a file by another window (Send files).
    fn hand(&mut self, _p: PathBuf) {}
    /// Given a file and a line to show (Code).
    fn hand_at(&mut self, _p: PathBuf, _line: usize) {}
    /// Same file / same singleton app already open?
    fn is_file(&self, _p: &std::path::Path) -> bool { false }
    /// Called about once a second for every open window, even hidden ones.
    fn background(&mut self, _cx: &mut Cx) {}
    /// Wants every key itself, Ctrl shortcuts included (the Terminal).
    fn raw_keys(&self) -> bool { false }
    /// Called on power-off so nothing typed is lost.
    fn emergency_save(&mut self) {}
    /// Holds changes that aren't on the stick yet.
    fn unsaved(&self) -> bool { false }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon { Lock, Sound, Bt, Sun, Play, Snake, Cards, Bomb, Doc, Web, Folder, Gear, Power, Back, Fwd, Reload, Star, StarOn, Plus, Close, Home, Up, Trash, AlignL, AlignC, AlignR, AlignJ, Bullets, Numbers, Table, Search, Undo, Redo, Usb, Image, Drive, Reader, Menu, Down, Term, Gauge, Pad, Keys, Clock, Apps }
pub fn icon(c: &mut Canvas, i: Icon, r: Rect, k: u32) {
    let (x, y, w) = (r.x as f32, r.y as f32, r.w.min(r.h) as f32); let x = x + (r.w as f32 - w) / 2.0; let y = y + (r.h as f32 - w) / 2.0;
    let t = (w / 11.0).max(1.2);
    let mut l = |a: f32, b: f32, d: f32, e: f32| c.line(x + a * w, y + b * w, x + d * w, y + e * w, t, k);
    let circ = |l: &mut dyn FnMut(f32, f32, f32, f32), cx: f32, cy: f32, rad: f32, a0: f32, a1: f32| { let n = 20; for i in 0..n { let p = a0 + (a1 - a0) * i as f32 / n as f32; let q = a0 + (a1 - a0) * (i + 1) as f32 / n as f32; l(cx + rad * p.cos(), cy + rad * p.sin(), cx + rad * q.cos(), cy + rad * q.sin()) } };
    use std::f32::consts::PI;
    match i {
        Icon::Doc => { l(0.2, 0.08, 0.2, 0.92); l(0.2, 0.92, 0.8, 0.92); l(0.8, 0.92, 0.8, 0.3); l(0.8, 0.3, 0.58, 0.08); l(0.58, 0.08, 0.2, 0.08); l(0.35, 0.45, 0.65, 0.45); l(0.35, 0.62, 0.65, 0.62) }
        Icon::Lock => { l(0.18, 0.46, 0.82, 0.46); l(0.82, 0.46, 0.82, 0.9); l(0.82, 0.9, 0.18, 0.9); l(0.18, 0.9, 0.18, 0.46); circ(&mut l, 0.5, 0.34, 0.2, PI, 2.0 * PI); l(0.3, 0.34, 0.3, 0.46); l(0.7, 0.34, 0.7, 0.46); l(0.5, 0.62, 0.5, 0.74) }
        Icon::Bt => { l(0.3, 0.3, 0.7, 0.68); l(0.7, 0.68, 0.5, 0.88); l(0.5, 0.88, 0.5, 0.12); l(0.5, 0.12, 0.7, 0.32); l(0.7, 0.32, 0.3, 0.7) }
        Icon::Sound => { l(0.1, 0.38, 0.28, 0.38); l(0.1, 0.38, 0.1, 0.62); l(0.1, 0.62, 0.28, 0.62); l(0.28, 0.38, 0.5, 0.18); l(0.28, 0.62, 0.5, 0.82); l(0.5, 0.18, 0.5, 0.82); circ(&mut l, 0.52, 0.5, 0.18, -PI * 0.3, PI * 0.3); circ(&mut l, 0.52, 0.5, 0.36, -PI * 0.3, PI * 0.3) }
        Icon::Sun => { circ(&mut l, 0.5, 0.5, 0.18, 0.0, 2.0 * PI); for i in 0..8 { let a = i as f32 * PI / 4.0; l(0.5 + 0.3 * a.cos(), 0.5 + 0.3 * a.sin(), 0.5 + 0.44 * a.cos(), 0.5 + 0.44 * a.sin()) } }
        Icon::Play => { circ(&mut l, 0.5, 0.5, 0.42, 0.0, 2.0 * PI); l(0.4, 0.3, 0.4, 0.7); l(0.4, 0.7, 0.72, 0.5); l(0.72, 0.5, 0.4, 0.3) }
        Icon::Snake => { l(0.1, 0.82, 0.55, 0.82); circ(&mut l, 0.55, 0.66, 0.16, -PI / 2.0, PI / 2.0); l(0.55, 0.5, 0.42, 0.5); circ(&mut l, 0.42, 0.34, 0.16, PI / 2.0, PI * 1.5); l(0.42, 0.18, 0.9, 0.18); l(0.76, 0.3, 0.9, 0.18) }
        Icon::Cards => { l(0.1, 0.28, 0.52, 0.16); l(0.52, 0.16, 0.68, 0.76); l(0.68, 0.76, 0.26, 0.88); l(0.26, 0.88, 0.1, 0.28); l(0.6, 0.12, 0.9, 0.2); l(0.9, 0.2, 0.78, 0.72) }
        Icon::Bomb => { circ(&mut l, 0.44, 0.6, 0.3, 0.0, 2.0 * PI); l(0.64, 0.38, 0.74, 0.26); l(0.74, 0.26, 0.84, 0.3); l(0.84, 0.1, 0.86, 0.16); l(0.94, 0.22, 0.98, 0.2) }
        Icon::Web => { circ(&mut l, 0.5, 0.5, 0.42, 0.0, 2.0 * PI); l(0.08, 0.5, 0.92, 0.5); for s in [-1.0f32, 1.0] { let n = 10; for i in 0..n { let a = -1.0 + 2.0 * i as f32 / n as f32; let b = a + 2.0 / n as f32; l(0.5 + s * 0.18 * (1.0 - a * a), 0.5 + a * 0.42, 0.5 + s * 0.18 * (1.0 - b * b), 0.5 + b * 0.42) } } }
        Icon::Folder => { l(0.08, 0.2, 0.4, 0.2); l(0.4, 0.2, 0.5, 0.32); l(0.5, 0.32, 0.92, 0.32); l(0.92, 0.32, 0.92, 0.82); l(0.92, 0.82, 0.08, 0.82); l(0.08, 0.82, 0.08, 0.2) }
        Icon::Gear => { circ(&mut l, 0.5, 0.5, 0.2, 0.0, 2.0 * PI); for i in 0..8 { let a = i as f32 * PI / 4.0; l(0.5 + 0.3 * a.cos(), 0.5 + 0.3 * a.sin(), 0.5 + 0.43 * a.cos(), 0.5 + 0.43 * a.sin()) } circ(&mut l, 0.5, 0.5, 0.31, 0.0, 2.0 * PI) }
        Icon::Power => { circ(&mut l, 0.5, 0.55, 0.36, -PI * 0.3, PI * 1.3); l(0.5, 0.08, 0.5, 0.5) }
        Icon::Back => { l(0.15, 0.5, 0.85, 0.5); l(0.15, 0.5, 0.45, 0.2); l(0.15, 0.5, 0.45, 0.8) }
        Icon::Fwd => { l(0.15, 0.5, 0.85, 0.5); l(0.85, 0.5, 0.55, 0.2); l(0.85, 0.5, 0.55, 0.8) }
        Icon::Up => { l(0.5, 0.15, 0.5, 0.85); l(0.5, 0.15, 0.2, 0.45); l(0.5, 0.15, 0.8, 0.45) }
        Icon::Reload => { circ(&mut l, 0.5, 0.5, 0.36, 0.0, PI * 1.65); l(0.67, 0.18, 0.67, -0.02); l(0.67, 0.18, 0.46, 0.22) }
        Icon::Star | Icon::StarOn => { let on = i == Icon::StarOn; let p = |i: i32| { let a = -PI / 2.0 + i as f32 * PI / 5.0; let r = if i % 2 == 0 { 0.48 } else { 0.2 }; (0.5 + r * a.cos(), 0.53 + r * a.sin()) }; for i in 0..10 { let (a, b) = (p(i), p(i + 1)); l(a.0, a.1, b.0, b.1); } if on { for i in 0..10 { let a = p(i); l(0.5, 0.53, a.0, a.1); let b = p(i + 1); l(0.5, 0.53, (a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0) } } }
        Icon::Plus => { l(0.5, 0.15, 0.5, 0.85); l(0.15, 0.5, 0.85, 0.5) }
        Icon::Close => { l(0.2, 0.2, 0.8, 0.8); l(0.8, 0.2, 0.2, 0.8) }
        Icon::Home => { l(0.08, 0.5, 0.5, 0.1); l(0.5, 0.1, 0.92, 0.5); l(0.2, 0.42, 0.2, 0.9); l(0.2, 0.9, 0.8, 0.9); l(0.8, 0.9, 0.8, 0.42) }
        Icon::Trash => { l(0.12, 0.22, 0.88, 0.22); l(0.38, 0.1, 0.62, 0.1); l(0.22, 0.22, 0.28, 0.92); l(0.28, 0.92, 0.72, 0.92); l(0.72, 0.92, 0.78, 0.22) }
        Icon::AlignL => for (j, e) in [(0.2, 0.9), (0.4, 0.6), (0.6, 0.9), (0.8, 0.6)] { l(0.1, j, e, j) },
        Icon::AlignR => for (j, e) in [(0.2, 0.1), (0.4, 0.4), (0.6, 0.1), (0.8, 0.4)] { l(0.9, j, e, j) },
        Icon::AlignC => for (j, e) in [(0.2, 0.4), (0.4, 0.22), (0.6, 0.4), (0.8, 0.22)] { l(0.5 - e, j, 0.5 + e, j) },
        Icon::AlignJ | Icon::Menu => for j in [0.2, 0.4, 0.6, 0.8] { l(0.1, j, 0.9, j) },
        Icon::Bullets => for j in [0.22, 0.5, 0.78] { l(0.1, j, 0.16, j); l(0.35, j, 0.92, j) },
        Icon::Numbers => { for j in [0.22, 0.5, 0.78] { l(0.4, j, 0.92, j) } l(0.1, 0.16, 0.17, 0.1); l(0.17, 0.1, 0.17, 0.36); l(0.08, 0.6, 0.22, 0.6); l(0.22, 0.6, 0.08, 0.86); l(0.08, 0.86, 0.24, 0.86) }
        Icon::Table => { l(0.1, 0.15, 0.9, 0.15); l(0.9, 0.15, 0.9, 0.85); l(0.9, 0.85, 0.1, 0.85); l(0.1, 0.85, 0.1, 0.15); l(0.1, 0.5, 0.9, 0.5); l(0.5, 0.15, 0.5, 0.85) }
        Icon::Search => { circ(&mut l, 0.42, 0.42, 0.3, 0.0, 2.0 * PI); l(0.64, 0.64, 0.92, 0.92) }
        Icon::Undo => { circ(&mut l, 0.52, 0.55, 0.32, -PI * 0.8, PI * 0.4); l(0.22, 0.36, 0.2, 0.08); l(0.22, 0.36, 0.5, 0.34) }
        Icon::Redo => { circ(&mut l, 0.48, 0.55, 0.32, -PI * 0.2, -PI * 1.4); l(0.78, 0.36, 0.8, 0.08); l(0.78, 0.36, 0.5, 0.34) }
        Icon::Usb => { l(0.3, 0.4, 0.3, 0.92); l(0.3, 0.92, 0.7, 0.92); l(0.7, 0.92, 0.7, 0.4); l(0.7, 0.4, 0.3, 0.4); l(0.38, 0.4, 0.38, 0.08); l(0.38, 0.08, 0.62, 0.08); l(0.62, 0.08, 0.62, 0.4) }
        Icon::Drive => { l(0.08, 0.3, 0.92, 0.3); l(0.92, 0.3, 0.92, 0.7); l(0.92, 0.7, 0.08, 0.7); l(0.08, 0.7, 0.08, 0.3); l(0.7, 0.5, 0.78, 0.5) }
        Icon::Image => { l(0.08, 0.15, 0.92, 0.15); l(0.92, 0.15, 0.92, 0.85); l(0.92, 0.85, 0.08, 0.85); l(0.08, 0.85, 0.08, 0.15); l(0.1, 0.75, 0.38, 0.45); l(0.38, 0.45, 0.6, 0.7); l(0.6, 0.7, 0.72, 0.58); l(0.72, 0.58, 0.9, 0.78) }
        Icon::Reader => { l(0.5, 0.2, 0.5, 0.88); l(0.5, 0.2, 0.1, 0.12); l(0.1, 0.12, 0.1, 0.8); l(0.1, 0.8, 0.5, 0.88); l(0.5, 0.2, 0.9, 0.12); l(0.9, 0.12, 0.9, 0.8); l(0.9, 0.8, 0.5, 0.88) }
        Icon::Pad => { l(0.1, 0.15, 0.9, 0.15); l(0.9, 0.15, 0.9, 0.85); l(0.9, 0.85, 0.1, 0.85); l(0.1, 0.85, 0.1, 0.15); l(0.1, 0.62, 0.9, 0.62); l(0.5, 0.62, 0.5, 0.85) }
        Icon::Keys => { l(0.05, 0.25, 0.95, 0.25); l(0.95, 0.25, 0.95, 0.75); l(0.95, 0.75, 0.05, 0.75); l(0.05, 0.75, 0.05, 0.25); for x in [0.22, 0.4, 0.58, 0.76] { l(x, 0.41, x + 0.03, 0.41) } l(0.3, 0.6, 0.7, 0.6) }
        Icon::Apps => { for (a, b) in [(0.08, 0.08), (0.56, 0.08), (0.08, 0.56), (0.56, 0.56)] { l(a, b, a + 0.36, b); l(a + 0.36, b, a + 0.36, b + 0.36); l(a + 0.36, b + 0.36, a, b + 0.36); l(a, b + 0.36, a, b) } }
        Icon::Clock => { circ(&mut l, 0.5, 0.5, 0.4, 0.0, 2.0 * PI); l(0.5, 0.24, 0.5, 0.5); l(0.5, 0.5, 0.68, 0.6) }
        Icon::Term => { l(0.06, 0.14, 0.94, 0.14); l(0.94, 0.14, 0.94, 0.86); l(0.94, 0.86, 0.06, 0.86); l(0.06, 0.86, 0.06, 0.14); l(0.22, 0.34, 0.4, 0.5); l(0.4, 0.5, 0.22, 0.66); l(0.48, 0.68, 0.72, 0.68) }
        Icon::Gauge => { circ(&mut l, 0.5, 0.58, 0.42, -PI * 1.1, PI * 0.1); l(0.5, 0.58, 0.72, 0.34); l(0.3, 0.86, 0.7, 0.86) }
        Icon::Down => { l(0.25, 0.4, 0.5, 0.65); l(0.5, 0.65, 0.75, 0.4) }
    }
}

/// Clickable areas noted while drawing, then looked up when the mouse is pressed.
pub struct Hits<T: Copy + PartialEq> { pub v: Vec<(Rect, T)>, hot: Option<T> }
impl<T: Copy + PartialEq> Default for Hits<T> { fn default() -> Self { Hits { v: vec![], hot: None } } }
impl<T: Copy + PartialEq> Hits<T> {
    pub fn clear(&mut self) { self.v.clear() }
    pub fn add(&mut self, r: Rect, t: T) { self.v.push((r, t)) }
    pub fn at(&self, x: i32, y: i32) -> Option<T> { self.v.iter().rev().find(|(r, _)| r.has(x, y)).map(|(_, t)| *t) }
    /// True if the mouse moved onto a different thing (so hover colours need repainting).
    pub fn hover(&mut self, x: i32, y: i32) -> bool { let n = self.at(x, y); if n != self.hot { self.hot = n; true } else { false } }
}

pub fn button(c: &mut Canvas, cx: &Cx, r: Rect, label: &str, primary: bool) {
    let hot = cx.over(r); let f = ui(14.0);
    if primary { c.round(r, s(6), if hot { col::mix(col::acc(), col::ink(), 25) } else { col::acc() }) } else { c.boxed(r, s(6), s(1), col::line(), if hot { col::acc_soft() } else { col::paper() }) }
    let w = width(label, f); c.text(r.x as f32 + (r.w as f32 - w) / 2.0, mid(r, f), label, f, if primary { col::on_acc() } else { col::ink() });
}
/// Baseline that centres text vertically in a box.
pub fn mid(r: Rect, f: Font) -> f32 { r.y as f32 + r.h as f32 / 2.0 + f.size * 0.35 }

/// One-line text box.
#[derive(Default, Clone)]
pub struct Field { pub t: Vec<char>, pub cur: usize, pub sel: usize, pub off: f32, pub secret: bool, /** text colour, 0 for the theme's own */ pub ink: u32 }
impl Field {
    pub fn new(s: &str) -> Field { let t: Vec<char> = s.chars().collect(); let n = t.len(); Field { t, cur: n, sel: n, off: 0.0, secret: false, ink: 0 } }
    pub fn text(&self) -> String { self.t.iter().collect() }
    pub fn all(&mut self) { self.sel = 0; self.cur = self.t.len() }
    fn range(&self) -> (usize, usize) { (self.cur.min(self.sel), self.cur.max(self.sel)) }
    fn cut(&mut self) -> bool { let (a, b) = self.range(); self.t.drain(a..b); self.cur = a; self.sel = a; a != b }
    pub fn insert(&mut self, s: &str) { self.cut(); for ch in s.chars().filter(|c| *c >= ' ') { self.t.insert(self.cur, ch); self.cur += 1 } self.sel = self.cur }
    /// Returns true if the key was used.
    pub fn key(&mut self, k: Key, cx: &mut Cx) -> bool {
        let n = self.t.len(); let (a, b) = self.range();
        let word = |me: &Field, d: i32| { let mut i = me.cur as i32; loop { i += d; if i <= 0 || i >= n as i32 { break } if me.t[(i - 1) as usize] == ' ' && me.t[i as usize] != ' ' { break } } i.clamp(0, n as i32) as usize };
        match k.code {
            key::LEFT => self.cur = if k.ctrl { word(self, -1) } else if a != b && !k.shift { a } else { self.cur.saturating_sub(1) },
            key::RIGHT => self.cur = if k.ctrl { word(self, 1) } else if a != b && !k.shift { b } else { (self.cur + 1).min(n) },
            key::HOME | key::UP => self.cur = 0, key::END | key::DOWN => self.cur = n,
            key::BACK => { if !self.cut() && self.cur > 0 { self.cur -= 1; self.t.remove(self.cur); } self.sel = self.cur; return true }
            key::DEL => { if !self.cut() && self.cur < n { self.t.remove(self.cur); } self.sel = self.cur; return true }
            _ if k.is('a') => { self.all(); return true }
            _ if k.is('c') || k.is('x') => { if a != b && !self.secret { cx.clip = self.t[a..b].iter().collect(); if k.is('x') { self.cut(); } } return true }
            _ if k.is('v') => { let c = cx.clip.clone(); self.insert(&c); return true }
            _ => return match k.ch { Some(ch) if !k.ctrl && !k.alt && ch >= ' ' => { self.insert(&ch.to_string()); true } _ => false },
        }
        if !k.shift { self.sel = self.cur } true
    }
    fn shown(&self) -> Vec<char> { if self.secret { vec!['•'; self.t.len()] } else { self.t.clone() } }
    pub fn click(&mut self, r: Rect, x: i32, f: Font, drag: bool) {
        let mut px = r.x as f32 + sf(10.0) - self.off; let t = self.shown(); let mut i = 0;
        while i < t.len() { let a = advance(t[i], f); if px + a / 2.0 > x as f32 { break } px += a; i += 1 }
        self.cur = i; if !drag { self.sel = i }
    }
    pub fn draw(&mut self, c: &mut Canvas, r: Rect, f: Font, focus: bool, hint: &str, blink: bool) {
        let ink = if self.ink == 0 { col::ink() } else { self.ink }; let t = self.shown(); let pad = sf(10.0); let room = r.w as f32 - 2.0 * pad; let w = |n: usize| t[..n.min(t.len())].iter().map(|c| advance(*c, f)).sum::<f32>();
        let cw = w(self.cur);
        if !focus { self.off = 0.0 } else { if cw - self.off > room { self.off = cw - room } if cw < self.off { self.off = cw } }
        let old = c.push_clip(Rect::new(r.x + s(6), r.y, r.w - s(12), r.h)); let x0 = r.x as f32 + pad - self.off; let y = mid(r, f);
        if t.is_empty() { c.text(x0, y, hint, f, col::faint()); }
        if focus { let (a, b) = self.range(); if a != b { let (p, q) = (w(a), w(b)); c.fill(Rect::new((x0 + p) as i32, r.y + s(5), (q - p) as i32, r.h - s(10)), col::sel()) } }
        c.text(x0, y, &t.iter().collect::<String>(), f, ink);
        if focus && blink { c.fill(Rect::new((x0 + cw) as i32, r.y + s(6), s(1).max(1), r.h - s(12)), ink) }
        c.clip = old;
    }
}
