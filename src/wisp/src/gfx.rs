//! Drawing: a plain block of 32-bit pixels, rectangles, pictures and text.
//! Everything on screen goes through here; there is no GPU, X11 or Wayland underneath.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self { Rect { x, y, w, h } }
    pub fn has(&self, x: i32, y: i32) -> bool { x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn inter(&self, o: Rect) -> Rect {
        let x = self.x.max(o.x); let y = self.y.max(o.y);
        Rect { x, y, w: ((self.x + self.w).min(o.x + o.w) - x).max(0), h: ((self.y + self.h).min(o.y + o.h) - y).max(0) }
    }
    pub fn empty(&self) -> bool { self.w <= 0 || self.h <= 0 }
    pub fn inset(&self, d: i32) -> Rect { Rect::new(self.x + d, self.y + d, self.w - 2 * d, self.h - 2 * d) }
}

/// A decoded picture, 0xAARRGGBB (not premultiplied).
pub struct Image { pub w: usize, pub h: usize, pub px: Vec<u32>, pub opaque: bool, /** Natural size (SVGs are drawn larger than this for sharpness). */ pub nat: (f32, f32) }
impl Image {
    pub fn from_rgba(w: usize, h: usize, d: &[u8]) -> Image {
        let mut opaque = true;
        let px = d.chunks_exact(4).map(|p| { if p[3] != 255 { opaque = false } (p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32 }).collect();
        Image { w, h, px, opaque, nat: (w as f32, h as f32) }
    }
    /// Decode PNG/JPEG/GIF/WebP/BMP/ICO, shrinking anything huge so old machines don't run out of memory.
    pub fn decode(data: &[u8]) -> Option<Image> {
        let mut r = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
        let mut lim = image::Limits::default();
        lim.max_alloc = Some(192 << 20); lim.max_image_width = Some(12000); lim.max_image_height = Some(12000);
        r.limits(lim);
        let mut im = r.decode().ok()?;
        if im.width() > 2400 || im.height() > 2400 { im = im.thumbnail(2400, 2400) }
        let im = im.to_rgba8();
        Some(Image::from_rgba(im.width() as usize, im.height() as usize, im.as_raw()))
    }
    /// Quality downscale / upscale to an exact size (averages source pixels when shrinking).
    pub fn scaled(&self, w: usize, h: usize) -> Image {
        let (w, h) = (w.max(1), h.max(1));
        if w == self.w && h == self.h { return Image { w, h, px: self.px.clone(), opaque: self.opaque, nat: self.nat } }
        let mut b = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px { b.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]) }
        let src = image::RgbaImage::from_raw(self.w as u32, self.h as u32, b).unwrap();
        let im = if w < self.w && h < self.h { image::imageops::thumbnail(&src, w as u32, h as u32) }
                 else { image::imageops::resize(&src, w as u32, h as u32, image::imageops::FilterType::Triangle) };
        Image::from_rgba(w, h, im.as_raw())
    }
}

pub struct Canvas { pub w: i32, pub h: i32, pub px: Vec<u32>, pub clip: Rect }

#[inline(always)]
pub fn blend(bg: u32, fg: u32, a: u32) -> u32 {
    // a is 0..=255
    let a = a + (a >> 7);
    let rb = bg & 0xff00ff; let g = bg & 0x00ff00;
    let frb = fg & 0xff00ff; let fgc = fg & 0x00ff00;
    let rb = (rb.wrapping_mul(256 - a).wrapping_add(frb.wrapping_mul(a)) >> 8) & 0xff00ff;
    let g = (g.wrapping_mul(256 - a).wrapping_add(fgc.wrapping_mul(a)) >> 8) & 0x00ff00;
    rb | g
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self { Canvas { w, h, px: vec![0; (w * h) as usize], clip: Rect::new(0, 0, w, h) } }
    pub fn full(&self) -> Rect { Rect::new(0, 0, self.w, self.h) }
    /// Narrow the clip; returns the old one to put back afterwards.
    pub fn push_clip(&mut self, r: Rect) -> Rect { let o = self.clip; self.clip = o.inter(r); o }
    /// Fill; colour is 0xAARRGGBB.
    pub fn fill(&mut self, r: Rect, c: u32) {
        let r = r.inter(self.clip); let a = c >> 24;
        if r.empty() || a == 0 { return }
        for y in r.y..r.y + r.h {
            let o = (y * self.w + r.x) as usize;
            let row = &mut self.px[o..o + r.w as usize];
            if a == 255 { row.fill(c & 0xffffff) } else { for p in row { *p = blend(*p, c, a) } }
        }
    }
    #[inline]
    pub fn dot(&mut self, x: i32, y: i32, c: u32, cov: f32) {
        if !self.clip.has(x, y) || cov <= 0.0 { return }
        let i = (y * self.w + x) as usize;
        self.px[i] = blend(self.px[i], c, ((c >> 24) as f32 * cov.min(1.0)) as u32);
    }
    /// Filled rectangle with rounded, smoothed corners.
    pub fn round(&mut self, r: Rect, rad: i32, c: u32) {
        let rad = rad.min(r.w / 2).min(r.h / 2).max(0);
        if rad == 0 { return self.fill(r, c) }
        self.fill(Rect::new(r.x, r.y + rad, r.w, r.h - 2 * rad), c);
        self.fill(Rect::new(r.x + rad, r.y, r.w - 2 * rad, rad), c);
        self.fill(Rect::new(r.x + rad, r.y + r.h - rad, r.w - 2 * rad, rad), c);
        let rf = rad as f32;
        for j in 0..rad { for i in 0..rad {
            let dx = rf - i as f32 - 0.5; let dy = rf - j as f32 - 0.5;
            let cov = (rf - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 { continue }
            self.dot(r.x + i, r.y + j, c, cov); self.dot(r.x + r.w - 1 - i, r.y + j, c, cov);
            self.dot(r.x + i, r.y + r.h - 1 - j, c, cov); self.dot(r.x + r.w - 1 - i, r.y + r.h - 1 - j, c, cov);
        } }
    }
    /// Rounded box with a border: the border colour is painted first, the inside on top.
    pub fn boxed(&mut self, r: Rect, rad: i32, t: i32, border: u32, inside: u32) { self.round(r, rad, border); self.round(r.inset(t), rad - t, inside) }
    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, t: f32, c: u32) {
        let (dx, dy) = (x1 - x0, y1 - y0); let l2 = (dx * dx + dy * dy).max(0.0001);
        let pad = t / 2.0 + 1.0;
        let (ax, bx) = ((x0.min(x1) - pad) as i32, (x0.max(x1) + pad) as i32 + 1);
        let (ay, by) = ((y0.min(y1) - pad) as i32, (y0.max(y1) + pad) as i32 + 1);
        for y in ay..by { for x in ax..bx {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let u = (((px - x0) * dx + (py - y0) * dy) / l2).clamp(0.0, 1.0);
            let (ex, ey) = (px - x0 - u * dx, py - y0 - u * dy);
            let d = (ex * ex + ey * ey).sqrt();
            self.dot(x, y, c, t / 2.0 + 0.5 - d);
        } }
    }
    /// Draw a picture that is already the right size.
    pub fn blit(&mut self, im: &Image, x: i32, y: i32) {
        let r = Rect::new(x, y, im.w as i32, im.h as i32).inter(self.clip); if r.empty() { return }
        for yy in r.y..r.y + r.h {
            let d = (yy * self.w + r.x) as usize; let s = (yy - y) as usize * im.w + (r.x - x) as usize;
            let (dst, src) = (&mut self.px[d..d + r.w as usize], &im.px[s..s + r.w as usize]);
            if im.opaque { for (a, b) in dst.iter_mut().zip(src) { *a = b & 0xffffff } }
            else { for (a, b) in dst.iter_mut().zip(src) { *a = blend(*a, *b, b >> 24) } }
        }
    }
    pub fn text(&mut self, x: f32, base: f32, s: &str, f: Font, c: u32) -> f32 {
        let mut x = x;
        for ch in s.chars() { x += self.glyph(x, base, ch, f, c) }
        x
    }
    /// Draws one character with its baseline at `base`; returns how far to move on.
    pub fn glyph(&mut self, x: f32, base: f32, ch: char, f: Font, c: u32) -> f32 {
        if ch == ' ' || ch == '\u{a0}' { return advance(ch, f) }
        let xi = x.floor(); let sub = ((x - xi) * 4.0) as u8;
        let g = glyph(ch, f, sub);
        let (gx, gy) = (xi as i32 + g.x, base.round() as i32 + g.y);
        let r = Rect::new(gx, gy, g.w, g.h).inter(self.clip); if r.empty() { return g.adv }
        let al = c >> 24;
        for yy in r.y..r.y + r.h {
            let d = (yy * self.w + r.x) as usize; let s = ((yy - gy) * g.w + r.x - gx) as usize;
            for (p, &a) in self.px[d..d + r.w as usize].iter_mut().zip(&g.a[s..s + r.w as usize]) {
                if a == 0 { continue }
                let a = if al == 255 { a as u32 } else { a as u32 * al / 255 };
                *p = blend(*p, c, a);
            }
        }
        g.adv
    }
    /// Text cut off with "…" if wider than `max`.
    pub fn text_fit(&mut self, x: f32, base: f32, s: &str, f: Font, c: u32, max: f32) -> f32 {
        if width(s, f) <= max + 1.5 { return self.text(x, base, s, f, c) }
        let room = max - advance('…', f); let mut used = 0.0; let mut cut = 0;
        for (i, ch) in s.char_indices() { let a = advance(ch, f); if used + a > room { break } used += a; cut = i + ch.len_utf8() }
        let x = self.text(x, base, &s[..cut], f, c); self.text(x, base, "…", f, c)
    }
}

// ---------------------------------------------------------------- fonts

pub const SANS: u8 = 0; pub const SERIF: u8 = 1; pub const CALIBRI: u8 = 2; pub const CAMBRIA: u8 = 3; pub const MONO: u8 = 4;
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Font { pub face: u8, pub bold: bool, pub italic: bool, pub size: f32 }
impl Font {
    pub const fn new(face: u8, size: f32) -> Font { Font { face, bold: false, italic: false, size } }
    pub const fn b(mut self) -> Font { self.bold = true; self }
}

macro_rules! f { ($n:literal) => { include_bytes!(concat!("../fonts/", $n, ".ttf")) as &[u8] } }
static DATA: [&[u8]; 21] = [
    f!("LiberationSans-Regular"), f!("LiberationSans-Bold"), f!("LiberationSans-Italic"), f!("LiberationSans-BoldItalic"),
    f!("LiberationSerif-Regular"), f!("LiberationSerif-Bold"), f!("LiberationSerif-Italic"), f!("LiberationSerif-BoldItalic"),
    f!("Carlito-Regular"), f!("Carlito-Bold"), f!("Carlito-Italic"), f!("Carlito-BoldItalic"),
    f!("Caladea-Regular"), f!("Caladea-Bold"), f!("Caladea-Italic"), f!("Caladea-BoldItalic"),
    f!("LiberationMono-Regular"), f!("LiberationMono-Bold"), f!("LiberationMono-Regular"), f!("LiberationMono-Bold"),
    f!("DejaVuSans"),
];
const FALLBACK: usize = 20;

pub struct Glyph { x: i32, y: i32, w: i32, h: i32, adv: f32, a: Vec<u8> }
struct Fonts {
    faces: Vec<Option<ttf_parser::Face<'static>>>,
    glyphs: HashMap<(u8, u16, char, u8), Rc<Glyph>>,
    adv: HashMap<(u8, char), f32>, // advance per 1px of font size
}
thread_local!(static FONTS: RefCell<Fonts> = RefCell::new(Fonts { faces: (0..21).map(|_| None).collect(), glyphs: HashMap::new(), adv: HashMap::new() }));

fn fid(f: Font) -> u8 { f.face * 4 + f.bold as u8 + 2 * f.italic as u8 }
impl Fonts {
    fn face(&mut self, i: usize) -> &ttf_parser::Face<'static> { self.faces[i].get_or_insert_with(|| ttf_parser::Face::parse(DATA[i], 0).unwrap()) }
    fn find(&mut self, id: u8, ch: char) -> (usize, ttf_parser::GlyphId) {
        if let Some(g) = self.face(id as usize).glyph_index(ch) { return (id as usize, g) }
        if let Some(g) = self.face(FALLBACK).glyph_index(ch) { return (FALLBACK, g) }
        (FALLBACK, self.face(FALLBACK).glyph_index('□').unwrap_or_default())
    }
    fn advance(&mut self, id: u8, ch: char) -> f32 {
        if let Some(a) = self.adv.get(&(id, ch)) { return *a }
        let c = ch as u32;
        let a = if (0x200b..=0x200f).contains(&c) || (0x2028..=0x202e).contains(&c) || (0xfe00..=0xfe0f).contains(&c) || c == 0xfeff || (c < 32) || c == 0xad { 0.0 } else {
            let (fi, g) = self.find(id, ch); let face = self.face(fi);
            face.glyph_hor_advance(g).unwrap_or(0) as f32 / face.units_per_em() as f32 };
        self.adv.insert((id, ch), a); a
    }
}
pub fn advance(ch: char, f: Font) -> f32 { FONTS.with(|t| t.borrow_mut().advance(fid(f), ch)) * f.size }
pub fn width(s: &str, f: Font) -> f32 { FONTS.with(|t| { let mut t = t.borrow_mut(); let id = fid(f); s.chars().map(|c| t.advance(id, c)).sum::<f32>() }) * f.size }
/// The outline of a character in font units; returns the scale to pixels and how far it leans.
pub fn outline(ch: char, f: Font, o: &mut dyn ttf_parser::OutlineBuilder) -> (f32, f32) { FONTS.with(|t| { let mut t = t.borrow_mut(); let (fi, g) = t.find(fid(f), ch); let face = t.face(fi); face.outline_glyph(g, o); (f.size / face.units_per_em() as f32, if f.italic && (f.face == MONO || fi == FALLBACK) { 0.2 } else { 0.0 }) }) }
/// (ascent, descent) in pixels, both positive.
pub fn metrics(f: Font) -> (f32, f32) {
    FONTS.with(|t| { let mut t = t.borrow_mut(); let face = t.face(fid(f) as usize); let u = face.units_per_em() as f32; (face.ascender() as f32 / u * f.size, -face.descender() as f32 / u * f.size) })
}

/// Extra gap the font asks for between lines.
pub fn line_gap(f: Font) -> f32 { FONTS.with(|t| { let mut t = t.borrow_mut(); let face = t.face(fid(f) as usize); face.line_gap().max(0) as f32 / face.units_per_em() as f32 * f.size }) }

struct Pen { r: ab_glyph_rasterizer::Rasterizer, s: f32, ox: f32, oy: f32, sk: f32, start: (f32, f32), at: (f32, f32) }
impl Pen { fn p(&self, x: f32, y: f32) -> (f32, f32) { ((x + y * self.sk) * self.s + self.ox, self.oy - y * self.s) } }
fn pt(p: (f32, f32)) -> ab_glyph_rasterizer::Point { ab_glyph_rasterizer::point(p.0, p.1) }
impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) { self.start = self.p(x, y); self.at = self.start }
    fn line_to(&mut self, x: f32, y: f32) { let p = self.p(x, y); self.r.draw_line(pt(self.at), pt(p)); self.at = p }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) { let (q, p) = (self.p(a, b), self.p(x, y)); self.r.draw_quad(pt(self.at), pt(q), pt(p)); self.at = p }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) { let (q, r, p) = (self.p(a, b), self.p(c, d), self.p(x, y)); self.r.draw_cubic(pt(self.at), pt(q), pt(r), pt(p)); self.at = p }
    fn close(&mut self) { self.r.draw_line(pt(self.at), pt(self.start)); self.at = self.start }
}
fn glyph(ch: char, f: Font, sub: u8) -> Rc<Glyph> {
    FONTS.with(|t| {
        let mut t = t.borrow_mut(); let id = fid(f); let key = (id, (f.size * 8.0).min(65000.0) as u16, ch, sub);
        if let Some(g) = t.glyphs.get(&key) { return g.clone() }
        if t.glyphs.len() > 8000 { t.glyphs.clear() }
        let adv = t.advance(id, ch) * f.size;
        let mut out = Glyph { x: 0, y: 0, w: 0, h: 0, adv, a: vec![] };
        if adv > 0.0 || ch as u32 > 0x2ff {
            let (fi, g) = t.find(id, ch); let face = t.face(fi); let s = f.size / face.units_per_em() as f32;
            if let Some(b) = face.glyph_bounding_box(g) {
                let sk = if f.italic && (f.face == MONO || fi == FALLBACK) { 0.2 } else { 0.0 };
                let dx = sub as f32 / 4.0 + 0.125;
                let x0 = ((b.x_min as f32 + b.y_min as f32 * sk) * s + dx).floor() as i32 - 1; let x1 = ((b.x_max as f32 + b.y_max as f32 * sk) * s + dx).ceil() as i32 + 1;
                let y0 = (-b.y_max as f32 * s).floor() as i32 - 1; let y1 = (-b.y_min as f32 * s).ceil() as i32 + 1;
                let (w, h) = (x1 - x0, y1 - y0);
                if w > 0 && h > 0 && w < 2000 && h < 2000 {
                    let mut p = Pen { r: ab_glyph_rasterizer::Rasterizer::new(w as usize, h as usize), s, ox: dx - x0 as f32, oy: -y0 as f32, sk, start: (0.0, 0.0), at: (0.0, 0.0) };
                    face.outline_glyph(g, &mut p);
                    let mut a = vec![0u8; (w * h) as usize];
                    // A slight contrast lift keeps small dark text crisp on white.
                    p.r.for_each_pixel(|i, v| a[i] = (v.clamp(0.0, 1.0).powf(0.82) * 255.0) as u8);
                    out = Glyph { x: x0, y: y0, w, h, adv, a };
                }
            }
        }
        let g = Rc::new(out); t.glyphs.insert(key, g.clone()); g
    })
}
