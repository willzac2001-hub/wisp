//! The page as a tree. html5ever does the fiddly job of making sense of real-world HTML.
use html5ever::tree_builder::*; use html5ever::tendril::*; use html5ever::*;
use std::borrow::Cow; use std::cell::RefCell;

pub type Id = u32;
#[derive(Default, Clone)]
pub struct Node { pub up: Id, pub kids: Vec<Id>, pub tag: LocalName, pub svg: bool, pub attrs: Vec<(LocalName, String)>, pub text: Option<String>, pub id: Option<LocalName>, pub classes: Vec<LocalName> }
impl Node {
    pub fn attr(&self, n: &str) -> Option<&str> { self.attrs.iter().find(|a| &*a.0 == n).map(|a| a.1.as_str()) }
    pub fn is(&self, t: &str) -> bool { &*self.tag == t }
    pub fn elem(&self) -> bool { self.text.is_none() && !self.tag.is_empty() }
}
#[derive(Default)]
pub struct Dom { pub n: Vec<Node>, pub quirks: bool }
pub const NONE: Id = u32::MAX;
impl Dom {
    pub fn parse(html: &str, scripts: bool) -> Dom {
        let sink = Sink { n: RefCell::new(vec![Node { up: NONE, ..Default::default() }]), q: Default::default() };
        let opts = ParseOpts { tree_builder: TreeBuilderOpts { scripting_enabled: scripts, ..Default::default() }, ..Default::default() };
        parse_document(sink, opts).one(html)
    }
    /// Parse a piece of HTML as it would appear inside a `ctx` element. Its pieces end up under node 0.
    pub fn fragment(html: &str, ctx: &str) -> Dom {
        let sink = Sink { n: RefCell::new(vec![Node { up: NONE, ..Default::default() }]), q: Default::default() };
        let opts = ParseOpts { tree_builder: TreeBuilderOpts { scripting_enabled: true, ..Default::default() }, ..Default::default() };
        let mut d = parse_fragment(sink, opts, QualName::new(None, ns!(html), ctx.into()), vec![], true).one(html);
        let top = d.n[0].kids.first().copied(); if let Some(h) = top { let k = std::mem::take(&mut d.n[h as usize].kids); for c in &k { d.n[*c as usize].up = 0 } d.n[0].kids = k } d
    }
    // ------------------------------------------------------------ editing (used by JavaScript)
    pub fn add(&mut self, n: Node) -> Id { self.n.push(Node { up: NONE, ..n }); self.n.len() as Id - 1 }
    pub fn set(&mut self, i: Id, k: &str, v: &str) {
        let n = &mut self.n[i as usize]; if k == "id" { n.id = Some(v.into()) } if k == "class" { n.classes = v.split_ascii_whitespace().map(|c| c.into()).collect() }
        if let Some(a) = n.attrs.iter_mut().find(|a| &*a.0 == k) { a.1 = v.into() } else { n.attrs.push((k.into(), v.into())) }
    }
    pub fn unset(&mut self, i: Id, k: &str) { let n = &mut self.n[i as usize]; if k == "id" { n.id = None } if k == "class" { n.classes.clear() } n.attrs.retain(|a| &*a.0 != k) }
    pub fn cut(&mut self, i: Id) { let p = self.n[i as usize].up; if p != NONE { self.n[p as usize].kids.retain(|k| *k != i); self.n[i as usize].up = NONE } }
    pub fn inside(&self, mut i: Id, top: Id) -> bool { while i != NONE { if i == top { return true } i = self.n[i as usize].up } false }
    /// Put `c` inside `p`, before `at` (or last). A fragment puts in its children instead.
    pub fn put(&mut self, p: Id, c: Id, at: Option<Id>) -> Result<(), &'static str> {
        if self.inside(p, c) { return Err("HierarchyRequestError: a node can't go inside itself") } if c == 0 || self.n[p as usize].text.is_some() { return Err("HierarchyRequestError: a node can't go there") }
        if at == Some(c) { return Ok(()) }
        let list = if self.n[c as usize].attr("\u{1}f").is_some() { let k = std::mem::take(&mut self.n[c as usize].kids); for x in &k { self.n[*x as usize].up = NONE } k } else { self.cut(c); vec![c] };
        let pos = match at { Some(a) => self.n[p as usize].kids.iter().position(|k| *k == a).ok_or("NotFoundError: the reference node isn't a child of this node")?, None => self.n[p as usize].kids.len() };
        for x in &list { self.n[*x as usize].up = p } self.n[p as usize].kids.splice(pos..pos, list); Ok(())
    }
    pub fn copy(&mut self, i: Id, deep: bool) -> Id { let mut n = self.n[i as usize].clone(); let k = std::mem::take(&mut n.kids); let r = self.add(n); if deep { for c in k { let c = self.copy(c, true); self.n[c as usize].up = r; self.n[r as usize].kids.push(c) } } r }
    /// Move another tree's pieces in here, as a fragment.
    pub fn graft(&mut self, o: Dom) -> Id {
        let off = self.n.len() as Id; for (j, mut n) in o.n.into_iter().enumerate() { n.up = if j == 0 || n.up == NONE { NONE } else { n.up + off }; for k in &mut n.kids { *k += off } if j == 0 { n.attrs.push(("\u{1}f".into(), String::new())) } self.n.push(n) } off
    }
    pub fn html(&self, i: Id, outer: bool, o: &mut String, depth: u32) {
        let n = &self.n[i as usize]; if depth > 400 { return }
        let raw = matches!(&*n.tag, "script" | "style");
        if let Some(t) = &n.text { if depth > 0 && n.up != NONE && matches!(&*self.n[n.up as usize].tag, "script" | "style") { o.push_str(t) } else { o.push_str(&t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\u{a0}', "&nbsp;")) } return }
        if let Some(c) = n.attr("\u{1}c") { o.push_str("<!--"); o.push_str(c); o.push_str("-->"); return }
        let tag = outer && !n.tag.is_empty(); if tag { o.push('<'); o.push_str(&n.tag); for (k, v) in &n.attrs { if k.starts_with('\u{1}') { continue } o.push(' '); o.push_str(k); o.push_str("=\""); o.push_str(&v.replace('&', "&amp;").replace('"', "&quot;")); o.push('"') } o.push('>') }
        if matches!(&*n.tag, "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta" | "source" | "track" | "wbr") { return } let _ = raw;
        for k in &n.kids { self.html(*k, true, o, depth + 1) } if tag { o.push_str("</"); o.push_str(&n.tag); o.push('>') }
    }
    /// Walk all elements below `from` in document order.
    pub fn walk(&self, from: Id, f: &mut dyn FnMut(Id, &Node)) { let mut st = vec![from]; while let Some(i) = st.pop() { let n = &self.n[i as usize]; f(i, n); st.extend(n.kids.iter().rev()) } }
    pub fn text(&self, from: Id) -> String { let mut s = String::new(); self.walk(from, &mut |_, n| if let Some(t) = &n.text { s.push_str(t) }); s }
    pub fn find(&self, t: &str) -> Option<Id> { let mut r = None; self.walk(0, &mut |i, n| if r.is_none() && n.is(t) && !n.svg { r = Some(i) }); r }
    pub fn up(&self, mut i: Id, t: &str) -> Option<Id> { while i != NONE { if self.n[i as usize].is(t) { return Some(i) } i = self.n[i as usize].up } None }
    /// Turn an inline <svg> back into text so the SVG renderer can draw it. `look` gives CSS fill and stroke.
    pub fn svg(&self, i: Id, color: u32, look: &mut dyn FnMut(Id) -> (Option<u32>, Option<u32>, bool), out: &mut String, depth: u32) {
        if depth > 200 { return }
        use crate::docx::esc; let n = &self.n[i as usize]; if let Some(t) = &n.text { out.push_str(&esc(t)); return } if n.tag.is_empty() || n.is("script") || n.is("style") { return }
        let (fill, stroke, gone) = look(i); if gone && !n.is("svg") { return } out.push('<'); out.push_str(&n.tag);
        if n.is("svg") { if n.attr("xmlns").is_none() { out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"") } out.push_str(&format!(" xmlns:xlink=\"http://www.w3.org/1999/xlink\" color=\"#{:06x}\"", color & 0xffffff)) }
        for (k, c) in [("fill", fill), ("stroke", stroke)] { if let Some(c) = c { if c == 0 { out.push_str(&format!(" {k}=\"none\"")) } else { out.push_str(&format!(" {k}=\"#{:06x}\"", c & 0xffffff)) } } }
        for (k, v) in &n.attrs { if matches!(&**k, "color" | "xmlns:xlink" | "class") || &**k == "fill" && fill.is_some() || &**k == "stroke" && stroke.is_some() || k.contains(':') && !k.starts_with("x") || k.starts_with('\u{1}') { continue } let k = if &**k == "href" && n.svg { "xlink:href" } else { k }; out.push_str(&format!(" {}=\"{}\"", k, esc(v))) }
        out.push('>'); for k in &n.kids { self.svg(*k, color, look, out, depth + 1) } out.push_str(&format!("</{}>", n.tag));
    }
}

struct Sink { n: RefCell<Vec<Node>>, q: std::cell::Cell<bool> }
#[derive(Debug)] struct Nm(Namespace, LocalName);
impl ElemName for Nm { fn ns(&self) -> &Namespace { &self.0 } fn local_name(&self) -> &LocalName { &self.1 } }
impl Sink {
    fn new_node(&self, n: Node) -> Id { let mut v = self.n.borrow_mut(); v.push(n); v.len() as Id - 1 }
    fn cut(&self, i: Id) { let mut v = self.n.borrow_mut(); let p = v[i as usize].up; if p != NONE { v[p as usize].kids.retain(|k| *k != i); v[i as usize].up = NONE } }
    fn put(&self, p: Id, at: Option<Id>, c: NodeOrText<Id>) {
        let pos = |v: &Vec<Node>| at.and_then(|a| v[p as usize].kids.iter().position(|k| *k == a)).unwrap_or(v[p as usize].kids.len());
        match c {
            NodeOrText::AppendNode(i) => { self.cut(i); let mut v = self.n.borrow_mut(); let k = pos(&v); v[p as usize].kids.insert(k, i); v[i as usize].up = p }
            NodeOrText::AppendText(t) => { { let mut v = self.n.borrow_mut(); let k = pos(&v); if k > 0 { let l = v[p as usize].kids[k - 1]; if let Some(s) = &mut v[l as usize].text { s.push_str(&t); return } } } let i = self.new_node(Node { up: NONE, text: Some(t.to_string()), ..Default::default() }); self.put(p, at, NodeOrText::AppendNode(i)) }
        }
    }
}
impl TreeSink for Sink {
    type Handle = Id; type Output = Dom; type ElemName<'a> = Nm;
    fn finish(self) -> Dom { Dom { n: self.n.into_inner(), quirks: self.q.get() } }
    fn parse_error(&self, _: Cow<'static, str>) {}
    fn get_document(&self) -> Id { 0 }
    fn elem_name<'a>(&'a self, t: &'a Id) -> Nm { let v = self.n.borrow(); let n = &v[*t as usize]; Nm(if n.svg { if n.attrs.first().map_or(false, |a| &*a.0 == "\u{1}math") { ns!(mathml) } else { ns!(svg) } } else { ns!(html) }, n.tag.clone()) }
    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _: ElementFlags) -> Id {
        let mut n = Node { up: NONE, tag: name.local, svg: name.ns != ns!(html), ..Default::default() }; if name.ns == ns!(mathml) { n.attrs.push(("\u{1}math".into(), String::new())) }
        for a in attrs { let v = a.value.to_string(); if &*a.name.local == "id" { n.id = Some(v.as_str().into()) } if &*a.name.local == "class" { n.classes = v.split_ascii_whitespace().map(|c| c.into()).collect() } n.attrs.push((a.name.local, v)) }
        self.new_node(n)
    }
    fn create_comment(&self, t: StrTendril) -> Id { self.new_node(Node { up: NONE, attrs: vec![("\u{1}c".into(), t.to_string())], ..Default::default() }) }
    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Id { self.new_node(Node { up: NONE, ..Default::default() }) }
    fn append(&self, p: &Id, c: NodeOrText<Id>) { self.put(*p, None, c) }
    fn append_based_on_parent_node(&self, e: &Id, prev: &Id, c: NodeOrText<Id>) { if self.n.borrow()[*e as usize].up != NONE { self.append_before_sibling(e, c) } else { self.put(*prev, None, c) } }
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    fn get_template_contents(&self, t: &Id) -> Id { *t }
    fn same_node(&self, a: &Id, b: &Id) -> bool { a == b }
    fn set_quirks_mode(&self, m: QuirksMode) { self.q.set(m == QuirksMode::Quirks) }
    fn append_before_sibling(&self, s: &Id, c: NodeOrText<Id>) { let p = self.n.borrow()[*s as usize].up; if p != NONE { self.put(p, Some(*s), c) } }
    fn add_attrs_if_missing(&self, t: &Id, attrs: Vec<Attribute>) { let mut v = self.n.borrow_mut(); let n = &mut v[*t as usize]; for a in attrs { if n.attr(&a.name.local).is_none() { let s = a.value.to_string(); if &*a.name.local == "class" { n.classes = s.split_ascii_whitespace().map(|c| c.into()).collect() } if &*a.name.local == "id" { n.id = Some(s.as_str().into()) } n.attrs.push((a.name.local, s)) } } }
    fn remove_from_parent(&self, t: &Id) { self.cut(*t) }
    fn reparent_children(&self, a: &Id, b: &Id) { let k = std::mem::take(&mut self.n.borrow_mut()[*a as usize].kids); let mut v = self.n.borrow_mut(); for c in &k { v[*c as usize].up = *b } v[*b as usize].kids.extend(k) }
}
