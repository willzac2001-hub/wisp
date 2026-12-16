//! Turns laid-out boxes into a flat list of things to draw, in the right order.
use super::css::*; use super::dom::*; use super::layout::*; use std::rc::Rc;

#[derive(Clone)]
pub enum Op { Fill(u32, f32), Border([f32; 4], [u32; 4], f32), Grad(u32, u32, bool), Shadow(f32), Img(String, u8), BgImg(String, u8, Len, (Len, Len), bool), Svg(Id, u32), Text { s: Rc<str>, st: Rc<Style>, base: f32 }, Ctl(Rc<Style>) }
pub struct Item { pub op: Op, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub clip: (f32, f32, f32, f32), pub fixed: bool, pub node: Id, pub alpha: f32 }
#[derive(Clone, Copy)] struct Cx { clip: (f32, f32, f32, f32), alpha: f32 }
const ALL: (f32, f32, f32, f32) = (-1e7, -1e7, 1e7, 1e7);

pub fn paint(p: &Page, root: usize) -> Vec<Item> { let mut o = vec![]; stack(p, root, Cx { clip: ALL, alpha: 1.0 }, &mut o, 0); o }
type Later = Vec<(i32, usize, usize, Cx)>;
fn stack(p: &Page, b: usize, cx: Cx, o: &mut Vec<Item>, d: u32) { if d > 200 { return } let mut l: Later = vec![]; let mut own = vec![]; walk(p, b, cx, &mut own, &mut l, d, true); l.sort_by_key(|x| (x.0, x.1)); let cut = l.iter().position(|x| x.0 >= 0).unwrap_or(l.len());
    // the element's own background goes first, then anything with a negative z-index
    let bg = own.iter().take_while(|i: &&Item| i.node == p.b[b].node && !matches!(i.op, Op::Text { .. })).count().min(3); let rest = own.split_off(bg); o.extend(own); for x in &l[..cut] { stack(p, x.2, x.3, o, d + 1) } o.extend(rest); for x in &l[cut..] { stack(p, x.2, x.3, o, d + 1) } }
fn walk(p: &Page, b: usize, mut cx: Cx, o: &mut Vec<Item>, l: &mut Later, d: u32, top: bool) {
    let q = &p.b[b]; let st = &q.st; if d > 400 || st.clipped { return }
    if !top && (st.pos != Pos::Static || st.opacity < 1.0 || st.z.is_some()) { let n = l.len(); if st.pos == Pos::Fixed { cx.clip = ALL } l.push((st.z.unwrap_or(0), n, b, cx)); return }
    cx.alpha *= st.opacity; if cx.alpha < 0.02 { return } let (x, y, w, h) = (q.ax, q.ay, q.w, q.h); let put = |o: &mut Vec<Item>, op: Op, x: f32, y: f32, w: f32, h: f32, node: Id| o.push(Item { op, x, y, w, h, clip: cx.clip, fixed: q.fixed, node, alpha: cx.alpha });
    if !st.hidden && q.kind != Kind::Span {
        boxy(st, q.bw, x, y, w, h, q.node, true, true, &put, o);
        let (px, py) = (q.bw[3] + st.p[3].get(w), q.bw[0] + st.p[0].get(w)); let (iw, ih) = (w - px - q.bw[1] - st.p[1].get(w), h - py - q.bw[2] - st.p[2].get(w));
        match &q.kind { Kind::Img(u) => put(o, Op::Img(u.clone(), st.fit), x + px, y + py, iw, ih, q.node), Kind::Svg(i) => put(o, Op::Svg(*i, st.color), x + px, y + py, iw, ih, q.node), Kind::Ctl => put(o, Op::Ctl(st.clone()), x, y, w, h, q.node), _ => {} }
        if let Some(m) = &q.marker { let f = st.font(1.0); let mw = crate::gfx::width(m, f); let base = first_base(p, b, 0).unwrap_or(y + py + st.size); let mx = if m == "▸" || m == "▾" { x + 2.0 } else { x + px - mw - st.size * 0.5 }; put(o, Op::Text { s: m.as_str().into(), st: st.clone(), base }, mx, base - st.size, mw, st.size, NONE) }
    }
    if st.clip && b != 0 { let c = cx.clip; let n = (x + q.bw[3], y + q.bw[0], x + w - q.bw[1], y + h - q.bw[2]); cx.clip = (c.0.max(n.0), c.1.max(n.1), c.2.min(n.2), c.3.min(n.3)); if cx.clip.2 <= cx.clip.0 || cx.clip.3 <= cx.clip.1 { return } }
    if q.ib {
        let put = |o: &mut Vec<Item>, op: Op, x: f32, y: f32, w: f32, h: f32, node: Id| o.push(Item { op, x, y, w, h, clip: cx.clip, fixed: q.fixed, node, alpha: cx.alpha });
        for f in &q.frags { match &f.k { Fk::Deco(k, a, z) => { let s = &p.b[*k].st; if !s.hidden { boxy(s, s.bw, x + f.x, y + f.y, f.w, f.h, p.b[*k].node, *a, *z, &put, o) } } Fk::Text(t, s, n) => if !s.hidden && s.size > 0.5 { put(o, Op::Text { s: t.as_str().into(), st: s.clone(), base: y + f.base }, x + f.x, y + f.y, f.w, f.h, *n) } } }
        for (k, _) in &q.atoms { walk(p, *k, cx, o, l, d + 1, false) }
    } else { for k in &q.kids { walk(p, *k, cx, o, l, d + 1, false) } }
}
fn first_base(p: &Page, b: usize, d: u8) -> Option<f32> { if d > 20 { return None } let q = &p.b[b]; if q.ib { return q.frags.iter().find(|f| matches!(f.k, Fk::Text(..))).map(|f| q.ay + f.base) } q.kids.iter().find_map(|k| first_base(p, *k, d + 1)) }
fn boxy(st: &Style, mut bw: [f32; 4], x: f32, y: f32, w: f32, h: f32, node: Id, first: bool, last: bool, put: &dyn Fn(&mut Vec<Item>, Op, f32, f32, f32, f32, Id), o: &mut Vec<Item>) {
    if !first { bw[3] = 0.0 } if !last { bw[1] = 0.0 } let r = st.rad.min(w / 2.0).min(h / 2.0).max(0.0); if w <= 0.0 || h <= 0.0 { return }
    if st.shadow && st.bg >> 24 > 200 { put(o, Op::Shadow(r), x, y, w, h, node) } if st.bg >> 24 != 0 { put(o, Op::Fill(st.bg, r), x, y, w, h, node) }
    match &st.img { Some(Bg::Grad(a, b, hz)) => put(o, Op::Grad(*a, *b, *hz), x, y, w, h, node), Some(Bg::Url(u)) if !u.is_empty() => put(o, Op::BgImg(u.clone(), st.bgsize, st.bgw, st.bgpos, st.bgrep), x, y, w, h, node), _ => {} }
    if bw.iter().any(|b| *b > 0.0) { put(o, Op::Border(bw, st.bc, r), x, y, w, h, node) }
}
