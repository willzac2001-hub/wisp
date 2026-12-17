//! What a window looks like while it's being dragged: a picture of it, hung on springs, so it stretches and wobbles like jelly.
//! Dragging only moves this picture, so it's quick even when what's inside takes a while to draw.
use crate::gfx::{Canvas, Rect}; use std::time::Instant;
/// Sixteen points in a 4 by 4 grid, each tied to its neighbours. The one nearest the mouse is held.
pub struct Mesh { w: f32, h: f32, p: [(f32, f32); 16], v: [(f32, f32); 16], held: usize }
const PULL: f32 = 380.0; const DRAG: f32 = 9.5;
impl Mesh {
    pub fn new(r: Rect, grab: (i32, i32)) -> Mesh { let (w, h) = (r.w as f32, r.h as f32); let mut m = Mesh { w, h, p: [(0.0, 0.0); 16], v: [(0.0, 0.0); 16], held: 0 }; for i in 0..16 { let o = m.rest(i); m.p[i] = (r.x as f32 + o.0, r.y as f32 + o.1) } let g = (grab.0 as f32, grab.1 as f32); m.held = (0..16).min_by(|a, b| { let d = |i: usize| (m.p[i].0 - g.0).hypot(m.p[i].1 - g.1); d(*a).total_cmp(&d(*b)) }).unwrap(); m }
    fn rest(&self, i: usize) -> (f32, f32) { (self.w * (i % 4) as f32 / 3.0, self.h * (i / 4) as f32 / 3.0) }
    /// Move on by some seconds, with the window's corner meant to be at `at`. False once it has stopped moving.
    pub fn step(&mut self, dt: f32, at: (i32, i32)) -> bool {
        let n = (dt.clamp(0.0, 0.1) / 0.004).ceil().max(1.0) as usize; let d = dt.clamp(0.0, 0.1) / n as f32; let at = (at.0 as f32, at.1 as f32); let rest: Vec<(f32, f32)> = (0..16).map(|i| self.rest(i)).collect(); let k = self.held;
        for _ in 0..n { let mut f = [(0.0f32, 0.0f32); 16]; for i in 0..16 { for j in [if i % 4 < 3 { i + 1 } else { 99 }, if i < 12 { i + 4 } else { 99 }] { if j == 99 { continue } let e = (self.p[j].0 - self.p[i].0 - (rest[j].0 - rest[i].0), self.p[j].1 - self.p[i].1 - (rest[j].1 - rest[i].1)); f[i].0 += e.0 * PULL; f[i].1 += e.1 * PULL; f[j].0 -= e.0 * PULL; f[j].1 -= e.1 * PULL } }
            for i in 0..16 { if i == k { self.p[i] = (at.0 + rest[i].0, at.1 + rest[i].1); self.v[i] = (0.0, 0.0); continue } let v = &mut self.v[i]; v.0 += (f[i].0 - v.0 * DRAG) * d; v.1 += (f[i].1 - v.1 * DRAG) * d; self.p[i].0 += v.0 * d; self.p[i].1 += v.1 * d } }
        (0..16).any(|i| self.v[i].0.abs() + self.v[i].1.abs() > 12.0 || (self.p[i].0 - at.0 - rest[i].0).abs() + (self.p[i].1 - at.1 - rest[i].1).abs() > 1.5) }
    /// Where a place in the window, from 0 to 1 each way, is now: a smooth curve through the points.
    pub fn at(&self, u: f32, v: f32) -> (f32, f32) { let b = |t: f32| { let s = 1.0 - t; [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t] }; let (a, c) = (b(u), b(v)); let mut o = (0.0, 0.0); for y in 0..4 { for x in 0..4 { let k = a[x] * c[y]; let p = self.p[y * 4 + x]; o.0 += p.0 * k; o.1 += p.1 * k } } o }
    /// Draw the picture stretched over it.
    pub fn draw(&self, c: &mut Canvas, px: &[u32], w: i32, h: i32) { const N: usize = 18; let g: Vec<(f32, f32)> = (0..=N).flat_map(|y| (0..=N).map(move |x| (x, y))).map(|(x, y)| self.at(x as f32 / N as f32, y as f32 / N as f32)).collect(); let t = |x: usize, y: usize| (x as f32 * w as f32 / N as f32, y as f32 * h as f32 / N as f32);
        for y in 0..N { for x in 0..N { let q = |dx: usize, dy: usize| (g[(y + dy) * (N + 1) + x + dx], t(x + dx, y + dy)); tri(c, px, w, h, [q(0, 0), q(1, 0), q(1, 1)]); tri(c, px, w, h, [q(0, 0), q(1, 1), q(0, 1)]) } } }
}
type V = ((f32, f32), (f32, f32));
/// One three-cornered piece of the picture.
fn tri(c: &mut Canvas, px: &[u32], w: i32, h: i32, v: [V; 3]) {
    let (a, b, d) = (v[0].0, v[1].0, v[2].0); let area = (b.0 - a.0) * (d.1 - a.1) - (d.0 - a.0) * (b.1 - a.1); if area.abs() < 0.01 { return } let lim = c.clip; let y0 = (a.1.min(b.1).min(d.1).floor() as i32).max(lim.y); let y1 = (a.1.max(b.1).max(d.1).ceil() as i32).min(lim.y + lim.h - 1);
    let (ux, uy) = (((v[1].1 .0 - v[0].1 .0) * (d.1 - a.1) - (v[2].1 .0 - v[0].1 .0) * (b.1 - a.1)) / area, ((v[2].1 .0 - v[0].1 .0) * (b.0 - a.0) - (v[1].1 .0 - v[0].1 .0) * (d.0 - a.0)) / area); let (vx, vy) = (((v[1].1 .1 - v[0].1 .1) * (d.1 - a.1) - (v[2].1 .1 - v[0].1 .1) * (b.1 - a.1)) / area, ((v[2].1 .1 - v[0].1 .1) * (b.0 - a.0) - (v[1].1 .1 - v[0].1 .1) * (d.0 - a.0)) / area);
    for y in y0..=y1 { let f = y as f32 + 0.5; let (mut lo, mut hi) = (f32::MAX, f32::MIN); for (p, q) in [(a, b), (b, d), (d, a)] { let (s, e) = if p.1 <= q.1 { (p, q) } else { (q, p) }; if f < s.1 || f > e.1 || e.1 - s.1 < 1e-4 { continue } let x = s.0 + (e.0 - s.0) * (f - s.1) / (e.1 - s.1); lo = lo.min(x); hi = hi.max(x) } if lo > hi { continue }
        // a hair wider each side, so there are no gaps between pieces
        let x0 = ((lo - 0.5 - 0.02).ceil() as i32).max(lim.x); let x1 = ((hi - 0.5 + 0.02).floor() as i32).min(lim.x + lim.w - 1); if x0 > x1 { continue } let fx = x0 as f32 + 0.5 - a.0; let (mut u, mut t) = (v[0].1 .0 + fx * ux + (f - a.1) * uy, v[0].1 .1 + fx * vx + (f - a.1) * vy); let row = (y * c.w) as usize; for o in &mut c.px[row + x0 as usize..=row + x1 as usize] { let (i, j) = ((u as i32).clamp(0, w - 1), (t as i32).clamp(0, h - 1)); *o = px[(j * w + i) as usize]; u += ux; t += vx } } }
/// Everything needed while a window is dragged: the rest of the screen, the window, and its springs.
pub struct Ghost { pub back: Vec<u32>, pub px: Vec<u32>, pub w: i32, pub h: i32, pub mesh: Option<Mesh>, pub at: (i32, i32), pub free: bool, last: Instant, slow: (u32, f32) }
impl Ghost {
    pub fn new(back: Vec<u32>, px: Vec<u32>, r: Rect, grab: (i32, i32), jelly: bool) -> Ghost { Ghost { back, px, w: r.w, h: r.h, mesh: if jelly { Some(Mesh::new(r, grab)) } else { None }, at: (r.x, r.y), free: false, last: Instant::now(), slow: (0, 0.0) } }
    /// False when it's been let go and has settled.
    pub fn tick(&mut self) -> bool { let d = self.last.elapsed().as_secs_f32(); self.last = Instant::now(); self.slow = (self.slow.0 + 1, self.slow.1 + d.min(0.2)); let moving = self.mesh.as_mut().map_or(false, |m| m.step(d, self.at)); moving || !self.free }
    /// This PC can't keep up, so it's better without the wobble.
    pub fn struggling(&self) -> bool { self.slow.0 >= 12 && self.slow.1 / self.slow.0 as f32 > 0.06 }
    pub fn draw(&self, c: &mut Canvas, lim: Rect) { c.px.copy_from_slice(&self.back); let old = c.push_clip(lim); match &self.mesh { Some(m) => m.draw(c, &self.px, self.w, self.h), None => { let v = Rect::new(self.at.0, self.at.1, self.w, self.h).inter(c.clip); for y in v.y..v.y + v.h { let s = ((y - self.at.1) * self.w + v.x - self.at.0) as usize; let d = (y * c.w + v.x) as usize; let n = v.w.max(0) as usize; c.px[d..d + n].copy_from_slice(&self.px[s..s + n]) } } } c.clip = old }
}
#[cfg(test)]
mod tests { use super::*;
    #[test] fn wobble_settles() { let mut m = Mesh::new(Rect::new(10, 20, 300, 200), (20, 25)); assert_eq!(m.held, 0); assert!(!m.step(0.016, (10, 20))); let mut t = 0; while m.step(0.016, (110, 60)) { t += 1; assert!(t < 400, "never settles") } assert!(t > 10, "{t}"); let p = m.at(1.0, 1.0); assert!((p.0 - 410.0).abs() < 2.0 && (p.1 - 260.0).abs() < 2.0, "{p:?}"); for _ in 0..50 { m.step(5.0, (900, 0)); } assert!(m.at(0.5, 0.5).0.is_finite()) }
    #[test] fn wobble_at_rest_is_the_same_picture() { let (w, h) = (97, 61); let px: Vec<u32> = (0..w * h).map(|i| 0xff000000 | i as u32).collect(); let mut c = Canvas::new(200, 150); c.fill(c.full(), 0xff123456); let r = Rect::new(31, 17, w, h); Mesh::new(r, (31, 17)).draw(&mut c, &px, w, h); let mut off = 0; for y in 0..150 { for x in 0..200 { let p = c.px[(y * 200 + x) as usize]; if r.has(x, y) { let want = px[((y - 17) * w + x - 31) as usize]; if p & 0xffffff != want & 0xffffff { off += 1 } assert_ne!(p & 0xffffff, 0x123456, "hole at {x},{y}") } else { assert_eq!(p & 0xffffff, 0x123456, "spill at {x},{y}") } } } assert!(off < 60, "{off} dots out of place") }
}
