//! Four small games: Solitaire, Mines, Snake and Tiles. They draw themselves, need nothing installed and work offline.
use crate::{gfx::*, settings, ui::*}; use std::time::{Duration, Instant};

pub const LIST: [(&str, Icon); 4] = [("Solitaire", Icon::Cards), ("Mines", Icon::Bomb), ("Snake", Icon::Snake), ("Tiles", Icon::Apps)];
/// A quick source of chance, good enough for games.
struct Luck(u64);
impl Luck { fn new() -> Luck { let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64); Luck(t.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1) } fn below(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; ((self.0 >> 11) % n.max(1) as u64) as usize } fn mix<T>(&mut self, v: &mut [T]) { for i in (1..v.len()).rev() { v.swap(i, self.below(i + 1)) } } }
fn best(k: &str, v: i64) -> i64 { let b = settings::num(k).unwrap_or(0); if v > b { settings::put(k, &v.to_string()); v } else { b } }
fn middle(c: &mut Canvas, r: Rect, t: &str, f: Font, k: u32) { c.text(r.x as f32 + (r.w as f32 - width(t, f)) / 2.0, mid(r, f), t, f, k); }

// ------------------------------------------------------------ Solitaire
#[derive(Clone, Copy, PartialEq, Debug)] enum Pile { Stock, Waste, Home(usize), Col(usize) }
#[derive(Clone)] struct Table { stock: Vec<u8>, waste: Vec<u8>, home: [Vec<u8>; 4], col: [Vec<(u8, bool)>; 7] }
fn suit(c: u8) -> usize { c as usize / 13 } fn rank(c: u8) -> u8 { c % 13 } fn red(c: u8) -> bool { matches!(suit(c), 1 | 2) }
impl Table {
    fn deal(l: &mut Luck) -> Table { let mut d: Vec<u8> = (0..52).collect(); l.mix(&mut d); let mut t = Table { stock: vec![], waste: vec![], home: Default::default(), col: Default::default() }; for i in 0..7 { for j in 0..=i { t.col[i].push((d.pop().unwrap(), j == i)) } } t.stock = d; t }
    /// The cards that would be picked up from a place: one, or a run from a column.
    fn lift(&self, p: Pile, at: usize) -> Vec<u8> { match p { Pile::Waste => self.waste.last().copied().into_iter().collect(), Pile::Home(i) => self.home[i].last().copied().into_iter().collect(), Pile::Col(i) if self.col[i].get(at).map_or(false, |c| c.1) => self.col[i][at..].iter().map(|c| c.0).collect(), _ => vec![] } }
    fn fits(&self, v: &[u8], to: Pile) -> bool { let Some(&c) = v.first() else { return false }; match to { Pile::Home(i) => v.len() == 1 && match self.home[i].last() { Some(&t) => suit(t) == suit(c) && rank(t) + 1 == rank(c), None => rank(c) == 0 }, Pile::Col(i) => match self.col[i].last() { Some(&(t, up)) => up && red(t) != red(c) && rank(t) == rank(c) + 1, None => rank(c) == 12 }, _ => false } }
    fn shift(&mut self, from: Pile, n: usize, to: Pile) { let v: Vec<u8> = match from { Pile::Waste => self.waste.pop().into_iter().collect(), Pile::Home(i) => self.home[i].pop().into_iter().collect(), Pile::Col(i) => { let k = self.col[i].len() - n; let v = self.col[i].split_off(k).into_iter().map(|c| c.0).collect(); if let Some(l) = self.col[i].last_mut() { l.1 = true } v } Pile::Stock => vec![] }; match to { Pile::Home(i) => self.home[i].extend(v), Pile::Col(i) => self.col[i].extend(v.into_iter().map(|c| (c, true))), _ => {} } }
    fn draw(&mut self) { if let Some(c) = self.stock.pop() { self.waste.push(c) } else { self.stock = self.waste.drain(..).rev().collect() } }
    fn won(&self) -> bool { self.home.iter().all(|h| h.len() == 13) }
}
struct Held { from: Pile, cards: Vec<u8>, off: (i32, i32), start: (i32, i32) }
struct Sol { t: Table, undo: Vec<Table>, held: Option<Held>, spots: Vec<(Rect, Pile, usize)>, size: (i32, i32), moves: u32, won: bool }
impl Sol {
    fn new() -> Sol { Sol { t: Table::deal(&mut Luck::new()), undo: vec![], held: None, spots: vec![], size: (1, 1), moves: 0, won: false } }
    fn keep(&mut self) { self.undo.push(self.t.clone()); if self.undo.len() > 300 { self.undo.remove(0); } self.moves += 1 }
    fn card(c: &mut Canvas, r: Rect, k: Option<u8>) {
        match k { None => { c.boxed(r, s(6), s(1).max(1), 0xff24414a, 0xffe9f1f0); c.round(r.inset(s(5)), s(4), 0xff2f7d7b); let g = r.inset(s(5)); let n = s(9).max(4); let mut y = g.y + n; while y < g.y + g.h { c.fill(Rect::new(g.x, y, g.w, 1), 0xff4a9592); y += n } }
            Some(k) => { c.boxed(r, s(6), s(1).max(1), 0xff9fb0b3, 0xfffdfdfb); let ink = if red(k) { 0xffc2331f } else { 0xff1c2b2d }; let n = ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"][rank(k) as usize]; let m = ["♠", "♥", "♦", "♣"][suit(k)]; let f = Font::new(SANS, r.w as f32 * 0.26).b(); c.text(r.x as f32 + r.w as f32 * 0.08, r.y as f32 + r.w as f32 * 0.28, n, f, ink); let g = Font::new(SANS, r.w as f32 * 0.26); c.text(r.x as f32 + r.w as f32 * 0.92 - width(m, g), r.y as f32 + r.w as f32 * 0.28, m, g, ink); let b = Font::new(SANS, r.w as f32 * 0.62); c.text(r.x as f32 + (r.w as f32 - width(m, b)) / 2.0, r.y as f32 + r.h as f32 * 0.8, m, b, ink); } }
    }
    fn draw(&mut self, c: &mut Canvas, a: Rect, mouse: (i32, i32)) {
        let gap = s(14); let cw = ((a.w - gap * 8) / 7).min(a.h * 10 / 52).min(s(130)); let ch = cw * 14 / 10; self.size = (cw, ch); let full = cw * 7 + gap * 6; let x0 = a.x + (a.w - full) / 2; let y0 = a.y + s(6); let at = |i: i32| x0 + (cw + gap) * i; self.spots.clear(); let hid = |h: &Option<Held>, p: Pile| h.as_ref().map_or(0, |h| if h.from == p { h.cards.len() } else { 0 });
        let empty = |c: &mut Canvas, r: Rect, t: &str| { c.boxed(r, s(6), s(1).max(1), col::line(), col::bg()); middle(c, r, t, Font::new(SANS, cw as f32 * 0.4), col::faint()) };
        let r = Rect::new(at(0), y0, cw, ch); if self.t.stock.is_empty() { empty(c, r, if self.t.waste.is_empty() { "" } else { "↻" }) } else { Sol::card(c, r, None) } self.spots.push((r, Pile::Stock, 0));
        let r = Rect::new(at(1), y0, cw, ch); let n = self.t.waste.len() - hid(&self.held, Pile::Waste); if n > 0 { Sol::card(c, r, Some(self.t.waste[n - 1])) } self.spots.push((r, Pile::Waste, 0));
        for i in 0..4 { let r = Rect::new(at(3 + i as i32), y0, cw, ch); let p = Pile::Home(i); let n = self.t.home[i].len() - hid(&self.held, p); if n > 0 { Sol::card(c, r, Some(self.t.home[i][n - 1])) } else { empty(c, r, "A") } self.spots.push((r, p, 0)) }
        let y1 = y0 + ch + gap + s(6); let room = a.y + a.h - y1 - ch - s(8);
        for i in 0..7 { let p = Pile::Col(i); let v = &self.t.col[i]; let x = at(i as i32); let down = v.iter().filter(|k| !k.1).count() as i32; let up = v.len() as i32 - down; let (mut d, mut u) = (ch / 8, ch * 3 / 10); let need = down * d + (up - 1).max(0) * u; if need > room && need > 0 { d = d * room / need; u = u * room / need } let n = v.len() - hid(&self.held, p);
            self.spots.push((Rect::new(x, y1, cw, ch), p, usize::MAX)); if n == 0 { empty(c, Rect::new(x, y1, cw, ch), "") } let mut y = y1; for (j, k) in v.iter().enumerate() { let r = Rect::new(x, y, cw, ch); if j < n { Sol::card(c, r, if k.1 { Some(k.0) } else { None }) } self.spots.push((r, p, j)); y += if k.1 { u } else { d } } }
        if let Some(h) = &self.held { let mut y = mouse.1 - h.off.1; for k in &h.cards { Sol::card(c, Rect::new(mouse.0 - h.off.0, y, cw, ch), Some(*k)); y += ch * 3 / 10 } }
    }
    fn home(&mut self, p: Pile, at: usize) -> bool { let v = self.t.lift(p, at); if v.len() != 1 || matches!(p, Pile::Home(_)) { return false } let Some(i) = (0..4).find(|i| self.t.fits(&v, Pile::Home(*i))) else { return false }; self.keep(); self.t.shift(p, 1, Pile::Home(i)); true }
    fn spot(&self, x: i32, y: i32) -> Option<(Rect, Pile, usize)> { self.spots.iter().rev().find(|q| q.0.has(x, y)).copied() }
    fn event(&mut self, e: &Event) -> bool {
        match *e {
            Event::Down { x, y, right, clicks, .. } => { let Some((r, p, at)) = self.spot(x, y) else { return false }; if p == Pile::Stock { if !self.t.stock.is_empty() || !self.t.waste.is_empty() { self.keep(); self.t.draw() } return true } if right || clicks == 2 { return self.home(p, at) } let v = self.t.lift(p, at); if v.is_empty() { return false } self.held = Some(Held { from: p, cards: v, off: (x - r.x, y - r.y), start: (x, y) }); true }
            Event::Move { drag: true, .. } => self.held.is_some(),
            Event::Up { x, y } => { let Some(h) = self.held.take() else { return false }; if (x - h.start.0).abs() + (y - h.start.1).abs() < s(5) { return true } let d = Rect::new(x - h.off.0, y - h.off.1, self.size.0, self.size.1); let mut win: Option<(i32, Pile)> = None; for (r, p, _) in &self.spots { let o = r.inter(d); let n = if o.empty() { 0 } else { o.w * o.h }; if n > 0 && *p != h.from && self.t.fits(&h.cards, *p) && win.map_or(true, |w| n > w.0) { win = Some((n, *p)) } } if let Some((_, p)) = win { self.keep(); self.t.shift(h.from, h.cards.len(), p) } true }
            Event::Key(k) if k.is('z') => { if let Some(t) = self.undo.pop() { self.t = t; self.held = None } true } Event::Key(k) if k.ch == Some(' ') => { self.keep(); self.t.draw(); true } _ => false,
        }
    }
}

// ------------------------------------------------------------ Mines
const LEVELS: [(&str, i32, i32, usize); 3] = [("Easy", 9, 9, 10), ("Medium", 16, 16, 40), ("Hard", 30, 16, 99)];
struct Mines { lv: usize, w: i32, h: i32, mine: Vec<bool>, open: Vec<bool>, flag: Vec<bool>, t0: Option<Instant>, end: Option<(bool, u64)>, grid: Rect, cell: i32 }
impl Mines {
    fn new(lv: usize) -> Mines { let (_, w, h, _) = LEVELS[lv]; let n = (w * h) as usize; Mines { lv, w, h, mine: vec![false; n], open: vec![false; n], flag: vec![false; n], t0: None, end: None, grid: Rect::default(), cell: 1 } }
    fn near(&self, i: usize) -> Vec<usize> { let (x, y) = (i as i32 % self.w, i as i32 / self.w); let mut v = vec![]; for dy in -1..=1 { for dx in -1..=1 { let (a, b) = (x + dx, y + dy); if (dx, dy) != (0, 0) && a >= 0 && b >= 0 && a < self.w && b < self.h { v.push((b * self.w + a) as usize) } } } v }
    fn count(&self, i: usize) -> usize { self.near(i).into_iter().filter(|j| self.mine[*j]).count() }
    /// The first square, and those around it, are always safe.
    fn lay(&mut self, first: usize) { let safe = self.near(first); let mut v: Vec<usize> = (0..self.mine.len()).filter(|i| *i != first && !safe.contains(i)).collect(); Luck::new().mix(&mut v); for i in v.into_iter().take(LEVELS[self.lv].3) { self.mine[i] = true } self.t0 = Some(Instant::now()) }
    fn dig(&mut self, i: usize) { if self.t0.is_none() { self.lay(i) } let mut st = vec![i]; while let Some(i) = st.pop() { if self.open[i] || self.flag[i] { continue } self.open[i] = true; if self.mine[i] { self.end = Some((false, self.secs())); return } if self.count(i) == 0 { st.extend(self.near(i)) } } if (0..self.open.len()).all(|i| self.open[i] || self.mine[i]) { self.end = Some((true, self.secs())) } }
    fn secs(&self) -> u64 { self.end.map_or_else(|| self.t0.map_or(0, |t| t.elapsed().as_secs()), |e| e.1) }
    fn draw(&mut self, c: &mut Canvas, a: Rect, mouse: (i32, i32)) {
        let k = ((a.w - s(20)) / self.w).min((a.h - s(16)) / self.h).min(s(44)).max(8); self.cell = k; self.grid = Rect::new(a.x + (a.w - k * self.w) / 2, a.y + s(4), k * self.w, k * self.h); let f = Font::new(SANS, k as f32 * 0.6).b(); let ink = if crate::theme::dark() { [0xff7fb4ff, 0xff7ed38f, 0xffff8f80, 0xffc3a1ff, 0xffffb070, 0xff6ed8d2, 0xffe5eeee, 0xffb0bcbc] } else { [0xff1f5fbf, 0xff2b7d3a, 0xffc2331f, 0xff5b36a6, 0xff8f4a10, 0xff0f7c78, 0xff1c2b2d, 0xff68787a] };
        for i in 0..self.open.len() { let r = Rect::new(self.grid.x + i as i32 % self.w * k, self.grid.y + i as i32 / self.w * k, k, k).inset(1); let show = self.end.map_or(false, |e| !e.0) && self.mine[i] && !self.flag[i];
            if self.open[i] || show { c.round(r, s(3), if self.open[i] && self.mine[i] { 0xffc2331f } else { col::bg() }); if self.mine[i] { let m = r.inset(k / 4); c.round(m, m.w / 2, if self.open[i] { 0xffffffff } else { col::ink() }) } else { let n = self.count(i); if n > 0 { middle(c, r, &n.to_string(), f, ink[n - 1]) } } }
            else { c.round(r, s(3), if r.has(mouse.0, mouse.1) && self.end.is_none() { col::mix(col::acc_soft(), col::acc(), 25) } else { col::acc_soft() }); if self.flag[i] { let wrong = self.end.map_or(false, |e| !e.0) && !self.mine[i]; let (x, y, z) = (r.x as f32, r.y as f32, r.w as f32); c.line(x + z * 0.35, y + z * 0.2, x + z * 0.35, y + z * 0.82, (z / 12.0).max(1.5), col::ink()); for q in 0..8 { let q = q as f32 / 8.0; c.line(x + z * 0.35, y + z * (0.2 + q * 0.32), x + z * (0.35 + 0.4 * (1.0 - (q * 2.0 - 1.0).abs())), y + z * (0.2 + q * 0.32), z * 0.06, 0xffc2331f) } if wrong { c.line(x + z * 0.1, y + z * 0.1, x + z * 0.9, y + z * 0.9, (z / 12.0).max(1.5), col::ink()) } } } }
    }
    fn event(&mut self, e: &Event) -> bool {
        let Event::Down { x, y, right, shift, .. } = *e else { return matches!(e, Event::Move { .. }) && self.end.is_none() }; if !self.grid.has(x, y) || self.end.is_some() { return false } let i = ((y - self.grid.y) / self.cell * self.w + (x - self.grid.x) / self.cell) as usize; if i >= self.open.len() { return false }
        if right || shift { if !self.open[i] { self.flag[i] = !self.flag[i] } } else if self.open[i] { let v = self.near(i); if v.iter().filter(|j| self.flag[**j]).count() == self.count(i) { for j in v { if self.end.is_none() || self.mine[j] { self.dig(j) } } } } else if !self.flag[i] { self.dig(i) } true
    }
}

// ------------------------------------------------------------ Snake
const SW: i32 = 28; const SH: i32 = 18;
struct Snake { body: Vec<(i32, i32)>, dir: (i32, i32), next: Vec<(i32, i32)>, food: (i32, i32), due: Option<Instant>, over: bool, luck: Luck }
impl Snake {
    fn new() -> Snake { let mut g = Snake { body: (0..4).map(|i| (9 - i, SH / 2)).collect(), dir: (1, 0), next: vec![], food: (0, 0), due: None, over: false, luck: Luck::new() }; g.feed(); g }
    fn feed(&mut self) { let v: Vec<_> = (0..SW * SH).map(|i| (i % SW, i / SW)).filter(|p| !self.body.contains(p)).collect(); if v.is_empty() { self.over = true; return } self.food = v[self.luck.below(v.len())] }
    fn score(&self) -> i64 { self.body.len() as i64 - 4 } fn pace(&self) -> u64 { 150u64.saturating_sub(self.score() as u64 * 2).max(65) }
    fn step(&mut self) { if !self.next.is_empty() { self.dir = self.next.remove(0) } let h = (self.body[0].0 + self.dir.0, self.body[0].1 + self.dir.1); let eat = h == self.food; let n = self.body.len() - !eat as usize; if h.0 < 0 || h.1 < 0 || h.0 >= SW || h.1 >= SH || self.body[..n].contains(&h) { self.over = true; best("best_snake", self.score()); return } self.body.insert(0, h); if eat { self.feed() } else { self.body.pop(); } }
    fn turn(&mut self, d: (i32, i32)) { let l = self.next.last().copied().unwrap_or(self.dir); if d != l && d != (-l.0, -l.1) && self.next.len() < 3 { self.next.push(d) } if self.due.is_none() && !self.over { self.due = Some(Instant::now() + Duration::from_millis(self.pace())); wake_in(self.pace()) } }
    /// Moves along if it's time. True if it did.
    fn run(&mut self) -> bool { let Some(d) = self.due else { return false }; if self.over { return false } let now = Instant::now(); if now < d { wake_in((d - now).as_millis() as u64 + 1); return false } self.step(); let p = self.pace(); self.due = Some(if now - d > Duration::from_millis(p) { now } else { d } + Duration::from_millis(p)); wake_in(p); true }
    fn draw(&mut self, c: &mut Canvas, a: Rect) { let k = ((a.w - s(20)) / SW).min((a.h - s(16)) / SH); let g = Rect::new(a.x + (a.w - k * SW) / 2, a.y + s(4), k * SW, k * SH); c.round(Rect::new(g.x - s(6), g.y - s(6), g.w + s(12), g.h + s(12)), s(8), col::bg()); let at = |p: (i32, i32)| Rect::new(g.x + p.0 * k, g.y + p.1 * k, k, k); c.round(at(self.food).inset(k / 8), k / 2, 0xffd9542f); for (i, p) in self.body.iter().enumerate().rev() { c.round(at(*p).inset(1), k / 4, if i == 0 { col::ink() } else { col::acc() }) } }
}

// ------------------------------------------------------------ Tiles
struct Tiles { v: [u32; 16], score: i64, undo: Option<([u32; 16], i64)>, over: bool, luck: Luck }
impl Tiles {
    fn new() -> Tiles { let mut t = Tiles { v: [0; 16], score: 0, undo: None, over: false, luck: Luck::new() }; t.add(); t.add(); t }
    fn add(&mut self) { let e: Vec<usize> = (0..16).filter(|i| self.v[*i] == 0).collect(); if !e.is_empty() { let i = e[self.luck.below(e.len())]; self.v[i] = if self.luck.below(10) == 0 { 4 } else { 2 } } }
    /// Slide one line towards its start, joining equal neighbours once each.
    fn slide(l: [u32; 4]) -> ([u32; 4], i64) { let v: Vec<u32> = l.into_iter().filter(|x| *x > 0).collect(); let mut o = [0; 4]; let (mut i, mut n, mut p) = (0, 0, 0); while i < v.len() { if i + 1 < v.len() && v[i] == v[i + 1] { o[n] = v[i] * 2; p += o[n] as i64; i += 2 } else { o[n] = v[i]; i += 1 } n += 1 } (o, p) }
    fn push(v: &[u32; 16], d: u8) -> ([u32; 16], i64) { let mut o = [0; 16]; let mut p = 0; for r in 0..4 { let ix = |k: usize| match d { 0 => r * 4 + k, 1 => r * 4 + 3 - k, 2 => k * 4 + r, _ => (3 - k) * 4 + r }; let (l, q) = Tiles::slide([v[ix(0)], v[ix(1)], v[ix(2)], v[ix(3)]]); p += q; for k in 0..4 { o[ix(k)] = l[k] } } (o, p) }
    fn go(&mut self, d: u8) -> bool { if self.over { return false } let (n, p) = Tiles::push(&self.v, d); if n == self.v { return false } self.undo = Some((self.v, self.score)); self.v = n; self.score += p; self.add(); best("best_tiles", self.score); self.over = (0..4).all(|d| Tiles::push(&self.v, d).0 == self.v); true }
    fn draw(&self, c: &mut Canvas, a: Rect) { let z = (a.w - s(20)).min(a.h - s(16)).min(s(520)); let g = Rect::new(a.x + (a.w - z) / 2, a.y + s(4), z, z); c.round(g, s(10), col::bg()); let p = s(10); let k = (z - p * 5) / 4; for i in 0..16 { let r = Rect::new(g.x + p + (k + p) * (i as i32 % 4), g.y + p + (k + p) * (i as i32 / 4), k, k); let v = self.v[i]; if v == 0 { c.round(r, s(7), col::panel()); continue } let n = v.trailing_zeros(); let (bg, fg) = if n <= 2 { (col::mix(col::paper(), col::acc(), n * 12), col::ink()) } else { ([0xff0f7c78, 0xff2a6f9e, 0xff4d5fb0, 0xff7a4fb0, 0xffa8479a, 0xffc2446e, 0xffd9542f, 0xffc96a12, 0xffb5850c][(n as usize - 3).min(8)], 0xffffffff) }; c.round(r, s(7), bg); let t = v.to_string(); let mut f = Font::new(SANS, k as f32 * 0.42).b(); let w = width(&t, f); if w > k as f32 * 0.82 { f.size *= k as f32 * 0.82 / w } middle(c, r, &t, f, fg) } }
}

// ------------------------------------------------------------ the window
enum G { Sol(Sol), Mines(Mines), Snake(Snake), Tiles(Tiles) }
#[derive(Clone, Copy, PartialEq)] enum Act { New, Undo, Level(usize), Again }
pub struct Game { i: usize, g: G, hits: Hits<Act> }
impl Game { pub fn new(i: usize) -> Game { let g = match i { 0 => G::Sol(Sol::new()), 1 => G::Mines(Mines::new(settings::num("mines_level").unwrap_or(0).clamp(0, 2) as usize)), 2 => G::Snake(Snake::new()), _ => G::Tiles(Tiles::new()) }; Game { i: i.min(3), g, hits: Hits::default() } }
    fn again(&mut self) { self.g = Game::new(self.i).g }
    fn undo(&mut self) { match &mut self.g { G::Sol(g) => if let Some(t) = g.undo.pop() { g.t = t; g.held = None }, G::Tiles(g) => if let Some((v, n)) = g.undo.take() { g.v = v; g.score = n; g.over = false }, _ => {} } }
}
impl App for Game {
    fn title(&self) -> String { LIST[self.i].0.into() }
    fn icon(&self) -> Icon { LIST[self.i].1 }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        self.hits.clear(); cx.cursor = Cursor::Arrow; c.fill(a, col::paper()); let top = Rect::new(a.x + s(16), a.y + s(12), a.w - s(32), s(34)); let body = Rect::new(a.x, a.y + s(58), a.w, a.h - s(62)); let mut x = top.x; let hits = &mut self.hits;
        let mut b = |c: &mut Canvas, t: &str, act: Act, on: bool| { let r = Rect::new(x, top.y, width(t, ui(14.0)) as i32 + s(28), top.h); button(c, cx, r, t, on); hits.add(r, act); x += r.w + s(8) };
        b(c, "New game", Act::New, false); if matches!(self.g, G::Sol(_) | G::Tiles(_)) { b(c, "Undo", Act::Undo, false) } if let G::Mines(m) = &self.g { for (i, l) in LEVELS.iter().enumerate() { b(c, l.0, Act::Level(i), m.lv == i) } } let left = x;
        let mut done: Option<String> = None; let note = match &mut self.g {
            G::Sol(g) => { g.draw(c, body, cx.mouse); if g.t.won() { done = Some(format!("You won in {} moves!", g.moves)) } format!("{} moves.  Drag cards, or double-click to send one up", g.moves) }
            G::Mines(g) => { g.draw(c, body, cx.mouse); if let Some((w, t)) = g.end { done = Some(if w { format!("Cleared in {t} seconds!") } else { "Boom!".into() }) } format!("{} left   {} s.  Right-click to flag", LEVELS[g.lv].3 as i64 - g.flag.iter().filter(|f| **f).count() as i64, g.secs()) }
            G::Snake(g) => { g.draw(c, body); if g.over { done = Some(format!("Game over. You ate {}.", g.score())) } if g.due.is_none() { "Press an arrow key to start".into() } else { format!("{}   Best {}", g.score(), settings::num("best_snake").unwrap_or(0).max(g.score())) } }
            G::Tiles(g) => { g.draw(c, body); if g.over { done = Some(format!("No moves left. {} points.", g.score)) } format!("{}   Best {}.  Arrow keys to slide", g.score, settings::num("best_tiles").unwrap_or(0)) } };
        let f = ui(14.0); let room = (top.x + top.w - left - s(10)).max(0); let w = width(&note, f).min(room as f32); c.text_fit((top.x + top.w) as f32 - w, mid(top, f), &note, f, col::soft(), room as f32);
        if let Some(t) = done { let f = ui(18.0).b(); let w = (width(&t, f) as i32).max(s(130)) + s(60); let r = Rect::new(a.x + (a.w - w) / 2, a.y + a.h - s(150), w, s(112)); c.boxed(r, s(12), s(1).max(1), col::line(), col::paper()); middle(c, Rect::new(r.x, r.y + s(12), r.w, s(32)), &t, f, col::ink()); let q = Rect::new(r.x + (r.w - s(120)) / 2, r.y + s(58), s(120), s(36)); button(c, cx, q, "Play again", true); self.hits.add(q, Act::Again) }
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        if let Event::Down { x, y, right: false, .. } = e { match self.hits.at(x, y) { Some(Act::New | Act::Again) => { self.again(); return true } Some(Act::Undo) => { self.undo(); return true } Some(Act::Level(i)) => { settings::put("mines_level", &i.to_string()); self.g = G::Mines(Mines::new(i)); return true } None => {} } }
        let hot = if let Event::Move { x, y, .. } = e { self.hits.hover(x, y) } else { false };
        if let Event::Key(k) = e { if k.code == key::ENTER { let over = match &self.g { G::Sol(g) => g.t.won(), G::Mines(g) => g.end.is_some(), G::Snake(g) => g.over, G::Tiles(g) => g.over }; if over { self.again(); return true } } if k.is('z') { self.undo(); return true }
            let c = k.ch.map(|c| c.to_ascii_lowercase()); let d = match k.code { key::LEFT => 0, key::RIGHT => 1, key::UP => 2, key::DOWN => 3, _ => match c { Some('a') => 0, Some('d') => 1, Some('w') => 2, Some('s') => 3, _ => 9 } }; if d < 4 { match &mut self.g { G::Snake(g) => { if g.over { return false } g.turn([(-1, 0), (1, 0), (0, -1), (0, 1)][d as usize]); return true } G::Tiles(g) => return g.go(d), _ => {} } } }
        let _ = cx; hot | match &mut self.g { G::Sol(g) => { let r = g.event(&e); if r && g.t.won() && !g.won { g.won = true } r } G::Mines(g) => matches!(e, Event::Tick) && g.t0.is_some() && g.end.is_none() || g.event(&e), G::Snake(g) => matches!(e, Event::Tick) && g.run(), G::Tiles(_) => false }
    }
}
#[cfg(test)]
mod tests { use super::*;
    #[test] fn games_tiles_join_once() { assert_eq!(Tiles::slide([2, 2, 2, 2]), ([4, 4, 0, 0], 8)); assert_eq!(Tiles::slide([0, 4, 0, 4]), ([8, 0, 0, 0], 8)); assert_eq!(Tiles::slide([2, 4, 2, 0]), ([2, 4, 2, 0], 0)) }
    #[test] fn games_mines_first_is_safe() { for _ in 0..200 { for lv in 0..3 { let mut m = Mines::new(lv); m.dig(0); assert!(m.open[0] && !m.mine[0] && m.count(0) == 0); assert_eq!(m.mine.iter().filter(|x| **x).count(), LEVELS[lv].3) } } }
    #[test] fn games_cards_are_never_lost() { let mut l = Luck::new(); for _ in 0..200 { let mut t = Table::deal(&mut l); for _ in 0..400 { let all = [Pile::Waste, Pile::Home(0), Pile::Home(1), Pile::Home(2), Pile::Home(3), Pile::Col(0), Pile::Col(1), Pile::Col(2), Pile::Col(3), Pile::Col(4), Pile::Col(5), Pile::Col(6)]; let (a, b) = (all[l.below(12)], all[1 + l.below(11)]); let at = if let Pile::Col(i) = a { l.below(t.col[i].len().max(1)) } else { 0 }; let v = t.lift(a, at); if a != b && t.fits(&v, b) { t.shift(a, v.len(), b) } else { t.draw() } let mut n: Vec<u8> = t.stock.iter().chain(&t.waste).chain(t.home.iter().flatten()).copied().chain(t.col.iter().flatten().map(|c| c.0)).collect(); n.sort(); assert_eq!(n, (0..52).collect::<Vec<u8>>()); assert!(t.col.iter().all(|c| c.last().map_or(true, |k| k.1))) } } }
    #[test] fn games_snake_cannot_turn_back() { let mut g = Snake::new(); g.turn((-1, 0)); assert!(g.next.is_empty()); g.turn((0, 1)); g.turn((-1, 0)); g.step(); g.step(); assert!(!g.over && g.dir == (-1, 0)) }
}
