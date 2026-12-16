//! "Write": the document editor. Shows .docx files as pages and edits them.
use crate::docx::*;
use crate::gfx::*;
use crate::ui::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const TYPE_STYLES: [(&str, &str); 5] = [("normal", "Normal text"), ("title", "Title"), ("heading 1", "Heading 1"), ("heading 2", "Heading 2"), ("heading 3", "Heading 3")];
const FONTS: [(&str, u8); 5] = [("Calibri", CALIBRI), ("Arial", SANS), ("Times New Roman", SERIF), ("Cambria", CAMBRIA), ("Courier New", MONO)];
const COLOURS: [u32; 10] = [0x000000, 0x44546a, 0x7f7f7f, 0xc00000, 0xe36c09, 0xbf9000, 0x2e7d32, 0x0b6e75, 0x1f5fbf, 0x7030a0];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act { Save, Undo, Redo, StyleMenu, FontMenu, ColMenu, Smaller, Bigger, B, I, U, Align(u8), List(bool), Table, Find, Style(usize), FontN(usize), Colour(usize), Highlight, ZoomIn, ZoomOut, FindNext, FindClose, Modal(u8), Place(usize), Page, NameField, Cover }
#[derive(Clone, Copy, PartialEq)]
enum Menu { None, Style, Font, Colour }
enum Modal { None, Name { f: Field, place: usize, then_close: bool, err: String }, Unsaved }

/// A paragraph broken into lines for a given width.
struct PLine { a: usize, b: usize, y: f32, h: f32, base: f32, xs: Vec<f32> }
struct PLay { lines: Vec<PLine>, h: f32, marker: Option<(String, f32, Look)>, looks: HashMap<u32, Look>, shade: Option<u32>, x0: f32, x1: f32, rule: bool }
#[derive(Clone, Copy)]
struct Look { f: Font, col: u32, u: bool, strike: bool, hl: Option<u32>, rise: f32, caps: bool, hidden: bool }
enum Prim { Line(usize, Rc<PLay>, usize, f32, f32), Box(f32, f32, f32, f32, Option<u32>, bool) }
struct Block { before: f32, h: f32, prims: Vec<Prim>, brk: bool }
struct Placed { item: usize, pl: Rc<PLay>, li: usize, x: f32, y: f32 }
struct Layout { lines: Vec<Placed>, boxes: Vec<(f32, f32, f32, f32, Option<u32>, bool)>, pages: usize }

type Pos = (usize, usize);
pub struct Writer {
    doc: Doc, path: Option<PathBuf>, dirty: bool, uid: usize,
    cur: Pos, anchor: Pos, want_x: Option<f32>, pending: Option<u32>,
    undo: Vec<(Vec<Item>, Pos)>, redo: Vec<(Vec<Item>, Pos)>, last_edit: u8,
    zoom: f32, scroll: f32, view: Rect, lay: Option<Layout>, cache: HashMap<(usize, u32, String), (Rc<Para>, Rc<PLay>)>, pics: HashMap<(String, u32), Option<Rc<Image>>>,
    hits: Hits<Act>, menu: Menu, modal: Modal, find: Option<Field>, reveal: bool, sdrag: bool, words: Option<usize>, saved_at: std::time::Instant,
}

fn face_of(n: &str) -> u8 {
    let n = n.to_lowercase();
    if n.contains("courier") || n.contains("consol") || n.contains("mono") { MONO }
    else if n.contains("cambria") { CAMBRIA }
    else if n.contains("times") || n.contains("georgia") || n.contains("garamond") || n.contains("serif") && !n.contains("sans") || n.contains("palatino") || n.contains("book") || n.contains("roman") { SERIF }
    else if n.contains("calibri") || n.contains("aptos") || n.contains("carlito") { CALIBRI } else { SANS }
}
fn hidden(doc: &Doc, c: char) -> bool { obj_of(c).map_or(false, |o| matches!(doc.objs[o].kind, Kind::Hidden | Kind::Open(_) | Kind::Close(_))) }

impl Writer {
    pub fn new(doc: Doc, path: Option<PathBuf>) -> Writer {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
        let first = doc.items.iter().position(|i| matches!(i, Item::P(_))).unwrap_or(0);
        Writer { doc, path, dirty: false, uid: N.fetch_add(1, std::sync::atomic::Ordering::Relaxed), cur: (first, 0), anchor: (first, 0), want_x: None, pending: None, undo: vec![], redo: vec![], last_edit: 0, zoom: crate::settings::num("doc_zoom").unwrap_or(100) as f32 / 100.0, scroll: 0.0, view: Rect::default(), lay: None, cache: HashMap::new(), pics: HashMap::new(), hits: Hits::default(), menu: Menu::None, modal: Modal::None, find: None, reveal: false, sdrag: false, words: None, saved_at: std::time::Instant::now() }
    }
    pub fn open(p: &Path) -> Result<Writer, String> {
        let data = std::fs::read(p).map_err(|e| format!("Couldn't read the file: {e}"))?;
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if ext == "docx" || ext == "docm" || data.starts_with(b"PK") || ext == "doc" { Ok(Writer::new(Doc::open(&data)?, Some(p.into()))) }
        else { let (t, _, _) = encoding_rs::UTF_8.decode(&data); Ok(Writer::new(Doc::from_text(&t), Some(p.into()))) }
    }
    fn k(&self) -> f32 { sf(96.0 / 72.0) * self.zoom } // pixels per point
    fn para(&self, i: usize) -> &Rc<Para> { match &self.doc.items[i] { Item::P(p) => p, _ => unreachable!() } }
    fn para_mut(&mut self, i: usize) -> &mut Para { match &mut self.doc.items[i] { Item::P(p) => { let p = Rc::make_mut(p); p.raw = None; p } _ => unreachable!() } }
    fn is_para(&self, i: usize) -> bool { matches!(self.doc.items.get(i), Some(Item::P(_))) }
    fn next_para(&self, i: usize) -> Option<usize> { (i + 1..self.doc.items.len()).find(|j| self.is_para(*j)) }
    fn prev_para(&self, i: usize) -> Option<usize> { (0..i).rev().find(|j| self.is_para(*j)) }
    fn sel(&self) -> (Pos, Pos) { (self.cur.min(self.anchor), self.cur.max(self.anchor)) }

    // ------------------------------------------------------------ layout
    fn look(&self, r: &Run, k: f32) -> Look {
        let mut size = r.half.unwrap_or(20.0) / 2.0 * k; let mut rise = 0.0;
        if r.vert != 0 { rise = if r.vert > 0 { -size * 0.33 } else { size * 0.14 }; size *= 0.65 }
        Look { f: Font { face: face_of(r.font.as_deref().unwrap_or("Times New Roman")), bold: r.b.unwrap_or(false), italic: r.i.unwrap_or(false), size }, col: 0xff000000 | r.color.unwrap_or(0), u: r.u.unwrap_or(false), strike: r.strike.unwrap_or(false), hl: r.hl, rise, caps: r.caps.unwrap_or(false), hidden: r.hidden.unwrap_or(false) }
    }
    fn lay_para(&self, p: &Para, pf: &ParaFmt, base: &Run, w: f32, k: f32, marker: &str) -> PLay {
        let mut looks: HashMap<u32, Look> = HashMap::new();
        let mut look = |f: u32| *looks.entry(f).or_insert_with(|| self.look(&self.doc.run(base, f), k));
        let x0 = pf.left.unwrap_or(0.0) * k; let x1 = (w - pf.right.unwrap_or(0.0) * k).max(x0 + 20.0);
        let first = x0 + pf.first.unwrap_or(0.0) * k;
        let tabs: Vec<(f32, u8)> = get(&p.ppr, "tabs").map(|t| { let mut v: Vec<(f32, u8)> = t.split("<w:tab ").skip(1).filter_map(|s| { let a = |n: &str| s.find(n).map(|i| s[i + n.len()..].split('"').next().unwrap_or("")); let pos: f32 = a("w:pos=\"")?.parse().ok()?; Some((pos / 20.0 * k, match a("w:val=\"")? { "right" | "end" => 2, "center" => 1, "clear" => return None, _ => 0 })) }).collect(); v.sort_by(|a, b| a.0.total_cmp(&b.0)); v }).unwrap_or_default();
        let n = p.chars.len();
        // width, ascent and line height of every character
        let mut adv = vec![0f32; n]; let mut asc = vec![(0f32, 0f32); n];
        for (i, c) in p.chars.iter().enumerate() {
            let l = look(c.f); let (a, d) = metrics(l.f); let g = line_gap(l.f);
            asc[i] = (a + g / 2.0, d + g / 2.0);
            if l.hidden { asc[i] = (0.0, 0.0); continue }
            match obj_of(c.c).map(|o| &self.doc.objs[o].kind) {
                Some(Kind::Image { w: iw, h: ih, .. }) => { let m = (x1 - x0) / (iw * k); let m = m.min(1.0); adv[i] = iw * k * m; asc[i] = (ih * k * m, d) }
                Some(Kind::Label(_)) => { adv[i] = width("[drawing]", l.f); }
                Some(_) => asc[i] = (0.0, 0.0),
                None => adv[i] = if c.c == '\n' || c.c == '\t' { 0.0 } else if l.caps { c.c.to_uppercase().map(|u| advance(u, l.f)).sum() } else { advance(c.c, l.f) },
            }
        }
        let end_look = look(p.chars.last().map_or(self.para_mark_fmt(p), |c| c.f));
        let mut lines = vec![]; let mut a = 0; let mut y = 0.0; let mut left = first;
        if !marker.is_empty() && pf.first.unwrap_or(0.0) >= 0.0 { left += width(marker, look(0).f) + 6.0 * k } else if !marker.is_empty() { left = x0.max(first + width(marker, look(0).f) + 3.0 * k) }
        loop {
            // fill one line
            let mut x = left; let mut i = a; let mut brk = None; let mut xs = vec![]; let mut hard = false;
            while i < n {
                let c = p.chars[i].c; xs.push(x);
                if c == '\n' { i += 1; hard = true; break }
                if let Some(Kind::PageBreak) = obj_of(c).map(|o| &self.doc.objs[o].kind) { i += 1; hard = true; break }
                if c == '\t' {
                    let seg: f32 = (i + 1..n).take_while(|j| !matches!(p.chars[*j].c, '\t' | '\n')).map(|j| adv[j]).sum();
                    let stop = tabs.iter().find(|t| t.0 > x + 0.5).copied().unwrap_or_else(|| { let d = 36.0 * k; if x < x0 - 1.0 { (x0, 0) } else { (((x + 0.5) / d).floor() * d + d, 0) } });
                    let to = match stop.1 { 2 => stop.0 - seg, 1 => stop.0 - seg / 2.0, _ => stop.0 };
                    x = to.max(x + 2.0 * k); i += 1; brk = Some(i); if x > x1 + 1.0 && i - 1 > a { i -= 1; xs.pop(); break } continue;
                }
                if x + adv[i] > x1 + 0.5 && c != ' ' && i > a {
                    if let Some(b) = brk { if b > a { i = b; xs.truncate(b - a); break } }
                    xs.pop(); break
                }
                x += adv[i]; i += 1;
                if c == ' ' || c == '-' || c == '\u{2013}' || c == '\u{2014}' || (c as u32) > 0x2e80 && (c as u32) < 0xE000 { brk = Some(i) }
            }
            let b = i; let last = b >= n;
            // position of the end of the line
            let end = if b > a { let j = b - 1; xs[j - a] + if p.chars[j].c == '\t' { 0.0 } else { adv[j] } } else { left };
            xs.push(end);
            let mut tail = b; while tail > a && p.chars[tail - 1].c == ' ' { tail -= 1 }
            let used = if tail > a { xs[tail - a] } else { left };
            let room = x1 - used;
            match pf.jc.unwrap_or(0) {
                1 => for v in &mut xs { *v += room / 2.0 }, 2 => for v in &mut xs { *v += room },
                3 if !last && !hard && room > 0.0 => { let sp = (a..tail).filter(|j| p.chars[*j].c == ' ').count(); if sp > 0 && !p.chars[a..b].iter().any(|c| c.c == '\t') { let each = room / sp as f32; let mut add = 0.0; for j in a..=b { xs[j - a] += add; if j < tail && p.chars[j].c == ' ' { add += each } } } }
                _ => {}
            }
            let (mut up, mut dn) = (0f32, 0f32);
            for j in a..b { up = up.max(asc[j].0); dn = dn.max(asc[j].1) }
            if up == 0.0 { let (p, d) = metrics(end_look.f); let g = line_gap(end_look.f) / 2.0; up = p + g; dn = d + g }
            let (h, base) = match pf.line { Some((v, 1)) => (v * k, (v * k - up - dn) / 2.0 + up), Some((v, 2)) => ((up + dn).max(v * k), up), Some((m, _)) => ((up + dn) * m, up + (up + dn) * (m - 1.0).min(0.0) / 2.0), None => (up + dn, up) };
            lines.push(PLine { a, b, y, h, base, xs }); y += h; a = b; left = x0;
            if last { if hard { lines.push(PLine { a: n, b: n, y, h, base, xs: vec![x0] }); y += h } break }
        }
        let m = if marker.is_empty() { None } else { let l = look(p.chars.iter().find(|c| !hidden(&self.doc, c.c)).map_or(0, |c| c.f)); Some((marker.to_string(), first, Look { u: false, strike: false, hl: None, ..l })) };
        PLay { lines, h: y, marker: m, looks, shade: pf.shade, x0: first.min(x0), x1, rule: pf.rule_below.unwrap_or(false) }
    }
    fn para_mark_fmt(&self, p: &Para) -> u32 { p.chars.last().map_or(0, |c| c.f) }

    fn marker(&self, num: (i32, usize), counts: &mut HashMap<i32, [i32; 9]>) -> String {
        let Some((key, lv)) = self.doc.nums.get(&num.0) else { return String::new() }; let Some(l) = lv.get(num.1) else { return String::new() };
        let c = counts.entry(*key).or_insert_with(|| { let mut c = [0; 9]; for (i, l) in lv.iter().enumerate().take(9) { c[i] = l.start - 1 } c });
        c[num.1] += 1; for j in num.1 + 1..9 { c[j] = lv.get(j).map_or(0, |l| l.start - 1) }
        if l.fmt == "bullet" { return l.text.chars().map(|c| match c as u32 { 0xf0b7 | 0xb7 => '•', 0xf0a7 | 0x25aa => '▪', 0x6f => '◦', 0xf0fc => '✓', 0xf0d8 => '▸', u if (0xe000..0xf8ff).contains(&u) => '•', _ => c }).collect() }
        if l.fmt == "none" { return String::new() }
        let mut out = String::new(); let mut it = l.text.chars().peekable();
        while let Some(ch) = it.next() {
            if ch == '%' { if let Some(d) = it.peek().and_then(|d| d.to_digit(10)) { it.next(); let j = (d as usize).saturating_sub(1); let v = c.get(j).copied().unwrap_or(1).max(if j < num.1 { 1 } else { 0 }); out += &number(v, lv.get(j).map_or("decimal", |l| l.fmt.as_str())); continue } } out.push(ch)
        }
        out
    }
    /// Lay out items[i..] until the matching end; returns blocks and the next index.
    fn flow(&mut self, mut i: usize, end: usize, w: f32, k: f32, counts: &mut HashMap<i32, [i32; 9]>) -> Vec<Block> {
        let mut out: Vec<Block> = vec![]; let mut gap = 0.0; let mut prev_style: Option<(String, bool)> = None; let mut brk = false;
        while i < end {
            match &self.doc.items[i] {
                Item::P(p) => {
                    let p = p.clone(); let (pf, base) = self.doc.resolve(&p);
                    let m = pf.num.map_or(String::new(), |n| self.marker(n, counts));
                    let key = (Rc::as_ptr(&p) as usize, (w * 8.0) as u32 ^ ((k * 4096.0) as u32) << 8, m.clone());
                    let pl = match self.cache.get(&key) { Some((_, l)) => l.clone(), None => { let l = Rc::new(self.lay_para(&p, &pf, &base, w, k, &m)); self.cache.insert(key, (p.clone(), l.clone())); l } };
                    let st = self.doc.para_style(&p).unwrap_or_default(); let ctx = pf.contextual.unwrap_or(false);
                    let same = prev_style.as_ref().map_or(false, |(s, _)| *s == st);
                    if same && prev_style.as_ref().map_or(false, |x| x.1) { gap = 0.0 }
                    gap += if same && ctx { 0.0 } else { pf.before.unwrap_or(0.0) * k };
                    if pf.break_before == Some(true) { brk = true }
                    for (li, l) in pl.lines.iter().enumerate() {
                        out.push(Block { before: if li == 0 { gap } else { 0.0 }, h: l.h, prims: vec![Prim::Line(i, pl.clone(), li, 0.0, 0.0)], brk }); brk = false;
                        if l.b > l.a && obj_of(p.chars[l.b - 1].c).map_or(false, |o| self.doc.objs[o].kind == Kind::PageBreak) { brk = true }
                    }
                    gap = pf.after.unwrap_or(0.0) * k; prev_style = Some((st, ctx)); i += 1;
                }
                Item::TblStart(_, cols, border) => {
                    let (cols, border) = (cols.clone(), *border); let total: f32 = cols.iter().sum::<f32>() * k; let sc = if total > w && total > 0.0 { w / total } else { 1.0 };
                    i += 1; prev_style = None;
                    loop {
                        match &self.doc.items[i] {
                            Item::TblEnd => { i += 1; break }
                            Item::Row(_) => {
                                i += 1; let mut col = 0; let mut x = 0.0; let mut cells = vec![]; let mut rh = 0f32;
                                while !matches!(self.doc.items[i], Item::RowEnd) {
                                    if let Item::Cell(_, info) = self.doc.items[i] {
                                        let mut d = 1; let mut e = i + 1; while d > 0 { match self.doc.items[e] { Item::Cell(..) => d += 1, Item::CellEnd => d -= 1, _ => {} } e += 1 }
                                        let cw = if cols.is_empty() { w / 3.0 } else { (col..col + info.span).filter_map(|c| cols.get(c)).sum::<f32>() * k * sc };
                                        let cw = if cw < 4.0 * k { 60.0 * k } else { cw }; let pad = 5.4 * k;
                                        let bl = self.flow(i + 1, e - 1, (cw - 2.0 * pad).max(10.0 * k), k, counts);
                                        let h: f32 = bl.iter().map(|b| b.before + b.h).sum::<f32>() + 2.0 * k; rh = rh.max(h);
                                        cells.push((x, cw, pad, info, bl)); x += cw; col += info.span; i = e;
                                    } else { i += 1 }
                                }
                                i += 1; let mut prims = vec![];
                                for (x, cw, pad, info, bl) in cells {
                                    prims.push(Prim::Box(x, 0.0, cw, rh, info.shade, border));
                                    let mut y = 1.0 * k;
                                    for b in bl { y += b.before; for p in b.prims { prims.push(match p { Prim::Line(a, l, li, px, py) => Prim::Line(a, l, li, px + x + pad, py + y), Prim::Box(a, b, c, d, e, f) => Prim::Box(a + x + pad, b + y, c, d, e, f) }) } y += b.h }
                                }
                                out.push(Block { before: gap, h: rh, prims, brk }); gap = 0.0; brk = false;
                            }
                            _ => i += 1,
                        }
                    }
                }
                _ => i += 1,
            }
        }
        out
    }
    fn layout(&mut self) {
        if self.lay.is_some() { return }
        let k = self.k(); let pg = self.doc.page; let w = (pg[0] - pg[3] - pg[5]) * k;
        if self.cache.len() > 20000 { self.cache.clear() }
        let n = self.doc.items.len(); let blocks = self.flow(0, n, w, k, &mut HashMap::new());
        let (ph, gap) = (pg[1] * k, sf(18.0)); let (top, room) = (pg[2] * k, (pg[1] - pg[2] - pg[4]) * k);
        let mut l = Layout { lines: vec![], boxes: vec![], pages: 1 }; let mut y = 0.0;
        for b in blocks {
            let before = if y == 0.0 && l.pages > 1 { 0.0 } else { b.before };
            if y > 0.0 && (b.brk || y + before + b.h > room + 0.5) { l.pages += 1; y = 0.0 } else { y += before }
            let oy = (l.pages - 1) as f32 * (ph + gap) + gap + top + y;
            for p in b.prims { match p { Prim::Line(item, pl, li, x, yy) => l.lines.push(Placed { item, pl, li, x, y: oy + yy }), Prim::Box(x, yy, bw, bh, s, bd) => l.boxes.push((x, oy + yy, bw, bh, s, bd)) } }
            y += b.h;
            // a table row taller than a page still has to push what follows along
            while y > room + 0.5 { y -= room; l.pages += 1; if y <= room { break } }
        }
        self.lay = Some(l);
        if self.words.is_none() { self.words = Some(self.doc.text().split_whitespace().count()) }
    }
    fn page_x(&self) -> f32 { let pw = self.doc.page[0] * self.k(); self.view.x as f32 + ((self.view.w as f32 - pw) / 2.0).max(sf(8.0)) }
    fn text_x(&self) -> f32 { self.page_x() + self.doc.page[5] * self.k() }
    fn max_scroll(&self) -> f32 { let l = self.lay.as_ref().map_or(1, |l| l.pages) as f32; (l * (self.doc.page[1] * self.k() + sf(18.0)) + sf(18.0) - self.view.h as f32).max(0.0) }
    /// Index of the placed line holding a position.
    fn line_at(&self, p: Pos) -> Option<usize> { let l = self.lay.as_ref()?; let mut best = None; for (i, q) in l.lines.iter().enumerate() { if q.item == p.0 { let pl = &q.pl.lines[q.li]; if p.1 >= pl.a { best = Some(i); if p.1 < pl.b { break } } else if best.is_none() { best = Some(i) } } else if best.is_some() { break } } best }
    fn caret(&self) -> Option<(f32, f32, f32)> { let i = self.line_at(self.cur)?; let q = &self.lay.as_ref()?.lines[i]; let l = &q.pl.lines[q.li]; Some((q.x + l.xs[(self.cur.1.max(l.a) - l.a).min(l.xs.len() - 1)], q.y, l.h)) }
    fn pos_in_line(&self, li: usize, x: f32) -> Pos {
        let q = &self.lay.as_ref().unwrap().lines[li]; let l = &q.pl.lines[q.li]; let x = x - q.x; let mut i = 0; let n = l.b - l.a;
        while i < n && (l.xs[i] + l.xs[i + 1]) / 2.0 < x { i += 1 }
        // stay on this line: the end of a wrapped line belongs to the next one
        let full = self.para(q.item).chars.len(); if l.a + i == l.b && l.b < full && i > 0 { i -= 1 }
        (q.item, l.a + i)
    }
    fn hit(&self, x: i32, y: i32) -> Option<Pos> {
        let l = self.lay.as_ref()?; let yy = (y - self.view.y) as f32 + self.scroll; let xx = x as f32 - self.text_x();
        let mut best = None; let mut bd = f32::MAX;
        for (i, q) in l.lines.iter().enumerate() { let h = q.pl.lines[q.li].h; let dy = if yy < q.y { q.y - yy } else if yy > q.y + h { yy - q.y - h } else { 0.0 }; let (a, b) = (q.x + q.pl.x0, q.x + q.pl.x1); let dx = if xx < a { a - xx } else if xx > b { xx - b } else { 0.0 }; let d = dy * 10.0 + dx; if d < bd { bd = d; best = Some(i) } }
        best.map(|i| self.pos_in_line(i, xx))
    }

    // ------------------------------------------------------------ editing
    fn touch(&mut self) { self.lay = None; self.dirty = true; self.words = None; self.reveal = true; self.want_x = None }
    /// Remember the current state for undo. Runs of typing (same `kind`) share one step.
    fn mark(&mut self, kind: u8) { if kind == 0 || kind != self.last_edit || self.undo.is_empty() { self.undo.push((self.doc.items.clone(), self.cur)); if self.undo.len() > 300 { self.undo.remove(0); } } self.last_edit = kind; self.redo.clear() }
    fn swap(&mut self, undo: bool) { let (a, b) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) }; if let Some((it, p)) = a.pop() { b.push((std::mem::replace(&mut self.doc.items, it), self.cur)); self.cur = p; self.anchor = p; self.last_edit = 0; self.pending = None; self.touch() } }
    fn cell_of(&self, i: usize) -> usize { let mut d = 0; for j in (0..i).rev() { match self.doc.items[j] { Item::CellEnd => d += 1, Item::Cell(..) => { if d == 0 { return j + 1 } d -= 1 } _ => {} } } 0 }
    /// Delete the selection. Text inside tables is emptied but the table itself stays.
    fn delete_sel(&mut self) -> bool {
        let (a, b) = self.sel(); if a == b { return false }
        if a.0 == b.0 { self.para_mut(a.0).chars.drain(a.1..b.1); }
        else if self.cell_of(a.0) == self.cell_of(b.0) {
            let tail = self.para(b.0).chars[b.1..].to_vec(); let q = self.para_mut(a.0); q.chars.truncate(a.1); q.chars.extend(tail);
            // Keep section breaks and other invisible pieces that sat between the two paragraphs.
            let keep: Vec<Item> = self.doc.items[a.0 + 1..=b.0].iter().filter(|i| matches!(i, Item::Raw(_))).cloned().collect();
            self.doc.items.splice(a.0 + 1..=b.0, keep);
        } else {
            for i in a.0..=b.0 { if self.is_para(i) { let n = self.para(i).chars.len(); let (s, e) = (if i == a.0 { a.1 } else { 0 }, if i == b.0 { b.1 } else { n }); if s < e { self.para_mut(i).chars.drain(s..e); } } }
        }
        self.cur = a; self.anchor = a; self.touch(); true
    }
    fn fmt_here(&self) -> u32 {
        if let Some(f) = self.pending { return f } let (a, b) = self.sel(); let c = &self.para(a.0).chars;
        let vis = |j: usize| obj_of(c[j].c).is_none();
        if a != b { if let Some(j) = (a.1..c.len()).find(|j| vis(*j)) { return c[j].f } }
        if let Some(j) = (0..a.1.min(c.len())).rev().find(|j| vis(*j)) { return c[j].f }
        (a.1..c.len()).find(|j| vis(*j)).map_or(0, |j| c[j].f)
    }
    fn type_str(&mut self, s: &str) { let f = self.fmt_here(); self.delete_sel(); let (i, o) = self.cur; let v: Vec<Ch> = s.chars().map(|c| Ch { c, f }).collect(); let n = v.len(); self.para_mut(i).chars.splice(o..o, v); self.cur.1 += n; self.anchor = self.cur; self.touch() }
    fn enter(&mut self) {
        let f = self.fmt_here(); self.delete_sel(); let (i, o) = self.cur;
        // Enter on an empty list line ends the list, like Word.
        if self.para(i).chars.is_empty() && get(&self.para(i).ppr, "numPr").is_some() { let q = self.para_mut(i); set_p(&mut q.ppr, "numPr", None); set_p(&mut q.ppr, "ind", None); if get(&q.ppr, "pStyle").map_or(false, |s| s.contains("ListParagraph")) { set_p(&mut q.ppr, "pStyle", None) } return self.touch() }
        let head = self.doc.style_name(self.para(i)); let q = self.para_mut(i); let rest = q.chars.split_off(o); let at_end = rest.is_empty();
        let mut n = Para { open: String::new(), ppr: q.ppr.clone(), chars: rest, raw: None };
        // a section break stored on this paragraph belongs to the later half
        if get(&q.ppr, "sectPr").is_some() { set_p(&mut q.ppr, "sectPr", None) }
        set_p(&mut n.ppr, "pageBreakBefore", None);
        if at_end && (head.starts_with("heading") || head == "title") { set_p(&mut n.ppr, "pStyle", None); self.pending = None } else if at_end { self.pending = Some(f) }
        self.doc.items.insert(i + 1, Item::P(Rc::new(n))); self.cur = (i + 1, 0); self.anchor = self.cur; let p = self.pending; self.touch(); self.pending = p;
    }
    fn backspace(&mut self) {
        if self.delete_sel() { return } let (i, o) = self.cur;
        if o > 0 {
            let mut j = o - 1; while j > 0 && hidden(&self.doc, self.para(i).chars[j].c) { j -= 1 }
            if !hidden(&self.doc, self.para(i).chars[j].c) { self.para_mut(i).chars.remove(j); self.cur = (i, j); self.anchor = self.cur; return self.touch() }
        }
        if get(&self.para(i).ppr, "numPr").is_some() { let q = self.para_mut(i); set_p(&mut q.ppr, "numPr", None); set_p(&mut q.ppr, "ind", None); return self.touch() }
        self.join(i)
    }
    /// Join paragraph `i` onto the one before it (only within the same cell / body).
    fn join(&mut self, i: usize) {
        let Some(p) = self.prev_para(i) else { return }; if self.doc.items[p + 1..i].iter().any(|x| !matches!(x, Item::Raw(_))) { return }
        let tail = self.para(i).chars.clone(); let sect = get(&self.para(i).ppr, "sectPr").map(|s| s.to_string()); let n = self.para(p).chars.len();
        if n == 0 { let ppr = self.para(i).ppr.clone(); self.para_mut(p).ppr = ppr } let q = self.para_mut(p); q.chars.extend(tail); if sect.is_some() { set_p(&mut q.ppr, "sectPr", sect) }
        self.doc.items.remove(i); self.cur = (p, n); self.anchor = self.cur; self.touch()
    }
    fn delete_fwd(&mut self) { if self.delete_sel() { return } let (i, o) = self.cur; let mut j = o; let n = self.para(i).chars.len(); while j < n && hidden(&self.doc, self.para(i).chars[j].c) { j += 1 } if j < n { self.para_mut(i).chars.remove(j); self.touch() } else if let Some(q) = self.next_para(i) { self.join(q) } }
    fn selected(&self) -> Vec<(usize, usize, usize)> { let (a, b) = self.sel(); (a.0..=b.0).filter(|i| self.is_para(*i)).map(|i| (i, if i == a.0 { a.1 } else { 0 }, if i == b.0 { b.1 } else { self.para(i).chars.len() })).collect() }
    fn set_char(&mut self, n: &str, raw: Option<String>) {
        let twin = match n { "b" => Some("bCs"), "i" => Some("iCs"), "sz" => Some("szCs"), _ => None }; let has = self.sel().0 != self.sel().1;
        let change = |d: &mut Doc, f: u32| { let f = d.fmt_with(f, n, raw.clone()); match twin { Some(t) => d.fmt_with(f, t, raw.as_ref().map(|r| r.replace(&format!("w:{n}"), &format!("w:{t}")))), None => f } };
        if !has { let f = self.fmt_here(); self.pending = Some(change(&mut self.doc, f)); return }
        self.mark(0);
        for (i, a, b) in self.selected() { let mut map = HashMap::new(); for j in a..b { let f = self.para(i).chars[j].f; let g = match map.get(&f) { Some(g) => *g, None => { let g = change(&mut self.doc, f); map.insert(f, g); g } }; self.para_mut(i).chars[j].f = g } }
        self.touch()
    }
    fn run_here(&self) -> Run { let (_, base) = self.doc.resolve(self.para(self.sel().0 .0)); self.doc.run(&base, self.fmt_here()) }
    fn toggle(&mut self, n: &str, now: bool) { let raw = match (n, now) { ("u", false) => "<w:u w:val=\"single\"/>".into(), ("u", true) => "<w:u w:val=\"none\"/>".into(), (_, false) => format!("<w:{n}/>"), _ => format!("<w:{n} w:val=\"0\"/>") }; self.set_char(n, Some(raw)) }
    fn set_para(&mut self, f: impl Fn(&mut Props)) { self.mark(0); for (i, _, _) in self.selected() { f(&mut self.para_mut(i).ppr) } self.touch() }
    fn list(&mut self, bullet: bool) {
        let cur = self.doc.resolve(self.para(self.sel().0 .0)).0.num; let is = cur.and_then(|n| self.doc.nums.get(&n.0).and_then(|x| x.1.get(n.1))).map(|l| l.fmt == "bullet");
        if is == Some(bullet) { return self.set_para(|p| { set_p(p, "numPr", None); set_p(p, "ind", None); if get(p, "pStyle").map_or(false, |s| s.contains("ListParagraph")) { set_p(p, "pStyle", None) } }) }
        // carry on the list directly above if it is the same kind
        let above = self.prev_para(self.sel().0 .0).and_then(|i| self.doc.resolve(self.para(i)).0.num).filter(|n| self.doc.nums.get(&n.0).and_then(|x| x.1.get(n.1)).map(|l| l.fmt == "bullet") == Some(bullet)).map(|n| n.0);
        let id = above.unwrap_or_else(|| self.doc.new_list(bullet)); let st = self.doc.style_id("list paragraph");
        self.set_para(|p| { set_p(p, "numPr", Some(format!("<w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"{id}\"/></w:numPr>"))); set_p(p, "ind", None); if get(p, "pStyle").is_none() { if let Some(s) = &st { set_p(p, "pStyle", Some(format!("<w:pStyle w:val=\"{s}\"/>"))) } } });
    }
    fn indent(&mut self, d: i32) {
        let pf = self.doc.resolve(self.para(self.sel().0 .0)).0;
        if let Some((id, l)) = pf.num { let l = (l as i32 + d).clamp(0, 8); self.set_para(|p| set_p(p, "numPr", Some(format!("<w:numPr><w:ilvl w:val=\"{l}\"/><w:numId w:val=\"{id}\"/></w:numPr>")))) }
        else { let v = ((pf.left.unwrap_or(0.0) * 20.0) as i32 + d * 720).max(0); self.set_para(|p| set_p(p, "ind", Some(format!("<w:ind w:left=\"{v}\"/>")))) }
    }
    fn copy(&self, cx: &mut Cx) {
        let (a, b) = self.sel(); if a == b { return } let mut plain = String::new(); let mut rich: Rich = vec![];
        for (n, (i, s, e)) in self.selected().into_iter().enumerate() { if n > 0 { plain.push('\n') } let mut r = vec![]; for c in &self.para(i).chars[s..e] { if obj_of(c.c).is_none() { plain.push(c.c) } r.push((c.c, self.doc.fmts[c.f as usize].clone())) } rich.push(r) }
        cx.clip = plain.clone(); cx.rich = Some((plain, self.uid, rich));
    }
    fn paste(&mut self, cx: &mut Cx) {
        if cx.clip.is_empty() { return } self.mark(0);
        let rich = match &cx.rich { Some((p, uid, r)) if *p == cx.clip => { let same = *uid == self.uid; Some(r.iter().map(|l| l.iter().filter(|c| same || obj_of(c.0).is_none()).map(|(c, p)| Ch { c: *c, f: self.doc.fmt(p.clone()) }).collect::<Vec<_>>()).collect::<Vec<_>>()) } _ => None };
        let f = self.fmt_here(); let lines = rich.unwrap_or_else(|| cx.clip.replace('\r', "").split('\n').map(|l| l.chars().filter(|c| *c >= ' ' || *c == '\t').map(|c| Ch { c, f }).collect()).collect());
        self.delete_sel();
        for (n, l) in lines.into_iter().enumerate() { if n > 0 { self.enter() } let (i, o) = self.cur; let k = l.len(); self.para_mut(i).chars.splice(o..o, l); self.cur.1 += k; self.anchor = self.cur }
        self.pending = None; self.touch()
    }
    fn step(&self, p: Pos, d: i32) -> Pos {
        let (mut i, mut o) = p;
        loop {
            let n = self.para(i).chars.len();
            if d > 0 { if o < n { o += 1 } else if let Some(j) = self.next_para(i) { return (j, 0) } else { return (i, o) } } else if o > 0 { o -= 1 } else if let Some(j) = self.prev_para(i) { i = j; return (i, self.para(i).chars.len()) } else { return (i, o) }
            let skip = if d > 0 { o > 0 && hidden(&self.doc, self.para(i).chars[o - 1].c) } else { o < self.para(i).chars.len() && hidden(&self.doc, self.para(i).chars[o].c) };
            if !skip { return (i, o) }
        }
    }
    fn word(&self, mut p: Pos, d: i32) -> Pos { let w = |p: Pos| self.para(p.0).chars.get(p.1).map_or(false, |c| c.c.is_alphanumeric() || c.c == '\'' || c.c == '’'); for _ in 0..4000 { let q = self.step(p, d); if q == p { return p } if q.0 != p.0 { return q } p = q; let before = p.1 > 0 && w((p.0, p.1 - 1)); if w(p) && !before { return p } if d < 0 && p.1 == 0 { return p } } p }
    fn vertical(&mut self, d: i32) {
        self.layout(); let Some(i) = self.line_at(self.cur) else { return }; let x = self.want_x.unwrap_or_else(|| self.caret().map_or(0.0, |c| c.0));
        let l = self.lay.as_ref().unwrap(); let y = l.lines[i].y; let mut j = i as i32; let n = l.lines.len() as i32;
        // inside tables several lines share a height; pick the next one that really is above/below
        let mut best: Option<(usize, f32, f32)> = None;
        loop { j += d; if j < 0 || j >= n { break } let q = &l.lines[j as usize]; if (q.y - y) * d as f32 <= 0.5 { continue } let dy = (q.y - y).abs(); if let Some(b) = best { if dy > b.1 + 1.0 && (j - i as i32).abs() > 60 { break } } let (a, b) = (q.x + q.pl.x0, q.x + q.pl.x1); let dx = if x < a { a - x } else if x > b { x - b } else { 0.0 }; if best.map_or(true, |b| dy < b.1 - 0.5 || (dy - b.1).abs() <= 0.5 && dx < b.2) { best = Some((j as usize, dy, dx)) } if dx == 0.0 && best.map_or(false, |b| b.0 == j as usize) && dy < 300.0 && self.cell_of(q.item) == 0 { break } }
        if let Some((j, ..)) = best { self.cur = self.pos_in_line(j, x) }
        self.want_x = Some(x); self.reveal = true
    }
    fn find_next(&mut self) -> bool {
        let Some(f) = &self.find else { return false }; let t: Vec<char> = f.text().to_lowercase().chars().collect(); if t.is_empty() { return true }
        let paras: Vec<usize> = (0..self.doc.items.len()).filter(|i| self.is_para(*i)).collect(); let s = paras.iter().position(|i| *i == self.sel().1 .0).unwrap_or(0);
        for n in 0..=paras.len() { let i = paras[(s + n) % paras.len()]; let vis: Vec<(usize, char)> = self.para(i).chars.iter().enumerate().filter(|(_, c)| obj_of(c.c).is_none()).map(|(j, c)| (j, c.c.to_lowercase().next().unwrap())).collect();
            let from = if n == 0 { self.sel().1 .1 } else { 0 };
            for w in vis.windows(t.len()) { if w[0].0 >= from && w.iter().zip(&t).all(|(a, b)| a.1 == *b) { self.anchor = (i, w[0].0); self.cur = (i, w[t.len() - 1].0 + 1); self.reveal = true; return true } } }
        false
    }

    // ------------------------------------------------------------ saving
    fn write_to(&mut self, p: &Path) -> Result<(), String> {
        let txt = p.extension().map_or(false, |e| !e.eq_ignore_ascii_case("docx") && !e.eq_ignore_ascii_case("docm"));
        let data = if txt { self.doc.text().into_bytes() } else { self.doc.save()? };
        crate::files::write_safe(p, &data)?; self.dirty = false; self.path = Some(p.into()); Ok(())
    }
    fn ask_name(&mut self, then_close: bool) {
        let guess: String = self.doc.text().lines().find(|l| !l.trim().is_empty()).unwrap_or("Untitled").chars().filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-').take(40).collect();
        let mut f = Field::new(guess.trim()); f.all(); self.modal = Modal::Name { f, place: 0, then_close, err: String::new() }
    }
    fn save(&mut self, cx: &mut Cx, then_close: bool) {
        match self.path.clone() { Some(p) => match self.write_to(&p) { Ok(()) => { cx.toast("Saved"); if then_close { cx.cmds.push(Cmd::ForceClose) } } Err(e) => { self.modal = Modal::None; cx.toast(format!("Not saved: {e}")) } }, None => self.ask_name(then_close) }
    }
    fn modal_ok(&mut self, cx: &mut Cx) {
        let Modal::Name { f, place, then_close, .. } = &self.modal else { return }; let (name, place, close) = (f.text(), *place, *then_close);
        let name: String = name.trim().chars().filter(|c| !"/\\:*?\"<>|".contains(*c)).collect(); let name = name.trim_end_matches('.').to_string();
        let mut err = |e: String| if let Modal::Name { err, .. } = &mut self.modal { *err = e };
        if name.is_empty() { return err("Type a name first".into()) }
        let name = if name.to_lowercase().ends_with(".docx") || name.to_lowercase().ends_with(".txt") { name } else { name + ".docx" };
        let places = crate::files::stores(); let Some(d) = places.get(place) else { return }; let p = d.path.join(&name);
        if p.exists() && self.path.as_ref() != Some(&p) { return err(format!("“{name}” already exists. Pick another name.")) }
        match self.write_to(&p) { Ok(()) => { self.modal = Modal::None; cx.toast(format!("Saved to {}", d.name)); if close { cx.cmds.push(Cmd::ForceClose) } } Err(e) => if let Modal::Name { err, .. } = &mut self.modal { *err = e } }
    }

    fn act(&mut self, a: Act, cx: &mut Cx) {
        let r = self.run_here(); let was = std::mem::replace(&mut self.menu, Menu::None);
        match a {
            Act::Save => self.save(cx, false), Act::Undo => self.swap(true), Act::Redo => self.swap(false),
            Act::StyleMenu => if was != Menu::Style { self.menu = Menu::Style }, Act::FontMenu => if was != Menu::Font { self.menu = Menu::Font }, Act::ColMenu => if was != Menu::Colour { self.menu = Menu::Colour },
            Act::Bigger | Act::Smaller => { let h = r.half.unwrap_or(22.0); let st = [16., 18., 20., 22., 24., 28., 32., 36., 40., 48., 56., 72., 96., 144.]; let v = if a == Act::Bigger { st.iter().find(|x| **x > h) } else { st.iter().rev().find(|x| **x < h) }; if let Some(v) = v { self.set_char("sz", Some(format!("<w:sz w:val=\"{v}\"/>"))) } }
            Act::B => self.toggle("b", r.b == Some(true)), Act::I => self.toggle("i", r.i == Some(true)), Act::U => self.toggle("u", r.u == Some(true)),
            Act::Align(j) => self.set_para(|p| set_p(p, "jc", Some(format!("<w:jc w:val=\"{}\"/>", ["left", "center", "right", "both"][j as usize])))),
            Act::List(b) => self.list(b),
            Act::Table => { self.mark(0); let t = self.doc.table(3, 3); let at = self.cur.0 + 1; if self.cell_of(self.cur.0) == 0 { let n = t.len(); self.doc.items.splice(at..at, t); self.doc.items.insert(at + n, Item::P(Rc::new(Para::default()))); self.cur = (self.next_para(at).unwrap(), 0); self.anchor = self.cur; self.touch() } else { cx.toast("Tables can't go inside another table") } }
            Act::Find => { self.find = Some(Field::default()) } Act::FindClose => self.find = None, Act::FindNext => if !self.find_next() { cx.toast("Not found") },
            Act::Style(i) => { let id = self.doc.style_id(TYPE_STYLES[i].0); self.set_para(|p| set_p(p, "pStyle", id.as_ref().map(|s| format!("<w:pStyle w:val=\"{s}\"/>")))) }
            Act::FontN(i) => { let n = FONTS[i].0; self.set_char("rFonts", Some(format!("<w:rFonts w:ascii=\"{n}\" w:hAnsi=\"{n}\" w:cs=\"{n}\"/>"))) }
            Act::Colour(i) => self.set_char("color", Some(format!("<w:color w:val=\"{:06X}\"/>", COLOURS[i]))),
            Act::Highlight => self.set_char("highlight", if r.hl.is_some() { None } else { Some("<w:highlight w:val=\"yellow\"/>".into()) }),
            Act::ZoomIn | Act::ZoomOut => { let f = self.scroll / (self.max_scroll() + 1.0); self.zoom = (self.zoom * if a == Act::ZoomIn { 1.1 } else { 1.0 / 1.1 }).clamp(0.4, 3.0); if (self.zoom - 1.0).abs() < 0.04 { self.zoom = 1.0 } self.lay = None; self.pics.clear(); self.cache.clear(); self.layout(); self.scroll = f * self.max_scroll() }
            Act::Modal(n) => match (&self.modal, n) { (Modal::Unsaved, 0) => { self.modal = Modal::None; self.save(cx, true) } (Modal::Unsaved, 1) => cx.cmds.push(Cmd::ForceClose), (Modal::Name { .. }, 0) => self.modal_ok(cx), _ => self.modal = Modal::None },
            Act::Place(i) => if let Modal::Name { place, .. } = &mut self.modal { *place = i },
            Act::Page | Act::NameField | Act::Cover => {}
        }
    }
    fn key(&mut self, k: Key, cx: &mut Cx) {
        if let Modal::Name { f, err, .. } = &mut self.modal { if k.code == key::ENTER { self.modal_ok(cx) } else if k.code == key::ESC { self.modal = Modal::None } else { f.key(k, cx); err.clear() } return }
        if let Modal::Unsaved = self.modal { if k.code == key::ENTER { self.act(Act::Modal(0), cx) } else if k.code == key::ESC { self.modal = Modal::None } return }
        if k.is('s') && !k.shift { return self.save(cx, false) } if k.is('s') { return self.ask_name(false) }
        if k.is('f') { return self.act(Act::Find, cx) }
        if let Some(f) = &mut self.find { match k.code { key::ESC => self.find = None, key::ENTER => self.act(Act::FindNext, cx), _ => { f.key(k, cx); } } return }
        if self.menu != Menu::None && k.code == key::ESC { self.menu = Menu::None; return }
        let r = || self.run_here();
        if k.ctrl && !k.alt { match k.ch.map(|c| c.to_ascii_lowercase()) {
            Some('z') if k.shift => return self.swap(false), Some('z') => return self.swap(true), Some('y') => return self.swap(false),
            Some('b') => { let v = r().b == Some(true); return self.toggle("b", v) } Some('i') => { let v = r().i == Some(true); return self.toggle("i", v) } Some('u') => { let v = r().u == Some(true); return self.toggle("u", v) }
            Some('a') => { self.anchor = (self.doc.items.iter().position(|i| matches!(i, Item::P(_))).unwrap(), 0); let l = self.prev_para(self.doc.items.len()).unwrap(); self.cur = (l, self.para(l).chars.len()); return }
            Some('c') => return self.copy(cx), Some('x') => { self.copy(cx); self.mark(0); self.delete_sel(); return } Some('v') => return self.paste(cx),
            Some('l') => return self.act(Act::Align(0), cx), Some('e') => return self.act(Act::Align(1), cx), Some('r') => return self.act(Act::Align(2), cx), Some('j') => return self.act(Act::Align(3), cx),
            Some('=') | Some('+') => return self.act(Act::ZoomIn, cx), Some('-') => return self.act(Act::ZoomOut, cx), Some('0') => { self.zoom = 1.0; return self.act(Act::ZoomIn, cx) }
            _ => {} } }
        let mut moved = true; let wx = self.want_x;
        match k.code {
            key::LEFT => { let (a, b) = self.sel(); self.cur = if k.ctrl { self.word(self.cur, -1) } else if a != b && !k.shift { a } else { self.step(self.cur, -1) } }
            key::RIGHT => { let (a, b) = self.sel(); self.cur = if k.ctrl { self.word(self.cur, 1) } else if a != b && !k.shift { b } else { self.step(self.cur, 1) } }
            key::UP => self.vertical(-1), key::DOWN => self.vertical(1),
            key::PGUP => for _ in 0..25 { self.vertical(-1) }, key::PGDN => for _ in 0..25 { self.vertical(1) },
            key::HOME if k.ctrl => self.cur = (self.doc.items.iter().position(|i| matches!(i, Item::P(_))).unwrap(), 0),
            key::END if k.ctrl => { let l = self.prev_para(self.doc.items.len()).unwrap(); self.cur = (l, self.para(l).chars.len()) }
            key::HOME | key::END => { self.layout(); if let Some(i) = self.line_at(self.cur) { let q = &self.lay.as_ref().unwrap().lines[i]; let l = &q.pl.lines[q.li]; let n = self.para(q.item).chars.len(); self.cur.1 = if k.code == key::HOME { l.a } else if l.b == n { n } else { l.b - 1 } } }
            _ => moved = false,
        }
        if moved { if !k.shift { self.anchor = self.cur } if !matches!(k.code, key::UP | key::DOWN | key::PGUP | key::PGDN) { self.want_x = None } else if self.want_x.is_none() { self.want_x = wx } self.pending = None; self.last_edit = 0; self.reveal = true; return }
        match k.code {
            key::ENTER if k.ctrl => { self.mark(0); if let Some(c) = self.doc.object("<w:br w:type=\"page\"/>", Kind::PageBreak, true) { let mut b = [0; 4]; self.type_str(c.encode_utf8(&mut b)); } }
            key::ENTER if k.shift => { self.mark(0); self.type_str("\n") }
            key::ENTER => { self.mark(0); self.enter() }
            key::BACK => { self.mark(2); self.backspace() } key::DEL => { self.mark(3); self.delete_fwd() }
            key::TAB => { let cell = self.cell_of(self.cur.0); if cell > 0 { if let Some(j) = if k.shift { self.prev_para(cell - 1) } else { let mut e = self.cur.0; while !matches!(self.doc.items[e], Item::CellEnd) { e += 1 } self.next_para(e) } { self.cur = (j, 0); self.anchor = self.cur; self.reveal = true } } else if self.cur.1 == 0 && self.doc.resolve(self.para(self.cur.0)).0.num.is_some() || k.shift || self.sel().0 .0 != self.sel().1 .0 { self.indent(if k.shift { -1 } else { 1 }) } else { self.mark(0); self.type_str("\t") } }
            _ => if let Some(ch) = k.ch { if (!k.ctrl || k.alt) && ch >= ' ' {
                self.mark(if ch == ' ' { 0 } else { 1 }); if ch == ' ' { self.last_edit = 1 }
                let mut b = [0; 4]; self.type_str(ch.encode_utf8(&mut b));
                // "- " or "1. " at the start of a line turns into a list
                if ch == ' ' && self.doc.resolve(self.para(self.cur.0)).0.num.is_none() { let t: String = self.para(self.cur.0).chars[..self.cur.1].iter().map(|c| c.c).collect(); let bl = match t.as_str() { "- " | "* " => Some(true), "1. " => Some(false), _ => None }; if let Some(b) = bl { let n = self.cur.1; self.mark(0); self.para_mut(self.cur.0).chars.drain(..n); self.cur.1 = 0; self.anchor = self.cur; let d = self.undo.len(); self.list(b); self.undo.truncate(d) } }
            } }
        }
    }

    // ------------------------------------------------------------ drawing
    fn draw_page(&mut self, c: &mut Canvas, cx: &Cx) {
        let v = self.view; let k = self.k(); let old = c.push_clip(v); c.fill(v, col::desk());
        self.layout(); let (px, tx) = (self.page_x(), self.text_x()); let (pw, ph, gap) = (self.doc.page[0] * k, self.doc.page[1] * k, sf(18.0));
        if std::mem::take(&mut self.reveal) { if let Some((_, y, h)) = self.caret() { let m = sf(30.0); if y - m < self.scroll { self.scroll = y - m } if y + h + m > self.scroll + v.h as f32 { self.scroll = y + h + m - v.h as f32 } } }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll()); let oy = v.y as f32 - self.scroll;
        let lay = self.lay.take().unwrap();
        for p in 0..lay.pages { let r = Rect::new(px as i32, (oy + gap + p as f32 * (ph + gap)) as i32, pw as i32, ph as i32); if r.inter(v).empty() { continue } c.fill(Rect::new(r.x + s(2), r.y + s(2), r.w, r.h), 0x22000000); c.fill(r, 0xffffffff) }
        for (x, y, w, h, sh, bd) in &lay.boxes {
            let r = Rect::new((tx + x).round() as i32, (oy + y).round() as i32, 0, 0); let (x2, y2) = ((tx + x + w).round() as i32, (oy + y + h).round() as i32); let r = Rect::new(r.x, r.y, x2 - r.x, y2 - r.y); if r.inter(v).empty() { continue }
            if let Some(s) = sh { c.fill(r, 0xff000000 | s) }
            if *bd { let g = 0xff8a9496; c.fill(Rect::new(r.x, r.y, r.w + 1, 1), g); c.fill(Rect::new(r.x, r.y + r.h, r.w + 1, 1), g); c.fill(Rect::new(r.x, r.y, 1, r.h), g); c.fill(Rect::new(r.x + r.w, r.y, 1, r.h), g) }
        }
        let (sa, sb) = self.sel();
        for q in &lay.lines {
            let l = &q.pl.lines[q.li]; let y = oy + q.y; if y > (v.y + v.h) as f32 { if self.cell_of(q.item) == 0 { break } continue } if y + l.h < v.y as f32 { continue }
            let p = self.para(q.item).clone(); let x = tx + q.x; let base = y + l.base;
            if let Some(sh) = q.pl.shade { c.fill(Rect::new((x + q.pl.x0) as i32, y as i32, (q.pl.x1 - q.pl.x0) as i32, l.h.ceil() as i32), 0xff000000 | sh) }
            if q.pl.rule && q.li + 1 == q.pl.lines.len() { c.fill(Rect::new((x + q.pl.x0) as i32, (y + l.h) as i32, (q.pl.x1 - q.pl.x0) as i32, s(1)), 0xff7a8588) }
            if q.li == 0 { if let Some((m, mx, lk)) = &q.pl.marker { c.text(x + mx, base, m, lk.f, lk.col); } }
            for j in l.a..l.b {
                let ch = p.chars[j]; let lk = q.pl.looks[&ch.f]; let (x0, x1) = (x + l.xs[j - l.a], x + l.xs[j - l.a + 1]);
                if let Some(h) = lk.hl { c.fill(Rect::new(x0 as i32, y as i32, x1.ceil() as i32 - x0 as i32, l.h as i32), 0xff000000 | h) }
                if lk.hidden { continue }
                if let Some(o) = obj_of(ch.c) { match &self.doc.objs[o].kind {
                    Kind::Image { rid, w, h } => { let m = ((x1 - x0) / (w * k)).min(1.0); let (iw, ih) = ((w * k * m) as i32, (h * k * m) as i32); let rid = rid.clone(); let key = (rid.clone(), iw as u32); if !self.pics.contains_key(&key) { let im = self.doc.image(&rid).and_then(Image::decode).map(|i| Rc::new(i.scaled(iw as usize, ih as usize))); self.pics.insert(key.clone(), im); }
                        let r = Rect::new(x0 as i32, base as i32 - ih, iw, ih); match &self.pics[&key] { Some(i) => c.blit(i, r.x, r.y), None => { c.boxed(r, 0, 1, 0xffb0b8ba, 0xfff0f3f3); c.text_fit(r.x as f32 + 6.0, mid(r, ui(12.0)), "Picture can't be shown", ui(12.0), col::soft(), r.w as f32 - 12.0); } } }
                    Kind::Label(_) => { c.text(x0, base, "[drawing]", lk.f, 0xff7a8588); } _ => {} } continue }
                if lk.caps { let mut xx = x0; for u in ch.c.to_uppercase() { xx += c.glyph(xx, base + lk.rise, u, lk.f, lk.col) } } else if ch.c > ' ' { c.glyph(x0, base + lk.rise, ch.c, lk.f, lk.col); }
                let th = (lk.f.size / 16.0).max(1.0) as i32; let rr = |yy: f32| Rect::new(x0.round() as i32, yy as i32, x1.round() as i32 - x0.round() as i32, th);
                if lk.u { c.fill(rr(base + lk.f.size * 0.1 + 1.0), lk.col) } if lk.strike { c.fill(rr(base - lk.f.size * 0.27), lk.col) }
            }
            if sa != sb && q.item >= sa.0 && q.item <= sb.0 { let n = p.chars.len(); let a = if q.item == sa.0 { sa.1 } else { 0 }.max(l.a); let b = if q.item == sb.0 { sb.1 } else { n + 1 }; if a <= l.b && b > l.a || l.a == l.b && a <= l.a && b >= l.a { let x0 = x + l.xs[(a - l.a).min(l.xs.len() - 1)]; let x1 = x + l.xs[(b.min(l.b) - l.a).min(l.xs.len() - 1)] + if b > l.b && l.b == n { sf(5.0) } else { 0.0 }; if x1 > x0 { c.fill(Rect::new(x0 as i32, y as i32, (x1 - x0) as i32, l.h.ceil() as i32), col::sel()) } } }
        }
        self.lay = Some(lay);
        if cx.blink && self.find.is_none() && matches!(self.modal, Modal::None) { if let Some((x, y, h)) = self.caret() { c.fill(Rect::new((tx + x) as i32, (oy + y) as i32, s(2).max(1), h as i32), 0xff101010) } }
        let ms = self.max_scroll(); if ms > 0.0 { let b = self.bar(); c.round(b, b.w / 2, if cx.over(b) || self.sdrag { col::soft() } else { col::faint() }) }
        c.clip = old;
    }
    fn bar(&self) -> Rect { let v = self.view; let ms = self.max_scroll(); let t = v.h as f32; let h = (t * t / (t + ms)).max(sf(40.0)); Rect::new(v.x + v.w - s(12), v.y + ((t - h) * self.scroll / ms.max(1.0)) as i32, s(8), h as i32) }
    fn draw_tools(&mut self, c: &mut Canvas, a: Rect, cx: &Cx) {
        let bar = Rect::new(a.x, a.y, a.w, s(46)); c.fill(bar, col::panel()); c.fill(Rect::new(a.x, a.y + bar.h - 1, a.w, 1), col::line());
        let r = self.run_here(); let (pf, _) = self.doc.resolve(self.para(self.sel().0 .0)); let st = self.doc.style_name(self.para(self.sel().0 .0));
        let mut x = a.x + s(8); let h = s(32); let y = a.y + s(7); let hits = &mut self.hits;
        let mut btn = |c: &mut Canvas, w: i32, act: Act, on: bool, gap: i32| { let r = Rect::new(x, y, s(w), h); if on { c.round(r, s(5), col::acc_soft()) } else if cx.over(r) { c.round(r, s(5), col::hover()) } hits.add(r, act); x += s(w + gap); r };
        let ic = |c: &mut Canvas, r: Rect, i: Icon, on: bool| icon(c, i, Rect::new(r.x, r.y + s(7), r.w, r.h - s(14)), if on { col::ink() } else { col::faint() });
        let b = btn(c, 64, Act::Save, false, 4); c.text(b.x as f32 + sf(14.0), mid(b, ui(14.0)), "Save", ui(14.0).b(), if self.dirty || self.path.is_none() { col::acc() } else { col::faint() });
        let b = btn(c, 32, Act::Undo, false, 0); ic(c, b, Icon::Undo, !self.undo.is_empty()); let b = btn(c, 32, Act::Redo, false, 8); ic(c, b, Icon::Redo, !self.redo.is_empty());
        let wide = a.w > s(980);
        let drop = |c: &mut Canvas, r: Rect, t: &str| { c.boxed(r, s(5), 1, col::line(), if cx.over(r) { col::hover() } else { col::paper() }); c.text_fit(r.x as f32 + sf(9.0), mid(r, ui(13.0)), t, ui(13.0), col::ink(), r.w as f32 - sf(32.0)); icon(c, Icon::Down, Rect::new(r.x + r.w - s(21), r.y + s(10), s(13), s(13)), col::soft()) };
        let sm = btn(c, if wide { 124 } else { 104 }, Act::StyleMenu, false, 6); drop(c, sm, TYPE_STYLES.iter().find(|t| t.0 == st).map_or(&st, |t| t.1));
        let fm = btn(c, if wide { 146 } else { 104 }, Act::FontMenu, false, 6); drop(c, fm, r.font.as_deref().unwrap_or("Times New Roman"));
        let b = btn(c, 26, Act::Smaller, false, 0); c.text(b.x as f32 + sf(9.0), mid(b, ui(17.0)), "–", ui(17.0), col::ink());
        let sz = r.half.unwrap_or(20.0) / 2.0; let b = btn(c, 30, Act::Page, false, 0); let t = format!("{sz}"); c.text(b.x as f32 + (b.w as f32 - width(&t, ui(14.0))) / 2.0, mid(b, ui(14.0)), &t, ui(14.0), col::ink());
        let b = btn(c, 26, Act::Bigger, false, 8); c.text(b.x as f32 + sf(8.0), mid(b, ui(17.0)), "+", ui(17.0), col::ink());
        for (act, t, on) in [(Act::B, "B", r.b), (Act::I, "I", r.i), (Act::U, "U", r.u)] { let b = btn(c, 30, act, on == Some(true), 2); let mut f = Font::new(SERIF, sf(17.0)); f.bold = t == "B"; f.italic = t == "I"; let w = width(t, f); let xx = b.x as f32 + (b.w as f32 - w) / 2.0; c.text(xx, mid(b, f), t, f, col::ink()); if t == "U" { c.fill(Rect::new(xx as i32, mid(b, f) as i32 + s(2), w as i32, s(1)), col::ink()) } }
        let cm = btn(c, 32, Act::ColMenu, false, 8); c.text(cm.x as f32 + sf(10.0), mid(cm, ui(15.0)) - sf(2.0), "A", ui(15.0).b(), col::ink()); c.fill(Rect::new(cm.x + s(8), cm.y + s(24), s(16), s(4)), 0xff000000 | r.color.unwrap_or(0));
        for (j, i) in [Icon::AlignL, Icon::AlignC, Icon::AlignR, Icon::AlignJ].into_iter().enumerate() { if !wide && j == 3 { break } let b = btn(c, 30, Act::Align(j as u8), pf.jc.unwrap_or(0) as usize == j, 1); ic(c, b, i, true) }
        let lf = pf.num.and_then(|n| self.doc.nums.get(&n.0).and_then(|x| x.1.get(n.1))).map(|l| l.fmt == "bullet");
        let b = btn(c, 30, Act::List(true), lf == Some(true), 1); ic(c, b, Icon::Bullets, true); let b = btn(c, 30, Act::List(false), lf == Some(false), 8); ic(c, b, Icon::Numbers, true);
        let b = btn(c, 30, Act::Table, false, 1); ic(c, b, Icon::Table, true); let b = btn(c, 30, Act::Find, self.find.is_some(), 1); ic(c, b, Icon::Search, true);
        // status line
        let sr = Rect::new(a.x, a.y + a.h - s(26), a.w, s(26)); c.fill(sr, col::panel()); let f = ui(12.0); let y0 = mid(sr, f);
        let (pg, n) = self.lay.as_ref().map_or((1, 1), |l| (((self.scroll + self.view.h as f32 / 2.0) / (self.doc.page[1] * self.k() + sf(18.0))) as usize + 1, l.pages));
        c.text(a.x as f32 + sf(14.0), y0, &format!("Page {} of {}     {} words", pg.min(n), n, self.words.unwrap_or(0)), f, col::soft());
        let z = format!("{}%", (self.zoom * 100.0).round()); let xr = a.x + a.w - s(120);
        for (dx, t, act) in [(0, "–", Act::ZoomOut), (76, "+", Act::ZoomIn)] { let r = Rect::new(xr + s(dx), sr.y, s(28), sr.h); if cx.over(r) { c.fill(r, col::hover()) } c.text(r.x as f32 + sf(10.0), mid(r, ui(15.0)), t, ui(15.0), col::ink()); self.hits.add(r, act) }
        c.text(xr as f32 + sf(52.0) - width(&z, f) / 2.0, y0, &z, f, col::soft());
        // find bar
        if let Some(fd) = &mut self.find { let r = Rect::new(a.x + a.w - s(380), a.y + bar.h + s(8), s(360), s(44)); c.boxed(r, s(8), 1, col::line(), col::panel()); self.hits.add(r, Act::Cover); let t = Rect::new(r.x + s(8), r.y + s(7), s(220), s(30)); c.boxed(t, s(5), 1, col::acc(), col::paper()); fd.draw(c, t, ui(14.0), true, "Find in document", cx.blink); let b = Rect::new(r.x + s(236), t.y, s(72), t.h); button(c, cx, b, "Next", true); self.hits.add(b, Act::FindNext); let b = Rect::new(r.x + s(316), t.y, s(36), t.h); icon(c, Icon::Close, b.inset(s(9)), col::soft()); self.hits.add(b, Act::FindClose) }
        // drop-down menus
        let menu = |c: &mut Canvas, at: Rect, w: i32, h: i32| { let r = Rect::new(at.x, at.y + at.h + s(4), w, h); c.round(Rect::new(r.x + s(2), r.y + s(3), r.w, r.h), s(8), 0x33000000); c.boxed(r, s(8), 1, col::line(), col::paper()); r };
        match self.menu {
            Menu::Style => { let m = menu(c, sm, s(200), s(5 * 38 + 12)); for (i, t) in TYPE_STYLES.iter().enumerate() { let r = Rect::new(m.x + s(6), m.y + s(6 + 38 * i as i32), m.w - s(12), s(38)); if cx.over(r) { c.round(r, s(5), col::acc_soft()) } let f = match i { 0 => Font::new(CALIBRI, sf(16.0)), 1 => Font::new(CALIBRI, sf(24.0)), _ => Font::new(CALIBRI, sf(23.0 - 2.0 * i as f32)).b() }; c.text(r.x as f32 + sf(10.0), mid(r, f), t.1, f, col::ink()); self.hits.add(r, Act::Style(i)) } }
            Menu::Font => { let m = menu(c, fm, s(210), s(5 * 34 + 12)); for (i, t) in FONTS.iter().enumerate() { let r = Rect::new(m.x + s(6), m.y + s(6 + 34 * i as i32), m.w - s(12), s(34)); if cx.over(r) { c.round(r, s(5), col::acc_soft()) } let f = Font::new(t.1, sf(16.0)); c.text(r.x as f32 + sf(10.0), mid(r, f), t.0, f, col::ink()); self.hits.add(r, Act::FontN(i)) } }
            Menu::Colour => { let m = menu(c, cm, s(196), s(126)); for (i, k) in COLOURS.iter().enumerate() { let r = Rect::new(m.x + s(10 + 36 * (i as i32 % 5)), m.y + s(10 + 36 * (i as i32 / 5)), s(32), s(32)); if cx.over(r) { c.round(r, s(6), col::acc_soft()) } c.boxed(r.inset(s(4)), s(4), 1, col::faint(), 0xff000000 | k); self.hits.add(r, Act::Colour(i)) } let r = Rect::new(m.x + s(10), m.y + s(86), m.w - s(20), s(30)); button(c, cx, r, "Highlighter", false); self.hits.add(r, Act::Highlight) }
            Menu::None => {}
        }
    }
    fn draw_modal(&mut self, c: &mut Canvas, a: Rect, cx: &Cx) {
        if let Modal::None = self.modal { return } c.fill(a, 0x66101c20); self.hits.clear(); self.hits.add(a, Act::Cover);
        let m = Rect::new(a.x + (a.w - s(460)) / 2, a.y + s(90), s(460), s(236)); c.round(m, s(12), col::paper()); let x = m.x + s(24);
        match &mut self.modal {
            Modal::Unsaved => { c.text(x as f32, m.y as f32 + sf(44.0), "Save your changes?", ui(19.0).b(), col::ink()); c.text(x as f32, m.y as f32 + sf(78.0), "Anything you don't save will be lost.", ui(14.0), col::soft());
                for (i, (t, w, p)) in [("Save", 100, true), ("Don't save", 120, false), ("Cancel", 100, false)].into_iter().enumerate() { let r = Rect::new(x + s([0, 110, 240][i]), m.y + s(176), s(w), s(38)); button(c, cx, r, t, p); self.hits.add(r, Act::Modal(i as u8)) } }
            Modal::Name { f, place, err, .. } => { c.text(x as f32, m.y as f32 + sf(40.0), "Save as", ui(19.0).b(), col::ink()); let r = Rect::new(x, m.y + s(58), m.w - s(48), s(38)); c.boxed(r, s(6), s(1), col::acc(), col::paper()); f.draw(c, r, ui(15.0), true, "Name", cx.blink); self.hits.add(r, Act::NameField);
                let mut xx = x; for (i, p) in crate::files::stores().iter().enumerate().take(3) { let w = (width(&p.name, ui(13.0)) as i32 + s(24)).min(s(180)); let r = Rect::new(xx, m.y + s(108), w, s(30)); c.boxed(r, s(15), s(1), if i == *place { col::acc() } else { col::line() }, if i == *place { col::acc_soft() } else { col::paper() }); c.text_fit(r.x as f32 + sf(12.0), mid(r, ui(13.0)), &p.name, ui(13.0), col::ink(), w as f32 - sf(24.0)); self.hits.add(r, Act::Place(i)); xx += w + s(8) }
                c.text_fit(x as f32, m.y as f32 + sf(160.0), err, ui(13.0), col::bad(), m.w as f32 - sf(48.0));
                let r = Rect::new(x, m.y + s(176), s(100), s(38)); button(c, cx, r, "Save", true); self.hits.add(r, Act::Modal(0)); let r = Rect::new(x + s(110), m.y + s(176), s(100), s(38)); button(c, cx, r, "Cancel", false); self.hits.add(r, Act::Modal(2)) }
            Modal::None => {}
        }
    }
}
fn number(v: i32, fmt: &str) -> String {
    match fmt {
        "lowerLetter" | "upperLetter" => { let v = v.max(1) - 1; let c = (b'a' + (v % 26) as u8) as char; let s = c.to_string().repeat(v as usize / 26 + 1); if fmt == "upperLetter" { s.to_uppercase() } else { s } }
        "lowerRoman" | "upperRoman" => { let mut n = v.max(1); let mut s = String::new(); for (k, r) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] { while n >= k { s += r; n -= k } } if fmt == "upperRoman" { s.to_uppercase() } else { s } }
        "decimalZero" => format!("{v:02}"), _ => v.to_string(),
    }
}

/// Speed test: pages of a plain document laid out per second.
pub fn bench(ms: u64) -> f64 {
    let t = "It was a bright morning and the beam was finally flat, so we wrote the results down before anybody could move the bench. ".repeat(5); let text = vec![t; 120].join("\n");
    let mut w = Writer::new(Doc::from_text(&text), None); w.view = Rect::new(0, 0, 1200, 800); let t0 = std::time::Instant::now(); let mut n = 0;
    loop { w.cache.clear(); w.lay = None; w.layout(); n += w.lay.as_ref().map_or(0, |l| l.pages); if t0.elapsed().as_millis() as u64 >= ms { return n as f64 / t0.elapsed().as_secs_f64() } }
}

impl App for Writer {
    fn title(&self) -> String { format!("{}{}", self.path.as_ref().and_then(|p| p.file_stem()).map_or("New document".into(), |n| n.to_string_lossy().to_string()), if self.dirty { " •" } else { "" }) }
    fn icon(&self) -> Icon { Icon::Doc }
    fn background(&mut self, cx: &mut Cx) { let n = crate::settings::num("autosave").unwrap_or(0); if !self.dirty || n == 0 { if !self.dirty { self.saved_at = std::time::Instant::now() } return } if self.saved_at.elapsed().as_secs() as i64 >= n { self.saved_at = std::time::Instant::now(); if let Some(p) = self.path.clone() { if let Err(e) = self.write_to(&p) { cx.toast(format!("Autosave didn't work: {e}")) } } } }
    fn is_file(&self, p: &Path) -> bool { self.path.as_deref() == Some(p) }
    fn closing(&mut self, _: &mut Cx) -> bool { if self.dirty { self.modal = Modal::Unsaved; false } else { true } }
    fn unsaved(&self) -> bool { self.dirty }
    fn emergency_save(&mut self) {
        if !self.dirty { return }
        // Never overwrite the original: keep an unsaved copy beside the other documents.
        let n = self.path.as_ref().and_then(|p| p.file_stem()).map_or("Untitled".into(), |s| s.to_string_lossy().to_string());
        if let (Some(d), Ok(b)) = (crate::files::stores().first(), self.doc.save()) { for i in 1..100 { let p = d.path.join(if i == 1 { format!("{n} (unsaved copy).docx") } else { format!("{n} (unsaved copy {i}).docx") }); if !p.exists() { let _ = crate::files::write_safe(&p, &b); break } } }
    }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        self.view = Rect::new(a.x, a.y + s(46), a.w, a.h - s(46) - s(26)); self.hits.clear(); self.hits.add(self.view, Act::Page);
        self.draw_page(c, cx); self.draw_tools(c, a, cx); self.draw_modal(c, a, cx);
        cx.cursor = match self.hits.at(cx.mouse.0, cx.mouse.1) { Some(Act::Page) | Some(Act::NameField) if !self.bar().has(cx.mouse.0, cx.mouse.1) => Cursor::Text, _ => Cursor::Arrow };
    }
    fn event(&mut self, e: Event, a: Rect, cx: &mut Cx) -> bool {
        match e {
            Event::Key(k) => { self.key(k, cx); true }
            Event::Down { x, y, right: false, clicks, shift } => {
                match self.hits.at(x, y) {
                    Some(Act::Page) => {
                        if self.menu != Menu::None { self.menu = Menu::None; return true }
                        if self.max_scroll() > 0.0 && x >= self.view.x + self.view.w - s(14) { self.sdrag = true; return self.event(Event::Move { x, y, drag: true }, a, cx) }
                        if let Some(p) = self.hit(x, y) { self.cur = p; if !shift { self.anchor = p } self.pending = None; self.last_edit = 0; self.want_x = None;
                            if clicks == 2 { let ch = &self.para(p.0).chars; let w = |c: &Ch| c.c.is_alphanumeric() || c.c == '\''; let mut s0 = p.1; while s0 > 0 && w(&ch[s0 - 1]) { s0 -= 1 } let mut e0 = p.1; while e0 < ch.len() && w(&ch[e0]) { e0 += 1 } self.anchor = (p.0, s0); self.cur = (p.0, e0) }
                            if clicks == 3 { self.anchor = (p.0, 0); self.cur = (p.0, self.para(p.0).chars.len()) } }
                    }
                    Some(Act::NameField) => { let r = self.hits.v.iter().find(|h| h.1 == Act::NameField).unwrap().0; if let Modal::Name { f, .. } = &mut self.modal { f.click(r, x, ui(15.0), shift) } }
                    Some(Act::Cover) | None => {} Some(act) => self.act(act, cx),
                } true
            }
            Event::Move { x, y, drag } => {
                if self.sdrag && drag { let v = self.view; let b = self.bar(); self.scroll = ((y - v.y) as f32 - b.h as f32 / 2.0) / (v.h - b.h).max(1) as f32 * self.max_scroll(); self.scroll = self.scroll.clamp(0.0, self.max_scroll()); return true }
                if drag && matches!(self.modal, Modal::None) && self.find.is_none() && self.menu == Menu::None && self.view.has(x, y.clamp(self.view.y, self.view.y + self.view.h - 1)) && self.hits.v.iter().rev().find(|h| h.0.has(x, y)).map_or(true, |h| h.1 == Act::Page) { if let Some(p) = self.hit(x, y) { if p != self.cur { self.cur = p; self.reveal = true; return true } } }
                self.hits.hover(x, y)
            }
            Event::Up { .. } => std::mem::take(&mut self.sdrag),
            Event::Wheel { dy, .. } => { if !matches!(self.modal, Modal::None) { return false } let o = self.scroll; self.scroll = (self.scroll + dy as f32).clamp(0.0, self.max_scroll()); o != self.scroll }
            _ => false,
        }
    }
}
