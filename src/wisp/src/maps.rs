//! The offline map of South Wales (bug-out mode): Ordnance Survey open data built by src/maps/build-maps.py into
//! maps.bin (tile levels plus heights) and names.tsv, kept in /usb/wisp/maps. Drag to move, scroll or + and - to
//! zoom, type a place, a grid reference or a GPS position to go there. Shows the grid reference, GPS position and
//! height under the pointer. Contains OS data © Crown copyright and database right, Open Government Licence.
use crate::{gfx::*, ui::*};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub fn dir() -> PathBuf { crate::files::home().join("wisp/maps") }
pub fn have() -> bool { dir().join("maps.bin").exists() }
pub static STATE: Mutex<(bool, String)> = Mutex::new((false, String::new()));

/// Downloads maps.bin and names.tsv from the "maps" release, checked against maps.txt.
pub fn get() { { let mut s = STATE.lock().unwrap(); if s.0 { return } *s = (true, "Starting…".into()) } std::thread::spawn(|| { let r = (|| -> Result<(), String> {
    let base = crate::update::base_for("maps")?; let l = crate::web::net::get(&format!("{base}/maps.txt"), None, None, "text/plain", 1 << 14)?; if l.status != 200 { return Err("The maps haven't been published at your update address yet.".into()) }
    let t = String::from_utf8_lossy(&l.body).into_owned(); let d = dir(); std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    for n in ["names.tsv", "maps.bin"] { let h = t.lines().find(|x| x.ends_with(n) && x.len() > 64).map(|x| x[..64].to_string()).ok_or("The maps list is incomplete.")?; let sz = t.lines().find_map(|x| x.strip_suffix(n).and_then(|s| s.trim().parse::<u64>().ok())).ok_or("The maps list is incomplete.")?;
        if crate::update::hash(&d.join(n)).as_deref() == Some(&h) { continue } let part = d.join(format!("{n}.part"));
        crate::update::fetch_resume(&format!("{base}/{n}"), &part, sz, &h, &|have| { STATE.lock().unwrap().1 = format!("Getting the map: {} of {} MB", have >> 20, sz >> 20); crate::ui::wake() })?; std::fs::rename(&part, d.join(n)).map_err(|e| e.to_string())?; } Ok(()) })();
    *STATE.lock().unwrap() = (false, match r { Ok(()) => "Ready: open Map of South Wales in Apps.".into(), Err(e) => e }); crate::ui::wake() }); }
pub fn remove() { for n in ["maps.bin", "names.tsv"] { let _ = std::fs::remove_file(dir().join(n)); } *STATE.lock().unwrap() = (false, "Removed.".into()) }

/// The height at a grid position from the map's height grid, without loading the whole map (for text mode).
pub fn height_at(e: f64, n: f64) -> Option<i16> { let mut f = std::fs::File::open(dir().join("maps.bin")).ok()?; f.seek(SeekFrom::End(-8)).ok()?; let mut b = [0u8; 8]; f.read_exact(&mut b).ok()?; f.seek(SeekFrom::Start(u64::from_le_bytes(b))).ok()?;
    let mut hh = [0u8; 36]; f.read_exact(&mut hh).ok()?; if &hh[..4] != b"HGT1" { return None } let (w, h, e0, nt, cell) = (u32_(&hh, 4) as u64, u32_(&hh, 8) as u64, f64_(&hh, 12), f64_(&hh, 20), f64_(&hh, 28)); let (x, y) = ((e - e0) / cell, (nt - n) / cell);
    if x < 0.0 || y < 0.0 || x as u64 >= w || y as u64 >= h { return None } f.seek(SeekFrom::Current(((y as u64 * w + x as u64) * 2) as i64)).ok()?; let mut v = [0u8; 2]; f.read_exact(&mut v).ok()?; Some(i16::from_le_bytes(v)) }
struct Level { cols: u32, rows: u32, mpp: f64, offs: Vec<u64> }
struct File { f: std::fs::File, lv: Vec<Level>, e0: f64, n1: f64, tile: u32, h: Option<(usize, usize, f64, f64, f64, Vec<i16>)> }
fn u32_(b: &[u8], p: usize) -> u32 { u32::from_le_bytes(b[p..p + 4].try_into().unwrap()) } fn f64_(b: &[u8], p: usize) -> f64 { f64::from_le_bytes(b[p..p + 8].try_into().unwrap()) } fn u64_(b: &[u8], p: usize) -> u64 { u64::from_le_bytes(b[p..p + 8].try_into().unwrap()) }
fn open() -> Option<File> { let mut f = std::fs::File::open(dir().join("maps.bin")).ok()?; let mut h = [0u8; 32]; f.read_exact(&mut h).ok()?; if &h[..8] != b"WISPMAP1" { return None }
    let (n, tile, e0, n1) = (u32_(&h, 8), u32_(&h, 12), f64_(&h, 16), f64_(&h, 24)); let mut lv = vec![];
    for _ in 0..n { let mut a = [0u8; 16]; f.read_exact(&mut a).ok()?; let (cols, rows, mpp) = (u32_(&a, 0), u32_(&a, 4), f64_(&a, 8)); let k = (cols * rows + 1) as usize; let mut o = vec![0u8; k * 8]; f.read_exact(&mut o).ok()?; lv.push(Level { cols, rows, mpp, offs: (0..k).map(|i| u64_(&o, i * 8)).collect() }) }
    let end = f.seek(SeekFrom::End(-8)).ok()?; let mut b = [0u8; 8]; f.read_exact(&mut b).ok()?; let hs = u64::from_le_bytes(b); let mut hgt = None;
    if hs < end && f.seek(SeekFrom::Start(hs)).is_ok() { let mut hh = [0u8; 36]; if f.read_exact(&mut hh).is_ok() && &hh[..4] == b"HGT1" { let (w, hgh) = (u32_(&hh, 4) as usize, u32_(&hh, 8) as usize); let mut d = vec![0u8; w * hgh * 2]; if f.read_exact(&mut d).is_ok() { hgt = Some((w, hgh, f64_(&hh, 12), f64_(&hh, 20), f64_(&hh, 28), d.chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())) } } }
    Some(File { f, lv, e0, n1, tile, h: hgt }) }

#[derive(Clone, Copy, PartialEq)] enum Act { Find, Pick(usize), Get }
pub struct Map { file: Option<File>, names: Vec<(String, String, f64, f64)>, e: f64, n: f64, mpp: f64, cache: HashMap<(usize, u32, u32, i32), Arc<Image>>, order: Vec<(usize, u32, u32, i32)>, q: Field, focus: bool, hits: Hits<Act>, found: Vec<usize>, drag: Option<(i32, i32, f64, f64)>, under: Option<(f64, f64)>, msg: String }
impl Map { pub fn new() -> Map { let names = std::fs::read_to_string(dir().join("names.tsv")).unwrap_or_default().lines().filter_map(|l| { let p: Vec<&str> = l.split('\t').collect(); Some((p.first()?.to_string(), p.get(1)?.to_string(), p.get(2)?.parse().ok()?, p.get(3)?.parse().ok()?)) }).collect();
    Map { file: open(), names, e: 318000.0, n: 176500.0, mpp: 10.0, cache: HashMap::new(), order: vec![], q: Field::new(""), focus: false, hits: Hits::default(), found: vec![], drag: None, under: None, msg: String::new() } }
    fn height(&self, e: f64, n: f64) -> Option<i16> { let (w, h, e0, nt, cell, d) = self.file.as_ref()?.h.as_ref()?; let (x, y) = ((e - e0) / cell, (nt - n) / cell); if x < 0.0 || y < 0.0 || x as usize >= *w || y as usize >= *h { return None } Some(d[y as usize * w + x as usize]) }
    fn tile(&mut self, lv: usize, c: u32, r: u32, px: i32) -> Option<Arc<Image>> { let k = (lv, c, r, px); if let Some(i) = self.cache.get(&k) { return Some(i.clone()) }
        let f = self.file.as_mut()?; let l = &f.lv[lv]; let i = (r * l.cols + c) as usize; let (a, b) = (l.offs[i], l.offs[i + 1]); if b <= a { return None }
        let mut buf = vec![0u8; (b - a) as usize]; f.f.seek(SeekFrom::Start(a)).ok()?; f.f.read_exact(&mut buf).ok()?; let im = Image::decode(&buf)?; let im = Arc::new(if px as usize == im.w { im } else { im.scaled(px.max(1) as usize, px.max(1) as usize) });
        self.cache.insert(k, im.clone()); self.order.push(k); if self.order.len() > 160 { let old = self.order.remove(0); self.cache.remove(&old); } Some(im) }
    fn go(&mut self, q: &str) { let q = q.trim(); if q.is_empty() { return }
        if let Some((e, n)) = crate::bugout::parse_ref(q) { self.e = e; self.n = n; self.mpp = self.mpp.min(5.0); self.msg = String::new(); return }
        let nums: Vec<f64> = q.replace(',', " ").split_whitespace().filter_map(|w| w.parse().ok()).collect(); if nums.len() == 2 && nums[0].abs() <= 90.0 { let (e, n) = crate::bugout::to_grid(nums[0], nums[1]); self.e = e; self.n = n; self.mpp = self.mpp.min(5.0); return }
        let l = q.to_lowercase(); let mut f: Vec<usize> = (0..self.names.len()).filter(|&i| self.names[i].0.to_lowercase().starts_with(&l)).collect(); if f.is_empty() { f = (0..self.names.len()).filter(|&i| self.names[i].0.to_lowercase().contains(&l)).collect() }
        let rank = |k: &str| match k { "City" => 0, "Town" => 1, "Village" => 2, "Hamlet" => 3, "Hill Or Mountain" => 4, _ => 5 }; f.sort_by_key(|&i| (rank(&self.names[i].1), self.names[i].0.len())); f.truncate(6);
        if let Some(&i) = f.first() { self.e = self.names[i].2; self.n = self.names[i].3; self.mpp = self.mpp.min(5.0); self.msg = String::new() } else { self.msg = format!("Nothing called \u{201c}{q}\u{201d} on this map.") } self.found = f; }
}
impl App for Map {
    fn title(&self) -> String { "Map of South Wales".into() }
    fn icon(&self) -> Icon { Icon::Web }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) { self.hits.clear(); c.fill(a, col::paper());
        if self.file.is_none() { let (busy, line) = STATE.lock().unwrap().clone(); let x = a.x + s(30); let mut y = a.y + s(50);
            c.text(x as f32, y as f32, "The offline map of South Wales isn't on this stick yet.", ui(18.0).b(), col::ink()); y += s(30);
            c.text(x as f32, y as f32, "Ordnance Survey maps with hills shaded, rivers, paths and place names, and heights. About 250 MB, downloaded once.", ui(14.0), col::soft()); y += s(30);
            if !busy { let b = Rect::new(x, y, s(220), s(38)); button(c, cx, b, "Download it now", true); self.hits.add(b, Act::Get); y += s(50) } if !line.is_empty() { c.text(x as f32, y as f32 + sf(14.0), &line, ui(14.0), col::ink()); }
            if have() && !busy { self.file = open() } return }
        let o = c.push_clip(a); let bar = s(56); let m = Rect::new(a.x, a.y + bar, a.w, a.h - bar - s(30));
        // the level whose pixels are just finer than the screen's, drawn scaled down
        let f = self.file.as_ref().unwrap(); let (tile, e0, n1) = (f.tile as f64, f.e0, f.n1); let lv = (0..f.lv.len()).rev().find(|&i| f.lv[i].mpp <= self.mpp * 1.001).unwrap_or(0); let (cols, rows, lmpp) = (f.lv[lv].cols, f.lv[lv].rows, f.lv[lv].mpp);
        let span = tile * lmpp; let px = (span / self.mpp).ceil() as i32; let left = self.e - m.w as f64 / 2.0 * self.mpp; let top = self.n + m.h as f64 / 2.0 * self.mpp;
        let c0 = ((left - e0) / span).floor().max(0.0) as u32; let r0 = ((n1 - top) / span).floor().max(0.0) as u32; let c1 = (((left + m.w as f64 * self.mpp - e0) / span).ceil() as i64).clamp(0, cols as i64) as u32; let r1 = (((n1 - (top - m.h as f64 * self.mpp)) / span).ceil() as i64).clamp(0, rows as i64) as u32;
        let cm = c.push_clip(m); c.fill(m, 0xffe8eef0);
        for r in r0..r1 { for cc in c0..c1 { let x = m.x + ((e0 + cc as f64 * span - left) / self.mpp).floor() as i32; let y = m.y + ((top - (n1 - r as f64 * span)) / self.mpp).floor() as i32; if let Some(im) = self.tile(lv, cc, r, px) { c.blit(&im, x, y) } } }
        let (mx, my) = (m.x + m.w / 2, m.y + m.h / 2); c.line((mx - s(10)) as f32, my as f32, (mx + s(10)) as f32, my as f32, sf(1.5), 0xffc0392b); c.line(mx as f32, (my - s(10)) as f32, mx as f32, (my + s(10)) as f32, sf(1.5), 0xffc0392b);
        // scale bar
        let want = self.mpp * s(120) as f64; let step = [10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0, 50000.0].into_iter().rev().find(|&v| v <= want).unwrap_or(10.0); let w = (step / self.mpp) as i32; let sx = m.x + s(16); let sy = m.y + m.h - s(18);
        c.fill(Rect::new(sx - s(6), sy - s(20), w + s(12), s(28)), 0xccffffff); c.fill(Rect::new(sx, sy, w, s(3)), col::ink()); c.text(sx as f32, (sy - s(6)) as f32, &if step >= 1000.0 { format!("{} km", step / 1000.0) } else { format!("{step} m") }, ui(12.0), col::ink());
        c.clip = cm;
        // search bar
        let fr = Rect::new(a.x + s(12), a.y + s(9), (a.w - s(24)).min(s(520)), s(38)); c.boxed(fr, s(8), s(1), if self.focus { col::acc() } else { col::line() }, col::paper()); self.q.draw(c, Rect::new(fr.x + s(12), fr.y, fr.w - s(24), fr.h), ui(15.0), self.focus, "A place, a grid reference (ST 180 766) or GPS (51.48 -3.18)", cx.blink); self.hits.add(fr, Act::Find);
        if self.focus && !self.found.is_empty() { let mut y = fr.y + fr.h + s(4); for (k, &i) in self.found.clone().iter().enumerate() { let r = Rect::new(fr.x, y, fr.w, s(32)); c.fill(r, col::panel()); let (nm, kind, _, _) = &self.names[i]; c.text_fit((r.x + s(12)) as f32, (r.y + s(21)) as f32, &format!("{nm}  ·  {kind}"), ui(14.0), col::ink(), (r.w - s(24)) as f32); self.hits.add(r, Act::Pick(k)); y += s(32) } }
        if !self.msg.is_empty() { c.text((fr.x + fr.w + s(14)) as f32, (fr.y + s(25)) as f32, &self.msg, ui(13.0), col::bad()); }
        // what's under the pointer (or the middle)
        let (pe, pn) = self.under.unwrap_or((self.e, self.n)); let (lat, lon) = crate::bugout::from_grid(pe, pn); let gr = crate::bugout::grid_ref(pe, pn).unwrap_or_default();
        let info = format!("{gr}    {lat:.5}, {lon:.5}{}    Contains OS data © Crown copyright and database right", self.height(pe, pn).map(|h| format!("    height {h} m")).unwrap_or_default());
        let ib = Rect::new(a.x, a.y + a.h - s(30), a.w, s(30)); c.fill(ib, col::panel()); c.text_fit((ib.x + s(12)) as f32, (ib.y + s(20)) as f32, &info, ui(13.0), col::ink(), (ib.w - s(24)) as f32);
        c.clip = o; }
    fn event(&mut self, e: Event, a: Rect, cx: &mut Cx) -> bool { let bar = s(56); let m = Rect::new(a.x, a.y + bar, a.w, a.h - bar - s(30));
        let at = |x: i32, y: i32, me: &Map| (me.e + (x - (m.x + m.w / 2)) as f64 * me.mpp, me.n - (y - (m.y + m.h / 2)) as f64 * me.mpp);
        let zoom = |me: &mut Map, f: f64, x: i32, y: i32| { let (pe, pn) = at(x, y, me); let nm = (me.mpp * f).clamp(1.25, 640.0); me.e = pe - (x - (m.x + m.w / 2)) as f64 * nm; me.n = pn + (y - (m.y + m.h / 2)) as f64 * nm; me.mpp = nm; };
        match e {
            Event::Down { x, y, .. } => { let h = self.hits.at(x, y); match h { Some(Act::Get) => { get(); return true } Some(Act::Find) => { self.focus = true; return true } Some(Act::Pick(k)) => { if let Some(&i) = self.found.get(k) { self.e = self.names[i].2; self.n = self.names[i].3; self.mpp = self.mpp.min(5.0); self.focus = false } return true } None => {} }
                self.focus = false; if m.has(x, y) { self.drag = Some((x, y, self.e, self.n)) } true }
            Event::Move { x, y, drag } => { if let (true, Some((dx, dy, ee, nn))) = (drag, self.drag) { self.e = ee - (x - dx) as f64 * self.mpp; self.n = nn + (y - dy) as f64 * self.mpp } if m.has(x, y) { self.under = Some(at(x, y, self)) } else { self.under = None } true }
            Event::Up { .. } => { self.drag = None; false }
            Event::Wheel { x, y, dy } => { if m.has(x, y) { zoom(self, if dy > 0 { 1.0 / 1.25 } else { 1.25 }, x, y) } true }
            Event::Key(k) if self.focus => { if k.code == key::ENTER { let q = self.q.text(); self.go(&q); return true } if k.code == key::ESC { self.focus = false; return true } let r = self.q.key(k, cx); let q = self.q.text(); if q.trim().len() > 1 && crate::bugout::parse_ref(&q).is_none() { let l = q.trim().to_lowercase(); let mut f: Vec<usize> = (0..self.names.len()).filter(|&i| self.names[i].0.to_lowercase().starts_with(&l)).collect(); f.sort_by_key(|&i| self.names[i].0.len()); f.truncate(6); self.found = f } else { self.found.clear() } r }
            Event::Key(k) => { let step = 120.0 * self.mpp; match k.code { key::LEFT => self.e -= step, key::RIGHT => self.e += step, key::UP => self.n += step, key::DOWN => self.n -= step, _ => match k.ch { Some('+') | Some('=') => zoom(self, 1.0 / 1.25, m.x + m.w / 2, m.y + m.h / 2), Some('-') | Some('_') => zoom(self, 1.25, m.x + m.w / 2, m.y + m.h / 2), Some('/') => self.focus = true, _ => return false } } true }
            Event::Tick => STATE.lock().unwrap().0,
            _ => false } }
}
