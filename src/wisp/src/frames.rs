//! Windows on the desktop: where each one is, its title bar, and moving, resizing and putting them side by side.
//! Only the window in front is redrawn as you work in it; everything beneath is kept as a picture until it changes.
use super::*; use crate::wobble::Ghost;
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Mode { Full, /** 0 left, 1 right, 2 to 5 the quarters */ Tile(u8), Free }
#[derive(Clone, Copy, Debug)] pub struct Geo { pub mode: Mode, /** where it goes when it isn't full size or side by side */ pub r: Rect, pub z: u64, pub min: bool }
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Grab { Move { off: (i32, i32), from: (i32, i32) }, Size { edge: u8, r: Rect, from: (i32, i32) }, Split }
#[derive(Default)] pub struct Frames { pub geo: Vec<Geo>, z: u64, /** how far across the two halves meet, in thousandths */ split: i32, pub grab: Option<Grab>, pub ghost: Option<Ghost>, snap: Option<Mode>, under: Option<(Vec<u32>, Vec<(Rect, Act)>)>, pub size: (i32, i32), tired: bool, hot: Option<Act> }
const L: u8 = 1; const R: u8 = 2; const T: u8 = 4; const B: u8 = 8;
pub fn tile(a: Rect, k: u8, split: i32) -> Rect { let m = (a.w as i64 * split as i64 / 1000) as i32; let h = a.h / 2; match k { 0 => Rect::new(a.x, a.y, m, a.h), 1 => Rect::new(a.x + m, a.y, a.w - m, a.h), 2 => Rect::new(a.x, a.y, m, h), 3 => Rect::new(a.x + m, a.y, a.w - m, h), 4 => Rect::new(a.x, a.y + h, m, a.h - h), _ => Rect::new(a.x + m, a.y + h, a.w - m, a.h - h) } }
/// Keep a window a sensible size, with enough of its title bar on the screen to get hold of.
pub fn keep(r: Rect, a: Rect) -> Rect { let w = r.w.clamp(s(MINW).min(a.w), a.w.max(1)); let h = r.h.clamp(s(MINH).min(a.h), a.h.max(1)); let k = s(90).min(w); Rect::new(r.x.clamp(a.x + k - w, (a.x + a.w - k).max(a.x + k - w)), r.y.clamp(a.y, (a.y + a.h - s(30)).max(a.y)), w, h) }
/// What letting go here would do: the edges put a window side by side, the top makes it full size, the corners a quarter.
pub fn snap(p: (i32, i32), a: Rect) -> Option<Mode> { let e = s(6); let (l, r) = (p.0 <= a.x + e, p.0 >= a.x + a.w - 1 - e); let (t, b) = (p.1 < a.y + a.h / 5, p.1 > a.y + a.h * 4 / 5); if l || r { return Some(Mode::Tile(if t { 2 } else if b { 4 } else { 0 } + r as u8)) } if p.1 <= a.y + e { return Some(Mode::Full) } None }
const MINW: i32 = 420; const MINH: i32 = 260;
fn title_h() -> i32 { s(30) }
impl Desktop {
    fn split(&self) -> i32 { if self.fr.split == 0 { 500 } else { self.fr.split } }
    pub(super) fn frame(&self, i: usize) -> Rect { let a = self.area(self.fr.size); let g = &self.fr.geo[i]; match g.mode { Mode::Full => a, Mode::Tile(k) => tile(a, k, self.split()), Mode::Free => keep(g.r, a) } }
    fn bare(&self, i: usize) -> bool { self.fr.geo[i].mode == Mode::Full && settings::num("titles") == Some(0) }
    /// The part of a window that belongs to the app.
    pub(super) fn inner(&self, i: usize) -> Rect { let f = self.frame(i); if self.bare(i) { return f } let t = title_h(); match self.fr.geo[i].mode { Mode::Full => Rect::new(f.x, f.y + t, f.w, f.h - t), _ => { let b = s(1).max(1); Rect::new(f.x + b, f.y + t, f.w - 2 * b, f.h - t - b) } } }
    /// Windows on show, from the back to the front, without any that are completely covered.
    fn shown(&self) -> Vec<usize> { if self.active.is_none() { return vec![] } let mut v: Vec<usize> = (0..self.wins.len()).filter(|i| !self.fr.geo[*i].min).collect(); v.sort_by_key(|i| self.fr.geo[*i].z); if let Some(p) = v.iter().rposition(|i| self.fr.geo[*i].mode == Mode::Full) { v.drain(..p); } v }
    pub(super) fn others(&self) -> Vec<usize> { let a = self.active; self.shown().into_iter().filter(|i| Some(*i) != a).collect() }
    pub(super) fn top_at(&self, x: i32, y: i32) -> Option<usize> { self.shown().into_iter().rev().find(|i| self.frame(*i).has(x, y)) }
    pub(super) fn stale(&mut self) { self.fr.under = None }
    /// Bring a window to the front.
    pub(super) fn focus(&mut self, i: usize) { if i >= self.wins.len() { return } self.fr.z += 1; let z = self.fr.z; let g = &mut self.fr.geo[i]; g.z = z; g.min = false; if self.active != Some(i) { self.fr.ghost = None } self.active = Some(i); self.stale() }
    /// A new window. Beside one that's on the left or right, it takes the other half.
    pub(super) fn add(&mut self, a: Box<dyn App>) {
        let was = self.active.filter(|i| *i < self.fr.geo.len()).map(|i| self.fr.geo[i].mode); let n = self.wins.len() as i32 % 6; let ar = self.area(self.fr.size); let (w, h) = (ar.w * 11 / 16, ar.h * 3 / 4); let r = Rect::new((ar.w - w) / 2 + s(26) * (n - 2), (ar.h - h) / 2 + s(26) * (n - 2), w, h);
        let mode = match was { Some(Mode::Tile(0)) => Mode::Tile(1), Some(Mode::Tile(1)) => Mode::Tile(0), _ if settings::num("win_open") == Some(1) => Mode::Free, _ => Mode::Full }; self.wins.push(a); self.fr.geo.push(Geo { mode, r, z: 0, min: false }); self.focus(self.wins.len() - 1) }
    /// Take a window away, and show the one that was used before it.
    pub(super) fn remove(&mut self, i: usize) -> Box<dyn App> { self.fr.ghost = None; self.fr.grab = None; self.stale(); self.fr.geo.remove(i); let w = self.wins.remove(i); let was = self.active; self.active = match was { Some(a) if a == i => None, Some(a) if a > i => Some(a - 1), a => a }; if was == Some(i) { self.next() } w }
    fn next(&mut self) { match (0..self.wins.len()).filter(|i| !self.fr.geo[*i].min).max_by_key(|i| self.fr.geo[*i].z) { Some(i) => self.focus(i), None => self.active = None } }
    pub(super) fn minimise(&mut self, i: usize) { self.fr.geo[i].min = true; self.fr.ghost = None; self.stale(); self.next(); if self.active.is_none() { self.home() } }
    pub(super) fn set_mode(&mut self, i: usize, m: Mode) { self.fr.geo[i].mode = m; self.fr.ghost = None; self.stale() }
    /// This window on the left and the last one used on the right.
    pub(super) fn beside(&mut self, i: usize) {
        let o = (0..self.wins.len()).filter(|j| *j != i).max_by_key(|j| self.fr.geo[*j].z); let pair = matches!(self.fr.geo[i].mode, Mode::Tile(0 | 1)) && o.map_or(false, |o| matches!(self.fr.geo[o].mode, Mode::Tile(0 | 1)) && self.fr.geo[o].mode != self.fr.geo[i].mode && !self.fr.geo[o].min);
        if pair { self.set_mode(i, Mode::Full); self.set_mode(o.unwrap(), Mode::Full); self.focus(i); return } self.set_mode(i, Mode::Tile(0)); match o { Some(o) => { self.set_mode(o, Mode::Tile(1)); self.focus(o) } None => self.say("Open another window and it goes on the right.".into()) } self.focus(i) }
    /// The Windows key with an arrow.
    pub(super) fn nudge(&mut self, code: u16) { let Some(i) = self.active else { return }; let m = self.fr.geo[i].mode; match code { key::LEFT => self.set_mode(i, Mode::Tile(0)), key::RIGHT => self.set_mode(i, Mode::Tile(1)), key::UP => self.set_mode(i, Mode::Full), _ => if m == Mode::Free { self.minimise(i) } else { self.set_mode(i, Mode::Free) } } }

    // -------------------------------------------------------- drawing
    /// Draw one window that isn't in front. Whatever the mouse is doing is none of its business.
    fn draw_under(&mut self, c: &mut Canvas, i: usize) { let (m, k, b) = (self.cx.mouse, self.cx.cursor, self.cx.blink); self.cx.mouse = (-9999, -9999); self.cx.blink = false; let f = self.frame(i); self.paint_frame(c, i, f, false); let r = self.inner(i); let old = c.push_clip(r); self.guard(i, |w, cx| w.draw(c, r, cx)); c.clip = old; (self.cx.mouse, self.cx.cursor, self.cx.blink) = (m, k, b) }
    pub(super) fn draw_wins(&mut self, c: &mut Canvas, area: Rect) {
        if self.fr.size != (c.w, c.h) { self.fr.size = (c.w, c.h); self.fr.ghost = None; self.stale() } let Some(i) = self.active else { self.stale(); self.draw_home(c, area); return };
        if let Some(g) = &mut self.fr.ghost { if g.mesh.is_some() && g.struggling() { g.mesh = None; self.fr.tired = true } if g.tick() { let g = self.fr.ghost.take().unwrap(); g.draw(c, area); self.fr.ghost = Some(g); self.cx.cursor = Cursor::Arrow; self.draw_snap(c); return } self.fr.ghost = None }
        if self.fr.geo[i].mode == Mode::Full { self.stale() } else { match &self.fr.under { Some((px, hits)) if px.len() == c.px.len() => { c.px.copy_from_slice(px); self.hits.v = hits.clone() } _ => if !self.draw_back(c, area) { return } } }
        let f = self.frame(i); self.paint_frame(c, i, f, true); let r = self.inner(i); let old = c.push_clip(r); let ok = self.guard(i, |w, cx| w.draw(c, r, cx)).is_some(); c.clip = old; if !ok { c.clip = c.full(); self.draw_home(c, area); return }
        self.set_cursor(); if let Some(Grab::Size { .. } | Grab::Split) = self.fr.grab { self.draw_snap(c) }
    }
    /// Everything behind the window in front, kept for next time. False if one of them stopped working.
    fn draw_back(&mut self, c: &mut Canvas, area: Rect) -> bool {
        let v = self.others(); let covered = { let t: Vec<Mode> = self.shown().iter().map(|i| self.fr.geo[*i].mode).collect(); v.first().map_or(false, |i| self.fr.geo[*i].mode == Mode::Full) || t.contains(&Mode::Tile(0)) && t.contains(&Mode::Tile(1)) }; let n = self.wins.len();
        if !covered { let m = self.cx.mouse; if self.top_at(m.0, m.1).is_some() { self.cx.mouse = (-9999, -9999) } self.draw_home(c, area); self.cx.mouse = m }
        for i in v { self.draw_under(c, i); c.clip = c.full(); if self.wins.len() != n { self.draw_home(c, area); return false } } self.fr.under = Some((c.px.clone(), self.hits.v.clone())); true }
    fn paint_frame(&mut self, c: &mut Canvas, i: usize, f: Rect, front: bool) {
        let bare = self.bare(i); let mode = self.fr.geo[i].mode; self.hits.add(f, Act::Frame(i)); if bare { return }
        if mode == Mode::Free { let area = self.area(self.fr.size); let old = c.push_clip(area); let n = s(if front { 12 } else { 7 }); for k in (1..=n).rev() { let a = (26 * (n - k) / n + 2) as u32; let r = Rect::new(f.x - k, f.y - k + n / 3, f.w + 2 * k, f.h + 2 * k); for e in [Rect::new(r.x, r.y, r.w, 1), Rect::new(r.x, r.y + r.h - 1, r.w, 1), Rect::new(r.x, r.y + 1, 1, r.h - 2), Rect::new(r.x + r.w - 1, r.y + 1, 1, r.h - 2)] { c.fill(e, a << 24) } } c.clip = old }
        let area = self.area(self.fr.size); let old = c.push_clip(area); let t = title_h(); let b = Rect::new(f.x, f.y, f.w, t); if mode != Mode::Full { c.fill(f, if front { col::acc() } else { col::line() }) } c.fill(b, if front { col::mix(col::panel(), col::acc(), 30) } else { col::panel() }); c.fill(Rect::new(b.x, b.y + t - 1, b.w, 1), col::line());
        let ink = if front { col::ink() } else { col::soft() }; icon(c, self.wins[i].icon(), Rect::new(b.x + s(10), b.y + s(8), s(14), s(14)), if front { col::acc() } else { col::soft() }); let w = s(38); let mut x = b.x + b.w; for (a, k) in [(Act::CloseWin(i), 0), (Act::Big(i), 1), (Act::Min(i), 2), (Act::Half(i), 3)] { x -= w; let r = Rect::new(x, b.y, w, t - 1); let over = self.cx.over(r); if over { c.fill(r, if k == 0 { 0xffc8432f } else { col::hover() }) } let ic = if over && k == 0 { 0xffffffff } else { ink }; let (cx, cy, q) = ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32, sf(4.5)); let th = sf(1.3).max(1.0); let mut bx = |x0: f32, y0: f32, x1: f32, y1: f32| { c.line(x0, y0, x1, y0, th, ic); c.line(x1, y0, x1, y1, th, ic); c.line(x1, y1, x0, y1, th, ic); c.line(x0, y1, x0, y0, th, ic) };
            match k { 0 => { c.line(cx - q, cy - q, cx + q, cy + q, th, ic); c.line(cx - q, cy + q, cx + q, cy - q, th, ic) } 1 if mode == Mode::Full => { bx(cx - q, cy - q + sf(2.0), cx + q - sf(2.0), cy + q); c.line(cx - q + sf(2.0), cy - q - sf(0.5), cx + q, cy - q - sf(0.5), th, ic); c.line(cx + q, cy - q, cx + q, cy + q - sf(2.0), th, ic) } 1 => bx(cx - q, cy - q, cx + q, cy + q), 2 => { c.line(cx - q, cy + q * 0.6, cx + q, cy + q * 0.6, th, ic); } _ => { bx(cx - q - sf(1.5), cy - q, cx + q + sf(1.5), cy + q); c.line(cx, cy - q, cx, cy + q, th, ic) } } self.hits.add(r, a) }
        c.text_fit(b.x as f32 + sf(32.0), mid(b, ui(13.5)), &self.wins[i].title(), ui(13.5), ink, (x - b.x) as f32 - sf(42.0)); c.clip = old
    }
    /// Show where a window would go if it were let go now.
    fn draw_snap(&self, c: &mut Canvas) { let a = self.area(self.fr.size); if let Some(m) = self.fr.snap { let r = match m { Mode::Tile(k) => tile(a, k, self.split()), _ => a }.inset(s(8)); c.round(r, s(10), 0x40000000 | col::acc() & 0xffffff) } }
    /// Pictures needed to drag the window in front: what's behind it, and the window itself.
    fn lift(&mut self, at: (i32, i32)) { let (Some(i), (w, h)) = (self.active, self.fr.size) else { return }; let area = self.area((w, h)); if self.fr.under.is_none() { let hits = std::mem::take(&mut self.hits.v); let mut c = Canvas::new(w, h); let ok = self.draw_back(&mut c, area); self.hits.v = hits; if !ok { return } } let f = self.frame(i);
        // Draw it on its own, so parts that are off the screen are there too.
        let keep_geo = self.fr.geo[i]; let keep_hits = std::mem::take(&mut self.hits.v); let mut c = Canvas::new(f.w.max(w), f.h.max(h)); self.fr.geo[i].r = Rect::new(0, 0, f.w, f.h); let m = self.cx.mouse; self.cx.mouse = (-9999, -9999); self.paint_frame(&mut c, i, Rect::new(0, 0, f.w, f.h), true); let r = self.inner(i); let old = c.push_clip(r); let ok = self.guard(i, |w, cx| w.draw(&mut c, r, cx)).is_some(); c.clip = old; self.cx.mouse = m; self.hits.v = keep_hits; if !ok { return } self.fr.geo[i] = keep_geo;
        let mut px = Vec::with_capacity((f.w * f.h) as usize); for y in 0..f.h { let o = (y * c.w) as usize; px.extend_from_slice(&c.px[o..o + f.w as usize]) } let jelly = settings::num("wobble") != Some(0) && !self.fr.tired; if let Some((back, _)) = &self.fr.under { self.fr.ghost = Some(Ghost::new(back.clone(), px, f, at, jelly)) } }
    /// Something on the desktop is moving by itself, so it needs drawing again straight away.
    pub fn moving(&self) -> bool { self.fr.ghost.as_ref().map_or(false, |g| g.mesh.is_some()) && self.lock.is_none() && !self.dark }

    // -------------------------------------------------------- mouse
    /// Which edges of the front window the mouse is on: bits for left, right, top and bottom.
    fn edge(&self, x: i32, y: i32) -> u8 { let Some(i) = self.active else { return 0 }; if self.fr.geo[i].mode != Mode::Free { return 0 } let f = self.frame(i); let m = s(5); let g = s(16); if !Rect::new(f.x - m, f.y - m, f.w + 2 * m, f.h + 2 * m).has(x, y) { return 0 } let (l, r, t, b) = (x < f.x + s(3), x >= f.x + f.w - s(3), y < f.y + s(3), y >= f.y + f.h - s(3)); if !(l || r || t || b) { return 0 }
        let mut e = l as u8 * L | r as u8 * R | t as u8 * T | b as u8 * B; if e & (T | B) != 0 { if x < f.x + g { e |= L } else if x >= f.x + f.w - g { e |= R } } if e & (L | R) != 0 { if y < f.y + g { e |= T } else if y >= f.y + f.h - g { e |= B } } e }
    /// On the line between two windows that are side by side.
    fn on_split(&self, x: i32, y: i32) -> bool { let a = self.area(self.fr.size); a.has(x, y) && (x - tile(a, 1, self.split()).x).abs() <= s(3) && { let v = self.shown(); let side = |k: u8| v.iter().any(|i| matches!(self.fr.geo[*i].mode, Mode::Tile(t) if t % 2 == k)); side(0) && side(1) } && self.top_at(x, y).map_or(false, |i| matches!(self.fr.geo[i].mode, Mode::Tile(_))) }
    fn set_cursor(&mut self) { let (x, y) = self.cx.mouse; let e = match self.fr.grab { Some(Grab::Size { edge, .. }) => edge, Some(Grab::Split) => L, Some(Grab::Move { .. }) => 0, None if self.drag_app => return, None => { let e = self.edge(x, y); if e == 0 && self.on_split(x, y) { L } else { e } } }; let over = self.active.map_or(false, |i| self.inner(i).has(x, y)) && self.top_at(x, y) == self.active; if e != 0 { self.cx.cursor = match e { L | R => Cursor::Wide, T | B => Cursor::Tall, 5 | 10 => Cursor::Back, _ => Cursor::Slash } } else if !over { self.cx.cursor = Cursor::Arrow } }
    /// Deal with the mouse on title bars, edges and windows behind. None if it's for the app in front.
    pub(super) fn frames_event(&mut self, e: &Event) -> Option<bool> {
        let a = self.area(self.fr.size); match *e {
            Event::Move { x, y, .. } if self.fr.grab.is_some() => { self.pull(x, y); Some(true) }
            Event::Up { x, y } if self.fr.grab.is_some() => { self.pull(x, y); self.drop_at(); Some(true) }
            Event::Down { x, y, right, clicks, .. } if a.has(x, y) && self.active.is_some() => {
                self.fr.ghost = None; let i = self.active.unwrap(); if !right { let g = self.edge(x, y); if g != 0 { self.fr.grab = Some(Grab::Size { edge: g, r: self.frame(i), from: (x, y) }); return Some(true) } if self.on_split(x, y) { self.fr.grab = Some(Grab::Split); return Some(true) } }
                let Some(w) = self.top_at(x, y) else { if !right { match self.hits_under(x, y) { Some(Act::Search) => self.home(), Some(act) => self.act(act), None => {} } } return Some(true) }; let moved = Some(w) != self.active; if moved { self.focus(w) } let f = self.frame(w); if self.bare(w) || y >= f.y + title_h() { if !self.inner(w).has(x, y) { return Some(true) } return None }
                if right { return Some(true) } let k = (f.x + f.w - 1 - x) / s(38); match k { 0 => self.close(w, false), 1 => self.set_mode(w, if self.fr.geo[w].mode == Mode::Full { Mode::Free } else { Mode::Full }), 2 => self.minimise(w), 3 => self.beside(w), _ if clicks == 2 => self.set_mode(w, if self.fr.geo[w].mode == Mode::Full { Mode::Free } else { Mode::Full }), _ => self.fr.grab = Some(Grab::Move { off: (x - f.x, y - f.y), from: (x, y) }) } Some(true) }
            Event::Move { x, y, .. } if !self.drag_app && a.has(x, y) && self.active.is_some() => { let was = self.cx.cursor; let w = self.top_at(x, y); let over = w == self.active && self.inner(w.unwrap()).has(x, y) && self.edge(x, y) == 0 && !self.on_split(x, y); let h = self.hits.at(x, y); let ch = h != self.fr.hot; if ch { if w != self.active || self.fr.hot.map_or(false, |o| !matches!(o, Act::Frame(i) | Act::Min(i) | Act::Big(i) | Act::Half(i) | Act::CloseWin(i) if Some(i) == self.active)) { self.stale() } self.fr.hot = h } if over { return if ch { self.hits.hover(x, y); Some(self.to_app(e) | true) } else { None } } self.hits.hover(x, y); self.set_cursor(); Some(ch || was != self.cx.cursor && false) }
            Event::Wheel { x, y, .. } if a.has(x, y) && self.active.is_some() => { let w = self.top_at(x, y)?; if Some(w) == self.active { return None } let r = self.inner(w); let e = *e; self.guard(w, |w, cx| w.event(e, r, cx)); self.stale(); Some(true) }
            Event::Key(_) => { if self.fr.ghost.as_ref().map_or(false, |g| g.free) { self.fr.ghost = None } None }
            _ => None }
    }
    pub(super) fn to_app(&mut self, e: &Event) -> bool { let Some(i) = self.active else { return false }; let r = self.inner(i); let e = *e; self.guard(i, |w, cx| w.event(e, r, cx)).unwrap_or(true) }
    fn hits_under(&self, x: i32, y: i32) -> Option<Act> { self.hits.at(x, y).filter(|a| !matches!(a, Act::Frame(_))) }
    fn pull(&mut self, x: i32, y: i32) {
        let (Some(g), Some(i)) = (self.fr.grab, self.active) else { self.fr.grab = None; return }; let a = self.area(self.fr.size); match g {
            Grab::Split => { let m = s(MINW).min(a.w / 3); self.fr.split = ((x.clamp(a.x + m, a.x + a.w - m) - a.x) as i64 * 1000 / a.w.max(1) as i64) as i32; self.stale() }
            Grab::Size { edge, r, from } => { let (dx, dy) = (x - from.0, y - from.1); let (mw, mh) = (s(MINW).min(a.w), s(MINH).min(a.h)); let mut n = r; if edge & L != 0 { let d = dx.min(r.w - mw); n.x += d; n.w -= d } if edge & R != 0 { n.w = (r.w + dx).max(mw) } if edge & T != 0 { let d = dy.min(r.h - mh).max(a.y - r.y); n.y += d; n.h -= d } if edge & B != 0 { n.h = (r.h + dy).max(mh) } self.fr.geo[i].r = n }
            Grab::Move { mut off, from } => { if self.fr.ghost.is_none() { if (x - from.0).abs().max((y - from.1).abs()) < s(5) { return }
                    // Pulling a full-size or side-by-side window loose: it goes back to its own size, still under the mouse.
                    if self.fr.geo[i].mode != Mode::Free { let f = self.frame(i); let r = keep(self.fr.geo[i].r, a); off.0 = (off.0 as i64 * r.w as i64 / f.w.max(1) as i64) as i32; self.fr.geo[i].r = Rect::new(from.0 - off.0, from.1 - off.1, r.w, r.h); self.fr.geo[i].mode = Mode::Free; self.fr.grab = Some(Grab::Move { off, from }); self.stale() } self.lift(from); if self.fr.ghost.is_none() { self.fr.grab = None; return } }
                let to = (x - off.0, (y - off.1).max(a.y)); if let Some(g) = &mut self.fr.ghost { g.at = to } self.fr.snap = snap((x, y), a) }
        } }
    fn drop_at(&mut self) { let g = self.fr.grab.take(); let sn = self.fr.snap.take(); let Some(i) = self.active else { return }; if let (Some(Grab::Move { .. }), Some(gh)) = (g, &mut self.fr.ghost) { let to = gh.at; if let Some(m) = sn { self.set_mode(i, m); return } let a = self.area(self.fr.size); let r = &mut self.fr.geo[i].r; r.x = to.0; r.y = to.1; *r = keep(*r, a); let at = (r.x, r.y); let gh = self.fr.ghost.as_mut().unwrap(); gh.at = at; gh.free = true; if gh.mesh.is_none() { self.fr.ghost = None } } }
    /// Let every window on show keep its picture up to date. Gives whether anything changed.
    pub(super) fn tick_wins(&mut self) -> bool { let mut ch = false; let mut v = self.others(); v.sort_by(|a, b| b.cmp(a)); for i in v { if i >= self.wins.len() { continue } let n = self.cx.cmds.len(); let r = self.inner(i); if self.guard(i, |w, cx| w.event(Event::Tick, r, cx)).unwrap_or(true) { self.stale(); ch = true } let mut shut = false; let mut k = n; while k < self.cx.cmds.len() { if matches!(self.cx.cmds[k], Cmd::Close | Cmd::ForceClose) { self.cx.cmds.remove(k); shut = true } else { k += 1 } } if shut && i < self.wins.len() { self.remove(i); ch = true } } ch }
}
#[cfg(test)]
mod tests { use super::*;
    #[test] fn frames_snap_and_fit() { let a = Rect::new(0, 0, 1920, 1036); assert_eq!(snap((0, 500), a), Some(Mode::Tile(0))); assert_eq!(snap((1919, 500), a), Some(Mode::Tile(1))); assert_eq!(snap((1919, 1030), a), Some(Mode::Tile(5))); assert_eq!(snap((2, 3), a), Some(Mode::Tile(2))); assert_eq!(snap((900, 1), a), Some(Mode::Full)); assert_eq!(snap((900, 500), a), None);
        let (l, r) = (tile(a, 0, 400), tile(a, 1, 400)); assert_eq!((l.w + r.w, r.x), (1920, l.w)); let q: i32 = (2..6).map(|k| { let t = tile(a, k, 333); t.w * t.h }).sum(); assert_eq!(q, 1920 * 1036);
        let k = keep(Rect::new(-5000, -40, 100, 9000), a); assert!(k.w >= 420 && k.h == 1036 && k.y == 0 && k.x + k.w >= 90, "{k:?}"); let k = keep(Rect::new(5000, 5000, 800, 600), a); assert!(k.x <= 1920 - 90 && k.y <= 1036 - 30) }
}
