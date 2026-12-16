//! Turns the styled page into boxes with positions: blocks, text lines, floats, flexbox, grid, tables.
//! Everything here is in CSS pixels; drawing scales it to the screen.
use super::css::*; use super::dom::*; use crate::gfx; use std::collections::HashMap; use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind { Block, Flex, Grid, Table, Text(Rc<str>), Span, Br, Img(String), Svg(Id), Ctl }
pub enum Fk { Text(String, Rc<Style>, Id), Deco(usize, bool, bool) }
pub struct Frag { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub base: f32, pub k: Fk }
pub struct Bx { pub node: Id, pub st: Rc<Style>, pub kind: Kind, pub kids: Vec<usize>, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub ax: f32, pub ay: f32, pub fixed: bool, pub bw: [f32; 4], pub ib: bool, pub frags: Vec<Frag>, pub atoms: Vec<(usize, Option<usize>)>, pub marker: Option<String>, base: Option<f32>, mm: Option<(f32, f32)>, mt: Option<f32>, pub gone: bool }
#[derive(Default, Clone)]
struct Floats { l: Vec<(f32, f32, f32)>, r: Vec<(f32, f32, f32)> }
impl Floats {
    fn band(&self, y: f32, h: f32, x0: f32, x1: f32) -> (f32, f32) { let h = h.max(1.0); let (mut a, mut b) = (x0, x1); for f in &self.l { if f.0 < y + h && f.1 > y { a = a.max(f.2) } } for f in &self.r { if f.0 < y + h && f.1 > y { b = b.min(f.2) } } (a, b) }
    fn next(&self, y: f32) -> Option<f32> { self.l.iter().chain(&self.r).map(|f| f.1).filter(|b| *b > y + 0.01).min_by(|a, b| a.total_cmp(b)) }
    fn bottom(&self, side: u8) -> f32 { let f = |v: &Vec<(f32, f32, f32)>| v.iter().map(|f| f.1).fold(f32::MIN, f32::max); match side { 1 => f(&self.l), 2 => f(&self.r), _ => f(&self.l).max(f(&self.r)) } }
}
#[derive(Default, Clone, Copy)] struct Opt { fw: Option<f32>, fh: Option<f32>, shrink: bool }
enum It { Word(String, Rc<Style>, Id, f32, bool), Space(Rc<Style>, Id, f32), Box(usize), Br, Open(usize), Close(usize), Out(usize, Option<usize>) }

pub struct Page<'a> { pub d: &'a Dom, pub sheet: &'a Sheet, pub vw: f32, pub vh: f32, pub b: Vec<Bx>, pub images: &'a super::net::Images, pub vals: &'a HashMap<Id, String>, rem: f32, /** sizes already measured, so nested layouts don't repeat work */ seen: HashMap<(usize, [u32; 5]), (f32, f32, Option<f32>)>, measuring: bool, depth: u32, counts: Vec<(i32, i32)>, pub bodybg: u32, /** inline SVG drawings, ready for the renderer */ pub svgs: HashMap<Id, Rc<str>> }
fn collapse(a: f32, b: f32) -> f32 { if a >= 0.0 && b >= 0.0 { a.max(b) } else if a < 0.0 && b < 0.0 { a.min(b) } else { a + b } }

impl<'a> Page<'a> {
    pub fn new(d: &'a Dom, sheet: &'a Sheet, vw: f32, vh: f32, images: &'a super::net::Images, vals: &'a HashMap<Id, String>) -> (Page<'a>, usize) {
        let mut p = Page { d, sheet, vw, vh, b: vec![], images, vals, rem: 16.0, seen: HashMap::new(), measuring: false, depth: 0, counts: vec![], bodybg: 0, svgs: HashMap::new() };
        let html = d.find("html").unwrap_or(0); let root = Style::root(); let cx = Ctx { d, vw, vh };
        sheet.begin(); let mut st = sheet.style(&cx, html, &root, 16.0, 0).unwrap_or(root); p.rem = st.size; if matches!(st.disp, Disp::None | Disp::Inline) { st.disp = Disp::Block } p.bodybg = st.bg;
        let r = p.new_box(html, Rc::new(st), Kind::Block); let kids = p.kids(html, &p.b[r].st.clone()); if p.bodybg >> 24 == 0 { if let Some(k) = kids.iter().find(|k| p.b[**k].node != NONE && d.n[p.b[**k].node as usize].is("body")) { p.bodybg = p.b[*k].st.bg } } p.finish(r, kids);
        p.lay(r, vw, Some(vh), Opt { fw: Some(vw), ..Default::default() }, &mut Floats::default(), 0.0, 0.0); p.b[r].h = p.b[r].h.max(vh);
        let h = p.b[r].h; p.place(r, 0.0, 0.0, (0.0, 0.0, vw, h), false); (p, r)
    }
    fn new_box(&mut self, node: Id, st: Rc<Style>, kind: Kind) -> usize { let bw = st.bw; self.b.push(Bx { node, st, kind, kids: vec![], x: 0.0, y: 0.0, w: 0.0, h: 0.0, ax: 0.0, ay: 0.0, fixed: false, bw, ib: false, frags: vec![], atoms: vec![], marker: None, base: None, mm: None, mt: None, gone: false }); self.b.len() - 1 }

    // ------------------------------------------------------------ building boxes
    fn kids(&mut self, i: Id, st: &Rc<Style>) -> Vec<usize> {
        let mut out = vec![]; self.depth += 1; if self.depth > 300 { self.depth -= 1; return out }
        let list = matches!(&*self.d.n[i as usize].tag, "ol" | "ul" | "menu"); if list { let n = &self.d.n[i as usize]; self.counts.push((n.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1), 1)) }
        self.pseudo(i, st, 1, &mut out); for k in &self.d.n[i as usize].kids { self.child(*k, st, &mut out) } self.pseudo(i, st, 2, &mut out);
        if list { self.counts.pop(); } self.depth -= 1; out
    }
    fn pseudo(&mut self, i: Id, st: &Rc<Style>, w: u8, out: &mut Vec<usize>) {
        if !self.sheet.has_pseudo || i == 0 { return } let Some(s) = self.sheet.style(&Ctx { d: self.d, vw: self.vw, vh: self.vh }, i, st, self.rem, w) else { return }; let Some(t) = s.content.clone() else { return }; if s.disp == Disp::None { return }
        // private-use characters are icon fonts we don't load; showing boxes for them would be noise
        let t: String = t.chars().filter(|c| !(0xe000..0xf900).contains(&(*c as u32))).collect(); let s = Rc::new(s);
        let k = self.new_box(i, s.clone(), match s.disp { Disp::Inline => Kind::Span, Disp::Flex | Disp::InlineFlex => Kind::Flex, _ => Kind::Block }); let kids = if t.is_empty() { vec![] } else { vec![self.new_box(i, Rc::new(s.inherit()), Kind::Text(t.as_str().into()))] }; self.finish(k, kids); out.push(k)
    }
    fn child(&mut self, i: Id, up: &Rc<Style>, out: &mut Vec<usize>) {
        let n = &self.d.n[i as usize];
        if let Some(t) = &n.text { let k = self.new_box(n.up, Rc::new(up.inherit()), Kind::Text(t.as_str().into())); out.push(k); return }
        if n.tag.is_empty() { return }
        let Some(mut st) = self.sheet.style(&Ctx { d: self.d, vw: self.vw, vh: self.vh }, i, up, self.rem, 0) else { return }; if st.disp == Disp::None || st.disp == Disp::Col { return }
        if st.disp == Disp::Contents { let st = Rc::new(st); let k = self.kids(i, &st); out.extend(k); return }
        let t = &*n.tag; let alt = |me: &mut Self, out: &mut Vec<usize>, st: &Style| if let Some(a) = n.attr("alt").filter(|a| !a.trim().is_empty()) { let k = me.new_box(i, Rc::new(Style { color: 0xff5d6f76, ..st.inherit() }), Kind::Text(a.into())); out.push(k) };
        if t == "svg" { let mut s = String::new(); let base = Style { fill: None, stroke: None, ..st.clone() }; let cx = Ctx { d: self.d, vw: self.vw, vh: self.vh }; let (sh, rem) = (self.sheet, self.rem); self.d.svg(i, st.color, &mut |j| if j == i { (st.fill, st.stroke, false) } else if self.d.n[j as usize].classes.is_empty() && self.d.n[j as usize].attr("style").is_none() && !sh.styles_svg { (None, None, false) } else { sh.style(&cx, j, &base, rem, 0).map_or((None, None, false), |s| (s.fill, s.stroke, s.disp == Disp::None)) }, &mut s, 0); self.svgs.insert(i, s.as_str().into()); }
        let kind = match t {
            "br" => Kind::Br, "wbr" => return, "svg" => Kind::Svg(i), "input" | "select" | "textarea" if st.disp != Disp::None => Kind::Ctl, "math" => Kind::Span,
            "img" => { let src = img_src(n); match self.images.get(&src) { Some(None) => { alt(self, out, &st); return } _ if src.is_empty() => { alt(self, out, &st); return } _ => Kind::Img(src) } }
            "canvas" => { let u = format!("canvas:{i}"); if matches!(self.images.get(&u), Some(Some(_))) { Kind::Img(u) } else { let d = |k: &str, v: f32| n.attr(k).and_then(|v| v.trim().parse().ok()).unwrap_or(v); if st.w.auto { st.w = Len { fix: d("width", 300.0), ..ZERO } } if st.h.auto { st.h = Len { fix: d("height", 150.0), ..ZERO } } if st.disp == Disp::Inline { st.disp = Disp::InlineBlock } let st = Rc::new(st); let k = self.new_box(i, st, Kind::Block); self.finish(k, vec![]); out.push(k); return } }
            "video" | "iframe" | "object" | "embed" | "audio" => { let p = n.attr("poster"); if let Some(p) = p.filter(|p| !matches!(self.images.get(*p), Some(None))) { Kind::Img(p.into()) } else if t == "object" { let st = Rc::new(st); let k = self.kids(i, &st); out.extend(k); return } else if t == "iframe" || t == "video" { if st.w.auto { st.w = Len { fix: 300.0, ..ZERO } } if st.h.auto { st.h = Len { fix: 150.0, ..ZERO } } Kind::Block } else { return } }
            _ => match st.disp { Disp::Flex | Disp::InlineFlex => Kind::Flex, Disp::Grid | Disp::InlineGrid => Kind::Grid, Disp::Table => Kind::Table, Disp::Inline => Kind::Span, _ => Kind::Block } };
        let marker = if st.li { let m = self.counts.last_mut().map(|c| { if let Some(v) = n.attr("value").and_then(|v| v.parse().ok()) { c.0 = v } let v = c.0; c.0 += c.1; v }).unwrap_or(1); match st.list { 0 => None, 1 => Some("•".into()), 2 => Some("◦".into()), 3 => Some("▪".into()), 5 | 6 => { let c = (b'a' + ((m - 1).max(0) % 26) as u8) as char; Some(format!("{}.", if st.list == 6 { c.to_ascii_uppercase() } else { c })) } _ => Some(format!("{m}.")) } } else if t == "summary" && st.list != 0 { let open = self.d.n[n.up as usize].attr("open").is_some(); Some(if open { "▾" } else { "▸" }.into()) } else { None };
        if t == "button" && st.disp == Disp::Inline { st.disp = Disp::InlineBlock }
        if t == "summary" && marker.is_some() && st.p[3] == ZERO { st.p[3] = Len { fix: 18.0, ..ZERO } }
        let st = Rc::new(st); let k = self.new_box(i, st.clone(), kind.clone()); self.b[k].marker = marker;
        let kids = match kind { Kind::Block | Kind::Flex | Kind::Grid | Kind::Table | Kind::Span if t != "iframe" && t != "video" => self.kids(i, &st), _ => vec![] };
        self.finish(k, kids); out.push(k)
    }
    fn out_of_flow(&self, k: usize) -> bool { matches!(self.b[k].st.pos, Pos::Absolute | Pos::Fixed) || self.b[k].st.float != 0 }
    fn inline(&self, k: usize) -> bool { let b = &self.b[k]; match b.kind { Kind::Text(_) | Kind::Br | Kind::Span => true, _ => matches!(b.st.disp, Disp::Inline | Disp::InlineBlock | Disp::InlineFlex | Disp::InlineGrid) } }
    fn blank(&self, k: usize) -> bool { let b = &self.b[k]; match &b.kind { Kind::Text(t) => !matches!(b.st.ws, 2 | 3) && t.bytes().all(|c| matches!(c, b' ' | b'\n' | b'\t' | b'\r')), _ => false } }
    fn anon(&mut self, up: usize, disp: Disp, kids: Vec<usize>) -> usize { let st = Rc::new(Style { disp, ..self.b[up].st.inherit() }); let k = self.new_box(NONE, st, if disp == Disp::Table { Kind::Table } else { Kind::Block }); self.finish(k, kids); k }
    /// Sort out children: wrap stray text and cells so each box holds only blocks or only inline content.
    fn finish(&mut self, b: usize, mut kids: Vec<usize>) {
        let kind = self.b[b].kind.clone(); let disp = self.b[b].st.disp;
        if kids.iter().any(|k| matches!(self.b[*k].st.disp, Disp::Cell | Disp::Row | Disp::RowGroup)) && disp != Disp::Row && kind != Kind::Span {
            let cell = |me: &Self, k: usize| me.b[k].st.disp == Disp::Cell; let part = |me: &Self, k: usize| matches!(me.b[k].st.disp, Disp::Row | Disp::RowGroup);
            let mut v = vec![]; let mut run = vec![]; for k in kids.into_iter().chain([usize::MAX]) { if k != usize::MAX && (cell(self, k) || self.blank(k) && !run.is_empty()) { run.push(k); continue } if !run.is_empty() { let r = std::mem::take(&mut run); let a = self.anon(b, Disp::Row, r); v.push(a) } if k != usize::MAX { v.push(k) } }
            if kind != Kind::Table && disp != Disp::RowGroup { let mut w = vec![]; let mut run = vec![]; for k in v.into_iter().chain([usize::MAX]) { if k != usize::MAX && part(self, k) { run.push(k); continue } if !run.is_empty() { let r = std::mem::take(&mut run); let a = self.anon(b, Disp::Table, r); w.push(a) } if k != usize::MAX { w.push(k) } } v = w }
            kids = v;
        }
        if kind == Kind::Table || disp == Disp::RowGroup || disp == Disp::Row { kids.retain(|k| !self.inline(*k) || !self.blank(*k)); self.b[b].kids = kids; return }
        let flexy = matches!(kind, Kind::Flex | Kind::Grid); let blocky = kids.iter().any(|k| !self.inline(*k) && !self.out_of_flow(*k));
        if kind == Kind::Span { if !blocky { self.b[b].kids = kids; return } self.b[b].kind = Kind::Block; let mut s = (*self.b[b].st).clone(); s.disp = Disp::Block; self.b[b].st = Rc::new(s) }
        if !blocky && !flexy { self.b[b].ib = kids.iter().any(|k| !self.blank(*k)); self.b[b].kids = if self.b[b].ib { kids } else { vec![] }; return }
        let mut v: Vec<usize> = vec![]; let mut run: Vec<usize> = vec![];
        for k in kids.into_iter().chain([usize::MAX]) {
            let end = k == usize::MAX; if !end && (if flexy { matches!(self.b[k].kind, Kind::Text(_) | Kind::Br) } else { self.inline(k) || self.out_of_flow(k) && !run.is_empty() }) { run.push(k); continue }
            if !run.is_empty() { let r = std::mem::take(&mut run); if r.iter().any(|k| !self.blank(*k)) { let a = self.anon(b, Disp::Block, r); v.push(a) } }
            if !end { if flexy && self.b[k].st.float != 0 { let mut s = (*self.b[k].st).clone(); s.float = 0; self.b[k].st = Rc::new(s) } if flexy && self.b[k].kind == Kind::Span { self.b[k].kind = Kind::Block; let q = std::mem::take(&mut self.b[k].kids); self.finish(k, q) } v.push(k) }
        }
        self.b[b].kids = v;
    }

    // ------------------------------------------------------------ measuring
    fn edges(&self, b: usize, cw: f32) -> ([f32; 4], [f32; 4]) { let x = &self.b[b]; let p = |i: usize| x.st.p[i].get(cw).max(0.0); ([p(0), p(1), p(2), p(3)], x.bw) }
    fn natural(&self, b: usize) -> (f32, f32) {
        let x = &self.b[b]; match &x.kind {
            Kind::Img(u) => self.images.get(u).and_then(|i| i.as_ref()).map_or_else(|| { let n = &self.d.n[x.node as usize]; let a = |k: &str| n.attr(k).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok()); match (a("width"), a("height")) { (Some(w), Some(h)) => (w, h), _ => (0.0, 0.0) } }, |i| i.nat),
            Kind::Svg(i) => { let n = &self.d.n[*i as usize]; let a = |k: &str| n.attr(k).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok()); let vb: Vec<f32> = n.attr("viewBox").map(|v| v.split([' ', ',']).filter_map(|x| x.parse().ok()).collect()).unwrap_or_default(); match (a("width"), a("height")) { (Some(w), Some(h)) => (w, h), (w, h) if vb.len() == 4 && vb[3] > 0.0 => { let r = vb[2] / vb[3]; match (w, h) { (Some(w), _) => (w, w / r), (_, Some(h)) => (h * r, h), _ => (vb[2], vb[3]) } } _ => (300.0, 150.0) } }
            Kind::Ctl => { let n = &self.d.n[x.node as usize]; let f = x.st.font(1.0); let lh = x.st.size * 1.35; let ty = n.attr("type").unwrap_or("text"); if n.is("textarea") { let g = |k: &str, d: f32| n.attr(k).and_then(|v| v.parse().ok()).unwrap_or(d); (g("cols", 24.0) * x.st.size * 0.55, g("rows", 3.0) * lh) } else if n.is("select") { let mut w = 30.0f32; self.d.walk(x.node, &mut |i, n| if n.is("option") { w = w.max(gfx::width(self.d.text(i).trim(), f)) }); (w.min(400.0) + 20.0, lh) } else { match ty { "checkbox" | "radio" => (13.0, 13.0), "submit" | "button" | "reset" | "file" => (gfx::width(&label(n), f), lh), "range" | "color" => (100.0, lh), _ => (n.attr("size").and_then(|v| v.parse::<f32>().ok()).unwrap_or(20.0) * x.st.size * 0.55, lh) } } }
            _ => (0.0, 0.0) }
    }
    fn replaced(&self, b: usize) -> bool { matches!(self.b[b].kind, Kind::Img(_) | Kind::Svg(_) | Kind::Ctl) }
    /// Size of a picture or form control.
    fn size_repl(&self, b: usize, cw: f32, ch: Option<f32>, o: Opt) -> (f32, f32) {
        let (p, bw) = self.edges(b, cw); let (hx, vx) = (p[1] + p[3] + bw[1] + bw[3], p[0] + p[2] + bw[0] + bw[2]); let st = &self.b[b].st; let (nw, nh) = self.natural(b); let ctl = self.b[b].kind == Kind::Ctl; let small = ctl && matches!(self.d.n[self.b[b].node as usize].attr("type"), Some("checkbox" | "radio")); if small { return (o.fw.unwrap_or(13.0), 13.0) }
        let inn = |v: f32, x: f32| if st.bbox { (v - x).max(0.0) } else { v }; let w = o.fw.map(|w| (w - hx).max(0.0)).or(st.w.opt(Some(cw)).map(|v| inn(v, hx))); let h = o.fh.map(|h| (h - vx).max(0.0)).or(st.h.opt(ch).map(|v| inn(v, vx)));
        let r = if st.ratio > 0.0 && !ctl { st.ratio } else if nw > 0.0 && nh > 0.0 && !ctl { nw / nh } else { 0.0 };
        let (mut w2, mut h2) = match (w, h) { (Some(w), Some(h)) => (w, h), (Some(w), None) => (w, if r > 0.0 { w / r } else { nh }), (None, Some(h)) => (if r > 0.0 { h * r } else { nw }, h), _ => (nw, nh) };
        if let Some(m) = st.maxw.opt(Some(cw)).map(|v| inn(v, hx)) { if w2 > m && o.fw.is_none() { w2 = m; if h.is_none() && r > 0.0 { h2 = w2 / r } } } if let Some(m) = st.minw.opt(Some(cw)).map(|v| inn(v, hx)) { if w2 < m { w2 = m; if h.is_none() && r > 0.0 { h2 = w2 / r } } } if let Some(m) = st.maxh.opt(ch).map(|v| inn(v, vx)) { if h2 > m && o.fh.is_none() { h2 = m; if w.is_none() && r > 0.0 { w2 = h2 * r } } } if let Some(m) = st.minh.opt(ch).map(|v| inn(v, vx)) { h2 = h2.max(m) }
        (w2 + hx, h2 + vx)
    }
    /// Narrowest and widest useful border-box widths.
    fn mm(&mut self, b: usize) -> (f32, f32) {
        if let Some(m) = self.b[b].mm { return m } self.depth += 1; if self.depth > 400 { self.depth -= 1; return (0.0, 0.0) }
        let st = self.b[b].st.clone(); let (p, bw) = self.edges(b, 0.0); let hx = p[1] + p[3] + bw[1] + bw[3];
        let mut m = if self.replaced(b) { let (w, _) = self.size_repl(b, 0.0, None, Opt::default()); let full = if st.w.pct > 0.0 || st.maxw.pct > 0.0 { self.natural(b).0 + hx } else { w }; (if st.w.pct > 0.0 || st.maxw.pct > 0.0 { hx } else { w }, full) } else {
            let (a, z) = match self.b[b].kind { Kind::Flex if !st.col => { let k = self.flow_kids(b); let g = st.gap.1 * (k.len().max(1) - 1) as f32; let (mut a, mut z) = (0f32, g); for i in k { let (x, y) = self.outer_mm(i); if st.wrap { a = a.max(x) } else { a += x } z += y } (if st.wrap { a } else { a + g }, z) } Kind::Table => { let t = self.table_cols(b); (t.iter().map(|c| c.0).sum::<f32>(), t.iter().map(|c| c.1).sum::<f32>()) } Kind::Grid => self.grid_mm(b),
                _ if self.b[b].ib => self.mm_inline(b), _ => { let mut r = (0f32, 0f32); let mut fl = 0.0; for i in self.b[b].kids.clone() { if matches!(self.b[i].st.pos, Pos::Absolute | Pos::Fixed) { continue } let (x, y) = self.outer_mm(i); r.0 = r.0.max(x); if self.b[i].st.float != 0 { fl += y; r.1 = r.1.max(fl) } else { r.1 = r.1.max(y); fl = 0.0 } } r } }; (a + hx, z.max(a) + hx) };
        let inn = |v: f32| if st.bbox { v.max(hx) } else { v + hx };
        if !self.replaced(b) && self.b[b].st.disp != Disp::Cell { if let Some(w) = st.w.opt(None) { m = (inn(w), inn(w)) } } else if let (Some(w), Disp::Cell) = (st.w.opt(None), st.disp) { m.1 = inn(w).max(m.0) }
        if let Some(w) = st.maxw.opt(None) { m = (m.0.min(inn(w)), m.1.min(inn(w))) } if let Some(w) = st.minw.opt(None) { m = (m.0.max(inn(w)), m.1.max(inn(w))) } if st.clip && !st.fitw && st.disp != Disp::Cell && st.w.auto { m.0 = m.0.min(hx + 20.0) }
        self.depth -= 1; self.b[b].mm = Some(m); m
    }
    fn outer_mm(&mut self, b: usize) -> (f32, f32) { let m = self.mm(b); let e = self.b[b].st.m[1].get(0.0) + self.b[b].st.m[3].get(0.0); (m.0 + e, m.1 + e) }
    fn mm_inline(&mut self, b: usize) -> (f32, f32) {
        let its = self.items(b); let (mut mn, mut mx, mut run, mut line, mut sp, mut fl) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
        for i in its { match i { It::Word(_, s, _, w, brk) => { if brk && s.ws != 1 && s.ws != 2 { run = 0.0 } let wd = if s.brk { w.min(s.size * 2.0) } else { w }; run += wd; line += sp + w; sp = 0.0; mn = mn.max(run) } It::Space(s, _, w) => { if matches!(s.ws, 1 | 2) { run += w } else { run = 0.0 } sp += w } It::Br => { mx = mx.max(line); line = 0.0; sp = 0.0; run = 0.0 } It::Open(k) => { let s = &self.b[k].st; line += s.p[3].get(0.0) + s.m[3].get(0.0) + s.bw[3] } It::Close(k) => { let s = &self.b[k].st; line += s.p[1].get(0.0) + s.m[1].get(0.0) + s.bw[1] } It::Box(k) => { let (a, z) = self.outer_mm(k); if self.b[b].st.ws == 1 { run += a } else { run = a } mn = mn.max(run); line += sp + z; sp = 0.0; if self.b[b].st.ws != 1 { run = 0.0 } } It::Out(k, _) => if self.b[k].st.float != 0 { let (a, z) = self.outer_mm(k); mn = mn.max(a); fl += z } } }
        (mn, mx.max(line) + fl)
    }
    fn top_margin(&mut self, b: usize, cw: f32) -> f32 {
        if let Some(m) = self.b[b].mt { return m } let st = self.b[b].st.clone(); let own = st.m[0].get(cw); let (p, bw) = self.edges(b, cw);
        let r = if p[0] == 0.0 && bw[0] == 0.0 && !self.bfc(b) && !self.b[b].ib && self.b[b].kind == Kind::Block { match self.b[b].kids.iter().copied().find(|k| !self.out_of_flow(*k)) { Some(k) if self.b[k].st.clear == 0 => collapse(own, self.top_margin(k, cw)), _ => own } } else { own }; self.b[b].mt = Some(r); r
    }
    fn bottom_margin(&mut self, b: usize, cw: f32) -> f32 {
        let st = self.b[b].st.clone(); let own = st.m[2].get(cw); let (p, bw) = self.edges(b, cw);
        if p[2] == 0.0 && bw[2] == 0.0 && st.h.auto && !self.bfc(b) && !self.b[b].ib && self.b[b].kind == Kind::Block { match self.b[b].kids.iter().rev().copied().find(|k| !self.out_of_flow(*k)) { Some(k) => collapse(own, self.bottom_margin(k, cw)), _ => own } } else { own }
    }
    /// Does this box keep its floats to itself?
    fn bfc(&self, b: usize) -> bool { let x = &self.b[b]; x.st.clip || x.st.float != 0 || x.kind != Kind::Block || matches!(x.st.pos, Pos::Absolute | Pos::Fixed) || matches!(x.st.disp, Disp::InlineBlock | Disp::Cell | Disp::Caption) || b == 0 }
    fn flow_kids(&self, b: usize) -> Vec<usize> { let mut v: Vec<usize> = self.b[b].kids.iter().copied().filter(|k| !matches!(self.b[*k].st.pos, Pos::Absolute | Pos::Fixed)).collect(); v.sort_by_key(|k| self.b[*k].st.order); v }

    // ------------------------------------------------------------ laying out
    /// Find out how big a box would be, without needing its contents placed yet.
    fn meas(&mut self, b: usize, cw: f32, ch: Option<f32>, o: Opt) {
        let f = |v: Option<f32>| v.map_or(u32::MAX, f32::to_bits); let key = (b, [cw.to_bits(), f(ch), f(o.fw), f(o.fh), o.shrink as u32]);
        if let Some(r) = self.seen.get(&key) { let q = &mut self.b[b]; (q.w, q.h, q.base) = *r; return }
        let was = std::mem::replace(&mut self.measuring, true); self.lay(b, cw, ch, o, &mut Floats::default(), 0.0, 0.0); self.measuring = was; let q = &self.b[b]; self.seen.insert(key, (q.w, q.h, q.base));
    }
    fn lay(&mut self, b: usize, cw: f32, ch: Option<f32>, o: Opt, fl: &mut Floats, ox: f32, oy: f32) {
        self.depth += 1; if self.depth > 400 { self.depth -= 1; return }
        if self.replaced(b) { let (w, h) = self.size_repl(b, cw, ch, o); let x = &mut self.b[b]; x.w = w; x.h = h; x.base = if x.kind == Kind::Ctl { let s = x.st.size; Some(h / 2.0 + s * 0.35) } else { None }; self.depth -= 1; return }
        let st = self.b[b].st.clone(); let (p, bw) = self.edges(b, cw); let (hx, vx) = (p[1] + p[3] + bw[1] + bw[3], p[0] + p[2] + bw[0] + bw[2]); let table = self.b[b].kind == Kind::Table;
        let inn = |v: f32, x: f32| if st.bbox || table { v.max(x) } else { v + x }; let margins = st.m[1].get(cw) + st.m[3].get(cw);
        let w = o.fw.unwrap_or_else(|| { let mut w = match st.w.opt(Some(cw)) { Some(w) => inn(w, hx), None => if o.shrink || table || st.fitw { let (a, z) = self.mm(b); let av = cw - margins; z.min(av.max(a)) } else if st.ratio > 0.0 && !st.h.auto { st.h.opt(ch).unwrap_or(0.0) * st.ratio } else { cw - margins } }; if let Some(m) = st.maxw.opt(Some(cw)) { w = w.min(inn(m, hx)) } if let Some(m) = st.minw.opt(Some(cw)) { w = w.max(inn(m, hx)) } if table { w = w.max(self.mm(b).0) } w.max(hx) });
        self.b[b].w = w; let iw = (w - hx).max(0.0); let spec = o.fh.or(st.h.opt(ch).map(|h| inn(h, vx))).or(if st.ratio > 0.0 && st.h.auto { Some(w / st.ratio) } else { None }); let minh = st.minh.opt(ch).map_or(0.0, |h| inn(h, vx)); let maxh = st.maxh.opt(ch).map_or(f32::MAX, |h| inn(h, vx));
        let ih = spec.map(|h| (h.min(maxh).max(minh) - vx).max(0.0)); let (ix, iy) = (bw[3] + p[3], bw[0] + p[0]);
        let own = self.bfc(b); let mut mine = Floats::default(); self.b[b].base = None;
        let mut c = { let (f, fx, fy) = if own { (&mut mine, ix, iy) } else { (&mut *fl, ox + ix, oy + iy) };
            match self.b[b].kind { Kind::Flex => self.flex(b, iw, ih, (minh - vx).max(0.0), ix, iy), Kind::Grid => self.grid(b, iw, ih, ix, iy), Kind::Table => self.table(b, iw, ih, ix, iy), _ if self.b[b].ib => self.lines(b, iw, f, fx, fy, ix, iy), _ => self.blocks(b, iw, ih, f, fx, fy, ix, iy, own || p[0] + bw[0] > 0.0, own || p[2] + bw[2] > 0.0 || ih.is_some()) } };
        if own { c = c.max(mine.bottom(3) - iy) }
        self.b[b].h = spec.unwrap_or(c + vx).min(maxh).max(minh).max(vx);
        // buttons centre their contents
        if self.b[b].node != NONE && self.b[b].kind == Kind::Block && self.d.n[self.b[b].node as usize].is("button") { let d = (self.b[b].h - vx - c) / 2.0; if d > 0.5 { self.sink(b, d) } } self.depth -= 1;
    }
    fn blocks(&mut self, b: usize, w: f32, h: Option<f32>, fl: &mut Floats, fx: f32, fy: f32, ix: f32, iy: f32, top: bool, bottom: bool) -> f32 {
        let mut y = 0.0; let mut pm = 0.0; let mut first = true; let center = self.b[b].st.align;
        for k in self.b[b].kids.clone() {
            let st = self.b[k].st.clone();
            if matches!(st.pos, Pos::Absolute | Pos::Fixed) { self.b[k].x = ix; self.b[k].y = iy + y + if first && !top { 0.0 } else { pm }; continue }
            if st.float != 0 { let at = y + if first && !top { 0.0 } else { pm }; self.float(k, w, h, fl, fx, fy + at, fx, fy, ix, iy); continue }
            let mt = self.top_margin(k, w); let mut at = if first && !top { y } else { y + collapse(pm, mt) };
            if st.clear != 0 { let c = fl.bottom(st.clear) - fy; if c > at { at = c } }
            let (ml, mr) = (st.m[3], st.m[1]); let mut x = ml.get(w);
            if self.bfc(k) && (!fl.l.is_empty() || !fl.r.is_empty()) {
                // a self-contained box sits beside floats, or below them if there isn't room
                let need = if let Some(v) = st.w.opt(Some(w)) { v } else { self.mm(k).0.min(w) }; loop { let (a, z) = fl.band(fy + at, 1.0, fx, fx + w); if z - a >= need - 0.5 || (z - a) >= w - 0.5 { let av = z - a; let o = Opt { shrink: false, ..Default::default() }; self.lay(k, av, h, o, fl, a, fy + at); x = a - fx + ml.get(av); break } match fl.next(fy + at) { Some(n) => at = n - fy, None => { self.lay(k, w, h, Opt::default(), fl, fx + x, fy + at); break } } }
            } else { self.lay(k, w, h, Opt::default(), fl, fx + x, fy + at) }
            let free = w - self.b[k].w; if free > 0.0 { if ml.auto && mr.auto || center == 4 && !ml.auto && !mr.auto && self.b[k].node != NONE { x = free / 2.0 } else if ml.auto { x = free - mr.get(w) } }
            self.b[k].x = ix + x; self.b[k].y = iy + at; let mb = self.bottom_margin(k, w); let kh = self.b[k].h;
            if kh == 0.0 && !self.bfc(k) { if first && !top { } else { pm = collapse(collapse(pm, mt), mb) } if st.clear != 0 { y = at; pm = 0.0; first = false } continue }
            y = at + kh; pm = mb; first = false;
            if self.b[b].base.is_none() { if let Some(bs) = self.b[k].base { self.b[b].base = Some(self.b[k].y + bs) } }
        }
        if bottom { y + pm.max(0.0).max(if first { 0.0 } else { pm }) } else { y }
    }
    fn float(&mut self, k: usize, w: f32, h: Option<f32>, fl: &mut Floats, _fx: f32, y0: f32, fx: f32, fy: f32, ix: f32, iy: f32) {
        self.lay(k, w, h, Opt { shrink: true, ..Default::default() }, &mut Floats::default(), 0.0, 0.0); let st = self.b[k].st.clone(); let m = |i: usize| st.m[i].get(w); let (ow, oh) = (self.b[k].w + m(1) + m(3), self.b[k].h + m(0) + m(2));
        let mut y = y0.max(fl.l.iter().chain(&fl.r).map(|f| f.0).fold(f32::MIN, f32::max)); if st.clear != 0 { y = y.max(fl.bottom(st.clear)) }
        let (a, z) = loop { let (a, z) = fl.band(y, oh, fx, fx + w); if z - a >= ow - 0.5 { break (a, z) } match fl.next(y) { Some(n) => y = n, None => break (a, z) } };
        let x = if st.float == 1 { a } else { z - ow }; if oh > 0.0 { if st.float == 1 { fl.l.push((y, y + oh, x + ow)) } else { fl.r.push((y, y + oh, x)) } }
        self.b[k].x = ix + x - fx + m(3); self.b[k].y = iy + y - fy + m(0);
    }

    // -------- text
    fn items(&mut self, b: usize) -> Vec<It> { let mut v = vec![]; let mut sp = true; for k in self.b[b].kids.clone() { self.item(k, &mut v, &mut sp, None) } while let Some(It::Space(s, ..)) = v.last() { if matches!(s.ws, 2 | 3) { break } v.pop(); } v }
    fn item(&mut self, k: usize, out: &mut Vec<It>, sp: &mut bool, rel: Option<usize>) {
        if self.out_of_flow(k) { out.push(It::Out(k, rel)); return }
        match self.b[k].kind.clone() {
            Kind::Text(t) => {
                let st = self.b[k].st.clone(); let node = self.b[k].node; let f = st.font(1.0); let ls = st.spacing; let t: std::borrow::Cow<str> = match st.upper { 1 => t.to_uppercase().into(), 2 => t.to_lowercase().into(), 3 => { let mut p = ' '; t.chars().map(|c| { let r = if !p.is_alphanumeric() && p != '\'' && p != '’' { c.to_uppercase().next().unwrap() } else { c }; p = c; r }).collect::<String>().into() } _ => (&*t).into() };
                let sw = gfx::advance(' ', f) + ls; let pre = matches!(st.ws, 2 | 3); let mut w = String::new(); let mut ww = 0.0; let mut brk = false;
                for c in t.chars() {
                    let nl = c == '\n'; if matches!(c, ' ' | '\t' | '\r' | '\n' | '\u{c}') {
                        if !w.is_empty() { out.push(It::Word(std::mem::take(&mut w), st.clone(), node, ww, brk)); ww = 0.0; *sp = false } brk = false;
                        if pre { if nl { out.push(It::Br); *sp = true } else if c != '\r' { for _ in 0..if c == '\t' { 4 } else { 1 } { out.push(It::Space(st.clone(), node, sw)) } } } else if nl && st.ws == 4 { out.push(It::Br); *sp = true } else if !*sp { out.push(It::Space(st.clone(), node, sw)); *sp = true }
                        continue }
                    let a = gfx::advance(c, f); ww += a + if a > 0.0 { ls } else { 0.0 }; if c != '\u{ad}' { w.push(c) }
                    let u = c as u32; if matches!(c, '-' | '–' | '—' | '/' | '\u{200b}' | '?') && w.chars().count() > 2 || (0x2e80..0xd7ff).contains(&u) { out.push(It::Word(std::mem::take(&mut w), st.clone(), node, ww, brk)); ww = 0.0; brk = true; *sp = false }
                }
                if !w.is_empty() { out.push(It::Word(w, st, node, ww, brk)); *sp = false }
            }
            Kind::Br => { out.push(It::Br); *sp = true }
            Kind::Span => { out.push(It::Open(k)); let r = if self.b[k].st.pos == Pos::Relative { Some(k) } else { rel }; for c in self.b[k].kids.clone() { self.item(c, out, sp, r) } out.push(It::Close(k)) }
            _ => { out.push(It::Box(k)); *sp = false }
        }
    }
    fn lh(st: &Style) -> f32 { if st.lh == 0.0 { let f = st.font(1.0); let (a, d) = gfx::metrics(f); a + d + gfx::line_gap(f) } else if st.lh_mul { st.lh * st.size } else { st.lh } }
    /// Break inline content into lines, flowing around floats. Returns the height used.
    fn lines(&mut self, b: usize, w: f32, fl: &mut Floats, fx: f32, fy: f32, ix: f32, iy: f32) -> f32 {
        let its = self.items(b); let st = self.b[b].st.clone(); self.b[b].frags.clear(); self.b[b].atoms.clear(); let mut frags: Vec<Frag> = vec![]; let strut = Self::lh(&st);
        for i in &its { if let It::Box(k) = i { self.lay(*k, w, None, Opt { shrink: true, ..Default::default() }, &mut Floats::default(), 0.0, 0.0); self.b[b].atoms.push((*k, None)) } }
        struct L { i: usize, x: f32, w: f32, cut: Option<String> } // one thing placed on the current line
        let mut y = 0.0; let mut i = 0; let mut open: Vec<usize> = vec![]; let mut left: Option<(usize, String)> = None; let mut first_base = None; let mut firstline = true;
        let itw = |me: &Self, it: &It| match it { It::Word(_, _, _, w, _) | It::Space(_, _, w) => *w, It::Box(k) => { let q = &me.b[*k]; q.w + q.st.m[1].get(w) + q.st.m[3].get(w) } It::Open(k) => { let s = &me.b[*k].st; s.p[3].get(w) + s.m[3].get(w) + s.bw[3] } It::Close(k) => { let s = &me.b[*k].st; s.p[1].get(w) + s.m[1].get(w) + s.bw[1] } _ => 0.0 };
        while i < its.len() || left.is_some() {
            let (mut a, mut z) = fl.band(fy + y, strut, fx, fx + w); let mut line: Vec<L> = vec![]; let mut x = if std::mem::take(&mut firstline) { st.indent } else { 0.0 }; let mut brk: Option<(usize, usize)> = None; let start = i; let mut solid = false; let mut ended = false; let mut after: Vec<usize> = vec![];
            while i < its.len() {
                let it = &its[i]; let (ww, cut) = match left.take() { Some((j, s)) if j == i => { let It::Word(_, s2, ..) = it else { unreachable!() }; (gfx::width(&s, s2.font(1.0)) + s2.spacing * s.chars().count() as f32, Some(s)) } _ => (itw(self, it), None) };
                match it {
                    It::Br => { i += 1; ended = true; break }
                    It::Out(k, rel) => { self.b[b].atoms.push((*k, *rel)); if self.b[*k].st.float != 0 { if solid && itw(self, &It::Box(*k)) + x + self.mm(*k).1.min(w) > z - a { after.push(*k) } else { self.float(*k, w, None, fl, fx, fy + y, fx, fy, ix, iy); (a, z) = fl.band(fy + y, strut, fx, fx + w) } } else { self.b[*k].x = ix + (a - fx) + x; self.b[*k].y = iy + y } i += 1; continue }
                    It::Space(s, ..) => { if !solid && !matches!(s.ws, 2 | 3) { i += 1; continue } line.push(L { i, x, w: ww, cut: None }); x += ww; i += 1; if !matches!(s.ws, 1 | 2) { brk = Some((line.len(), i)) } continue }
                    _ => {}
                }
                let can = match it { It::Word(_, s, _, _, b) => { if *b && !matches!(s.ws, 1 | 2) { brk = Some((line.len(), i)) } true } It::Box(_) => { if st.ws != 1 && solid { brk = Some((line.len(), i)) } true } _ => false };
                if can && x + ww > z - a + 0.5 {
                    if !solid && z - a < w - 0.5 { if let Some(n) = fl.next(fy + y) { y = n - fy; (a, z) = fl.band(fy + y, strut, fx, fx + w); if let Some(c) = cut { left = Some((i, c)) } continue } }
                    if let Some((n, j)) = brk { if n > 0 { line.truncate(n); i = j; left = None; break } }
                    if let It::Word(t, s, ..) = it { if s.brk || ww > w && !solid && s.ws == 0 && t.len() > 60 { let t = cut.as_deref().unwrap_or(t); let f = s.font(1.0); let mut q = x; let mut n = 0; for (bi, c) in t.char_indices() { let ad = gfx::advance(c, f) + s.spacing; if q + ad > z - a && (bi > 0 || solid) { break } q += ad; n = bi + c.len_utf8() } if n > 0 && n < t.len() { line.push(L { i, x, w: q - x, cut: Some(t[..n].into()) }); left = Some((i, t[n..].into())); break } if n == 0 { if let Some(c) = cut { left = Some((i, c)) } break } } }
                }
                solid |= can; line.push(L { i, x, w: ww, cut }); x += ww; i += 1; if let It::Box(_) = it { if st.ws != 1 { brk = Some((line.len(), i)) } }
            }
            if i == start && left.is_none() && line.is_empty() && !ended { i += 1; continue }
            // drop trailing spaces, then work out the height and baseline
            while line.last().map_or(false, |l| matches!(&its[l.i], It::Space(s, ..) if !matches!(s.ws, 2 | 3))) { line.pop(); }
            let (mut up, mut dn) = (0f32, 0f32); let mut tall = 0f32; let half = |s: &Style| { let (a, d) = gfx::metrics(s.font(1.0)); let l = (Self::lh(s) - a - d) / 2.0; (a + l, d + l) }; let shift = |s: &Style| match s.va { 4 => s.size * 0.2, 5 => -s.size * 0.4, _ => 0.0 };
            let vis = line.iter().any(|l| matches!(its[l.i], It::Word(..) | It::Box(_) | It::Space(..))); if vis || ended { let h = half(&st); up = h.0; dn = h.1 }
            let mut vas: Vec<(f32, f32)> = open.iter().map(|k| shift(&self.b[*k].st)).map(|s| (s, 0.0)).collect(); let mut sh: f32 = vas.iter().map(|v| v.0).sum(); let mut off = vec![0f32; line.len()];
            for (n, l) in line.iter().enumerate() { match &its[l.i] {
                It::Open(k) => { let s = shift(&self.b[*k].st); vas.push((s, 0.0)); sh += s } It::Close(_) => { sh -= vas.pop().map_or(0.0, |v| v.0) }
                It::Word(_, s, ..) | It::Space(s, ..) => { let h = half(s); off[n] = sh; up = up.max(h.0 - sh); dn = dn.max(h.1 + sh) }
                It::Box(k) => { let q = &self.b[*k]; let (mt, mb) = (q.st.m[0].get(w), q.st.m[2].get(w)); let h = q.h + mt + mb; match q.st.va { 1 | 3 => { tall = tall.max(h); off[n] = f32::NAN } 2 => { let t = -h / 2.0 - st.size * 0.25; off[n] = t + mt; up = up.max(-t); dn = dn.max(h + t) } _ => { let bs = if q.st.clip && q.kind == Kind::Block { q.h + mb } else { q.base.unwrap_or(q.h + mb) }; let t = sh + shift(&q.st) - bs; off[n] = t; up = up.max(mt - t); dn = dn.max(h - mt + t) } } } _ => {} } }
            if tall > up + dn { dn = tall - up } let lh = up + dn;
            // taller than expected and now hitting a float lower down? accept it; text keeps its band
            let used = line.last().map_or(0.0, |l| l.x + l.w); let room = (z - a - used).max(0.0); let sx = a - fx + match st.align { 1 | 4 => room / 2.0, 2 => room, _ => 0.0 }; let base = y + up; if first_base.is_none() && vis { first_base = Some(base) }
            let at = frags.len(); let mut decos: Vec<(usize, f32, bool)> = open.iter().map(|k| (*k, 0.0, false)).collect(); let mut done: Vec<(usize, f32, f32, bool, bool)> = vec![];
            for (n, l) in line.into_iter().enumerate() { let px = sx + l.x; match &its[l.i] {
                It::Word(t, s, nd, ..) => { let t = l.cut.as_deref().unwrap_or(t); let b0 = base + off[n]; let (aa, d) = gfx::metrics(s.font(1.0)); if let Some(Frag { w: fw, x: lx, k: Fk::Text(lt, ls, ln), base: lb, .. }) = frags[at..].last_mut() { if Rc::ptr_eq(ls, s) && ln == nd && (*lx + *fw - ix - px).abs() < 0.1 && (*lb - iy - b0).abs() < 0.1 { lt.push_str(t); *fw += l.w; continue } } frags.push(Frag { x: ix + px, y: iy + b0 - aa, w: l.w, h: aa + d, base: iy + b0, k: Fk::Text(t.into(), s.clone(), *nd) }) }
                It::Space(s, nd, _) => { let b0 = base + off[n]; let (aa, d) = gfx::metrics(s.font(1.0)); if let Some(Frag { w: fw, k: Fk::Text(lt, ls, _), base: lb, .. }) = frags[at..].last_mut() { if Rc::ptr_eq(ls, s) && (*lb - iy - b0).abs() < 0.1 { lt.push(' '); *fw += l.w; continue } } frags.push(Frag { x: ix + px, y: iy + b0 - aa, w: l.w, h: aa + d, base: iy + b0, k: Fk::Text(" ".into(), s.clone(), *nd) }) }
                It::Box(k) => { let (mt, ml, mb) = (self.b[*k].st.m[0].get(w), self.b[*k].st.m[3].get(w), self.b[*k].st.m[2].get(w)); let q = &mut self.b[*k]; q.x = ix + px + ml; q.y = iy + if off[n].is_nan() { if q.st.va == 1 { y + mt } else { y + lh - q.h - mb } } else { base + off[n] } }
                It::Open(k) => { open.push(*k); let ml = self.b[*k].st.m[3].get(w); decos.push((*k, px + ml, true)) }
                It::Close(k) => { open.pop(); if let Some((_, x0, f)) = decos.pop() { let mr = self.b[*k].st.m[1].get(w); done.push((*k, x0 + if f { 0.0 } else { sx }, px + l.w - mr, f, true)) } } _ => {} } }
            for (k, x0, f) in decos { done.push((k, if f { x0 } else { sx }, sx + used, f, false)) }
            let mut ds = vec![]; for (k, x0, x1, f, e) in done.into_iter().rev() { let s = self.b[k].st.clone(); let (aa, d) = gfx::metrics(s.font(1.0)); let (t, bt) = (s.p[0].get(w) + s.bw[0], s.p[2].get(w) + s.bw[2]); let (fy0, fh) = (iy + base + shift(&s) - aa - t, aa + d + t + bt); let q = &mut self.b[k]; if f { q.x = ix + x0; q.y = fy0; q.w = x1 - x0; q.h = fh } else { q.h = fy0 + fh - q.y; q.w = q.w.max(x1 - x0) } if s.bg >> 24 != 0 || s.img.is_some() || s.bw.iter().any(|b| *b > 0.0) { ds.push(Frag { x: ix + x0, y: fy0, w: x1 - x0, h: fh, base: 0.0, k: Fk::Deco(k, f, e) }) } }
            if !ds.is_empty() { let tail = frags.split_off(at); frags.extend(ds); frags.extend(tail) }
            y += lh; for k in after { self.float(k, w, None, fl, fx, fy + y, fx, fy, ix, iy) }
        }
        self.b[b].frags = frags; self.b[b].base = first_base.map(|f| f + iy); y
    }

    // -------- flexbox
    fn flex(&mut self, b: usize, w: f32, h: Option<f32>, minh: f32, ix: f32, iy: f32) -> f32 {
        let st = self.b[b].st.clone(); let kids = self.flow_kids(b); for k in self.b[b].kids.clone() { self.b[k].x = ix; self.b[k].y = iy } if kids.is_empty() { return 0.0 } let (gm, gc) = if st.col { (st.gap.0, st.gap.1) } else { (st.gap.1, st.gap.0) };
        struct F { k: usize, base: f32, main: f32, min: f32, max: f32, mg: f32, frozen: bool, cross: f32, o: Opt } let mut f: Vec<F> = vec![]; let size = if st.col { h } else { Some(w) };
        for k in kids {
            let s = self.b[k].st.clone(); let (p, bw) = self.edges(k, w); let (mx, x) = if st.col { (s.m[0].get(w) + s.m[2].get(w), p[0] + p[2] + bw[0] + bw[2]) } else { (s.m[1].get(w) + s.m[3].get(w), p[1] + p[3] + bw[1] + bw[3]) }; let border = s.bbox || self.b[k].kind == Kind::Table; let inn = |v: f32| if border { v.max(x) } else { v + x };
            let spec = s.basis.opt(size).or(if st.col { s.h.opt(h) } else { s.w.opt(Some(w)) }).map(inn); let (mn, mxx) = if st.col { (s.minh.opt(h), s.maxh.opt(h)) } else { (s.minw.opt(Some(w)), s.maxw.opt(Some(w))) };
            let (base, auto) = if st.col { let cwid = self.cross_w(k, &st, w); self.meas(k, w, h, Opt { fw: cwid, shrink: true, fh: None }); let c = self.b[k].h; (spec.unwrap_or(c), if s.clip { 0.0 } else if s.basis.auto { spec.unwrap_or(c).min(c) } else { c.min(s.h.opt(h).map(inn).unwrap_or(c)) }) }
                else { let rep = self.replaced(k); let m = if rep { let z = self.size_repl(k, w, h, Opt::default()).0; (if s.maxw.pct > 0.0 || s.w.pct > 0.0 { 0.0 } else { z }, z) } else { self.mm(k) }; (spec.unwrap_or(m.1), if s.clip { 0.0 } else { m.0.min(s.w.opt(Some(w)).map(inn).unwrap_or(f32::MAX)) }) };
            let min = mn.map(inn).unwrap_or(auto.min(mxx.map(inn).unwrap_or(f32::MAX))); let max = mxx.map(inn).unwrap_or(f32::MAX).max(min); f.push(F { k, base, main: base.clamp(min, max), min, max, mg: mx, frozen: false, cross: 0.0, o: Opt::default() });
        }
        // split into lines
        let mut lines: Vec<Vec<F>> = vec![vec![]]; let mut used = 0.0; for x in f { let n = x.main + x.mg; let l = lines.last_mut().unwrap(); if st.wrap && !l.is_empty() && size.map_or(false, |s| used + gm + n > s + 0.5) { used = n; lines.push(vec![x]) } else { used += n + if l.is_empty() { 0.0 } else { gm }; l.push(x) } }
        let nl = lines.len(); let mut cy = 0.0; let mut res: Vec<(Vec<F>, f32, f32)> = vec![];
        let total = size.unwrap_or_else(|| lines[0].iter().map(|x| x.main + x.mg).sum::<f32>() + gm * (lines[0].len() - 1) as f32).max(if st.col { minh } else { 0.0 });
        for mut l in lines {
            let gaps = gm * (l.len() - 1) as f32; let sum: f32 = l.iter().map(|x| x.main + x.mg).sum::<f32>() + gaps; let grow = sum < total;
            for x in &mut l { let s = &self.b[x.k].st; if grow && (s.grow == 0.0 || x.base > x.main) || !grow && (s.shrink == 0.0 || x.base < x.main) { x.frozen = true } else { x.main = x.base } }
            for _ in 0..l.len() + 1 { let free = total - gaps - l.iter().map(|x| x.mg + if x.frozen { x.main } else { x.base }).sum::<f32>(); let tf: f32 = l.iter().filter(|x| !x.frozen).map(|x| { let s = &self.b[x.k].st; if grow { s.grow } else { s.shrink * x.base } }).sum(); if tf <= 0.0 { break } let free = if grow && tf < 1.0 { free * tf } else { free }; let mut viol = 0.0; for x in l.iter_mut().filter(|x| !x.frozen) { let s = &self.b[x.k].st; let t = x.base + free * if grow { s.grow } else { s.shrink * x.base } / tf; x.main = t.clamp(x.min, x.max).max(0.0); viol += x.main - t } let mut any = false; for x in l.iter_mut().filter(|x| !x.frozen) { let s = &self.b[x.k].st; let t = x.base + free * if grow { s.grow } else { s.shrink * x.base } / tf; if viol.abs() < 0.01 || viol > 0.0 && x.main > t || viol < 0.0 && x.main < t { x.frozen = true } else { any = true } } if !any { break } }
            // cross sizes
            let mut cs = 0f32; let mut bs = 0f32; for x in &mut l { let (o, mc) = { let s = self.b[x.k].st.clone(); if st.col { (Opt { fw: self.cross_w(x.k, &st, w), fh: Some(x.main), shrink: true }, s.m[1].get(w) + s.m[3].get(w)) } else { (Opt { fw: Some(x.main), ..Default::default() }, s.m[0].get(w) + s.m[2].get(w)) } }; self.meas(x.k, w, h, o); x.o = o; x.cross = if st.col { self.b[x.k].w } else { self.b[x.k].h } + mc; cs = cs.max(x.cross); bs = bs.max(self.b[x.k].base.unwrap_or(0.0)) }
            if nl == 1 { if st.col { cs = w } else if let Some(h) = h { cs = h } else { cs = cs.max(minh) } }
            res.push((l, cs, bs)); cy += cs;
        }
        cy += gc * (nl - 1) as f32; let cross = if st.col { Some(w) } else { h }; let spare = cross.map_or(0.0, |c| (c - cy).max(0.0)); let (mut c0, mut cg) = (0.0, 0.0); if nl > 1 { match st.acont { 2 => c0 = spare, 3 => c0 = spare / 2.0, 4 => cg = spare / (nl - 1) as f32, 0 | 8 => for r in &mut res { r.1 += spare / nl as f32 }, _ => {} } }
        for (l, cs, bs) in res {
            let used: f32 = l.iter().map(|x| x.main + x.mg).sum::<f32>() + gm * (l.len() - 1) as f32; let mut free = total - used; let n = l.len() as f32;
            let am = |me: &Self, k: usize| { let m = &me.b[k].st.m; if st.col { m[0].auto as u8 + m[2].auto as u8 } else { m[1].auto as u8 + m[3].auto as u8 } }; let autos: u8 = l.iter().map(|x| am(self, x.k)).sum(); let each = if autos > 0 && free > 0.0 { free / autos as f32 } else { 0.0 }; if autos > 0 { free = free.min(0.0) }
            let j = if st.rev { match st.justify { 0 | 1 => 2, 2 => 1, j => j } } else { st.justify }; let (mut m, g) = match j { 2 => (free, 0.0), 3 => (free / 2.0, 0.0), 4 if n > 1.0 && free > 0.0 => (0.0, free / (n - 1.0)), 5 if free > 0.0 => (free / n / 2.0, free / n), 6 if free > 0.0 => (free / (n + 1.0), free / (n + 1.0)), _ => (0.0, 0.0) };
            let l: Vec<F> = if st.rev { l.into_iter().rev().collect() } else { l };
            for x in l { let s = self.b[x.k].st.clone(); let a = s.selfa.unwrap_or(st.items); let (m0, m1, c0m, c1m) = if st.col { (s.m[0], s.m[2], s.m[3], s.m[1]) } else { (s.m[3], s.m[1], s.m[0], s.m[2]) }; m += m0.get(w) + if m0.auto { each } else { 0.0 };
                let stretch = matches!(a, 0 | 8) && !c0m.auto && !c1m.auto; let room = cs - x.cross;
                let mut o = x.o; if stretch && room > 0.5 && !st.col && s.h.auto && !self.replaced(x.k) { let mut t = cs - c0m.get(w) - c1m.get(w); if let Some(m) = s.maxh.opt(h) { t = t.min(m) } o = Opt { fw: Some(x.main), fh: Some(t), shrink: false } } if self.measuring { self.meas(x.k, w, h, o) } else { self.lay(x.k, w, h, o, &mut Floats::default(), 0.0, 0.0) }
                let c = c0 + c0m.get(w) + if c0m.auto && c1m.auto { room / 2.0 } else if c0m.auto { room } else { match a { 2 => room, 3 => room / 2.0, 7 if !st.col => bs - self.b[x.k].base.unwrap_or(0.0), _ => 0.0 } };
                let q = &mut self.b[x.k]; if st.col { q.x = ix + c; q.y = iy + m } else { q.x = ix + m; q.y = iy + c } m += x.main + m1.get(w) + gm + g + if m1.auto { each } else { 0.0 };
                if self.b[b].base.is_none() { let q = &self.b[x.k]; self.b[b].base = q.base.map(|v| v + q.y) } }
            c0 += cs + gc + cg;
        }
        if st.col { total } else { (c0 - gc - cg).max(0.0) }
    }
    /// Width of a child in a column flexbox.
    fn cross_w(&mut self, k: usize, st: &Style, w: f32) -> Option<f32> { let s = self.b[k].st.clone(); let a = s.selfa.unwrap_or(st.items); if matches!(a, 0 | 8) && s.w.auto && !s.m[1].auto && !s.m[3].auto && !self.replaced(k) && !s.fitw { let (p, bw) = self.edges(k, w); let hx = p[1] + p[3] + bw[1] + bw[3]; let mut v = w - s.m[1].get(w) - s.m[3].get(w); let inn = |m: f32| if s.bbox { m } else { m + hx }; if let Some(m) = s.maxw.opt(Some(w)) { v = v.min(inn(m)) } if let Some(m) = s.minw.opt(Some(w)) { v = v.max(inn(m)) } Some(v.max(hx)) } else { None } }

    // -------- grid
    fn grid_place(&mut self, b: usize, avail: Option<f32>) -> (Vec<Track>, usize, Vec<(usize, usize, usize, usize, usize)>) {
        let st = self.b[b].st.clone(); let dg = GridSt::default(); let g = st.grid.as_deref().unwrap_or(&dg); let mut cols = g.cols.t.clone();
        if let Some((at, inner)) = &g.cols.repeat { let one: f32 = inner.iter().map(|t| fixed(t, avail.unwrap_or(0.0)) + st.gap.1).sum(); let rest: f32 = cols.iter().map(|t| fixed(t, avail.unwrap_or(0.0)) + st.gap.1).sum(); let mut n = avail.map_or(1, |a| ((a + st.gap.1 - rest) / one.max(1.0)).floor().max(1.0) as usize).min(100); let k = self.flow_kids(b).len().max(1); if n * inner.len() > k && inner.iter().any(|t| matches!(t, Track::MinMax(_, m) if matches!(**m, Track::Fr(_)))) && self.b[b].kids.iter().all(|k| self.b[*k].st.gl[1] == Line::Auto) { n = k.div_ceil(inner.len()).max(1).min(n) } let v: Vec<Track> = (0..n).flat_map(|_| inner.iter().cloned()).collect(); cols.splice(*at..*at, v); }
        let ac = g.areas.iter().map(|a| a.4 - 1).max().unwrap_or(0) as usize; let auto = g.auto_cols.clone().unwrap_or(Track::Auto); while cols.len() < ac.max(1) { cols.push(auto.clone()) }
        let explicit = cols.len() as i32; let erows = g.rows.t.len() as i32; let mut occ: Vec<Vec<bool>> = vec![]; let mut out = vec![]; let (mut cr, mut cc) = (0usize, 0usize);
        let find = |l: &Line, col: bool, end: bool, n: i32| -> Result<i32, i32> { match l { Line::N(v) if *v > 0 => Ok(v - 1), Line::N(v) if *v < 0 => Ok((n + 1 + v).max(0)), Line::Span(s) => Err((*s).max(1)), Line::Name(s) => { let base = s.trim_end_matches("-start").trim_end_matches("-end"); if let Some(a) = g.areas.iter().find(|a| a.0 == base) { let e = if s.ends_with("-start") { false } else if s.ends_with("-end") { true } else { end }; return Ok(match (col, e) { (true, false) => a.2, (true, true) => a.4, (false, false) => a.1, _ => a.3 } - 1) } let t = if col { &g.cols } else { &g.rows }; t.names.iter().find(|x| x.0 == *s || x.0 == format!("{s}-{}", if end { "end" } else { "start" })).map(|x| x.1 - 1).ok_or(1) } _ => Err(1) } };
        for k in self.flow_kids(b) {
            let gl = self.b[k].st.gl.clone(); let res = |s: usize, e: usize, col: bool, n: i32| -> (Option<i32>, i32) { match (find(&gl[s], col, false, n), find(&gl[e], col, true, n)) { (Ok(a), Ok(b)) => (Some(a.min(b)), (b - a).abs().max(1)), (Ok(a), Err(s)) => (Some(a), s), (Err(s), Ok(b)) => (Some((b - s).max(0)), s), (Err(a), Err(b)) => (None, a.max(b)) } };
            let (c, cs) = res(1, 3, true, explicit); let (r, rs) = res(0, 2, false, erows.max(g.areas.iter().map(|a| a.3 - 1).max().unwrap_or(0))); let cs = (cs as usize).min(200); let rs = (rs as usize).min(200); if c.is_none() && cs > cols.len() && !g.flow_col { while cols.len() < cs { cols.push(auto.clone()) } }
            let free = |occ: &Vec<Vec<bool>>, r: usize, c: usize| (r..r + rs).all(|y| occ.get(y).map_or(true, |o| (c..c + cs).all(|x| !o.get(x).copied().unwrap_or(false))));
            let (r, c) = match (r, c) { (Some(r), Some(c)) => (r as usize, c as usize), (Some(r), None) => { let mut c = 0; while !free(&occ, r as usize, c) { c += 1 } (r as usize, c) } (None, Some(c)) => { let c = c as usize; let mut r = if c < cc { cr + 1 } else { cr }; while !free(&occ, r, c) { r += 1 } cr = r; cc = c; (r, c) }
                _ if g.flow_col => { let nr = erows.max(1) as usize; let (mut r, mut c) = (cr, cc); while r + rs > nr.max(rs) || !free(&occ, r, c) { r += 1; if r + rs > nr.max(rs) { r = 0; c += 1 } } cr = r; cc = c; (r, c) } _ => { let (mut r, mut c) = (cr, cc); while c + cs > cols.len() || !free(&occ, r, c) { c += 1; if c + cs > cols.len() { c = 0; r += 1 } } cr = r; cc = c; (r, c) } };
            let (r, c) = (r.min(5000), c.min(500)); while cols.len() < c + cs { cols.push(auto.clone()) } while occ.len() < r + rs { occ.push(vec![]) } for y in r..r + rs { let o = &mut occ[y]; if o.len() < c + cs { o.resize(c + cs, false) } for x in c..c + cs { o[x] = true } } out.push((k, r, c, rs, cs));
        }
        (cols, occ.len(), out)
    }
    fn grid_cols(&mut self, cols: &[Track], items: &[(usize, usize, usize, usize, usize)], gap: f32, avail: Option<f32>) -> Vec<(f32, f32, f32)> {
        // per column: (min, max, fr)
        let a = avail.unwrap_or(0.0); let mut v: Vec<(f32, f32, f32)> = cols.iter().map(|t| match t { Track::L(l) => { let x = l.get(a); (x, x, 0.0) } Track::Fr(f) => (0.0, 0.0, *f), Track::MinMax(m, x) => { let lo = fixed(m, a); match &**x { Track::Fr(f) => (lo, lo, *f), Track::L(l) => (lo, l.get(a).max(lo), 0.0), _ => (lo, lo, 0.0) } } _ => (0.0, 0.0, 0.0) }).collect();
        let content = |t: &Track| match t { Track::L(_) => (false, false), Track::MinMax(a, b) => (matches!(**a, Track::Auto | Track::Min | Track::Max), matches!(**b, Track::Auto | Track::Min | Track::Max)), Track::Fr(_) => (true, false), _ => (true, true) };
        for span1 in [true, false] { for (k, _, c, _, cs) in items { if (*cs == 1) != span1 || *c + *cs > v.len() { continue } let (mn, mx) = self.outer_mm(*k); if span1 { let (x, y) = content(&cols[*c]); if x { v[*c].0 = v[*c].0.max(mn) } if y { v[*c].1 = v[*c].1.max(mx) } v[*c].1 = v[*c].1.max(v[*c].0); if matches!(cols[*c], Track::Fr(_)) { v[*c].1 = v[*c].1.max(mx) } if matches!(cols[*c], Track::Min) { v[*c].1 = v[*c].0 } if matches!(cols[*c], Track::Max) { v[*c].0 = v[*c].1 } }
            else { let r = *c..*c + *cs; let g = gap * (*cs - 1) as f32; for (want, hi) in [(mn, false), (mx, true)] { let have: f32 = v[r.clone()].iter().map(|x| if hi { x.1 } else { x.0 }).sum::<f32>() + g; let can: Vec<usize> = r.clone().filter(|i| content(&cols[*i]).0 && (!hi || v[*i].2 == 0.0)).collect(); if want > have && !can.is_empty() && !r.clone().any(|i| v[i].2 > 0.0) { let e = (want - have) / can.len() as f32; for i in can { if hi { v[i].1 += e } else { v[i].0 += e; v[i].1 = v[i].1.max(v[i].0) } } } } } } }
        v
    }
    fn grid_mm(&mut self, b: usize) -> (f32, f32) { let (c, _, it) = self.grid_place(b, None); let g = self.b[b].st.gap.1; let v = self.grid_cols(&c, &it, g, None); let gs = g * (v.len().max(1) - 1) as f32; (v.iter().map(|x| x.0).sum::<f32>() + gs, v.iter().map(|x| x.1.max(x.0)).sum::<f32>() + gs) }
    fn grid(&mut self, b: usize, w: f32, h: Option<f32>, ix: f32, iy: f32) -> f32 {
        let st = self.b[b].st.clone(); for k in self.b[b].kids.clone() { self.b[k].x = ix; self.b[k].y = iy } let (cols, nrows, items) = self.grid_place(b, Some(w)); let v = self.grid_cols(&cols, &items, st.gap.1, Some(w)); let n = v.len(); let room = w - st.gap.1 * (n - 1) as f32;
        let mut cw: Vec<f32> = v.iter().map(|x| x.0).collect(); let frs: f32 = v.iter().map(|x| x.2).sum(); let mut free = room - cw.iter().sum::<f32>();
        // let content-sized columns grow towards their ideal width
        let want: f32 = v.iter().zip(&cw).filter(|x| x.0 .2 == 0.0).map(|(x, c)| (x.1 - c).max(0.0)).sum(); if free > 0.0 && want > 0.0 { let k = (free / want).min(1.0); for (c, x) in cw.iter_mut().zip(&v) { if x.2 == 0.0 { *c += (x.1 - *c).max(0.0) * k } } free = room - cw.iter().sum::<f32>() }
        if frs > 0.0 { let mut fx: Vec<bool> = v.iter().map(|x| x.2 == 0.0).collect(); loop { let used: f32 = cw.iter().zip(&fx).filter(|x| *x.1).map(|x| *x.0).sum(); let t: f32 = v.iter().zip(&fx).filter(|x| !*x.1).map(|x| x.0 .2).sum(); if t == 0.0 { break } let unit = (room - used).max(0.0) / t.max(1.0); let mut ch = false; for i in 0..n { if !fx[i] && v[i].0 > unit * v[i].2 + 0.01 { fx[i] = true; cw[i] = v[i].0; ch = true } } if !ch { for i in 0..n { if !fx[i] { cw[i] = unit * v[i].2 } } break } } }
        else if free > 0.0 && matches!(st.justify, 0 | 8) { let au: Vec<usize> = (0..n).filter(|i| matches!(cols[*i], Track::Auto) || matches!(&cols[*i], Track::MinMax(_, m) if **m == Track::Auto)).collect(); if !au.is_empty() { for i in &au { cw[*i] += free / au.len() as f32 } } }
        let tot: f32 = cw.iter().sum::<f32>() + st.gap.1 * (n - 1) as f32; let fr = (w - tot).max(0.0); let (x0, xg) = match st.justify { 2 => (fr, 0.0), 3 => (fr / 2.0, 0.0), 4 if n > 1 => (0.0, fr / (n - 1) as f32), 5 => (fr / n as f32 / 2.0, fr / n as f32), 6 => (fr / (n + 1) as f32, fr / (n + 1) as f32), _ => (0.0, 0.0) };
        let mut xs = vec![x0]; for c in &cw { xs.push(xs.last().unwrap() + c + st.gap.1 + xg) } let span = |c: usize, cs: usize| xs[c + cs] - xs[c] - st.gap.1 - xg;
        let dg = GridSt::default(); let g = st.grid.as_deref().unwrap_or(&dg); let nrows = nrows.max(g.rows.t.len()); let rt: Vec<Track> = (0..nrows).map(|r| g.rows.t.get(r).cloned().or(g.auto_rows.clone()).unwrap_or(Track::Auto)).collect(); let mut rh: Vec<f32> = rt.iter().map(|t| match t { Track::L(l) if l.pct == 0.0 || h.is_some() => l.get(h.unwrap_or(0.0)), t => fixed(t, h.unwrap_or(0.0)) }).collect();
        for pass in [true, false] { for (k, r, c, rs, cs) in &items { let s = self.b[*k].st.clone(); let cwid = span(*c, *cs); let j = s.jself.unwrap_or(st.jitems); let str = matches!(j, 0 | 8) && s.w.auto && !s.m[1].auto && !s.m[3].auto; if pass { self.meas(*k, cwid, None, Opt { shrink: !str, ..Default::default() }) } if (*rs == 1) != pass { continue } let need = self.b[*k].h + s.m[0].get(cwid) + s.m[2].get(cwid); let have: f32 = rh[*r..r + rs].iter().sum::<f32>() + st.gap.0 * (*rs - 1) as f32; if need > have { let can: Vec<usize> = (*r..r + rs).filter(|i| !matches!(rt[*i], Track::L(_))).collect(); if let Some(l) = can.iter().rev().find(|i| matches!(rt[**i], Track::Fr(_))).or(can.last()) { rh[*l] += need - have } } } }
        let gr = st.gap.0 * (nrows.max(1) - 1) as f32; let used: f32 = rh.iter().sum::<f32>() + gr; if let Some(h) = h { if h > used { let fs: f32 = rt.iter().map(|t| frac(t)).sum(); if fs > 0.0 { for (i, t) in rt.iter().enumerate() { rh[i] += (h - used) * frac(t) / fs } } else if matches!(st.acont, 0 | 8) { let au: Vec<usize> = (0..nrows).filter(|i| rt[*i] == Track::Auto).collect(); for i in &au { rh[*i] += (h - used) / au.len() as f32 } } } }
        let tot: f32 = rh.iter().sum::<f32>() + gr; let mut ys = vec![match (h, st.acont) { (Some(h), 3) => ((h - tot) / 2.0).max(0.0), (Some(h), 2) => (h - tot).max(0.0), _ => 0.0 }]; for r in &rh { ys.push(ys.last().unwrap() + r + st.gap.0) }
        for (k, r, c, rs, cs) in items { let s = self.b[k].st.clone(); let (cwid, rhei) = (span(c, cs), ys[r + rs] - ys[r] - st.gap.0); let m = |i: usize| s.m[i].get(cwid); let (j, a) = (s.jself.unwrap_or(st.jitems), s.selfa.unwrap_or(st.items)); if matches!(a, 0 | 8) && s.h.auto && !s.m[0].auto && !s.m[2].auto && !self.replaced(k) && (rhei - m(0) - m(2) - self.b[k].h).abs() > 0.5 { let bw = self.b[k].w; let o = Opt { fw: Some(bw), fh: Some(rhei - m(0) - m(2)), shrink: false }; if self.measuring { self.meas(k, cwid, Some(rhei), o) } else { self.lay(k, cwid, Some(rhei), o, &mut Floats::default(), 0.0, 0.0) } } else if !self.measuring { let bw = self.b[k].w; self.lay(k, cwid, None, Opt { fw: Some(bw), ..Default::default() }, &mut Floats::default(), 0.0, 0.0) }
            let (fx, fy) = (cwid - self.b[k].w - m(1) - m(3), rhei - self.b[k].h - m(0) - m(2)); let q = &mut self.b[k]; q.x = ix + xs[c] + m(3) + if s.m[1].auto && s.m[3].auto { fx.max(0.0) / 2.0 } else if s.m[3].auto { fx } else { match j { 2 => fx, 3 => fx / 2.0, _ => 0.0 } }; q.y = iy + ys[r] + m(0) + if s.m[0].auto && s.m[2].auto { fy.max(0.0) / 2.0 } else { match a { 2 => fy, 3 => fy / 2.0, _ => 0.0 } } }
        tot
    }

    // -------- tables
    fn rows(&self, b: usize) -> Vec<(usize, Option<usize>)> { let mut v = vec![]; for k in &self.b[b].kids { match self.b[*k].st.disp { Disp::Row => v.push((*k, None)), Disp::RowGroup => for r in &self.b[*k].kids { if self.b[*r].st.disp == Disp::Row { v.push((*r, Some(*k))) } }, _ => {} } } v }
    fn cells(&self, b: usize) -> (usize, Vec<(usize, usize, usize, usize, usize)>) {
        let mut occ: Vec<usize> = vec![]; let mut out = vec![]; let rows = self.rows(b); let nr = rows.len(); let mut n = 0;
        for (r, (row, _)) in rows.iter().enumerate() { let mut c = 0; for k in &self.b[*row].kids { if matches!(self.b[*k].st.pos, Pos::Absolute | Pos::Fixed) { continue } while occ.get(c).map_or(false, |o| *o > r) { c += 1 } let a = |n: &str| if self.b[*k].node == NONE { 1 } else { self.d.n[self.b[*k].node as usize].attr(n).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1) }; let cs = a("colspan").clamp(1, 200); let rs = match a("rowspan") { 0 => nr - r, v => v.min(nr - r) }; if occ.len() < c + cs { occ.resize(c + cs, 0) } for o in &mut occ[c..c + cs] { *o = r + rs } out.push((*k, r, c, rs, cs)); c += cs; n = n.max(c) } } (n, out)
    }
    /// Per column: (min, max, percent). Spacing is included in the first column.
    fn table_cols(&mut self, b: usize) -> Vec<(f32, f32, f32)> {
        let (n, cells) = self.cells(b); let st = self.b[b].st.clone(); let sp = if st.collapse { 0.0 } else { st.bspace }; let mut v = vec![(0f32, 0f32, 0f32); n.max(1)];
        if st.collapse { for (k, r, c, _, _) in &cells { if *c > 0 { self.b[*k].bw[3] = 0.0 } if *r > 0 { self.b[*k].bw[0] = 0.0 } } if cells.first().map_or(false, |c| self.b[c.0].st.bw[0] > 0.0) { self.b[b].bw = [0.0; 4] } }
        for (k, _, c, _, cs) in cells.iter().filter(|c| c.4 == 1) { let _ = cs; let m = self.mm(*k); let p = self.b[*k].st.w.pct; v[*c].0 = v[*c].0.max(m.0); v[*c].1 = v[*c].1.max(m.1); v[*c].2 = v[*c].2.max(p) }
        for (k, _, c, _, cs) in cells.iter().filter(|c| c.4 > 1) { let m = self.mm(*k); let g = sp * (*cs - 1) as f32; for hi in [false, true] { let want = if hi { m.1 } else { m.0 }; let sl = &mut v[*c..c + cs]; let have: f32 = sl.iter().map(|x| if hi { x.1 } else { x.0 }).sum::<f32>() + g; if want > have { let t: f32 = sl.iter().map(|x| x.1).sum(); for x in sl.iter_mut() { let e = (want - have) * if t > 0.0 { x.1 / t } else { 1.0 / *cs as f32 }; if hi { x.1 += e } else { x.0 += e } } } } for x in &mut v[*c..c + cs] { x.1 = x.1.max(x.0) } }
        let e = sp * (v.len() + 1) as f32; v[0].0 += e; v[0].1 += e; v
    }
    fn table(&mut self, b: usize, w: f32, h: Option<f32>, ix: f32, iy: f32) -> f32 {
        let st = self.b[b].st.clone(); let mut v = self.table_cols(b); let sp = if st.collapse { 0.0 } else { st.bspace }; let n = v.len(); let e = sp * (n + 1) as f32; v[0].0 -= e; v[0].1 -= e; let room = (w - e).max(0.0);
        for x in &mut v { if x.2 > 0.0 { let t = (x.2 * room).max(x.0); x.1 = t } } let (mn, mx): (f32, f32) = v.iter().fold((0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1));
        let cw: Vec<f32> = if room >= mx { let flex: f32 = v.iter().filter(|x| x.2 == 0.0).map(|x| x.1.max(1.0)).sum(); v.iter().map(|x| if flex > 0.0 { if x.2 == 0.0 { x.1 + (room - mx) * x.1.max(1.0) / flex } else { x.1 } } else { x.1 * room / mx.max(1.0) }).collect() } else { let k = if mx > mn { ((room - mn) / (mx - mn)).max(0.0) } else { 0.0 }; v.iter().map(|x| x.0 + (x.1 - x.0) * k).collect() };
        let mut xs = vec![sp]; for c in &cw { xs.push(xs.last().unwrap() + c + sp) } let (_, cells) = self.cells(b); let rows = self.rows(b); let mut rh: Vec<f32> = rows.iter().map(|(r, _)| self.b[*r].st.h.opt(h).unwrap_or(0.0)).collect();
        for k in self.b[b].kids.clone() { if matches!(self.b[k].st.pos, Pos::Absolute | Pos::Fixed) { self.b[k].x = ix; self.b[k].y = iy } }
        let mut y = 0.0; for k in self.b[b].kids.clone() { if self.b[k].st.disp == Disp::Caption { self.lay(k, w, None, Opt { fw: Some(w), ..Default::default() }, &mut Floats::default(), 0.0, 0.0); self.b[k].x = ix; self.b[k].y = iy + y; y += self.b[k].h } }
        for pass in [true, false] { for (k, r, c, rs, cs) in &cells { if (*rs == 1) != pass { continue } let cwid = xs[c + cs] - xs[*c] - sp; self.meas(*k, cwid, None, Opt { fw: Some(cwid), ..Default::default() }); let have: f32 = rh[*r..r + rs].iter().sum::<f32>() + sp * (*rs - 1) as f32; let need = self.b[*k].h; if need > have { rh[r + rs - 1] += need - have } } }
        let tot: f32 = rh.iter().sum::<f32>() + sp * (rh.len() + 1) as f32; if let Some(h) = h { if h > tot + y && !rh.is_empty() { let e = (h - tot - y) / rh.len() as f32; for r in &mut rh { *r += e } } }
        let mut ys = vec![y + sp]; for r in &rh { ys.push(ys.last().unwrap() + r + sp) }
        for k in self.b[b].kids.clone() { if self.b[k].st.disp == Disp::RowGroup { let rs: Vec<usize> = rows.iter().enumerate().filter(|r| r.1 .1 == Some(k)).map(|r| r.0).collect(); if let (Some(a), Some(z)) = (rs.first(), rs.last()) { let q = &mut self.b[k]; q.x = ix; q.y = iy + ys[*a]; q.w = w; q.h = ys[z + 1] - sp - ys[*a] } } }
        for (r, (row, grp)) in rows.iter().enumerate() { let gy = grp.map_or(0.0, |g| self.b[g].y); let q = &mut self.b[*row]; q.x = if grp.is_some() { sp } else { ix + sp }; q.y = iy + ys[r] - gy; q.w = w - 2.0 * sp; q.h = rh[r] }
        for (k, r, c, rs, cs) in cells { let cwid = xs[c + cs] - xs[c] - sp; let full = ys[r + rs] - ys[r] - sp; let ch = self.b[k].h; let va = self.b[k].st.va; if self.measuring { continue } self.lay(k, cwid, None, Opt { fw: Some(cwid), fh: Some(full), shrink: false }, &mut Floats::default(), 0.0, 0.0); let d = match va { 1 | 0 => 0.0, 3 => full - ch, _ => (full - ch) / 2.0 }; if d > 0.0 { self.sink(k, d) } let q = &mut self.b[k]; q.x = xs[c] - sp; q.y = 0.0 }
        *ys.last().unwrap()
    }

    /// Move a box's contents down.
    fn sink(&mut self, k: usize, d: f32) { for f in &mut self.b[k].frags { f.y += d; f.base += d } let ks: Vec<usize> = if self.b[k].ib { self.b[k].atoms.iter().map(|a| a.0).collect() } else { self.b[k].kids.clone() }; for x in ks { self.b[x].y += d } }
    // ------------------------------------------------------------ final positions
    /// Work out where each box is on the page; absolutely positioned ones are laid out here.
    fn place(&mut self, b: usize, x: f32, y: f32, cb: (f32, f32, f32, f32), fixed: bool) {
        self.depth += 1; if self.depth > 400 { self.depth -= 1; return }
        let st = self.b[b].st.clone(); let (mut x, mut y) = (x, y); if st.pos == Pos::Relative { let i = &st.inset; x += i[3].opt(Some(cb.2)).or(i[1].opt(Some(cb.2)).map(|v| -v)).unwrap_or(0.0); y += if i[0].pct == 0.0 { i[0].opt(None).or(i[2].opt(None).map(|v| -v)).unwrap_or(0.0) } else { 0.0 } } let (w, h) = (self.b[b].w, self.b[b].h); x += st.tr.0.get(w); y += st.tr.1.get(h);
        { let q = &mut self.b[b]; q.ax = x; q.ay = y; q.fixed = fixed } let bw = self.b[b].bw; let cb = if st.pos != Pos::Static || st.tr != (ZERO, ZERO) { (x + bw[3], y + bw[0], w - bw[1] - bw[3], h - bw[0] - bw[2]) } else { cb };
        if self.b[b].ib { let mut st2 = self.b[b].kids.clone(); while let Some(k) = st2.pop() { if self.b[k].kind == Kind::Span { let q = &mut self.b[k]; q.ax = x + q.x; q.ay = y + q.y; q.fixed = fixed; st2.extend(q.kids.iter()) } }
            for (k, rel) in self.b[b].atoms.clone() { let c = rel.map_or(cb, |r| { let q = &self.b[r]; (q.ax, q.ay, q.w, q.h) }); self.place_kid(k, x, y, c, fixed) } } else { for k in self.b[b].kids.clone() { self.place_kid(k, x, y, cb, fixed) } }
        self.depth -= 1;
    }
    fn place_kid(&mut self, k: usize, x: f32, y: f32, cb: (f32, f32, f32, f32), fixed: bool) {
        let st = self.b[k].st.clone(); if !matches!(st.pos, Pos::Absolute | Pos::Fixed) { let (kx, ky) = (self.b[k].x, self.b[k].y); return self.place(k, x + kx, y + ky, cb, fixed) }
        let fx = fixed || st.pos == Pos::Fixed; let cb = if st.pos == Pos::Fixed { (0.0, 0.0, self.vw, self.vh) } else { cb }; let (cw, ch) = (cb.2.max(0.0), cb.3.max(0.0)); let i: Vec<Option<f32>> = (0..4).map(|n| st.inset[n].opt(Some(if n % 2 == 1 { cw } else { ch }))).collect(); let m = |n: usize| st.m[n].get(cw);
        let rep = self.replaced(k); let fw = if st.w.auto && !rep && !st.fitw { if let (Some(r), Some(l)) = (i[1], i[3]) { let (p, bw) = self.edges(k, cw); let hx = p[1] + p[3] + bw[1] + bw[3]; let v = (cw - l - r - m(1) - m(3)).max(hx); Some(st.maxw.opt(Some(cw)).map_or(v, |x| v.min(if st.bbox { x } else { x + hx }))) } else { None } } else { None }; let fh = if st.h.auto && !rep { if let (Some(t), Some(b)) = (i[0], i[2]) { Some((ch - t - b - m(0) - m(2)).max(0.0)) } else { None } } else { None };
        let av = if i[3].is_none() && i[1].is_none() && st.w.auto { (self.vw - (x + self.b[k].x)).max(cw.min(self.vw)) } else { cw - i[3].unwrap_or(0.0) - i[1].unwrap_or(0.0) }; self.lay(k, if st.w.auto && fw.is_none() { av.max(0.0) } else { cw }, Some(ch), Opt { fw, fh, shrink: true }, &mut Floats::default(), 0.0, 0.0);
        let (w, h) = (self.b[k].w, self.b[k].h); let (sx, sy) = if st.pos == Pos::Fixed && i.iter().all(|v| v.is_none()) { (0.0, 0.0) } else { (x + self.b[k].x, y + self.b[k].y) };
        let px = match (i[3], i[1]) { (Some(l), Some(r)) if st.m[1].auto && st.m[3].auto => cb.0 + l + ((cw - l - r - w) / 2.0).max(0.0), (Some(l), _) => cb.0 + l + m(3), (None, Some(r)) => cb.0 + cw - r - w - m(1), _ => sx + m(3) }; let py = match (i[0], i[2]) { (Some(t), Some(b)) if st.m[0].auto && st.m[2].auto => cb.1 + t + ((ch - t - b - h) / 2.0).max(0.0), (Some(t), _) => cb.1 + t + m(0), (None, Some(b)) => cb.1 + ch - b - h - m(2), _ => sy + m(0) };
        self.place(k, px, py, cb, fx)
    }
}
fn fixed(t: &Track, a: f32) -> f32 { match t { Track::L(l) => l.get(a), Track::MinMax(m, x) => { let v = fixed(m, a); if v > 0.0 { v } else if let Track::L(l) = &**x { l.get(a) * 0.0 } else { 0.0 } } _ => 0.0 } }
fn frac(t: &Track) -> f32 { match t { Track::Fr(f) => *f, Track::MinMax(_, m) => frac(m), _ => 0.0 } }
pub fn label(n: &Node) -> String { n.attr("value").map(|s| s.to_string()).unwrap_or(match n.attr("type") { Some("submit") => "Submit", Some("reset") => "Reset", Some("file") => "Choose file", _ => "" }.into()) }
/// Pick the picture address, coping with sites that only fill it in with JavaScript.
pub fn img_src(n: &Node) -> String { n.attr("\u{1}i").map_or_else(|| pick_src(n), |s| s.to_string()) }
/// Choose between src, srcset and the many ways of loading pictures late.
pub fn pick_src(n: &Node) -> String {
    let ok = |s: &&str| !s.trim().is_empty(); let s = n.attr("src").filter(ok).unwrap_or(""); let set = |a: &str| n.attr(a).filter(ok).and_then(|v| { let c: Vec<(&str, f32)> = v.split(", ").filter_map(|p| { let mut w = p.split_whitespace(); let u = w.next()?; Some((u, w.next().map_or(1.0, |d| { let x: f32 = d[..d.len() - 1].parse().unwrap_or(1.0); if d.ends_with('x') { x * 800.0 } else { x } }))) }).collect(); c.iter().filter(|x| x.1 >= 600.0).min_by(|a, b| a.1.total_cmp(&b.1)).or(c.last()).map(|x| x.0.to_string()) });
    if s.is_empty() || s.starts_with("data:image/gif") || s.starts_with("data:image/svg") && n.attr("data-src").is_some() { if let Some(d) = n.attr("data-src").or(n.attr("data-original")).or(n.attr("data-lazy-src")).filter(ok) { return d.trim().into() } if let Some(d) = set("srcset").or(set("data-srcset")) { return d } } s.trim().into()
}
