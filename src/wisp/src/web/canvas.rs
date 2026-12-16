//! The 2D drawing surface behind <canvas>, so games and charts work. Drawn in memory by tiny-skia.
use crate::gfx::{self, Font, Image};
use std::rc::Rc;
use tiny_skia::*;

#[derive(Clone)]
enum Ink { Plain(u32), Line([f32; 4], Vec<(f32, u32)>), Round([f32; 6], Vec<(f32, u32)>) }
#[derive(Clone)]
struct State { fill: Ink, stroke: Ink, width: f32, cap: LineCap, join: LineJoin, miter: f32, dash: Vec<f32>, dash_at: f32, alpha: f32, tf: Transform, font: Font, align: u8, base: u8, clip: Option<Rc<Mask>>, mix: BlendMode, smooth: bool }
pub struct Surface { pm: Pixmap, st: State, stack: Vec<State>, path: PathBuilder, at: Option<(f32, f32)>, pub changed: bool, /** holds another site's picture, so the page may not read it back */ pub foreign: bool }

fn rgba(c: u32, a: f32) -> Color { Color::from_rgba8((c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8).apply(a) }
trait Fade { fn apply(self, a: f32) -> Self; }
impl Fade for Color { fn apply(mut self, a: f32) -> Color { self.set_alpha(self.alpha() * a.clamp(0.0, 1.0)); self } }
fn pixmap(w: f64, h: f64) -> Pixmap { let f = |v: f64| if v.is_finite() { v.clamp(1.0, 4096.0) as u32 } else { 1 }; Pixmap::new(f(w), f(h)).unwrap() }
/// "300 12px/1.5 Arial, sans-serif"
fn font(s: &str) -> Font {
    let l = s.to_lowercase(); let mut f = Font::new(gfx::SANS, 10.0);
    for w in l.split([' ', '/']) { for (u, k) in [("px", 1.0), ("pt", 4.0 / 3.0), ("rem", 16.0), ("em", 16.0)] { if let Some(n) = w.strip_suffix(u).and_then(|n| n.parse::<f32>().ok()) { f.size = n * k; break } } if w == "bold" || w == "bolder" || w.parse::<u32>().map_or(false, |n| (600..=900).contains(&n)) { f.bold = true } if w == "italic" || w == "oblique" { f.italic = true } }
    if l.contains("mono") || l.contains("courier") || l.contains("consolas") { f.face = gfx::MONO } else if l.contains("georgia") || l.contains("times") || l.contains("serif") && !l.contains("sans") { f.face = gfx::SERIF }
    f.size = f.size.clamp(1.0, 600.0); f
}
/// Turns font outlines into a path, through the current transform.
struct Pen<'a> { b: &'a mut PathBuilder, segs: Vec<(u8, [f32; 6])> }
impl ttf_parser::OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) { self.segs.push((0, [x, y, 0., 0., 0., 0.])) }
    fn line_to(&mut self, x: f32, y: f32) { self.segs.push((1, [x, y, 0., 0., 0., 0.])) }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) { self.segs.push((2, [a, b, x, y, 0., 0.])) }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) { self.segs.push((3, [a, b, c, d, x, y])) }
    fn close(&mut self) { self.segs.push((4, [0.; 6])) }
}
impl Pen<'_> { fn done(self, f: impl Fn(f32, f32) -> (f32, f32)) { for (k, p) in self.segs { let (a, b) = (f(p[0], p[1]), f(p[2], p[3])); match k { 0 => self.b.move_to(a.0, a.1), 1 => self.b.line_to(a.0, a.1), 2 => self.b.quad_to(a.0, a.1, b.0, b.1), 3 => { let c = f(p[4], p[5]); self.b.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1) } _ => self.b.close() } } } }

impl Surface {
    pub fn new(w: f64, h: f64) -> Surface {
        let black = Ink::Plain(0xff000000);
        Surface { pm: pixmap(w, h), st: State { fill: black.clone(), stroke: black, width: 1.0, cap: LineCap::Butt, join: LineJoin::Miter, miter: 10.0, dash: vec![], dash_at: 0.0, alpha: 1.0, tf: Transform::identity(), font: Font::new(gfx::SANS, 10.0), align: 0, base: 0, clip: None, mix: BlendMode::SourceOver, smooth: true }, stack: vec![], path: PathBuilder::new(), at: None, changed: true, foreign: false }
    }
    pub fn size(&self) -> (u32, u32) { (self.pm.width(), self.pm.height()) }
    /// The surface as a picture the page can show.
    pub fn image(&self) -> Image {
        let mut opaque = true; let px = self.pm.pixels().iter().map(|p| { let a = p.alpha(); if a == 255 { 0xff000000 | (p.red() as u32) << 16 | (p.green() as u32) << 8 | p.blue() as u32 } else { opaque = false; let c = p.demultiply(); (a as u32) << 24 | (c.red() as u32) << 16 | (c.green() as u32) << 8 | c.blue() as u32 } }).collect();
        let (w, h) = self.size(); Image { w: w as usize, h: h as usize, px, opaque, nat: (w as f32, h as f32) }
    }
    pub fn png(&self) -> Vec<u8> { let mut o = std::io::Cursor::new(vec![]); let (w, h) = self.size(); let d: Vec<u8> = self.pm.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect(); let _ = image::write_buffer_with_format(&mut o, &d, w, h, image::ColorType::Rgba8, image::ImageFormat::Png); o.into_inner() }
    pub fn read(&self, x: i32, y: i32, w: i32, h: i32) -> Vec<u8> { let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32); let mut o = vec![0u8; (w * h * 4) as usize]; for j in 0..h { for i in 0..w { let (a, b) = (x + i, y + j); if a >= 0 && b >= 0 && a < pw && b < ph { let c = self.pm.pixels()[(b * pw + a) as usize].demultiply(); let k = ((j * w + i) * 4) as usize; o[k..k + 4].copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]) } } } o }
    pub fn write(&mut self, d: &[u8], w: i32, x: i32, y: i32) { if w < 1 { return } let (pw, ph) = (self.pm.width() as i32, self.pm.height() as i32); for (n, p) in d.chunks_exact(4).enumerate() { let (a, b) = (x + n as i32 % w, y + n as i32 / w); if a >= 0 && b >= 0 && a < pw && b < ph { self.pm.pixels_mut()[(b * pw + a) as usize] = ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply() } } self.changed = true }

    fn pt(&self, x: f32, y: f32) -> (f32, f32) { let t = &self.st.tf; (x * t.sx + y * t.kx + t.tx, x * t.ky + y * t.sy + t.ty) }
    fn scale(&self) -> f32 { let t = &self.st.tf; (t.sx * t.sy - t.kx * t.ky).abs().sqrt() }
    fn line(&mut self, x: f32, y: f32) { if self.at.is_none() { return self.go(x, y) } let p = self.pt(x, y); self.path.line_to(p.0, p.1); self.at = Some((x, y)) }
    fn go(&mut self, x: f32, y: f32) { let p = self.pt(x, y); self.path.move_to(p.0, p.1); self.at = Some((x, y)) }
    fn cubic(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) { if self.at.is_none() { self.go(a, b) } let (p, q, r) = (self.pt(a, b), self.pt(c, d), self.pt(x, y)); self.path.cubic_to(p.0, p.1, q.0, q.1, r.0, r.1); self.at = Some((x, y)) }
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32) { self.go(x, y); self.line(x + w, y); self.line(x + w, y + h); self.line(x, y + h); self.path.close(); self.at = Some((x, y)) }
    #[allow(clippy::too_many_arguments)]
    fn arc(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, a0: f32, a1: f32, ccw: bool) {
        use std::f32::consts::TAU; let mut d = a1 - a0; if ccw { if d <= -TAU { d = -TAU } else { d = d.rem_euclid(TAU) - TAU; if d <= -TAU { d = 0.0 } } } else if d >= TAU { d = TAU } else { d = d.rem_euclid(TAU) }
        let (s, c) = rot.sin_cos(); let on = |a: f32| { let (x, y) = (rx * a.cos(), ry * a.sin()); (cx + x * c - y * s, cy + x * s + y * c) }; let dir = |a: f32| { let (x, y) = (-rx * a.sin(), ry * a.cos()); (x * c - y * s, x * s + y * c) };
        let p = on(a0); self.line(p.0, p.1); let n = (d.abs() / (TAU / 4.0)).ceil().max(1.0); let st = d / n; let k = 4.0 / 3.0 * (st / 4.0).tan(); let mut a = a0;
        for _ in 0..n as i32 { let (p, q, u, v) = (on(a), on(a + st), dir(a), dir(a + st)); self.cubic(p.0 + u.0 * k, p.1 + u.1 * k, q.0 - v.0 * k, q.1 - v.1 * k, q.0, q.1); a += st }
    }
    fn paint(&self, ink: &Ink) -> Option<Paint<'static>> {
        let a = self.st.alpha; let stops = |v: &Vec<(f32, u32)>| v.iter().map(|s| GradientStop::new(s.0, rgba(s.1, a))).collect::<Vec<_>>(); let t = self.st.tf;
        let sh = match ink { Ink::Plain(c) => Shader::SolidColor(rgba(*c, a)), Ink::Line(p, s) => LinearGradient::new(Point::from_xy(p[0], p[1]), Point::from_xy(p[2], p[3]), stops(s), SpreadMode::Pad, t)?, Ink::Round(p, s) => RadialGradient::new(Point::from_xy(p[0], p[1]), p[2].max(0.0), Point::from_xy(p[3], p[4]), p[5].max(0.0), stops(s), SpreadMode::Pad, t)? };
        Some(Paint { shader: sh, blend_mode: self.st.mix, anti_alias: true, ..Default::default() })
    }
    fn fill(&mut self, p: &Path, rule: FillRule) { if let Some(k) = self.paint(&self.st.fill.clone()) { let m = self.st.clip.clone(); self.pm.fill_path(p, &k, rule, Transform::identity(), m.as_deref()); self.changed = true } }
    fn stroke(&mut self, p: &Path) { if let Some(k) = self.paint(&self.st.stroke.clone()) { let z = self.scale(); let s = Stroke { width: self.st.width * z, miter_limit: self.st.miter, line_cap: self.st.cap, line_join: self.st.join, dash: if self.st.dash.is_empty() { None } else { StrokeDash::new(self.st.dash.iter().map(|d| d * z).collect(), self.st.dash_at * z) } }; let m = self.st.clip.clone(); self.pm.stroke_path(p, &k, &s, Transform::identity(), m.as_deref()); self.changed = true } }
    fn quad(&self, x: f32, y: f32, w: f32, h: f32) -> Option<Path> { let mut b = PathBuilder::new(); for (n, (x, y)) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].into_iter().enumerate() { let p = self.pt(x, y); if n == 0 { b.move_to(p.0, p.1) } else { b.line_to(p.0, p.1) } } b.close(); b.finish() }
    fn text(&mut self, s: &str, x: f32, y: f32, max: f32) -> Option<Path> {
        let f = self.st.font; let w = gfx::width(s, f); let sq = if max > 0.0 && w > max { max / w } else { 1.0 }; let x = x - w * sq * match self.st.align { 1 => 0.5, 2 => 1.0, _ => 0.0 }; let (up, down) = gfx::metrics(f); let y = y + match self.st.base { 1 => up, 2 => (up - down) / 2.0, 3 => -down, _ => 0.0 };
        let mut b = PathBuilder::new(); let mut at = 0.0; for ch in s.chars() { let mut p = Pen { b: &mut b, segs: vec![] }; let (k, lean) = gfx::outline(ch, f, &mut p); p.done(|a, c| self.pt(x + (at + (a + c * lean) * k) * sq, y - c * k)); at += gfx::advance(ch, f) } b.finish()
    }
    pub fn picture(&mut self, im: &Image, v: &[f32]) { let mut p = match Pixmap::new(im.w as u32, im.h as u32) { Some(p) => p, None => return }; for (d, s) in p.pixels_mut().iter_mut().zip(&im.px) { *d = ColorU8::from_rgba((s >> 16) as u8, (s >> 8) as u8, *s as u8, (s >> 24) as u8).premultiply() } self.draw(p.as_ref(), im.nat, v) }
    pub fn surface(&mut self, o: &Surface, v: &[f32]) { let n = o.size(); self.draw(o.pm.as_ref(), (n.0 as f32, n.1 as f32), v); self.foreign |= o.foreign }
    pub fn copy(&self) -> Surface { Surface { pm: self.pm.clone(), st: self.st.clone(), stack: vec![], path: PathBuilder::new(), at: None, changed: false, foreign: self.foreign } }
    fn draw(&mut self, p: PixmapRef, nat: (f32, f32), v: &[f32]) {
        let (mut s, d) = match v.len() { 2 | 3 => ([0.0, 0.0, nat.0, nat.1], [v[0], v[1], nat.0, nat.1]), 4..=7 => ([0.0, 0.0, nat.0, nat.1], [v[0], v[1], v[2], v[3]]), _ if v.len() >= 8 => ([v[0], v[1], v[2], v[3]], [v[4], v[5], v[6], v[7]]), _ => return }; if s[2] == 0.0 || s[3] == 0.0 || !s.iter().chain(&d).all(|x| x.is_finite()) { return }
        let (kx, ky) = (p.width() as f32 / nat.0.max(1.0), p.height() as f32 / nat.1.max(1.0)); s = [s[0] * kx, s[1] * ky, s[2] * kx, s[3] * ky];
        let (zx, zy) = (d[2] / s[2], d[3] / s[3]); let t = self.st.tf.pre_translate(d[0] - s[0] * zx, d[1] - s[1] * zy).pre_scale(zx, zy);
        let Some(area) = self.quad(d[0], d[1], d[2], d[3]) else { return }; let q = if self.st.smooth { FilterQuality::Bilinear } else { FilterQuality::Nearest };
        let k = Paint { shader: Pattern::new(p, SpreadMode::Pad, q, self.st.alpha, t), blend_mode: self.st.mix, anti_alias: !(self.st.tf.kx == 0.0 && self.st.tf.ky == 0.0 && area.bounds().x().fract() == 0.0 && area.bounds().y().fract() == 0.0), ..Default::default() };
        let m = self.st.clip.clone(); self.pm.fill_path(&area, &k, FillRule::Winding, Transform::identity(), m.as_deref()); self.changed = true
    }
    /// One drawing command from JavaScript. Returns numbers where the command has an answer.
    pub fn op(&mut self, op: &str, v: &[f32], s: &str) -> Vec<f64> {
        let a = |i: usize| v.get(i).copied().unwrap_or(0.0); if v.iter().any(|x| !x.is_finite()) { return vec![] } let id = Transform::identity();
        match op {
            "size" => { let f = Surface::new(a(0) as f64, a(1) as f64); *self = f }
            "save" => if self.stack.len() < 500 { self.stack.push(self.st.clone()) }, "restore" => if let Some(s) = self.stack.pop() { self.st = s },
            "tf" => self.st.tf = Transform::from_row(a(0), a(1), a(2), a(3), a(4), a(5)), "mul" => self.st.tf = self.st.tf.pre_concat(Transform::from_row(a(0), a(1), a(2), a(3), a(4), a(5))),
            "getTf" => { let t = self.st.tf; return [t.sx, t.ky, t.kx, t.sy, t.tx, t.ty].iter().map(|x| *x as f64).collect() }
            "alpha" => self.st.alpha = a(0).clamp(0.0, 1.0), "width" => if a(0) > 0.0 { self.st.width = a(0) }, "miter" => self.st.miter = a(0).max(1.0), "smooth" => self.st.smooth = a(0) != 0.0,
            "cap" => self.st.cap = match s { "round" => LineCap::Round, "square" => LineCap::Square, _ => LineCap::Butt }, "join" => self.st.join = match s { "round" => LineJoin::Round, "bevel" => LineJoin::Bevel, _ => LineJoin::Miter },
            "dash" => { let mut d = v.to_vec(); if d.len() % 2 == 1 { d.extend(v) } self.st.dash = if d.iter().any(|x| *x < 0.0) || d.iter().sum::<f32>() <= 0.0 { vec![] } else { d } } "dashAt" => self.st.dash_at = a(0),
            "font" => self.st.font = font(s), "align" => self.st.align = match s { "center" => 1, "right" | "end" => 2, _ => 0 }, "base" => self.st.base = match s { "top" | "hanging" => 1, "middle" => 2, "bottom" | "ideographic" => 3, _ => 0 },
            "mix" => self.st.mix = match s { "source-in" => BlendMode::SourceIn, "source-out" => BlendMode::SourceOut, "source-atop" => BlendMode::SourceAtop, "destination-over" => BlendMode::DestinationOver, "destination-in" => BlendMode::DestinationIn, "destination-out" => BlendMode::DestinationOut, "destination-atop" => BlendMode::DestinationAtop, "lighter" => BlendMode::Plus, "copy" => BlendMode::Source, "xor" => BlendMode::Xor, "multiply" => BlendMode::Multiply, "screen" => BlendMode::Screen, "overlay" => BlendMode::Overlay, "darken" => BlendMode::Darken, "lighten" => BlendMode::Lighten, "color-dodge" => BlendMode::ColorDodge, "color-burn" => BlendMode::ColorBurn, "hard-light" => BlendMode::HardLight, "soft-light" => BlendMode::SoftLight, "difference" => BlendMode::Difference, "exclusion" => BlendMode::Exclusion, _ => BlendMode::SourceOver },
            "fillInk" | "strokeInk" => {
                // "c#rrggbb", or "l"/"r" then stops as "offset=colour|offset=colour" with the points in v
                let stops = |t: &str| -> Vec<(f32, u32)> { let mut o: Vec<(f32, u32)> = t.split('|').filter_map(|x| { let (p, c) = x.split_once('=')?; Some((p.parse::<f32>().ok()?.clamp(0.0, 1.0), super::css::color(c, 0xff000000)?)) }).collect(); o.sort_by(|a, b| a.0.total_cmp(&b.0)); if o.len() == 1 { o.push((1.0, o[0].1)) } if o.is_empty() { o = vec![(0.0, 0), (1.0, 0)] } o };
                let k = match s.get(..1) { Some("l") => Ink::Line([a(0), a(1), a(2), a(3)], stops(&s[1..])), Some("r") => Ink::Round([a(0), a(1), a(2), a(3), a(4), a(5)], stops(&s[1..])), Some("c") => match super::css::color(s[1..].trim(), 0xff000000) { Some(c) => Ink::Plain(c), None => return vec![] }, _ => return vec![] }; if op == "fillInk" { self.st.fill = k } else { self.st.stroke = k }
            }
            "begin" => { self.path = PathBuilder::new(); self.at = None } "move" => self.go(a(0), a(1)), "line" => self.line(a(0), a(1)), "close" => if self.at.is_some() { self.path.close() },
            "quad" => { if self.at.is_none() { self.go(a(0), a(1)) } let (p, q) = (self.pt(a(0), a(1)), self.pt(a(2), a(3))); self.path.quad_to(p.0, p.1, q.0, q.1); self.at = Some((a(2), a(3))) }
            "cubic" => self.cubic(a(0), a(1), a(2), a(3), a(4), a(5)), "rect" => self.rect(a(0), a(1), a(2), a(3)),
            "arc" => if a(2) >= 0.0 { self.arc(a(0), a(1), a(2), a(2), 0.0, a(3), a(4), a(5) != 0.0) }, "ellipse" => self.arc(a(0), a(1), a(2).abs(), a(3).abs(), a(4), a(5), a(6), a(7) != 0.0),
            "arcTo" => { let Some(p0) = self.at else { self.go(a(0), a(1)); return vec![] }; let (p1, p2, r) = ((a(0), a(1)), (a(2), a(3)), a(4)); let n = |a: (f32, f32), b: (f32, f32)| { let d = (b.0 - a.0, b.1 - a.1); let l = (d.0 * d.0 + d.1 * d.1).sqrt().max(1e-6); (d.0 / l, d.1 / l) }; let (u, w) = (n(p1, p0), n(p1, p2)); let cr = u.0 * w.1 - u.1 * w.0; let dt = u.0 * w.0 + u.1 * w.1; if cr.abs() < 1e-4 || r == 0.0 { self.line(p1.0, p1.1); return vec![] }
                let ang = dt.clamp(-1.0, 1.0).acos(); let t = r / (ang / 2.0).tan(); let s = (p1.0 + u.0 * t, p1.1 + u.1 * t); let e = (p1.0 + w.0 * t, p1.1 + w.1 * t); let nrm = if cr > 0.0 { (-u.1, u.0) } else { (u.1, -u.0) }; let c = (s.0 + nrm.0 * r, s.1 + nrm.1 * r); self.line(s.0, s.1); self.arc(c.0, c.1, r, r, 0.0, (s.1 - c.1).atan2(s.0 - c.0), (e.1 - c.1).atan2(e.0 - c.0), cr > 0.0) }
            "roundRect" => { let (x, y, w, h) = (a(0), a(1), a(2), a(3)); let m = (w.abs().min(h.abs())) / 2.0; let r = |i: usize| a(4 + i).clamp(0.0, m); let (p, q, t, b) = (r(0), r(1), r(2), r(3)); use std::f32::consts::{FRAC_PI_2 as H, PI}; self.go(x + p, y); self.line(x + w - q, y); if q > 0.0 { self.arc(x + w - q, y + q, q, q, 0.0, -H, 0.0, false) } self.line(x + w, y + h - t); if t > 0.0 { self.arc(x + w - t, y + h - t, t, t, 0.0, 0.0, H, false) } self.line(x + b, y + h); if b > 0.0 { self.arc(x + b, y + h - b, b, b, 0.0, H, PI, false) } self.line(x, y + p); if p > 0.0 { self.arc(x + p, y + p, p, p, 0.0, PI, PI + H, false) } self.path.close() }
            "fill" | "stroke" | "clip" | "inPath" => { let Some(p) = self.path.clone().finish() else { if op == "clip" { let (w, h) = self.size(); self.st.clip = Mask::new(w, h).map(Rc::new) } return vec![0.0] }; let rule = if s == "evenodd" { FillRule::EvenOdd } else { FillRule::Winding };
                match op { "fill" => self.fill(&p, rule), "stroke" => self.stroke(&p), "clip" => { let (w, h) = self.size(); let mut m = match &self.st.clip { Some(m) => (**m).clone(), None => { let mut m = Mask::new(w, h).unwrap(); m.data_mut().fill(255); m } }; m.intersect_path(&p, rule, true, id); self.st.clip = Some(Rc::new(m)) }
                    _ => { let mut m = Mask::new(1, 1).unwrap(); m.fill_path(&p, rule, false, Transform::from_translate(0.5 - a(0), 0.5 - a(1))); return vec![(m.data()[0] > 0) as u8 as f64] } } }
            "fillRect" => if let Some(p) = self.quad(a(0), a(1), a(2), a(3)) { self.fill(&p, FillRule::Winding) }, "strokeRect" => if let Some(p) = self.quad(a(0), a(1), a(2), a(3)) { self.stroke(&p) },
            "clearRect" => if let Some(p) = self.quad(a(0), a(1), a(2), a(3)) { if self.st.clip.is_none() && self.st.tf.kx == 0.0 && self.st.tf.ky == 0.0 && { let b = p.bounds(); b.left() <= 0.0 && b.top() <= 0.0 && b.right() >= self.pm.width() as f32 && b.bottom() >= self.pm.height() as f32 } { self.pm.fill(Color::TRANSPARENT) } else { let k = Paint { blend_mode: BlendMode::Clear, anti_alias: false, ..Default::default() }; let m = self.st.clip.clone(); self.pm.fill_path(&p, &k, FillRule::Winding, id, m.as_deref()) } self.changed = true },
            "fillText" => if let Some(p) = self.text(s, a(0), a(1), a(2)) { self.fill(&p, FillRule::Winding) }, "strokeText" => if let Some(p) = self.text(s, a(0), a(1), a(2)) { self.stroke(&p) },
            "measure" => { let (u, d) = gfx::metrics(self.st.font); return vec![gfx::width(s, self.st.font) as f64, u as f64, d as f64] }
            _ => {}
        }
        vec![]
    }
}
