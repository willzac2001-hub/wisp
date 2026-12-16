//! Reading and writing Word .docx files.
//!
//! A .docx is a zip of XML. We keep the whole original zip and the original XML of every
//! paragraph. Saving copies everything back exactly as it was, except paragraphs that were
//! edited. So headers, comments, charts etc. that we can't show are never lost.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::rc::Rc;

// ------------------------------------------------------------ tiny XML helpers
/// Name of the tag starting at `i` (which must be '<').
fn tag_name(x: &str, i: usize) -> &str {
    let s = &x[i + 1..]; let s = s.strip_prefix('/').unwrap_or(s);
    &s[..s.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(s.len())]
}
/// Index just past the '>' of the tag starting at `i` (quotes respected).
fn tag_end(x: &str, i: usize) -> Option<usize> {
    let b = x.as_bytes();
    if x[i..].starts_with("<!--") { return x[i..].find("-->").map(|p| i + p + 3) }
    let mut q = 0u8; let mut j = i;
    while j < b.len() { let c = b[j]; if q != 0 { if c == q { q = 0 } } else if c == b'"' || c == b'\'' { q = c } else if c == b'>' { return Some(j + 1) } j += 1 }
    None
}
/// Index just past the closing tag of the element that starts at `i`.
fn elem_end(x: &str, i: usize) -> Option<usize> {
    let e = tag_end(x, i)?;
    if x[i..].starts_with("<!") || x[i..].starts_with("<?") || x.as_bytes()[e - 2] == b'/' { return Some(e) }
    let mut depth = 1; let mut p = e;
    while depth > 0 {
        let l = p + x[p..].find('<')?; let e = tag_end(x, l)?;
        if x[l..].starts_with("</") { depth -= 1 } else if !(x[l..].starts_with("<!") || x[l..].starts_with("<?")) && x.as_bytes()[e - 2] != b'/' { depth += 1 }
        p = e;
    }
    Some(p)
}
/// Child elements of an element given as raw XML.
fn children(raw: &str) -> Vec<&str> {
    let mut v = vec![]; let Some(mut p) = tag_end(raw, 0) else { return v };
    if raw.as_bytes()[p - 2] == b'/' { return v }
    while let Some(l) = raw[p..].find('<') { let l = p + l; if raw[l..].starts_with("</") { break } let Some(e) = elem_end(raw, l) else { break }; v.push(&raw[l..e]); p = e }
    v
}
fn attr(raw: &str, name: &str) -> Option<String> {
    let e = tag_end(raw, 0)?; let t = &raw[..e]; let mut p = 0;
    while let Some(i) = t[p..].find(name) {
        let i = p + i; let a = &t[i + name.len()..];
        if t.as_bytes()[i - 1].is_ascii_whitespace() && a.starts_with('=') { let q = a[1..].chars().next()?; let a = &a[2..]; return Some(unesc(&a[..a.find(q)?])) }
        p = i + name.len();
    }
    None
}
fn child<'a>(raw: &'a str, name: &str) -> Option<&'a str> { children(raw).into_iter().find(|c| tag_name(c, 0) == name) }
pub fn unesc(s: &str) -> String {
    if !s.contains('&') { return s.to_string() }
    let mut o = String::new(); let mut s = s;
    while let Some(i) = s.find('&') {
        o.push_str(&s[..i]); s = &s[i..];
        let Some(e) = s.find(';').filter(|e| *e < 12) else { o.push('&'); s = &s[1..]; continue };
        match &s[1..e] { "amp" => o.push('&'), "lt" => o.push('<'), "gt" => o.push('>'), "quot" => o.push('"'), "apos" => o.push('\''),
            n => { let c = if let Some(h) = n.strip_prefix("#x") { u32::from_str_radix(h, 16).ok() } else { n.strip_prefix('#').and_then(|d| d.parse().ok()) }; if let Some(c) = c.and_then(char::from_u32) { o.push(c) } } }
        s = &s[e + 1..];
    }
    o + s
}
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() { match c { '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), '"' => o.push_str("&quot;"), c if (c as u32) < 32 && c != '\t' && c != '\n' => {} c => o.push(c) } }
    o
}

// ------------------------------------------------------------ properties
/// Property lists (w:rPr / w:pPr) are kept as raw XML pieces, so ones we don't know about survive.
pub type Props = Vec<(String, String)>;
const RPR: &[&str] = &["rStyle", "rFonts", "b", "bCs", "i", "iCs", "caps", "smallCaps", "strike", "dstrike", "outline", "shadow", "emboss", "imprint", "noProof", "snapToGrid", "vanish", "webHidden", "color", "spacing", "w", "kern", "position", "sz", "szCs", "highlight", "u", "effect", "bdr", "shd", "fitText", "vertAlign", "rtl", "cs", "em", "lang", "eastAsianLayout", "specVanish", "oMath"];
const PPR: &[&str] = &["pStyle", "keepNext", "keepLines", "pageBreakBefore", "framePr", "widowControl", "numPr", "suppressLineNumbers", "pBdr", "shd", "tabs", "suppressAutoHyphens", "kinsoku", "wordWrap", "overflowPunct", "topLinePunct", "autoSpaceDE", "autoSpaceDN", "bidi", "adjustRightInd", "snapToGrid", "spacing", "ind", "contextualSpacing", "mirrorIndents", "suppressOverlap", "jc", "textDirection", "textAlignment", "textboxTightWrap", "outlineLvl", "divId", "cnfStyle", "rPr", "sectPr", "pPrChange"];
fn props(raw: Option<&str>) -> Props { raw.map(|r| children(r).iter().map(|c| (tag_name(c, 0).trim_start_matches("w:").to_string(), c.to_string())).collect()).unwrap_or_default() }
pub fn get<'a>(p: &'a Props, n: &str) -> Option<&'a str> { p.iter().find(|(k, _)| k == n).map(|(_, r)| r.as_str()) }
/// Set (or with None, remove) one property, keeping the order Word insists on.
pub fn set(p: &mut Props, n: &str, raw: Option<String>) { set_in(RPR, p, n, raw) }
/// The same for paragraph properties.
pub fn set_p(p: &mut Props, n: &str, raw: Option<String>) { set_in(PPR, p, n, raw) }
fn set_in(order: &[&str], p: &mut Props, n: &str, raw: Option<String>) {
    p.retain(|(k, _)| k != n);
    if let Some(r) = raw {
        let rank = |k: &str| order.iter().position(|o| *o == k).unwrap_or(99);
        let at = p.iter().position(|(k, _)| rank(k) > rank(n)).unwrap_or(p.len());
        p.insert(at, (n.to_string(), r));
    }
}
fn on(p: &Props, n: &str) -> Option<bool> { get(p, n).map(|r| !matches!(attr(r, "w:val").as_deref(), Some("0" | "false" | "off" | "none"))) }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run { pub font: Option<String>, pub half: Option<f32>, pub b: Option<bool>, pub i: Option<bool>, pub u: Option<bool>, pub strike: Option<bool>, pub color: Option<u32>, pub hl: Option<u32>, pub caps: Option<bool>, pub hidden: Option<bool>, pub vert: i8 }
impl Run {
    fn over(&mut self, o: &Run) {
        macro_rules! t { ($($f:ident)*) => { $(if o.$f.is_some() { self.$f = o.$f.clone() })* } }
        t!(font half b i u strike color hl caps hidden); if o.vert != 0 { self.vert = o.vert }
    }
}
#[derive(Clone, Debug, Default)]
pub struct ParaFmt { pub style: Option<String>, pub jc: Option<u8>, pub left: Option<f32>, pub right: Option<f32>, pub first: Option<f32>, pub before: Option<f32>, pub after: Option<f32>, pub line: Option<(f32, u8)>, pub num: Option<(i32, usize)>, pub lvl_only: Option<usize>, pub break_before: Option<bool>, pub contextual: Option<bool>, pub shade: Option<u32>, pub rule_below: Option<bool> }
impl ParaFmt { fn over(&mut self, o: &ParaFmt) {
    macro_rules! t { ($($f:ident)*) => { $(if o.$f.is_some() { self.$f = o.$f.clone() })* } }
    t!(style jc left right first before after line num lvl_only break_before contextual shade rule_below);
} }

fn hex(s: &str) -> Option<u32> { if s.len() == 6 { u32::from_str_radix(s, 16).ok() } else { None } }
const HL: &[(&str, u32)] = &[("yellow", 0xffff00), ("green", 0x00ff00), ("cyan", 0x00ffff), ("magenta", 0xff00ff), ("blue", 0x0000ff), ("red", 0xff0000), ("darkBlue", 0x000080), ("darkCyan", 0x008080), ("darkGreen", 0x008000), ("darkMagenta", 0x800080), ("darkRed", 0x800000), ("darkYellow", 0x808000), ("darkGray", 0x808080), ("lightGray", 0xc0c0c0), ("black", 0)];

// ------------------------------------------------------------ the document
/// Characters in Unicode's private plane 15 stand for objects (pictures, bookmarks, links…).
pub const OBJ: u32 = 0xF0000;
pub fn obj_of(c: char) -> Option<usize> { let c = c as u32; if (OBJ..OBJ + 0xfff0).contains(&c) { Some((c - OBJ) as usize) } else { None } }
#[derive(Clone, Debug, PartialEq)]
pub enum Kind { Hidden, Open(String), Close(String), Image { rid: String, w: f32, h: f32 }, PageBreak, Label(String) }
#[derive(Clone, Debug)]
pub struct Obj { pub raw: String, pub kind: Kind, pub in_run: bool }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ch { pub c: char, pub f: u32 }
#[derive(Clone, Debug, Default)]
pub struct Para { pub open: String, pub ppr: Props, pub chars: Vec<Ch>, pub raw: Option<String> }

#[derive(Clone, Debug)]
pub enum Item { P(Rc<Para>), Raw(Rc<str>), TblStart(Rc<str>, Rc<Vec<f32>>, bool), Row(Rc<str>), Cell(Rc<str>, CellInfo), CellEnd, RowEnd, TblEnd }
#[derive(Clone, Copy, Debug)]
pub struct CellInfo { pub span: usize, pub vcont: bool, pub shade: Option<u32> }

#[derive(Default, Clone)]
struct Style { name: String, based: Option<String>, r: Run, p: ParaFmt }
#[derive(Clone, Default)]
pub struct Level { pub fmt: String, pub text: String, pub start: i32, pub left: Option<f32>, pub first: Option<f32> }

pub struct Doc {
    zip: Vec<(String, Vec<u8>)>,
    prefix: String, suffix: String,
    pub items: Vec<Item>,
    pub fmts: Vec<Props>, fmt_run: Vec<Run>, fmt_ids: HashMap<String, u32>,
    pub objs: Vec<Obj>,
    styles: HashMap<String, Style>, def_style: Option<String>, def_r: Run, def_p: ParaFmt,
    pub nums: HashMap<i32, (i32, Vec<Level>)>, // numId -> (abstract id, levels)
    rels: HashMap<String, String>,
    theme: (String, String),
    /// page width, height, margins top right bottom left, all in points
    pub page: [f32; 6],
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
fn pt(s: Option<String>) -> Option<f32> { s?.parse::<f32>().ok().map(|v| v / 20.0) }

impl Doc {
    pub fn blank() -> Doc {
        let x = |s: &str| format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{s}").into_bytes();
        let head = |id: &str, name: &str, sz: u32, before: u32, lvl: u32, col: &str| format!(r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="9"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="{before}" w:after="80"/><w:outlineLvl w:val="{lvl}"/></w:pPr><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Calibri"/><w:b/><w:color w:val="{col}"/><w:sz w:val="{sz}"/><w:szCs w:val="{sz}"/></w:rPr></w:style>"#);
        let styles = format!(r#"<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="en-GB"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{}{}{}{}{}</w:styles>"#,
            r#"<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:uiPriority w:val="10"/><w:qFormat/><w:pPr><w:spacing w:after="120" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:sz w:val="56"/><w:szCs w:val="56"/></w:rPr></w:style>"#,
            head("Heading1", "heading 1", 32, 360, 0, "1F3B4D"), head("Heading2", "heading 2", 26, 240, 1, "1F3B4D"), head("Heading3", "heading 3", 23, 200, 2, "1F3B4D"),
            r#"<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:uiPriority w:val="34"/><w:qFormat/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style>"#);
        let zip = vec![
            ("[Content_Types].xml".into(), x(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#)),
            ("_rels/.rels".into(), x(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)),
            ("word/_rels/document.xml.rels".into(), x(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#)),
            ("word/document.xml".into(), x(&format!(r#"<w:document {W} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p/><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#))),
            ("word/styles.xml".into(), x(&styles)),
        ];
        Doc::from_parts(zip).unwrap()
    }
    /// A new document with the font, size and paper chosen in Settings.
    pub fn fresh() -> Doc {
        let g = |k: &str, d: i64| crate::settings::num(k).unwrap_or(d); let mut d = Doc::blank(); let font = ["Calibri", "Arial", "Times New Roman", "Cambria"][g("doc_font", 0).clamp(0, 3) as usize]; let half = g("doc_size", 11).clamp(6, 72) * 2;
        if let Some(x) = d.part("word/styles.xml") { let x = x.replace("\"Calibri\"", &format!("\"{font}\"")).replace("<w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/><w:lang", &format!("<w:sz w:val=\"{half}\"/><w:szCs w:val=\"{half}\"/><w:lang")); d.put("word/styles.xml", x) }
        if g("doc_paper", 0) == 1 { if let Some(x) = d.part("word/document.xml") { let x = x.replace("w:w=\"11906\" w:h=\"16838\"", "w:w=\"12240\" w:h=\"15840\""); d.put("word/document.xml", x) } }
        Doc::from_parts(d.zip).unwrap_or_else(|_| Doc::blank())
    }
    pub fn from_text(t: &str) -> Doc {
        let mut d = Doc::blank(); let tail = d.items.split_off(1); d.items.clear();
        for l in t.replace("\r\n", "\n").split('\n') { d.items.push(Item::P(Rc::new(Para { chars: l.chars().filter(|c| *c >= ' ' || *c == '\t').map(|c| Ch { c, f: 0 }).collect(), ..Default::default() }))) }
        d.items.extend(tail); d
    }
    pub fn open(data: &[u8]) -> Result<Doc, String> {
        if data.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) { return Err("This is an old-style .doc file or a password-protected one. Only .docx files can be opened.".into()) }
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| "This isn't a readable Word document.")?;
        let mut parts = vec![]; let mut total = 0u64;
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|e| e.to_string())?; if f.is_dir() { continue }
            let mut v = vec![]; (&mut f).take(300 << 20).read_to_end(&mut v).map_err(|_| "The document is damaged.")?;
            total += v.len() as u64; if total > 400 << 20 { return Err("This document is too big to open.".into()) }
            let n = f.name().map_err(|e| e.to_string())?.to_string(); parts.push((n, v));
        }
        Doc::from_parts(parts)
    }
    fn part(&self, n: &str) -> Option<&str> { self.zip.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).and_then(|(_, v)| std::str::from_utf8(v).ok()).map(|s| s.trim_start_matches('\u{feff}')) }
    fn put(&mut self, n: &str, s: String) { if let Some(e) = self.zip.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(n)) { e.1 = s.into_bytes() } else { self.zip.push((n.into(), s.into_bytes())) } }

    fn from_parts(zip: Vec<(String, Vec<u8>)>) -> Result<Doc, String> {
        let mut d = Doc { zip, prefix: String::new(), suffix: String::new(), items: vec![], fmts: vec![], fmt_run: vec![], fmt_ids: HashMap::new(), objs: vec![], styles: HashMap::new(), def_style: None, def_r: Run::default(), def_p: ParaFmt::default(), nums: HashMap::new(), rels: HashMap::new(), theme: ("Calibri".into(), "Calibri".into()), page: [595.3, 841.9, 72.0, 72.0, 72.0, 72.0] };
        let x = d.part("word/document.xml").ok_or("This isn't a Word document.")?.to_string();
        d.fmt(vec![]);
        d.load_theme(); d.load_styles(); d.load_nums();
        if let Some(r) = d.part("word/_rels/document.xml.rels") { d.rels = r.match_indices("<Relationship ").filter_map(|(i, _)| { let t = &r[i..]; Some((attr(t, "Id")?, attr(t, "Target")?)) }).collect() }
        let b = x.find("<w:body").ok_or("This document uses a layout that can't be read.")?;
        let s = tag_end(&x, b).ok_or("The document is damaged.")?;
        let e = x.rfind("</w:body>").ok_or("The document is damaged.")?;
        if e < s { return Err("The document is damaged.".into()) }
        d.prefix = x[..s].to_string(); d.suffix = x[e..].to_string();
        let mut items = vec![];
        d.blocks(&x[s..e], &mut items, 0).ok_or("The document is damaged.")?;
        if let Some(i) = x.rfind("<w:sectPr") { if let Some(e) = elem_end(&x, i) { d.load_page(&x[i..e]) } }
        if !items.iter().any(|i| matches!(i, Item::P(_))) { items.insert(0, Item::P(Rc::new(Para::default()))) }
        d.items = items;
        Ok(d)
    }
    fn load_page(&mut self, s: &str) {
        if let Some(z) = child(s, "w:pgSz") { if let (Some(w), Some(h)) = (pt(attr(z, "w:w")), pt(attr(z, "w:h"))) { if w > 72.0 && h > 72.0 { self.page[0] = w; self.page[1] = h } } }
        if let Some(m) = child(s, "w:pgMar") { for (i, n) in ["w:top", "w:right", "w:bottom", "w:left"].iter().enumerate() { if let Some(v) = pt(attr(m, n)) { self.page[2 + i] = v.abs() } } }
        if self.page[3] + self.page[5] > self.page[0] - 36.0 { self.page[3] = 36.0; self.page[5] = 36.0 }
        if self.page[2] + self.page[4] > self.page[1] - 72.0 { self.page[2] = 36.0; self.page[4] = 36.0 }
    }
    fn load_theme(&mut self) {
        let Some(t) = self.zip.iter().find(|(k, _)| k.starts_with("word/theme/theme")).and_then(|(_, v)| std::str::from_utf8(v).ok()) else { return };
        let f = |n: &str| { let i = t.find(n)?; let l = i + t[i..].find("<a:latin")?; attr(&t[l..], "typeface").filter(|s| !s.is_empty()) };
        let (a, b) = (f("<a:majorFont"), f("<a:minorFont"));
        if let Some(a) = a { self.theme.0 = a } if let Some(b) = b { self.theme.1 = b }
    }
    fn load_styles(&mut self) {
        let Some(x) = self.part("word/styles.xml").map(|s| s.to_string()) else { return };
        let Some(r) = x.find("<w:styles") else { return };
        for c in children(&x[r..]) { match tag_name(c, 0) {
            "w:docDefaults" => {
                if let Some(r) = child(c, "w:rPrDefault").and_then(|d| child(d, "w:rPr")) { self.def_r = self.run_of(&props(Some(r))) }
                if let Some(r) = child(c, "w:pPrDefault").and_then(|d| child(d, "w:pPr")) { self.def_p = para_of(&props(Some(r))) }
            }
            "w:style" => {
                let Some(id) = attr(c, "w:styleId") else { continue };
                if attr(c, "w:type").as_deref() == Some("paragraph") && matches!(attr(c, "w:default").as_deref(), Some("1" | "true")) { self.def_style = Some(id.clone()) }
                let val = |n| child(c, n).and_then(|x| attr(x, "w:val"));
                let s = Style { name: val("w:name").unwrap_or_default(), based: val("w:basedOn"), r: self.run_of(&props(child(c, "w:rPr"))), p: para_of(&props(child(c, "w:pPr"))) };
                self.styles.insert(id, s);
            }
            _ => {}
        } }
    }
    fn load_nums(&mut self) {
        self.nums.clear();
        let Some(x) = self.part("word/numbering.xml").map(|s| s.to_string()) else { return };
        let Some(r) = x.find("<w:numbering") else { return };
        let mut abs: HashMap<i32, Vec<Level>> = HashMap::new();
        for c in children(&x[r..]) { match tag_name(c, 0) {
            "w:abstractNum" => {
                let id = attr(c, "w:abstractNumId").and_then(|v| v.parse().ok()).unwrap_or(-1);
                let l = children(c).into_iter().filter(|l| tag_name(l, 0) == "w:lvl").map(|l| {
                    let v = |n| child(l, n).and_then(|x| attr(x, "w:val")); let p = para_of(&props(child(l, "w:pPr")));
                    Level { fmt: v("w:numFmt").unwrap_or("decimal".into()), text: v("w:lvlText").unwrap_or_default(), start: v("w:start").and_then(|s| s.parse().ok()).unwrap_or(1), left: p.left, first: p.first }
                }).collect();
                abs.insert(id, l);
            }
            "w:num" => {
                let id = attr(c, "w:numId").and_then(|v| v.parse().ok()).unwrap_or(-1);
                let a = child(c, "w:abstractNumId").and_then(|x| attr(x, "w:val")).and_then(|v| v.parse().ok()).unwrap_or(-1);
                // A num with an override restarts its own count, so give it a separate counter.
                let key = if c.contains("w:startOverride") { -1000 - id } else { a };
                self.nums.insert(id, (key, abs.get(&a).cloned().unwrap_or_default()));
            }
            _ => {}
        } }
    }
    fn run_of(&self, p: &Props) -> Run {
        let v = |n: &str| get(p, n).and_then(|r| attr(r, "w:val"));
        Run {
            font: get(p, "rFonts").and_then(|r| match attr(r, "w:asciiTheme") { Some(t) => Some(if t.starts_with("major") { self.theme.0.clone() } else { self.theme.1.clone() }), None => attr(r, "w:ascii").or(attr(r, "w:hAnsi")) }),
            half: v("sz").and_then(|s| s.parse().ok()), b: on(p, "b"), i: on(p, "i"), u: on(p, "u"),
            strike: on(p, "strike").or(on(p, "dstrike")), color: v("color").map(|c| hex(&c).unwrap_or(0)),
            hl: v("highlight").and_then(|h| HL.iter().find(|x| x.0 == h).map(|x| x.1)).or(get(p, "shd").and_then(|r| attr(r, "w:fill")).and_then(|f| hex(&f))),
            caps: on(p, "caps"), hidden: on(p, "vanish"), vert: match v("vertAlign").as_deref() { Some("superscript") => 1, Some("subscript") => -1, _ => 0 },
        }
    }
    /// Number for a set of character formatting, adding it if new.
    pub fn fmt(&mut self, p: Props) -> u32 {
        let key: String = p.iter().map(|x| x.1.as_str()).collect();
        if let Some(i) = self.fmt_ids.get(&key) { return *i }
        let i = self.fmts.len() as u32; self.fmt_run.push(self.run_of(&p)); self.fmts.push(p); self.fmt_ids.insert(key, i); i
    }
    /// Copy formatting with one property changed.
    pub fn fmt_with(&mut self, f: u32, n: &str, raw: Option<String>) -> u32 { let mut p = self.fmts[f as usize].clone(); set(&mut p, n, raw); self.fmt(p) }

    // -------- parsing
    fn blocks(&mut self, x: &str, out: &mut Vec<Item>, depth: usize) -> Option<()> {
        if depth > 40 { return None }
        let mut p = 0;
        while let Some(l) = x[p..].find('<') {
            let l = p + l; let e = elem_end(x, l)?; let raw = &x[l..e];
            match tag_name(x, l) {
                "w:p" => { let q = self.para(raw)?; out.push(Item::P(Rc::new(q))) }
                "w:tbl" => {
                    let mut head = raw[..tag_end(raw, 0)?].to_string(); let mut cols = vec![]; let mut started = false; let mut border = false;
                    for c in children(raw) { match tag_name(c, 0) {
                        n @ ("w:tblPr" | "w:tblGrid") => {
                            if n == "w:tblGrid" { cols = children(c).iter().filter_map(|g| pt(attr(g, "w:w"))).collect() }
                            else { border = c.contains("<w:tblBorders") && !c.contains("w:val=\"nil\"") || c.contains("Grid") || c.contains("w:tblStyle") && !c.contains("TableNormal") }
                            head.push_str(c);
                        }
                        "w:tr" => {
                            if !started { out.push(Item::TblStart(head.as_str().into(), Rc::new(cols.clone()), border)); started = true }
                            self.row(c, out, depth)?;
                        }
                        _ => if started { out.push(Item::Raw(c.into())) } else { head.push_str(c) }
                    } }
                    if started { out.push(Item::TblEnd) } else { out.push(Item::Raw(raw.into())) }
                }
                "w:sdt" if raw.contains("<w:sdtContent>") => {
                    let i = raw.find("<w:sdtContent>")? + 14; let j = raw.rfind("</w:sdtContent>")?;
                    out.push(Item::Raw(raw[..i].into())); self.blocks(&raw[i..j], out, depth + 1)?; out.push(Item::Raw(raw[j..].into()));
                }
                _ => out.push(Item::Raw(raw.into())),
            }
            p = e;
        }
        Some(())
    }
    fn row(&mut self, raw: &str, out: &mut Vec<Item>, depth: usize) -> Option<()> {
        let mut head = raw[..tag_end(raw, 0)?].to_string(); let mut started = false;
        for c in children(raw) {
            if tag_name(c, 0) == "w:tc" {
                if !started { out.push(Item::Row(head.as_str().into())); started = true }
                let s = tag_end(c, 0)?; let pr = child(c, "w:tcPr");
                let info = CellInfo {
                    span: pr.and_then(|p| child(p, "w:gridSpan")).and_then(|g| attr(g, "w:val")).and_then(|v| v.parse().ok()).unwrap_or(1),
                    vcont: pr.and_then(|p| child(p, "w:vMerge")).map_or(false, |v| attr(v, "w:val").as_deref() != Some("restart")),
                    shade: pr.and_then(|p| child(p, "w:shd")).and_then(|g| attr(g, "w:fill")).and_then(|v| hex(&v)),
                };
                let after = s + pr.map_or(0, |p| { let i = c[s..].find("<w:tcPr").unwrap_or(0); i + p.len() });
                out.push(Item::Cell(c[..after].into(), info));
                self.blocks(&c[after..c.rfind("</w:tc>")?], out, depth + 1)?;
                out.push(Item::CellEnd);
            } else if started { out.push(Item::Raw(c.into())) } else { head.push_str(c) }
        }
        if !started { out.push(Item::Row(head.as_str().into())) }
        out.push(Item::RowEnd); Some(())
    }
    pub fn object(&mut self, raw: &str, kind: Kind, in_run: bool) -> Option<char> {
        if self.objs.len() >= 0xfff0 { return None }
        self.objs.push(Obj { raw: raw.into(), kind, in_run }); char::from_u32(OBJ + self.objs.len() as u32 - 1)
    }
    fn para(&mut self, raw: &str) -> Option<Para> {
        let mut q = Para { open: raw[..tag_end(raw, 0)?].replace("/>", ">"), raw: Some(raw.into()), ..Default::default() };
        let mut field = 0; self.inline(raw, &mut q, 0, &mut field)?; Some(q)
    }
    fn inline(&mut self, raw: &str, q: &mut Para, depth: usize, field: &mut i32) -> Option<()> {
        if depth > 40 { return None }
        for c in children(raw) { match tag_name(c, 0) {
            "w:pPr" => q.ppr = props(Some(c)),
            "w:r" => {
                let f = self.fmt(props(child(c, "w:rPr")));
                for t in children(c) {
                    let push = |q: &mut Para, c: char| q.chars.push(Ch { c, f });
                    match tag_name(t, 0) {
                        "w:rPr" | "w:lastRenderedPageBreak" => {}
                        "w:t" => { let s = tag_end(t, 0)?; if t.as_bytes()[s - 2] != b'/' { for c in unesc(&t[s..t.rfind("</")?]).chars() { if c >= ' ' && obj_of(c).is_none() { push(q, c) } } } }
                        "w:tab" => push(q, '\t'),
                        "w:noBreakHyphen" => push(q, '\u{2011}'),
                        "w:br" if attr(t, "w:type").as_deref() == Some("page") => { let o = self.object(t, Kind::PageBreak, true)?; push(q, o) }
                        "w:br" if attr(t, "w:type").is_none() && attr(t, "w:clear").is_none() || t.starts_with("<w:cr") => push(q, '\n'),
                        n => {
                            let k = if matches!(n, "w:drawing" | "w:pict" | "w:object") || n == "mc:AlternateContent" { image_of(t) } else { Kind::Hidden };
                            let o = self.object(t, k, true)?; push(q, o)
                        }
                    }
                }
            }
            n @ ("w:hyperlink" | "w:ins" | "w:smartTag" | "w:fldSimple" | "w:sdt") => {
                let (s, e) = if n == "w:sdt" { if !c.contains("<w:sdtContent>") { continue } (c.find("<w:sdtContent>")? + 14, c.rfind("</w:sdtContent>")?) } else { let s = tag_end(c, 0)?; if c.as_bytes()[s - 2] == b'/' { continue } (s, c.rfind("</")?) };
                let o = self.object(&c[..s], Kind::Open(n.into()), false)?; q.chars.push(Ch { c: o, f: 0 });
                // wrap the inside so `children` can walk it
                self.inline(&format!("<x>{}</x>", &c[s..e]), q, depth + 1, field)?;
                let o = self.object(&c[e..], Kind::Close(n.into()), false)?; q.chars.push(Ch { c: o, f: 0 });
            }
            _ => { let o = self.object(c, Kind::Hidden, false)?; q.chars.push(Ch { c: o, f: 0 }) }
        } }
        Some(())
    }

    // -------- resolving styles
    fn chain(&self, id: &str) -> Vec<&Style> { let mut v = vec![]; let mut id = id.to_string(); while let Some(s) = self.styles.get(&id) { v.push(s); if v.len() > 20 { break } match &s.based { Some(b) => id = b.clone(), None => break } } v.reverse(); v }
    pub fn para_style(&self, q: &Para) -> Option<String> { get(&q.ppr, "pStyle").and_then(|r| attr(r, "w:val")).or(self.def_style.clone()) }
    /// Everything that applies to a paragraph, plus the base character look for its text.
    pub fn resolve(&self, q: &Para) -> (ParaFmt, Run) {
        let mut p = self.def_p.clone(); let mut r = self.def_r.clone();
        if let Some(id) = self.para_style(q) { for s in self.chain(&id) { p.over(&s.p); r.over(&s.r) } }
        let own = para_of(&q.ppr);
        let num = own.num.or(p.num.map(|(n, l)| (n, p.lvl_only.unwrap_or(l))));
        // Indents from a list level sit between the style and the paragraph's own settings.
        if let Some((n, l)) = num { if let Some(lv) = self.nums.get(&n).and_then(|x| x.1.get(l)) { if lv.left.is_some() { p.left = lv.left } if lv.first.is_some() { p.first = lv.first } } }
        p.over(&own); p.num = num.filter(|n| n.0 != 0); (p, r)
    }
    pub fn run(&self, base: &Run, f: u32) -> Run {
        let mut r = base.clone();
        if let Some(id) = get(&self.fmts[f as usize], "rStyle").and_then(|r| attr(r, "w:val")) { for s in self.chain(&id) { r.over(&s.r) } }
        r.over(&self.fmt_run[f as usize]); r
    }
    pub fn style_name(&self, q: &Para) -> String { self.para_style(q).and_then(|id| self.styles.get(&id).map(|s| s.name.to_lowercase())).unwrap_or("normal".into()) }
    pub fn image(&self, rid: &str) -> Option<&[u8]> {
        let t = self.rels.get(rid)?; let n = if let Some(a) = t.strip_prefix('/') { a.to_string() } else { format!("word/{}", t.trim_start_matches("./")) };
        self.zip.iter().find(|(k, _)| *k == n).map(|(_, v)| v.as_slice())
    }
    /// Id of the style with this name ("heading 1", "title"…), adding it to the file if missing.
    pub fn style_id(&mut self, name: &str) -> Option<String> {
        if name == "normal" { return None }
        if let Some((k, _)) = self.styles.iter().find(|(_, s)| s.name.eq_ignore_ascii_case(name)) { return Some(k.clone()) }
        let t = Doc::blank(); let id = t.styles.iter().find(|(_, s)| s.name.eq_ignore_ascii_case(name))?.0.clone();
        let src = t.part("word/styles.xml")?; let i = src.find(&format!("w:styleId=\"{id}\""))?; let i = src[..i].rfind("<w:style ")?; let e = elem_end(src, i)?;
        let mut piece = src[i..e].to_string();
        piece = match &self.def_style { Some(d) => piece.replace("\"Normal\"", &format!("\"{}\"", esc(d))), None => piece };
        self.ensure("styles", "styles", &format!("<w:styles {W}></w:styles>"));
        let s = self.part("word/styles.xml")?.replace("</w:styles>", &(piece + "</w:styles>")); self.put("word/styles.xml", s); self.load_styles(); Some(id)
    }
    /// Make sure an optional part (styles, numbering) exists and is linked up.
    fn ensure(&mut self, part: &str, ty: &str, body: &str) {
        let path = format!("word/{part}.xml"); if self.part(&path).is_some() { return }
        self.put(&path, format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{body}"));
        if let Some(c) = self.part("[Content_Types].xml") { let c = c.replace("</Types>", &format!("<Override PartName=\"/{path}\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.{ty}+xml\"/></Types>")); self.put("[Content_Types].xml", c) }
        let r = self.part("word/_rels/document.xml.rels").map(|s| s.to_string()).unwrap_or(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#.into());
        self.put("word/_rels/document.xml.rels", r.replace("</Relationships>", &format!("<Relationship Id=\"wisp{ty}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{ty}\" Target=\"{part}.xml\"/></Relationships>")));
    }
    /// A fresh bullet or numbered list; returns its numId.
    pub fn new_list(&mut self, bullet: bool) -> i32 {
        if bullet { if let Some((id, _)) = self.nums.iter().filter(|(_, n)| n.1.first().map_or(false, |l| l.fmt == "bullet")).min_by_key(|x| x.0) { return *id } }
        self.ensure("numbering", "numbering", &format!("<w:numbering {W}></w:numbering>"));
        let x = self.part("word/numbering.xml").unwrap_or("").to_string();
        let top = |pat: &str| x.match_indices(pat).filter_map(|(i, _)| attr(&x[x[..i].rfind('<').unwrap_or(0)..], pat.trim()).and_then(|v| v.parse::<i32>().ok())).max().unwrap_or(0);
        let (a, n) = (top(" w:abstractNumId") + 1, top(" w:numId") + 1);
        let lv: String = (0..9).map(|l| { let (f, t) = if bullet { ("bullet", ["•", "◦", "▪"][l % 3].to_string()) } else { (["decimal", "lowerLetter", "lowerRoman"][l % 3], format!("%{}.", l + 1)) };
            format!(r#"<w:lvl w:ilvl="{l}"><w:start w:val="1"/><w:numFmt w:val="{f}"/><w:lvlText w:val="{t}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="360"/></w:pPr></w:lvl>"#, 720 * (l + 1)) }).collect();
        let an = format!(r#"<w:abstractNum w:abstractNumId="{a}"><w:multiLevelType w:val="hybridMultilevel"/>{lv}</w:abstractNum>"#);
        let nu = format!(r#"<w:num w:numId="{n}"><w:abstractNumId w:val="{a}"/></w:num>"#);
        // Word wants all abstractNum before all num.
        let at = x.find("<w:num ").or(x.find("<w:numIdMacAtCleanup")).or(x.find("</w:numbering>")).unwrap_or(x.len());
        let mut y = format!("{}{}{}", &x[..at], an, &x[at..]);
        let at = y.find("<w:numIdMacAtCleanup").or(y.find("</w:numbering>")).unwrap_or(y.len()); y.insert_str(at, &nu);
        self.put("word/numbering.xml", y); self.load_nums(); n
    }

    // -------- writing
    fn para_xml(&self, q: &Para) -> String {
        if let Some(r) = &q.raw { return r.clone() }
        let mut o = if q.open.is_empty() { "<w:p>".to_string() } else { q.open.clone() };
        if !q.ppr.is_empty() { o.push_str("<w:pPr>"); for (_, r) in &q.ppr { o.push_str(r) } o.push_str("</w:pPr>") }
        // Links and similar wrap text between an Open and a Close marker. If editing removed one
        // half of a pair, drop the other so the XML stays valid.
        let mut keep = vec![true; q.chars.len()]; let mut st: Vec<(usize, &str)> = vec![];
        for (i, c) in q.chars.iter().enumerate() { if let Some(ob) = obj_of(c.c).and_then(|k| self.objs.get(k)) { match &ob.kind {
            Kind::Open(n) => st.push((i, n)),
            Kind::Close(n) => if let Some(p) = st.iter().rposition(|s| s.1 == n) { for s in st.drain(p..).skip(1) { keep[s.0] = false } } else { keep[i] = false },
            _ => {} } } }
        for s in st { keep[s.0] = false }
        let mut run: Option<u32> = None; let mut text = false;
        macro_rules! end_text { () => { if text { o.push_str("</w:t>"); text = false } } }
        macro_rules! end_run { () => { end_text!(); if run.take().is_some() { o.push_str("</w:r>") } } }
        for (i, c) in q.chars.iter().enumerate() {
            if !keep[i] { continue }
            let ob = obj_of(c.c).and_then(|k| self.objs.get(k));
            if let Some(ob) = ob { if !ob.in_run { end_run!(); o.push_str(&ob.raw); continue } }
            if run != Some(c.f) { end_run!(); run = Some(c.f); o.push_str("<w:r>"); let p = &self.fmts[c.f as usize]; if !p.is_empty() { o.push_str("<w:rPr>"); for (_, r) in p { o.push_str(r) } o.push_str("</w:rPr>") } }
            match c.c {
                '\t' => { end_text!(); o.push_str("<w:tab/>") }
                '\n' => { end_text!(); o.push_str("<w:br/>") }
                '\u{2011}' => { end_text!(); o.push_str("<w:noBreakHyphen/>") }
                _ if ob.is_some() => { end_text!(); o.push_str(&ob.unwrap().raw) }
                ch => { if !text { o.push_str("<w:t xml:space=\"preserve\">"); text = true } match ch { '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"), c => o.push(c) } }
            }
        }
        end_run!(); let _ = text;
        o + "</w:p>"
    }
    pub fn save(&self) -> Result<Vec<u8>, String> {
        let mut x = self.prefix.clone(); if x.ends_with("/>") { return Err("Can't save this document.".into()) }
        for i in &self.items { match i { Item::P(p) => x.push_str(&self.para_xml(p)), Item::Raw(r) | Item::TblStart(r, ..) | Item::Row(r) | Item::Cell(r, _) => x.push_str(r), Item::CellEnd => x.push_str("</w:tc>"), Item::RowEnd => x.push_str("</w:tr>"), Item::TblEnd => x.push_str("</w:tbl>") } }
        x.push_str(&self.suffix);
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (n, v) in &self.zip {
            z.start_file(n.as_str(), o).map_err(|e| e.to_string())?;
            z.write_all(if n.eq_ignore_ascii_case("word/document.xml") { x.as_bytes() } else { v }).map_err(|e| e.to_string())?;
        }
        Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
    }
    pub fn text(&self) -> String { self.items.iter().filter_map(|i| if let Item::P(p) = i { Some(p.chars.iter().filter(|c| obj_of(c.c).is_none()).map(|c| c.c).collect::<String>()) } else { None }).collect::<Vec<_>>().join("\n") }
    /// A bordered table of empty cells.
    pub fn table(&self, rows: usize, cols: usize) -> Vec<Item> {
        let w = (self.page[0] - self.page[3] - self.page[5]) / cols as f32; let tw = (w * 20.0) as i32;
        let b: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|s| format!(r#"<w:{s} w:val="single" w:sz="4" w:space="0" w:color="808080"/>"#)).collect();
        let head = format!(r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders>{b}</w:tblBorders></w:tblPr><w:tblGrid>{}</w:tblGrid>"#, format!(r#"<w:gridCol w:w="{tw}"/>"#).repeat(cols));
        let mut v = vec![Item::TblStart(head.as_str().into(), Rc::new(vec![w; cols]), true)];
        for _ in 0..rows { v.push(Item::Row("<w:tr>".into())); for _ in 0..cols {
            v.push(Item::Cell(format!(r#"<w:tc><w:tcPr><w:tcW w:w="{tw}" w:type="dxa"/></w:tcPr>"#).as_str().into(), CellInfo { span: 1, vcont: false, shade: None }));
            v.push(Item::P(Rc::new(Para { ppr: vec![("spacing".into(), r#"<w:spacing w:after="0"/>"#.into())], ..Default::default() }))); v.push(Item::CellEnd) } v.push(Item::RowEnd) }
        v.push(Item::TblEnd); v
    }
}
fn para_of(p: &Props) -> ParaFmt {
    let sp = get(p, "spacing"); let ind = get(p, "ind"); let a = |r: Option<&str>, n: &str| r.and_then(|r| attr(r, n));
    let num = get(p, "numPr"); let nv = |n: &str| num.and_then(|r| child(r, n)).and_then(|c| attr(c, "w:val")).and_then(|v| v.parse::<i32>().ok());
    ParaFmt {
        style: None, jc: a(get(p, "jc"), "w:val").map(|v| match v.as_str() { "center" => 1, "right" | "end" => 2, "both" | "distribute" => 3, _ => 0 }),
        left: pt(a(ind, "w:left").or(a(ind, "w:start"))), right: pt(a(ind, "w:right").or(a(ind, "w:end"))),
        first: pt(a(ind, "w:hanging")).map(|v| -v).or(pt(a(ind, "w:firstLine"))),
        before: pt(a(sp, "w:before")), after: pt(a(sp, "w:after")),
        line: a(sp, "w:line").and_then(|l| l.parse::<f32>().ok()).map(|l| match a(sp, "w:lineRule").as_deref() { Some("exact") => (l / 20.0, 1), Some("atLeast") => (l / 20.0, 2), _ => (l / 240.0, 0) }),
        num: nv("w:numId").map(|n| (n, nv("w:ilvl").unwrap_or(0).clamp(0, 8) as usize)), lvl_only: nv("w:ilvl").map(|l| l.clamp(0, 8) as usize),
        break_before: on(p, "pageBreakBefore"), contextual: on(p, "contextualSpacing"), shade: a(get(p, "shd"), "w:fill").and_then(|f| hex(&f)),
        rule_below: get(p, "pBdr").map(|b| b.contains("<w:bottom")),
    }
}
/// What to show for a drawing: a picture if we can find one, otherwise a labelled box.
fn image_of(t: &str) -> Kind {
    let rid = t.find("r:embed=\"").map(|i| i + 9).or(t.find("<v:imagedata").and_then(|i| t[i..].find("r:id=\"").map(|j| i + j + 6))).map(|i| t[i..].split('"').next().unwrap_or("").to_string());
    let dim = |n: &str| t.find("<wp:extent").and_then(|i| attr(&t[i..], n)).and_then(|v| v.parse::<f32>().ok()).map(|v| v / 12700.0);
    let css = |n: &str| t.find(n).and_then(|i| { let s = &t[i + n.len()..]; let e = s.find(|c: char| !c.is_ascii_digit() && c != '.')?; let v: f32 = s[..e].parse().ok()?; Some(if s[e..].starts_with("in") { v * 72.0 } else { v }) });
    let (w, h) = (dim("cx").or(css("width:")).unwrap_or(120.0), dim("cy").or(css("height:")).unwrap_or(60.0));
    match rid { Some(rid) if !rid.is_empty() => Kind::Image { rid, w, h }, _ if h < 4.0 => Kind::Hidden, _ => Kind::Label("drawing".into()) }
}
