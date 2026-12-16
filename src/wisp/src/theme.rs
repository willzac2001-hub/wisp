//! Themes: every colour the interface uses, and the wallpaper behind the home screen.
use crate::gfx::{Canvas, Image, Rect};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub struct Theme { pub name: &'static str, pub ink: u32, pub soft: u32, pub faint: u32, pub paper: u32, pub bg: u32, pub panel: u32, pub line: u32, pub hover: u32, pub acc: u32, pub acc_soft: u32, pub on_acc: u32, pub bar: u32, pub bar_hi: u32, pub bar_hov: u32, pub bar_txt: u32, pub bar_acc: u32, pub desk: u32, pub sel: u32, pub bad: u32,
    /** sky top, sky bottom, then hills from far to near */ pub sky: [u32; 5], /** sun or moon */ pub orb: u32 }
pub static THEMES: [Theme; 6] = [
    Theme { name: "Mist", ink: 0xff1b2a30, soft: 0xff5d6f76, faint: 0xff93a2a7, paper: 0xffffffff, bg: 0xffe9eeee, panel: 0xfff6f8f8, line: 0xffcfd8d9, hover: 0xffe3ebeb, acc: 0xff0b6e75, acc_soft: 0xffcfe6e6, on_acc: 0xffffffff, bar: 0xff15272e, bar_hi: 0xff2a424b, bar_hov: 0xff20363e, bar_txt: 0xffdfe9ea, bar_acc: 0xff8fd6c8, desk: 0xffd6dddd, sel: 0x554aa3c9, bad: 0xffa8322a, sky: [0xffe6eeed, 0xffd9e5e4, 0xffcadbda, 0xffb6cdcc, 0xff9dbbbb], orb: 0xfff8fbfa },
    Theme { name: "Harbour", ink: 0xff16223a, soft: 0xff53627d, faint: 0xff8e9ab0, paper: 0xffffffff, bg: 0xffe6ebf4, panel: 0xfff4f6fb, line: 0xffc8d1e0, hover: 0xffdde5f2, acc: 0xff2453b3, acc_soft: 0xffcfdcf6, on_acc: 0xffffffff, bar: 0xff14203c, bar_hi: 0xff2b3d66, bar_hov: 0xff1f2e51, bar_txt: 0xffdde5f5, bar_acc: 0xffffc36b, desk: 0xffd1d9e6, sel: 0x554a86d9, bad: 0xffb0303a, sky: [0xffbcd2f2, 0xffffe3c4, 0xffa9bbdb, 0xff7d95c0, 0xff53699a], orb: 0xfffff3d6 },
    Theme { name: "Midnight", ink: 0xffe3ebee, soft: 0xffa0b1b9, faint: 0xff6d818a, paper: 0xff18252c, bg: 0xff111b21, panel: 0xff1d2c34, line: 0xff34474f, hover: 0xff263840, acc: 0xff4fc3b8, acc_soft: 0xff1f4a4b, on_acc: 0xff08201f, bar: 0xff0a1216, bar_hi: 0xff25363e, bar_hov: 0xff182429, bar_txt: 0xffd5e0e3, bar_acc: 0xff4fc3b8, desk: 0xff0c1418, sel: 0x664fa3c9, bad: 0xffff8d7e, sky: [0xff0b141b, 0xff173039, 0xff14262d, 0xff101d23, 0xff0b1519], orb: 0xffd9e8e6 },
    Theme { name: "Ember", ink: 0xfff3e7dc, soft: 0xffc0a895, faint: 0xff8a7363, paper: 0xff2a1f1a, bg: 0xff1f1612, panel: 0xff33261f, line: 0xff514036, hover: 0xff3f3027, acc: 0xffff9a52, acc_soft: 0xff5e3a22, on_acc: 0xff2a1405, bar: 0xff150e0b, bar_hi: 0xff3b2a21, bar_hov: 0xff281c16, bar_txt: 0xffeedfd3, bar_acc: 0xffffa869, desk: 0xff17100d, sel: 0x66d98a4a, bad: 0xffff8a7a, sky: [0xff2b1620, 0xffb4532f, 0xff6d2f2a, 0xff44201f, 0xff241311], orb: 0xffffc27a },
    Theme { name: "Dusk", ink: 0xffece6f6, soft: 0xffb1a5c8, faint: 0xff7d7196, paper: 0xff251f36, bg: 0xff1a1528, panel: 0xff2e2742, line: 0xff483f61, hover: 0xff3a3152, acc: 0xffd79bf0, acc_soft: 0xff4c3766, on_acc: 0xff26102f, bar: 0xff120e1d, bar_hi: 0xff352c4c, bar_hov: 0xff231c34, bar_txt: 0xffe3dcf0, bar_acc: 0xfff2a7c3, desk: 0xff130f1e, sel: 0x668f6fd0, bad: 0xffff8fa0, sky: [0xff1c1738, 0xff9a5a8c, 0xff5a3f78, 0xff3a2b57, 0xff1f1836], orb: 0xfffbe3d6 },
    Theme { name: "Phosphor", ink: 0xff8dffa4, soft: 0xff5cc474, faint: 0xff3b844c, paper: 0xff050a06, bg: 0xff020403, panel: 0xff0a140c, line: 0xff1f4a29, hover: 0xff12261a, acc: 0xff6dff8c, acc_soft: 0xff17401f, on_acc: 0xff021005, bar: 0xff000000, bar_hi: 0xff15341c, bar_hov: 0xff0c1f11, bar_txt: 0xff8dffa4, bar_acc: 0xff6dff8c, desk: 0xff010201, sel: 0x6635a050, bad: 0xffffb454, sky: [0xff000000, 0xff04110a, 0xff06200e, 0xff041509, 0xff020a04], orb: 0xff1f7a35 },
];
static NOW: AtomicUsize = AtomicUsize::new(0);
pub fn index() -> usize { NOW.load(Relaxed) }
pub fn choose(i: usize) { NOW.store(i % THEMES.len(), Relaxed) }
pub fn dark() -> bool { t().paper >> 8 & 255 < 100 }
pub fn find(n: &str) -> Option<usize> { THEMES.iter().position(|t| t.name.eq_ignore_ascii_case(n.trim())) }
fn t() -> &'static Theme { &THEMES[index()] }
macro_rules! g { ($($f:ident)*) => { $(pub fn $f() -> u32 { t().$f })* } }
g!(ink soft faint paper bg panel line hover acc acc_soft on_acc bar bar_hi bar_hov bar_txt bar_acc desk sel bad);
/// Blend `pc` percent of b into a.
pub fn mix(a: u32, b: u32, pc: u32) -> u32 { let f = |s: u32| ((a >> s & 255) * (100 - pc) + (b >> s & 255) * pc) / 100 << s; 0xff000000 | f(16) | f(8) | f(0) }

/// The home screen picture: layered hills under a sun or moon, drawn once and kept.
pub fn wallpaper(w: i32, h: i32, t: &Theme) -> Image {
    let mut c = Canvas::new(w, h); let (wf, hf) = (w as f32, h as f32);
    for y in 0..h { let k = (y as f32 / (hf * 0.8)).min(1.0); let p = (k * 1000.0) as u32; let m = |s: u32| ((t.sky[0] >> s & 255) * (1000 - p) + (t.sky[1] >> s & 255) * p) / 1000 << s; c.fill(Rect::new(0, y, w, 1), 0xff000000 | m(16) | m(8) | m(0)) }
    let r = (hf * 0.07) as i32; let (ox, oy) = ((wf * 0.84) as i32, (hf * 0.2) as i32);
    for i in (1..5).rev() { let q = r + r * i / 3; c.round(Rect::new(ox - q, oy - q, 2 * q, 2 * q), q, 0x0c000000 | t.orb & 0xffffff) } c.round(Rect::new(ox - r, oy - r, 2 * r, 2 * r), r, t.orb);
    for (n, col) in t.sky[2..].iter().enumerate() { let f = n as f32; for x in 0..w { let u = x as f32 / hf; let y = hf * (0.70 + 0.10 * f) + hf * 0.055 * (u * (2.1 + f * 0.7) + f * 2.4 + 0.6).sin() + hf * 0.022 * (u * (5.3 + f) + f * 1.7).sin(); let yi = y as i32; c.dot(x, yi, *col, 1.0 - y.fract()); c.fill(Rect::new(x, yi + 1, 1, h - yi - 1), *col) } }
    for p in &mut c.px { *p |= 0xff000000 }
    Image { w: w as usize, h: h as usize, px: c.px, opaque: true, nat: (wf, hf) }
}
