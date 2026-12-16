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
pub struct Dom { pub n: Vec<Node>, pub quirks: bool }
pub const NONE: Id = u32::MAX;
impl Dom {
    pub fn parse(html: &str) -> Dom {
        let sink = Sink { n: RefCell::new(vec![Node { up: NONE, ..Default::default() }]), q: Default::default() };
        let opts = ParseOpts { tree_builder: TreeBuilderOpts { scripting_enabled: false, ..Default::default() }, ..Default::default() };
        parse_document(sink, opts).one(html)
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
    fn create_comment(&self, _: StrTendril) -> Id { self.new_node(Node { up: NONE, ..Default::default() }) }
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
