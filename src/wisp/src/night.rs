//! Night light: warmer colours in the evening. The graphics driver does it for nothing where there is one; otherwise it's done
//! as pixels are sent to the screen. The full browser has a screen of its own, so it's told to do the same.
use crate::settings; use std::time::{Duration, Instant};
/// How warm, as a colour temperature. 6500 is ordinary daylight white, shown here as 0: nothing to do.
pub fn want() -> u32 { let k = match settings::num("night_level").unwrap_or(2) { 1 => 4600, 3 => 2700, _ => 3500 }; let h = crate::clock::local(crate::clock::now()).tm_hour; match settings::num("night").unwrap_or(0) { 1 => k, 2 if evening(h, settings::num("night_from").unwrap_or(20) as i32) => k, _ => 0 } }
/// From the chosen hour until seven in the morning.
fn evening(h: i32, from: i32) -> bool { h >= from || h < 7 }
/// What's left of green and blue at that warmth, out of 256. Red stays as it is.
pub fn mix(k: u32) -> (u32, u32) { if k == 0 { return (256, 256) } const T: [(u32, u32, u32); 7] = [(2000, 137, 14), (2700, 168, 87), (3400, 189, 128), (4000, 206, 160), (4600, 219, 187), (5500, 238, 222), (6500, 256, 256)]; let k = k.clamp(2000, 6500); let i = T.iter().position(|t| t.0 >= k).unwrap_or(6).max(1); let (a, b) = (T[i - 1], T[i]); let m = |x: u32, y: u32| x + (y - x) * (k - a.0) / (b.0 - a.0); (m(a.1, b.1), m(a.2, b.2)) }
pub fn tint(p: u32, m: (u32, u32)) -> u32 { p & 0xffff0000 | ((p >> 8 & 255) * m.0 >> 8) << 8 | (p & 255) * m.1 >> 8 }
/// Tells the full browser when the answer changes.
pub struct Tell(Option<u32>, Instant);
impl Tell { pub fn new() -> Tell { Tell(None, Instant::now()) } pub fn tick(&mut self) { let w = want(); if self.0 != Some(w) && self.1.elapsed() > Duration::from_secs(2) && crate::full::tell(&format!("night {w}")) { self.0 = Some(w) } } }
#[cfg(test)]
mod tests { use super::*; #[test] fn night_colours() { assert_eq!(mix(0), (256, 256)); assert_eq!(mix(6500), (256, 256)); assert_eq!(mix(2700), (168, 87)); let m = mix(3500); assert!(m.0 > 189 && m.0 < 206 && m.1 < m.0); assert_eq!(tint(0xffffffff, (256, 256)), 0xffffffff); assert_eq!(tint(0xff000000, (100, 50)), 0xff000000); assert_eq!(tint(0xffffffff, (128, 64)), 0xffff7f3f); assert!(evening(23, 20) && evening(3, 20) && !evening(12, 20) && evening(18, 18)) } }
