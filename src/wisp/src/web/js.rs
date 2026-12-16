//! JavaScript for web pages. The engine is QuickJS; prelude.js builds the objects pages expect on top
//! of the small set of functions here. Each tab has its own engine, with limits on time and memory.
use super::{canvas::Surface, css, css::{Disp, Pos, Style}, dom::*, net};
use rquickjs::{function::Func, loader::{ImportAttributes, Loader, Resolver}, module::Declared, ArrayBuffer, CatchResultExt, Context, Ctx, Function, IntoJs, Module, Object, Persistent, Runtime, Value};
use std::cell::{Cell, RefCell}; use std::collections::{HashMap, HashSet}; use std::rc::Rc; use std::sync::mpsc::Sender; use std::time::{Duration, Instant};

pub const AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) Wisp/0.4";
/// Things a script asked the browser window to do, carried out once the script has finished.
pub enum Do { Nav(String, bool), Push(String, bool, String), Go(i32), Focus(i32), Act(Id), Submit(Id), Toast(String), Clip(String), Want(String), Scroll(f32) }
#[derive(Default)]
pub struct Host {
    dom: Dom, vals: HashMap<Id, String>, images: net::Images, pub url: String, pub base: Option<url::Url>, /** where each element is: x, y, width, height */ pub rects: HashMap<Id, [f32; 4]>, pub styles: HashMap<Id, Rc<Style>>, pub laid: bool,
    /** scroll x, y, window width, height, page height */ pub view: [f32; 5], pub focus: i32, pub hist: usize, pub dirty: bool, pub css_dirty: bool, /** rules added one at a time by scripts */ pub rules: HashMap<Id, String>, pub todo: Vec<Do>, pub fresh: Vec<Id>, seen: HashSet<Id>, sels: HashMap<String, Option<Rc<Vec<css::Sel>>>>,
    pub surf: HashMap<Id, Surface>, tx: Option<Sender<net::Done>>, mods: HashMap<String, Option<String>>, map: Vec<(String, String)>, /** modules scripts are waiting for: request number and address */ asked: Vec<(u32, String)>, store: Option<String>, stored: bool,
}
thread_local! { static H: RefCell<Host> = RefCell::new(Host::default()); static STOP: Cell<Option<Instant>> = const { Cell::new(None) }; static HALTED: Cell<bool> = const { Cell::new(false) }; }
fn h<R>(f: impl FnOnce(&mut Host) -> R) -> R { H.with(|x| f(&mut x.borrow_mut())) }
fn debug() -> bool { static D: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *D.get_or_init(|| std::env::var("WISP_DEBUG").is_ok()) }

impl Host {
    fn ok(&self, i: i32) -> bool { i >= 0 && (i as usize) < self.dom.n.len() }
    fn sel(&mut self, s: &str) -> Option<Rc<Vec<css::Sel>>> { if self.sels.len() > 3000 { self.sels.clear() } self.sels.entry(s.into()).or_insert_with(|| css::sels(&s.replace(":scope", "[wisp-scope]")).map(Rc::new)).clone() }
    fn touch(&mut self, i: Id) { if self.dom.inside(i, 0) { self.dirty = true; let mut j = i; while j != NONE { if matches!(&*self.dom.n[j as usize].tag, "style" | "link") { self.css_dirty = true; break } j = self.dom.n[j as usize].up } } }
    /// Work out the full address of a picture whose attributes changed.
    fn pic(&mut self, i: Id) { let s = super::layout::pick_src(&self.dom.n[i as usize]); let u = if s.is_empty() { String::new() } else { self.join(&s).map(|u| u.to_string()).unwrap_or_default() }; self.dom.set(i, "\u{1}i", &u) }
    fn join(&self, u: &str) -> Option<url::Url> { match &self.base { Some(b) => b.join(u.trim()).ok(), None => url::Url::parse(u.trim()).ok() } }
    /// Scripts only run on live pages that sites serve; local pages keep what they store, websites don't.
    fn store_file(&self) -> Option<std::path::PathBuf> { if !self.url.starts_with("file:") { return None } let u = url::Url::parse(&self.url).ok()?; let n: String = u.path().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect(); Some(crate::files::home().join("system/saved").join(format!("{}.json", n.trim_matches('_')))) }
}
/// What a form control currently holds.
pub fn value(d: &Dom, vals: &HashMap<Id, String>, i: Id) -> String {
    if let Some(v) = vals.get(&i) { return v.clone() } let n = &d.n[i as usize];
    match &*n.tag { "textarea" => d.text(i).trim_start_matches('\n').into(), "select" => { let o = crate::browser::options(d, i); o.iter().find(|x| x.2).or(o.first()).map_or(String::new(), |x| x.1.clone()) } _ => match n.attr("type") { Some("checkbox" | "radio") => if n.attr("checked").is_some() { "on" } else { "" }.into(), _ => n.attr("value").unwrap_or("").into() } }
}

// ------------------------------------------------------------ functions given to prelude.js
type R<T> = rquickjs::Result<T>;
fn f_type(i: i32) -> i32 { h(|h| { if !h.ok(i) { return 8 } let n = &h.dom.n[i as usize]; if n.text.is_some() { 3 } else if !n.tag.is_empty() { 1 } else if i == 0 { 9 } else if n.attr("\u{1}f").is_some() { 11 } else { 8 } }) }
fn f_tag(i: i32) -> String { h(|h| if h.ok(i) { h.dom.n[i as usize].tag.to_string() } else { String::new() }) }
fn f_kids(i: i32) -> Vec<u32> { h(|h| if h.ok(i) { h.dom.n[i as usize].kids.clone() } else { vec![] }) }
fn f_up(i: i32) -> i32 { h(|h| if h.ok(i) { let u = h.dom.n[i as usize].up; if u == NONE { -1 } else { u as i32 } } else { -1 }) }
fn f_sib(i: i32, d: i32) -> i32 { h(|h| { if !h.ok(i) { return -1 } let u = h.dom.n[i as usize].up; if u == NONE { return -1 } let k = &h.dom.n[u as usize].kids; k.iter().position(|x| *x == i as u32).and_then(|p| k.get((p as i32 + d) as usize)).map_or(-1, |x| *x as i32) }) }
fn f_get(i: i32, k: String) -> Option<String> { h(|h| if h.ok(i) && !k.starts_with('\u{1}') { h.dom.n[i as usize].attr(&k).map(|s| s.to_string()) } else { None }) }
fn f_set(i: i32, k: String, v: String) { h(|h| if h.ok(i) && !k.starts_with('\u{1}') {
    let i = i as Id; if h.dom.n[i as usize].attr(&k) == Some(&v) { return } h.dom.set(i, &k, &v); if h.dom.n[i as usize].is("img") && matches!(k.as_str(), "src" | "srcset") { h.pic(i) } if k == "value" && h.dom.n[i as usize].is("input") { h.vals.remove(&i); } h.touch(i) }) }
fn f_del(i: i32, k: String) { h(|h| if h.ok(i) { h.dom.unset(i as Id, &k); h.touch(i as Id) }) }
fn f_names(i: i32) -> Vec<String> { h(|h| if h.ok(i) { h.dom.n[i as usize].attrs.iter().filter(|a| !a.0.starts_with('\u{1}')).map(|a| a.0.to_string()).collect() } else { vec![] }) }
fn f_data(i: i32) -> String { h(|h| if h.ok(i) { let n = &h.dom.n[i as usize]; n.text.clone().or(n.attr("\u{1}c").map(|s| s.into())).unwrap_or_default() } else { String::new() }) }
fn f_set_data(i: i32, s: String) { h(|h| if h.ok(i) { let n = &mut h.dom.n[i as usize]; if n.text.is_some() { n.text = Some(s) } else { n.attrs = vec![("\u{1}c".into(), s)]; return } h.touch(i as Id) }) }
/// Visible text with line breaks, like innerText.
fn f_inner(i: i32) -> String {
    fn go(d: &Dom, i: Id, o: &mut String, pre: bool, depth: u32) { let n = &d.n[i as usize]; if depth > 300 { return } if let Some(t) = &n.text { if pre { o.push_str(t) } else { for w in t.split_inclusive(|c: char| c.is_ascii_whitespace()) { let x = w.trim_end_matches(|c: char| c.is_ascii_whitespace()); o.push_str(x); if x.len() < w.len() && !o.ends_with([' ', '\n']) { o.push(' ') } } } return }
        match &*n.tag { "script" | "style" | "template" | "noscript" | "head" => return, "br" => { o.push('\n'); return } _ => {} } let block = matches!(&*n.tag, "div" | "p" | "li" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "section" | "article" | "tr" | "pre" | "header" | "footer" | "main" | "form" | "table" | "blockquote"); if block && !o.is_empty() && !o.ends_with('\n') { o.push('\n') } for k in &n.kids { go(d, *k, o, pre || n.is("pre"), depth + 1) } if n.is("td") || n.is("th") { o.push('\t') } if block && !o.ends_with('\n') { o.push('\n') } }
    h(|h| { let mut o = String::new(); if h.ok(i) { go(&h.dom, i as Id, &mut o, false, 0) } o.trim().to_string() })
}
fn f_mk(k: i32, s: String, svg: bool) -> R<i32> { h(|h| { if h.dom.n.len() > 600_000 { return Err(rquickjs::Error::Unknown) } let n = match k { 1 => Node { tag: s.as_str().into(), svg, ..Default::default() }, 3 => Node { text: Some(s), ..Default::default() }, 8 => Node { attrs: vec![("\u{1}c".into(), s)], ..Default::default() }, _ => Node { attrs: vec![("\u{1}f".into(), String::new())], ..Default::default() } }; Ok(h.dom.add(n) as i32) }) }
fn f_put(p: i32, c: i32, at: i32) -> Option<String> { h(|h| { if !h.ok(p) || !h.ok(c) { return Some("NotFoundError: no such node".into()) } let was = h.dom.inside(c as Id, 0); let r = h.dom.put(p as Id, c as Id, if at < 0 { None } else { Some(at as Id) }); if was { h.dirty = true; h.css_dirty = true } if h.dom.inside(p as Id, 0) { h.dirty = true; let mut st = matches!(&*h.dom.n[p as usize].tag, "style"); let d = std::mem::take(&mut h.dom); d.walk(p as Id, &mut |_, n| if matches!(&*n.tag, "style" | "link") { st = true }); h.dom = d; if st { h.css_dirty = true } } r.err().map(|e| e.into()) }) }
fn f_cut(i: i32) { h(|h| if h.ok(i) { if h.dom.inside(i as Id, 0) { h.dirty = true; let mut st = false; h.dom.walk(i as Id, &mut |_, n| if matches!(&*n.tag, "style" | "link") { st = true }); if st || h.dom.n[i as usize].up != NONE && h.dom.n[h.dom.n[i as usize].up as usize].is("style") { h.css_dirty = true } } h.dom.cut(i as Id) }) }
/// Scripts just added to the page. Returns the inline ones to run now; the others are left for the browser to fetch.
fn f_scripts(i: i32) -> Vec<u32> { h(|h| {
    let mut now = vec![]; if !h.ok(i) || !h.dom.inside(i as Id, 0) { return now } let mut v = vec![]; h.dom.walk(i as Id, &mut |j, n| if n.is("script") { v.push(j) });
    for j in v { if !h.seen.insert(j) { continue } let n = &h.dom.n[j as usize]; match kind(n) { Some(k) => if n.attr("src").is_some() || k == 1 { h.fresh.push(j) } else if !h.dom.text(j).trim().is_empty() { now.push(j) } else { h.seen.remove(&j); }, None => {} } } now }) }
fn f_parse(ctx: String, s: String) -> i32 { h(|h| { let d = Dom::fragment(&s, &ctx); let at = h.dom.graft(d); let mut v = vec![]; h.dom.walk(at, &mut |j, n| if n.is("script") { v.push(j) } else if n.is("img") { v.push(j) }); for j in v { if h.dom.n[j as usize].is("script") { h.seen.insert(j); } else { h.pic(j) } } at as i32 }) }
fn f_copy(i: i32, deep: bool) -> i32 { h(|h| if h.ok(i) { let r = h.dom.copy(i as Id, deep); let mut v = vec![]; h.dom.walk(i as Id, &mut |j, _| v.push(j)); let mut w = vec![]; h.dom.walk(r, &mut |j, _| w.push(j)); for (a, b) in v.iter().zip(&w) { if h.seen.contains(a) { h.seen.insert(*b); } if let Some(x) = h.vals.get(a).cloned() { h.vals.insert(*b, x); } } r as i32 } else { -1 }) }
fn f_q<'js>(c: Ctx<'js>, i: i32, s: String, all: bool) -> R<Value<'js>> {
    let r = h(|h| { if !h.ok(i) { return Ok(vec![]) } let Some(v) = h.sel(&s) else { return Err(format!("'{s}' is not a valid selector")) }; let scope = s.contains(":scope"); if scope { h.dom.n[i as usize].attrs.push(("wisp-scope".into(), String::new())) }
        let mut o = vec![]; let d = &h.dom; let mut st: Vec<Id> = d.n[i as usize].kids.iter().rev().copied().collect(); while let Some(j) = st.pop() { let n = &d.n[j as usize]; if n.elem() && d.hit(j, &v) { o.push(j); if !all { break } } if !n.is("template") { st.extend(n.kids.iter().rev()) } } if scope { h.dom.unset(i as Id, "wisp-scope") } Ok(o) });
    match r { Ok(v) => v.into_js(&c), Err(e) => e.into_js(&c) }
}
fn f_match<'js>(c: Ctx<'js>, i: i32, s: String) -> R<Value<'js>> { match h(|h| if !h.ok(i) { Ok(false) } else { h.sel(&s).map(|v| h.dom.hit(i as Id, &v)).ok_or(format!("'{s}' is not a valid selector")) }) { Ok(v) => v.into_js(&c), Err(e) => e.into_js(&c) } }
fn f_by_id(s: String) -> i32 { h(|h| { let a: html5ever::LocalName = s.as_str().into(); let mut st = vec![0u32]; while let Some(j) = st.pop() { let n = &h.dom.n[j as usize]; if n.id.as_ref() == Some(&a) { return j as i32 } if !n.is("template") { st.extend(n.kids.iter().rev()) } } -1 }) }
fn f_rect(i: i32) -> Vec<f64> { h(|h| h.rects.get(&(i as u32)).map_or(vec![], |r| r.iter().map(|v| *v as f64).collect())) }
fn f_at(x: f64, y: f64) -> i32 { h(|h| { let (x, y) = (x as f32 + h.view[0], y as f32 + h.view[1]); h.rects.iter().filter(|(i, r)| h.dom.n.get(**i as usize).map_or(false, |n| n.elem()) && x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]).min_by(|a, b| (a.1[2] * a.1[3]).total_cmp(&(b.1[2] * b.1[3])).then(b.0.cmp(a.0))).map_or(-1, |r| *r.0 as i32) }) }
fn f_computed(i: i32) -> Vec<String> { h(|h| {
    let Some(s) = h.styles.get(&(i as u32)).cloned() else { return if h.laid && h.ok(i) && h.dom.inside(i as Id, 0) { vec!["none".into()] } else { vec![] } }; let px = |v: f32| format!("{}px", (v * 100.0).round() / 100.0); let col = |c: u32| if c >> 24 == 255 { format!("rgb({}, {}, {})", c >> 16 & 255, c >> 8 & 255, c & 255) } else { format!("rgba({}, {}, {}, {})", c >> 16 & 255, c >> 8 & 255, c & 255, ((c >> 24) as f32 / 2.55).round() / 100.0) };
    let r = h.rects.get(&(i as u32)).copied().unwrap_or_default(); let mut v = vec![match s.disp { Disp::None => "none", Disp::Contents => "contents", Disp::Inline => "inline", Disp::InlineBlock => "inline-block", Disp::Flex => "flex", Disp::InlineFlex => "inline-flex", Disp::Grid => "grid", Disp::InlineGrid => "inline-grid", Disp::Table => "table", Disp::Row => "table-row", Disp::Cell => "table-cell", _ => "block" }.to_string(), match s.pos { Pos::Static => "static", Pos::Relative => "relative", Pos::Absolute => "absolute", Pos::Fixed => "fixed" }.into(), col(s.color), col(s.bg), px(s.size), px(r[2]), px(r[3]), if s.hidden { "hidden" } else { "visible" }.into(), "1".into(), "visible".into(), "none".into()];
    for m in &s.m { v.push(px(m.get(r[2]))) } for p in &s.p { v.push(px(p.get(r[2]))) } v }) }
fn f_val(i: i32) -> String { h(|h| if h.ok(i) { value(&h.dom, &h.vals, i as Id) } else { String::new() }) }
fn f_set_val(i: i32, s: String) { h(|h| if h.ok(i) { if h.vals.get(&(i as u32)) != Some(&s) { h.vals.insert(i as Id, s); h.dirty = true } if h.focus == i { h.todo.push(Do::Focus(i)) } }) }
fn f_url(u: String, b: String) -> Option<Vec<String>> { let u = u.trim(); let p = if b.is_empty() { url::Url::parse(u) } else { url::Url::parse(&b).and_then(|b| b.join(u)) }.ok()?; let port = p.port().map(|p| p.to_string()).unwrap_or_default(); let host = p.host_str().unwrap_or("").to_string();
    Some(vec![p.to_string(), format!("{}:", p.scheme()), p.username().into(), p.password().unwrap_or("").into(), if port.is_empty() { host.clone() } else { format!("{host}:{port}") }, host, port, p.path().into(), p.query().filter(|q| !q.is_empty()).map(|q| format!("?{q}")).unwrap_or_default(), p.fragment().filter(|q| !q.is_empty()).map(|q| format!("#{q}")).unwrap_or_default(), p.origin().ascii_serialization()]) }
fn f_url_set(u: String, k: String, v: String) -> String { let Ok(mut p) = url::Url::parse(&u) else { return u }; match k.as_str() { "search" => { let q = v.trim_start_matches('?'); p.set_query(if q.is_empty() { None } else { Some(q) }) } "hash" => { let q = v.trim_start_matches('#'); p.set_fragment(if q.is_empty() { None } else { Some(q) }) } "pathname" => p.set_path(&v), "protocol" => { let _ = p.set_scheme(v.trim_end_matches(':')); } "port" => { let _ = p.set_port(v.parse().ok()); } "hostname" => { let _ = p.set_host(Some(&v)); } "host" => { let (a, b) = v.split_once(':').unwrap_or((&v, "")); let _ = p.set_host(Some(a)); let _ = p.set_port(b.parse().ok()); } "username" => { let _ = p.set_username(&v); } "password" => { let _ = p.set_password(Some(&v)); } _ => {} } p.to_string() }
fn f_net(id: u32, method: String, url: String, hs: String, body: ArrayBuffer) { let b = unsafe { body.as_bytes() }.map(|b| b.to_vec()).unwrap_or_default(); let hs = pairs(&hs); h(|h| if let Some(tx) = &h.tx { net::xhr(tx.clone(), id, net::Ask { method, url, headers: hs, body: b, page: h.url.clone() }) }) }
fn f_push(u: String, replace: bool, st: String) -> Option<String> { h(|h| { let Some(n) = h.join(&u) else { return Some("bad address".into()) }; let cur = url::Url::parse(&h.url).ok()?; let same = if cur.scheme() == "file" { n.scheme() == "file" && n.path() == cur.path() } else { n.origin() == cur.origin() }; if !same { return Some("a page can't pretend to be at another site's address".into()) } let s = n.to_string(); if h.base.as_ref().map(|b| b.as_str()) == Some(cur.as_str()) { h.base = Some(n) } h.url = s.clone(); h.todo.push(Do::Push(s, replace, st)); None }) }
fn f_dec(b: ArrayBuffer, l: String) -> String { let b = unsafe { b.as_bytes() }.unwrap_or_default(); encoding_rs::Encoding::for_label(l.as_bytes()).unwrap_or(encoding_rs::UTF_8).decode(b).0.into_owned() }
fn f_enc<'js>(c: Ctx<'js>, s: String) -> R<ArrayBuffer<'js>> { ArrayBuffer::new(c, s.into_bytes()) }
fn f_rand<'js>(c: Ctx<'js>, n: usize) -> R<ArrayBuffer<'js>> { use std::io::Read; let mut v = vec![0u8; n.min(1 << 20)]; if let Ok(mut f) = std::fs::File::open("/dev/urandom") { let _ = f.read_exact(&mut v); } ArrayBuffer::new(c, v) }
fn f_img(i: i32) -> Vec<i32> { h(|h| { if !h.ok(i) { return vec![0, 0, 0] } let s = h.dom.n[i as usize].attr("\u{1}i").unwrap_or(""); match h.images.get(s) { Some(Some(p)) => vec![p.nat.0 as i32, p.nat.1 as i32, 1], Some(None) => vec![0, 0, 2], None => vec![0, 0, 0] } }) }
fn f_want(i: i32) { h(|h| if h.ok(i) { if let Some(u) = h.dom.n[i as usize].attr("\u{1}i").filter(|s| !s.is_empty()).map(|s| s.to_string()) { h.todo.push(Do::Want(u)) } }) }
fn f_cv(i: i32, op: String, v: Vec<f64>, s: String) -> Vec<f64> { let v: Vec<f32> = v.iter().map(|x| *x as f32).collect(); h(|h| h.surf.get_mut(&(i as u32)).map_or(vec![], |c| c.op(&op, &v, &s))) }
fn f_cv_img(i: i32, src: i32, v: Vec<f64>) -> Option<String> { let v: Vec<f32> = v.iter().map(|x| *x as f32).collect(); h(|h| {
    if !h.ok(src) { return Some("that isn't a picture".into()) } if h.surf.contains_key(&(src as u32)) { let o = h.surf[&(src as u32)].copy(); if let Some(c) = h.surf.get_mut(&(i as u32)) { c.surface(&o, &v) } return None } if h.dom.n[src as usize].is("canvas") { return None }
    let u = h.dom.n[src as usize].attr("\u{1}i").unwrap_or("").to_string(); let im = match h.images.get(&u) { Some(Some(im)) => im.clone(), Some(None) => return Some("the picture didn't load".into()), None => return None }; let own = u.starts_with("data:") || net::origin(&u) == net::origin(&h.url) && u.starts_with("http") || u.starts_with("file:") && h.url.starts_with("file:"); if let Some(c) = h.surf.get_mut(&(i as u32)) { c.picture(&im, &v); if !own { c.foreign = true } } None }) }
const FOREIGN: &str = "this canvas holds a picture from another site, so it can't be read";
fn f_cv_read<'js>(c: Ctx<'js>, i: i32, x: i32, y: i32, w: i32, hh: i32) -> R<Value<'js>> { if w < 1 || hh < 1 || w > 4096 || hh > 4096 { return "bad size".into_js(&c) } match h(|h| h.surf.get(&(i as u32)).map(|s| if s.foreign { None } else { Some(s.read(x, y, w, hh)) })) { Some(Some(v)) => ArrayBuffer::new(c.clone(), v)?.into_js(&c), Some(None) => FOREIGN.into_js(&c), None => "no drawing".into_js(&c) } }
fn f_cv_png<'js>(c: Ctx<'js>, i: i32) -> R<Value<'js>> { match h(|h| h.surf.get(&(i as u32)).map(|s| if s.foreign { None } else { Some(s.png()) })) { Some(Some(v)) => ArrayBuffer::new(c.clone(), v)?.into_js(&c), _ => FOREIGN.into_js(&c) } }
fn f_cv_write(i: i32, b: ArrayBuffer, w: i32, x: i32, y: i32) { if let Some(b) = unsafe { b.as_bytes() } { h(|h| if let Some(s) = h.surf.get_mut(&(i as u32)) { s.write(b, w, x, y) }) } }

fn natives<'js>(c: &Ctx<'js>) -> R<Object<'js>> {
    let w = Object::new(c.clone())?; let t0 = Instant::now(); macro_rules! put { ($($n:literal : $f:expr),* $(,)?) => { $( w.set($n, Func::from($f))?; )* } }
    put! {
        "type": f_type, "tag": f_tag, "kids": f_kids, "up": f_up, "sib": f_sib, "get": f_get, "set": f_set, "del": f_del, "names": f_names, "data": f_data, "setData": f_set_data, "inner": f_inner, "mk": f_mk, "put": f_put, "cut": f_cut, "scripts": f_scripts, "parse": f_parse, "copy": f_copy, "q": f_q, "match": f_match, "byId": f_by_id,
        "rect": f_rect, "at": f_at, "computed": f_computed, "val": f_val, "setVal": f_set_val, "url": f_url, "urlSet": f_url_set, "net": f_net, "push": f_push, "dec": f_dec, "enc": f_enc, "rand": f_rand, "img": f_img, "want": f_want, "cv": f_cv, "cvImg": f_cv_img, "cvRead": f_cv_read, "cvPng": f_cv_png, "cvWrite": f_cv_write,
        "svg": |i: i32| h(|h| h.ok(i) && h.dom.n[i as usize].svg), "text": |i: i32| h(|h| if h.ok(i) { h.dom.text(i as Id) } else { String::new() }), "inside": |i: i32, t: i32| h(|h| h.ok(i) && h.ok(t) && h.dom.inside(i as Id, t as Id)),
        "html": |i: i32, outer: bool| h(|h| { let mut o = String::new(); if h.ok(i) { h.dom.html(i as Id, outer, &mut o, 0) } o }), "unVal": |i: i32| h(|h| { h.vals.remove(&(i as u32)); h.dirty = true }),
        "view": || h(|h| h.view.iter().map(|v| v.round() as f64).collect::<Vec<f64>>()), "active": || h(|h| h.focus), "focus": |i: i32| h(|h| h.todo.push(Do::Focus(i))), "act": |i: i32| h(|h| h.todo.push(Do::Act(i as Id))), "submit": |i: i32| h(|h| h.todo.push(Do::Submit(i as Id))),
        "css": |i: i32, s: String| h(|h| { h.rules.insert(i as Id, s); h.css_dirty = true; h.dirty = true }), "here": || h(|h| h.url.clone()), "base": || h(|h| h.base.as_ref().map(|b| b.to_string()).unwrap_or_default()), "resolve": |u: String, _b: String| h(|h| h.join(&u).map(|u| u.to_string())),
        "nav": |u: String, r: bool| h(|h| { let t = if u.starts_with('\u{1}') { u } else { match h.join(&u) { Some(u) => u.to_string(), None => return } }; if h.todo.iter().filter(|d| matches!(d, Do::Nav(..))).count() < 3 { h.todo.push(Do::Nav(t, r)) } }), "hist": |_x: i32| h(|h| h.hist as i32), "go": |n: i32| h(|h| h.todo.push(Do::Go(n))), "scroll": |_x: f64, y: f64| h(|h| { h.view[1] = (y as f32).clamp(0.0, (h.view[4] - h.view[3]).max(0.0)); h.todo.push(Do::Scroll(y as f32)) }),
        "toast": |s: String| h(|h| if h.todo.len() < 100 { h.todo.push(Do::Toast(s.chars().take(200).collect())) }), "clip": |s: String| h(|h| h.todo.push(Do::Clip(s))), "log": |s: String| if debug() { eprintln!("js: {}", s.chars().take(1500).collect::<String>()) }, "now": move || t0.elapsed().as_secs_f64() * 1000.0, "agent": || AGENT.to_string(),
        "cookie": |s: String| h(|h| net::cookie(&s, &h.url)), "media": |q: String| h(|h| css::media(&q, h.view[2], h.view[3])), "cvNew": |i: i32, w: f64, hh: f64| h(|h| if h.surf.len() < 400 { h.surf.insert(i as Id, Surface::new(w, hh)); h.dirty = true }),
        "mod": |id: u32, base: String, name: String| h(|h| h.url.clone()).pipe(|page| { let u = resolve(if base.is_empty() { &page } else { &base }, &name); if let Some(u) = &u { h(|h| h.asked.push((id, u.clone()))) } u }),
        "load": || h(|h| h.store.clone().or_else(|| h.store_file().and_then(|f| std::fs::read_to_string(f).ok()))), "save": |s: String| h(|h| if s.len() < 5 << 20 { h.store = Some(s); h.stored = true }),
    }
    Ok(w)
}
fn pairs(s: &str) -> Vec<(String, String)> { let s = s.trim().trim_start_matches('[').trim_end_matches(']'); let mut o = vec![]; let mut cur: Vec<String> = vec![]; let mut it = s.chars(); while let Some(c) = it.next() { if c == '"' { let mut t = String::new(); while let Some(c) = it.next() { match c { '"' => break, '\\' => match it.next() { Some('n') => t.push('\n'), Some('t') => t.push('\t'), Some('u') => { let x: String = it.by_ref().take(4).collect(); if let Some(c) = u32::from_str_radix(&x, 16).ok().and_then(char::from_u32) { t.push(c) } } Some(c) => t.push(c), None => break }, c => t.push(c) } } cur.push(t); if cur.len() == 2 { let v = cur.pop().unwrap(); o.push((cur.pop().unwrap(), v)) } } } o }
fn quote(s: &str) -> String { let mut o = String::from("\""); for c in s.chars() { match c { '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), c if (c as u32) < 32 || c == '\u{2028}' || c == '\u{2029}' => o.push_str(&format!("\\u{:04x}", c as u32)), c => o.push(c) } } o.push('"'); o }

// ------------------------------------------------------------ modules
fn resolve(base: &str, name: &str) -> Option<String> { let m = h(|h| h.map.iter().filter(|(k, _)| k == name || k.ends_with('/') && name.starts_with(k.as_str())).max_by_key(|(k, _)| k.len()).map(|(k, v)| format!("{v}{}", &name[k.len()..]))); if let Some(u) = m { return h(|h| h.join(&u)).map(|u| u.to_string()) } if name.starts_with(['.', '/']) || name.contains("://") || name.starts_with("data:") { url::Url::parse(name).ok().or_else(|| url::Url::parse(base).ok()?.join(name).ok()).map(|u| u.to_string()) } else { None } }
struct Mods;
impl Resolver for Mods { fn resolve<'js>(&mut self, _: &Ctx<'js>, base: &str, name: &str, _: Option<ImportAttributes<'js>>) -> R<String> { resolve(base, name).ok_or_else(|| rquickjs::Error::new_resolving(base, name)) } }
impl Loader for Mods { fn load<'js>(&mut self, c: &Ctx<'js>, name: &str, _: Option<ImportAttributes<'js>>) -> R<Module<'js, Declared>> {
    let (have, page) = h(|h| (h.mods.get(name).cloned(), h.url.clone())); let src = match have { Some(s) => s, None => { if debug() { eprintln!("js: waiting for {name}") } let s = net::module_now(name, &page).map(|s| later(&s, true)); STOP.with(|t| t.set(Some(Instant::now() + Duration::from_secs(4)))); h(|h| h.mods.insert(name.into(), s.clone())); s } };
    let src = src.ok_or_else(|| rquickjs::Error::new_loading(name))?; let src = if name.split('?').next().unwrap_or("").ends_with(".json") { format!("export default {src}") } else { src }; let m = Module::declare(c.clone(), name, src)?; if let Ok(o) = m.meta() { let _ = o.set("url", name); } Ok(m) } }
/// Scripts may ask for more modules while running: import("./x.js"). Point those at prelude.js's `$wimport`, which lets
/// them download in the background instead of holding everything up.
fn later(src: &str, module: bool) -> String {
    let b = src.as_bytes(); let mut o = String::new(); let mut at = 0; let mut from = 0;
    while let Some(p) = src[from..].find("import(") { let i = from + p; from = i + 7; if i > 0 && (b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'_' | b'$' | b'.' | b'"' | b'\'' | b'`')) { continue } o.push_str(&src[at..i]); o.push_str(if module { "$wimport(import.meta.url," } else { "$wimport(null," }); at = i + 7 }
    if at == 0 { return src.into() } o.push_str(&src[at..]); o
}
/// Addresses of the modules a module imports, found by a quick look through its text.
fn imports(src: &str) -> Vec<String> {
    let b = src.as_bytes(); let mut o = vec![]; let mut i = 0;
    while i + 6 < b.len() { let k = if &b[i..i + 4] == b"from" { 4 } else if &b[i..i + 6] == b"import" { 6 } else { i += 1; continue }; if i > 0 && (b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'_' | b'$' | b'.')) { i += k; continue } let mut j = i + k; while j < b.len() && (b[j].is_ascii_whitespace() || b[j] == b'(' && k == 6) { j += 1 }
        if j < b.len() && matches!(b[j], b'"' | b'\'' | b'`') { let q = b[j]; if let Some(e) = b[j + 1..].iter().take(400).position(|c| *c == q) { if let Ok(s) = std::str::from_utf8(&b[j + 1..j + 1 + e]) { if !s.is_empty() && !s.contains(['\n', ' ', '$']) && !o.iter().any(|x| x == s) { o.push(s.to_string()) } } } } i = j.max(i + 1) } o
}

// ------------------------------------------------------------ a page's engine
/// Run one piece of follow-up work (a promise's next step). False when there's none left.
fn job(c: &Ctx) -> bool { use rquickjs::qjs; let mut x = std::ptr::null_mut(); let r = unsafe { qjs::JS_ExecutePendingJob(qjs::JS_GetRuntime(c.as_raw().as_ptr()), &mut x) }; if r < 0 { let e = c.catch(); if debug() { eprintln!("js promise: {e:?}") } } r != 0 }
/// 0 ordinary, 1 module, None for data or anything else in a script tag.
fn kind(n: &Node) -> Option<u8> { let t = n.attr("type").unwrap_or("").trim().to_lowercase(); match t.as_str() { "module" => Some(1), "" | "text/javascript" | "application/javascript" | "application/x-javascript" | "text/ecmascript" | "application/ecmascript" => if n.attr("nomodule").is_some() { None } else { Some(0) }, _ => None } }
struct Script { id: Id, module: bool, /** 0 in order, 1 after the page, 2 whenever it arrives */ when: u8, url: Option<String>, code: Option<String>, state: u8 }
pub struct Js { w: Option<Persistent<Object<'static>>>, ctx: Option<Context>, _rt: Runtime, pub host: Host, scripts: Vec<Script>, stage: u8, wait: HashSet<String>, strikes: u8, /** time scripts have used lately, in ms */ busy: u64, since: Instant, /** module requests on their way */ mods: Vec<(u32, String)>, pub dead: bool, next: Option<Instant>, born: Instant }
pub struct Bits<'a> { pub dom: &'a mut Dom, pub vals: &'a mut HashMap<Id, String>, pub images: &'a mut net::Images }

impl Js {
    pub fn new(url: &str, base: &url::Url, tx: Sender<net::Done>, view: [f32; 5]) -> Option<Js> {
        let rt = Runtime::new().ok()?; let ram = std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| t.split_whitespace().nth(1).and_then(|n| n.parse::<usize>().ok())).unwrap_or(1 << 20) << 10; rt.set_memory_limit((ram / 4).clamp(48 << 20, 320 << 20)); rt.set_max_stack_size(8 << 20); rt.set_gc_threshold(8 << 20); rt.set_loader(Mods, Mods);
        rt.set_interrupt_handler(Some(Box::new(|| { let over = STOP.with(|s| s.get()).map_or(false, |t| Instant::now() > t); if over { HALTED.with(|h| h.set(true)) } over })));
        rt.set_host_promise_rejection_tracker(Some(Box::new(|c, p, r, handled| if !handled && debug() { let _ = p; eprintln!("js: unhandled rejection: {}", r.as_object().and_then(|o| o.get::<_, String>("message").ok()).or_else(|| r.get::<rquickjs::convert::Coerced<String>>().ok().map(|s| s.0)).unwrap_or_default()); let _ = c; })));
        let ctx = Context::full(&rt).ok()?; let host = Host { url: url.into(), base: Some(base.clone()), tx: Some(tx), view, focus: -1, ..Default::default() };
        let mut j = Js { w: None, ctx: Some(ctx), _rt: rt, host, scripts: vec![], stage: 0, wait: HashSet::new(), strikes: 0, busy: 0, since: Instant::now(), mods: vec![], dead: false, next: None, born: Instant::now() };
        H.with(|h| std::mem::swap(&mut j.host, &mut h.borrow_mut()));
        let r = j.ctx.as_ref().unwrap().with(|c| { let go = || -> R<Persistent<Object<'static>>> { let w = natives(&c)?; let f: Function = c.eval(include_str!("prelude.js"))?; let _: () = f.call((w.clone(), c.globals()))?; Ok(Persistent::save(&c, w)) }; go().catch(&c).map_err(|e| e.to_string()) });
        H.with(|h| std::mem::swap(&mut j.host, &mut h.borrow_mut()));
        match r { Ok(w) => { j.w = Some(w); Some(j) } Err(e) => { eprintln!("Wisp: JavaScript couldn't start: {e}"); None } }
    }
    /// Lend the page to the engine, run something, and give scripts' follow-up work a turn too.
    fn with(&mut self, b: Bits, secs: f32, f: impl for<'js> FnOnce(&Ctx<'js>, &Object<'js>)) {
        if self.dead { return } let Bits { dom, vals, images } = b; let swap = |me: &mut Js, dom: &mut Dom, vals: &mut HashMap<Id, String>, images: &mut net::Images| { std::mem::swap(dom, &mut me.host.dom); std::mem::swap(vals, &mut me.host.vals); std::mem::swap(images, &mut me.host.images) };
        swap(self, dom, vals, images); H.with(|h| std::mem::swap(&mut self.host, &mut h.borrow_mut())); HALTED.with(|h| h.set(false)); let t0 = Instant::now(); let end = t0 + Duration::from_secs_f32(secs); STOP.with(|s| s.set(Some(end)));
        let w = self.w.clone().unwrap(); self.ctx.as_ref().unwrap().with(|c| { if let Ok(w) = w.restore(&c) { f(&c, &w); let _ = c.catch(); while job(&c) { if Instant::now() > end { HALTED.with(|h| h.set(true)); break } } let _ = c.catch(); } });
        STOP.with(|s| s.set(None)); H.with(|h| std::mem::swap(&mut self.host, &mut h.borrow_mut())); swap(self, dom, vals, images);
        self.busy += t0.elapsed().as_millis() as u64; let w = self.since.elapsed().as_millis() as u64; if w > 8000 { if self.stage == 2 && self.busy * 10 > w * 9 { HALTED.with(|h| h.set(true)); self.strikes += 1 } self.busy = 0; self.since = Instant::now() }
        // A page that keeps hanging loses its scripts rather than taking Wisp down with it.
        if HALTED.with(|h| h.get()) { self.strikes += 1; if debug() { eprintln!("js: stopped, it was taking too long ({})", self.strikes) } if self.strikes >= 4 { self.dead = true; self.host.todo.push(Do::Toast("This page's scripts kept hanging, so Wisp switched them off here".into())) } }
        self.next = None; if self.host.stored { self.host.stored = false; if let (Some(f), Some(s)) = (self.host.store_file(), &self.host.store) { let _ = crate::files::write_safe(&f, s.as_bytes()); } }
    }
    fn tell(c: &Ctx, w: &Object, name: &str, r: R<()>) { if let Err(e) = r.catch(c) { if debug() { eprintln!("js {name}: {e}") } } let _ = w; }

    /// Find the page's scripts and start fetching them.
    pub fn collect(&mut self, d: &Dom) {
        let mut v = vec![]; let mut st = vec![0u32]; while let Some(i) = st.pop() { let n = &d.n[i as usize]; if n.is("script") { v.push(i); continue } if !n.is("template") && !n.svg { st.extend(n.kids.iter().rev()) } }
        for i in &v { let n = &d.n[*i as usize]; if n.attr("type") == Some("importmap") { let t = d.text(*i); if let Some(p) = t.find("\"imports\"").and_then(|p| t[p..].find('{').map(|q| p + q)) { let e = t[p..].find('}').map_or(t.len(), |e| p + e); self.host.map = pairs(&t[p + 1..e]) } } }
        for i in v { self.host.seen.insert(i); self.add(d, i, false) }
    }
    fn add(&mut self, d: &Dom, i: Id, late: bool) {
        let n = &d.n[i as usize]; let Some(k) = kind(n) else { return }; let module = k == 1; let src = n.attr("src").map(|s| s.to_string()); let url = src.as_ref().and_then(|s| self.host.join(s)).map(|u| u.to_string()); let code = if src.is_some() { None } else { let t = d.text(i); Some(if module { t } else { later(&t, false) }) };
        let when = if late && !module || url.is_some() && n.attr("async").is_some() { 2 } else if module || url.is_some() && n.attr("defer").is_some() { if late { 2 } else { 1 } } else { 0 };
        let mut s = Script { id: i, module, when, state: if src.is_some() && url.is_none() { 3 } else if code.is_some() { 1 } else { 0 }, url, code }; if self.scripts.len() > 600 { return }
        if let Some(u) = s.url.clone() { if module { self.need(&u) } else { net::script(self.host.tx.clone().unwrap(), u, self.host.url.clone()) } } else if module { let u = format!("{}#inline{}", self.host.url.split('#').next().unwrap(), i); let c = s.code.clone().unwrap_or_default(); self.scan(&u, &c); self.host.mods.insert(u.clone(), Some(later(&c, true))); s.url = Some(u) }
        self.scripts.push(s)
    }
    fn need(&mut self, u: &str) { if !self.host.mods.contains_key(u) && self.wait.len() < 300 && self.wait.insert(u.into()) { net::module(self.host.tx.clone().unwrap(), u.into(), self.host.url.clone()) } }
    fn scan(&mut self, url: &str, src: &str) { H.with(|h| std::mem::swap(&mut self.host, &mut h.borrow_mut())); let v: Vec<String> = imports(src).iter().filter_map(|n| resolve(url, n)).collect(); H.with(|h| std::mem::swap(&mut self.host, &mut h.borrow_mut())); for u in v { self.need(&u) } }
    /// A script's text arrived (or didn't).
    pub fn got(&mut self, url: &str, t: Option<String>) {
        if self.wait.remove(url) { if let Some(t) = &t { self.scan(url, t) } self.host.mods.insert(url.into(), t.as_ref().map(|t| later(t, true))); }
        for s in &mut self.scripts { if s.state == 0 && s.url.as_deref() == Some(url) && !s.module { match &t { Some(t) => { s.code = Some(later(t, false)); s.state = 1 } None => s.state = 3 } } }
    }
    /// Scripts that were added to the page by other scripts.
    pub fn fresh(&mut self, d: &Dom) { for (id, u) in std::mem::take(&mut self.host.asked) { self.need(&u); self.mods.push((id, u)) } for i in std::mem::take(&mut self.host.fresh) { self.add(d, i, true) } }
    /// Which script may run next, if any: ones in order first, then those that wait for the page.
    fn pick(&self) -> Option<usize> {
        let ready = |s: &Script| s.state == 3 || if s.module { self.wait.is_empty() } else { s.state == 1 }; let open = |s: &Script| s.state != 2;
        if let Some(i) = self.scripts.iter().position(|s| open(s) && s.when == 2 && ready(s)) { return Some(i) }
        for w in [0, 1] { if let Some(i) = self.scripts.iter().position(|s| open(s) && s.when == w) { return if ready(&self.scripts[i]) { Some(i) } else { None } } } None
    }
    pub fn loading(&self) -> bool { self.stage < 2 && !self.dead }
    /// Do one step of loading. True if something ran.
    pub fn step(&mut self, b: Bits, css_done: bool) -> bool {
        if self.dead { return false }
        if self.stage == 0 && self.born.elapsed().as_millis() > 0 && self.scripts.iter().all(|s| s.when == 2 || s.state == 2) { self.stage = 1; self.with(b, 3.0, |c, w| { let r = w.get::<_, Function>("state").and_then(|f| f.call::<_, ()>(("interactive",))); Self::tell(c, w, "ready", r) }); return true }
        if self.stage == 1 && css_done && self.scripts.iter().all(|s| s.state == 2) { self.stage = 2; self.with(b, 3.0, |c, w| { let r = w.get::<_, Function>("state").and_then(|f| f.call::<_, ()>(("complete",))); Self::tell(c, w, "load", r) }); return true }
        if self.wait.is_empty() && !self.mods.is_empty() { let v = std::mem::take(&mut self.mods); self.with(b, 5.0, |c, w| for (id, _) in &v { let r = w.get::<_, Function>("modReady").and_then(|f| f.call::<_, ()>((*id,))); Self::tell(c, w, "import", r) }); return true }
        let Some(i) = self.pick() else { return false }; let first = !self.scripts.iter().any(|s| s.state == 2); let s = &mut self.scripts[i]; let bad = s.state == 3 || s.module && s.url.as_ref().map_or(true, |u| matches!(self.host.mods.get(u), Some(None) | None)); s.state = 2; let (id, module, url, code) = (s.id, s.module, s.url.clone(), s.code.take()); let ext = url.is_some() && !url.as_ref().unwrap().contains("#inline"); let t0 = Instant::now();
        self.with(b, 5.0, |c, w| {
            if first { let r = w.get::<_, Function>("named").and_then(|f| f.call::<_, ()>(())); Self::tell(c, w, "named", r) }
            let cur = |i: i32| { let r = w.get::<_, Function>("cur").and_then(|f| f.call::<_, ()>((i,))); Self::tell(c, w, "cur", r) }; let name = url.clone().unwrap_or("inline".into());
            if !bad { if module { match Module::import(c, name.as_str()) { Ok(p) => { while Instant::now() < STOP.with(|s| s.get()).unwrap() && p.result::<Value>().is_none() && job(c) {} if let Some(Err(e)) = p.result::<Value>() { Self::tell(c, w, &name, Err(e)) } } Err(e) => Self::tell(c, w, &name, Err(e)) } }
                else { cur(id as i32); let mut o = rquickjs::context::EvalOptions::default(); o.strict = false; let r = c.eval_with_options::<(), _>(code.unwrap_or_default(), o); Self::tell(c, w, &name, r); cur(-1) } }
            if ext { let r = w.get::<_, Function>("fire").and_then(|f| f.call::<_, Value>((id as i32, if bad { "error" } else { "load" }, "{}")).map(|_| ())); Self::tell(c, w, "load", r) }
        });
        if debug() { eprintln!("js ran {} in {:?}{}", url.as_deref().unwrap_or("inline"), t0.elapsed(), if bad { " (not loaded)" } else { "" }) } true
    }
    /// Tell the page something happened. False means a script said not to do the usual thing.
    pub fn fire(&mut self, b: Bits, id: i32, ty: &str, o: &str) -> bool { let mut go = true; self.with(b, 2.5, |c, w| { let r = w.get::<_, Function>("fire").and_then(|f| f.call::<_, bool>((id, ty, o))); match r { Ok(v) => go = v, Err(e) => Self::tell(c, w, ty, Err(e)) } }); go }
    pub fn code(&mut self, b: Bits, s: &str) { self.with(b, 2.5, |c, w| { let mut o = rquickjs::context::EvalOptions::default(); o.strict = false; let r = c.eval_with_options::<Value, _>(s, o).map(|_| ()); Self::tell(c, w, "link", r) }) }
    pub fn resized(&mut self, b: Bits) { self.with(b, 1.5, |c, w| { let r = w.get::<_, Function>("resized").and_then(|f| f.call::<_, ()>(())); Self::tell(c, w, "resize", r) }) }
    pub fn reply(&mut self, b: Bits, id: u32, r: Result<net::Xr, String>) {
        self.with(b, 4.0, |c, w| { let go = || -> R<()> { let f: Function = w.get("reply")?; match r { Ok(x) => { let hs = format!("[{}]", x.headers.iter().map(|(k, v)| format!("[{},{}]", quote(k), quote(v))).collect::<Vec<_>>().join(",")); f.call((id, x.status, x.url, hs, ArrayBuffer::new(c.clone(), x.body)?, None::<String>)) } Err(e) => f.call((id, 0, "", "[]", None::<String>, Some(e))) } }; let r = go(); Self::tell(c, w, "reply", r) })
    }
    /// Run timers that are due. True if it did anything.
    pub fn tick(&mut self, b: Bits, every: u64) -> bool {
        if self.dead || self.next.map_or(false, |t| Instant::now() < t) { return false } let mut n = -1.0f64; self.with(b, 1.5, |c, w| { let r = w.get::<_, Function>("tick").and_then(|f| f.call::<_, f64>(())); match r { Ok(v) => n = v, Err(e) => Self::tell(c, w, "timer", Err(e)) } });
        self.next = Some(Instant::now() + if n < 0.0 { Duration::from_secs(3600) } else { Duration::from_millis((n as u64).clamp(every, 3_600_000)) }); if n >= 0.0 { crate::ui::wake_in((n as u64).clamp(every, 60_000)) } true
    }
}
trait Pipe: Sized { fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R { f(self) } } impl Pipe for String {}
impl Drop for Js { fn drop(&mut self) { self.w = None; self.ctx = None } }
