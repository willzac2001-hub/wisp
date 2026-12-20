//! "Files": browse Documents on the Wisp stick and any other USB sticks plugged in.
use crate::gfx::*;
use crate::ui::*;
use std::path::{Path, PathBuf};

pub struct Place { pub name: String, pub path: PathBuf }
/// Folder where everything lasting is kept (the USB stick's own partition).
pub fn home() -> PathBuf { std::env::var_os("WISP_HOME").map(PathBuf::from).unwrap_or("/usb".into()) }
pub fn places() -> Vec<Place> {
    let d = home().join("Documents"); let _ = std::fs::create_dir_all(&d); let _ = std::fs::create_dir_all(crate::apps::dir());
    let mut v = vec![Place { name: "Documents".into(), path: d }, Place { name: "Apps".into(), path: crate::apps::dir() }];
    let media = std::env::var_os("WISP_MEDIA").map(PathBuf::from).unwrap_or("/media".into());
    if let Ok(r) = std::fs::read_dir(media) { let mut o: Vec<_> = r.flatten().map(|e| Place { name: e.file_name().to_string_lossy().into(), path: e.path() }).collect(); o.sort_by(|a, b| a.name.cmp(&b.name)); v.extend(o) }
    v
}
/// Places that make sense for saving documents.
pub fn stores() -> Vec<Place> { places().into_iter().filter(|p| p.path != crate::apps::dir()).collect() }
/// A short, friendly name for the drive Wisp keeps everything on: "Kingston SSD", "SanDisk stick".
pub fn drive() -> &'static str { static N: std::sync::OnceLock<String> = std::sync::OnceLock::new(); N.get_or_init(|| {
    let rd = |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default().trim().to_string(); let part = rd("/run/stick".into()); let d = std::fs::canonicalize(format!("/sys/class/block/{part}")).ok().and_then(|p| p.parent().map(|p| p.to_path_buf())); let Some(d) = d.filter(|d| !part.is_empty() && d.join("queue").exists()) else { return "storage".into() };
    drive_name(&format!("{} {}", rd(d.join("device/vendor")), rd(d.join("device/model"))), if !crate::host::inside() { "stick" } else if rd(d.join("queue/rotational")) == "1" { "drive" } else { "SSD" }) }) }
fn drive_name(model: &str, kind: &str) -> String {
    let w = model.split_whitespace().find(|w| w.len() > 1 && w.chars().all(|c| c.is_ascii_alphabetic()) && !["USB", "ATA", "GENERAL", "GENERIC", "FLASH", "DISK", "UDISK", "NVME", "SSD", "MASS", "STORAGE", "DEVICE", "DRIVE"].contains(&w.to_uppercase().as_str()));
    match w { Some(w) if w.len() > 3 && w.chars().all(|c| c.is_ascii_uppercase()) => format!("{}{} {kind}", &w[..1], w[1..].to_lowercase()), Some(w) => format!("{w} {kind}"), None => if kind == "stick" { "USB stick".into() } else { format!("internal {kind}") } }
}
/// How full it is, in bytes: (free, all of it).
pub fn space() -> (u64, u64) { if crate::safe::open_now() { let (a, all) = room(Path::new("/safe")); return (a.min(room(Path::new("/data")).0), all) } room(&home()) }
fn room(p: &Path) -> (u64, u64) { let mut s: libc::statvfs = unsafe { std::mem::zeroed() }; let p = std::ffi::CString::new(p.to_string_lossy().as_bytes()).unwrap(); if unsafe { libc::statvfs(p.as_ptr(), &mut s) } == 0 { (s.f_bavail as u64 * s.f_frsize as u64, s.f_blocks as u64 * s.f_frsize as u64) } else { (0, 0) } }
/// True while Wisp's own stick is unplugged (src/system/sticks keeps track).
pub fn away() -> bool { crate::safe::shut() || std::path::Path::new(if std::env::var_os("WISP_HOME").is_some() { "/tmp/wisp-stick.gone" } else { "/run/stick.gone" }).exists() }
/// Write a file so that a power cut can't leave it half written: write beside it, flush, then swap in.
pub fn write_safe(p: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let nice = |e: std::io::Error| match e.raw_os_error() { Some(libc::ENOSPC) => "the drive is full".to_string(), Some(libc::EROFS) => "the drive is read-only".to_string(), _ => e.to_string() };
    if away() && p.starts_with(home()) { return Err("the Wisp stick is unplugged. Plug it back in, then try again".into()) }
    let dir = p.parent().ok_or("bad path")?; std::fs::create_dir_all(dir).map_err(nice)?;
    let tmp = dir.join(format!("~saving-{}.tmp", std::process::id()));
    let r = (|| { let mut f = std::fs::File::create(&tmp)?; f.write_all(data)?; f.sync_all()?; drop(f); std::fs::rename(&tmp, p)?; if let Ok(d) = std::fs::File::open(dir) { let _ = d.sync_all(); } Ok(()) })();
    if r.is_err() { let _ = std::fs::remove_file(&tmp); } r.map_err(nice)
}
/// Pick "name 2.ext", "name 3.ext"… if the name is taken.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name); if !p.exists() { return p } let (a, b) = match name.rfind('.') { Some(i) if i > 0 => name.split_at(i), _ => (name, "") };
    (2..).map(|i| dir.join(format!("{a} {i}{b}"))).find(|p| !p.exists()).unwrap()
}
/// A folder another window wants shown.
pub static GO: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
/// A copy that's running: what to say, how far it's got, and whether to stop.
pub struct Job { pub line: String, pub done: f32, pub busy: bool }
pub static JOB: std::sync::Mutex<Job> = std::sync::Mutex::new(Job { line: String::new(), done: 0.0, busy: false }); static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Copy a file or a whole folder in the background. Anything that can't be read is skipped and counted, not fatal: it may be coming off a dying drive.
pub fn copy_to(from: PathBuf, dir: PathBuf, place: String) {
    { let mut j = JOB.lock().unwrap(); if j.busy { return } *j = Job { line: "Counting files…".into(), done: 0.0, busy: true } } STOP.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || { let line = match copy_all(&from, &dir, &|l, d| { { let mut j = JOB.lock().unwrap(); if j.line == l { return } j.line = l; j.done = d } crate::ui::wake() }, &|| STOP.load(std::sync::atomic::Ordering::Relaxed)) { Ok((n, bad)) => format!("Copied {n} {} to {place}.{}", if n == 1 { "file" } else { "files" }, if bad > 0 { format!(" {bad} couldn't be read and were skipped.") } else { String::new() }), Err(e) => format!("Copying stopped: {e}.") }; unsafe { libc::sync() } *JOB.lock().unwrap() = Job { line, done: 1.0, busy: false }; crate::ui::wake() });
}
/// A name that USB sticks and Windows accept too.
fn plain_name(n: &str) -> String { let t: String = n.chars().map(|c| if c < ' ' || "\\:*?\"<>|".contains(c) { '_' } else { c }).collect(); let u = t.trim_end_matches(['.', ' ']); if u.is_empty() { "_".into() } else { u.into() } }
fn copy_all(from: &Path, dir: &Path, say: &dyn Fn(String, f32), stop: &dyn Fn() -> bool) -> Result<(u32, u32), String> {
    if away() && dir.starts_with(home()) { return Err("the Wisp stick is unplugged".into()) } if dir.starts_with(from) { return Err("a folder can't be copied into itself".into()) } let name = from.file_name().ok_or("bad name")?.to_string_lossy().to_string(); let top = free_name(dir, &plain_name(&name)); let link = |p: &Path| std::fs::symlink_metadata(p).map_or(true, |m| m.file_type().is_symlink());
    let mut v: Vec<(PathBuf, PathBuf, u64)> = vec![]; let mut dirs = vec![]; let mut st = vec![(from.to_path_buf(), top.clone())]; while let Some((a, b)) = st.pop() { if stop() { return Err("you stopped it".into()) } if link(&a) { continue } let Ok(m) = a.metadata() else { v.push((a, b, 0)); continue }; if m.is_dir() { for e in std::fs::read_dir(&a).into_iter().flatten().flatten() { st.push((e.path(), b.join(plain_name(&e.file_name().to_string_lossy())))) } dirs.push(b) } else if m.is_file() { v.push((a, b, m.len())) } }
    let all = v.iter().map(|x| x.2).sum::<u64>().max(1); if room(dir).0 < all { return Err(format!("there isn't enough room there. It needs {}", crate::rescue::size(all))) } let io = |e: &std::io::Error| match e.raw_os_error() { Some(libc::ENOSPC) => Some("there isn't enough room there".to_string()), Some(libc::EROFS) => Some("that drive can't be written to".into()), Some(libc::ENODEV | libc::ENXIO) => Some("the drive was unplugged".into()), _ => None };
    for d in &dirs { std::fs::create_dir_all(d).map_err(|e| io(&e).unwrap_or(e.to_string()))? } v.sort(); let (mut have, mut n, mut bad) = (0u64, 0, 0);
    for (a, b, len) in v { let start = have; let part = b.with_file_name(format!("~saving-{n}.tmp")); let r = (|| -> Result<bool, String> { let Ok(mut i) = std::fs::File::open(&a) else { return Ok(false) }; let mut o = std::fs::File::create(&part).map_err(|e| io(&e).unwrap_or(e.to_string()))?; let mut buf = vec![0u8; 1 << 20]; use std::io::{Read, Write};
            loop { if stop() { return Err("you stopped it".into()) } let k = match i.read(&mut buf) { Ok(0) => break, Ok(k) => k, Err(_) => return Ok(false) }; if let Err(e) = o.write_all(&buf[..k]) { if e.raw_os_error() == Some(libc::EFBIG) { return Ok(false) } return Err(io(&e).unwrap_or(e.to_string())) } have += k as u64; say(format!("Copying {} of {}", crate::rescue::size(have), crate::rescue::size(all)), have as f32 / all as f32) }
            if let Ok(t) = a.metadata().and_then(|m| m.modified()) { let _ = o.set_modified(t); } drop(o); std::fs::rename(&part, &b).map_err(|e| e.to_string())?; Ok(true) })();
        match r { Ok(true) => n += 1, Ok(false) => { let _ = std::fs::remove_file(&part); bad += 1; have = start + len } Err(e) => { let _ = std::fs::remove_file(&part); return Err(e) } } } Ok((n, bad))
}
pub struct Entry { pub name: String, pub path: PathBuf, pub dir: bool, pub size: u64, pub time: i64 }
pub fn list(d: &Path) -> Vec<Entry> {
    let mut v: Vec<Entry> = std::fs::read_dir(d).map(|r| r.flatten().filter_map(|e| { let name = e.file_name().to_string_lossy().to_string(); if name.starts_with('.') || name.starts_with('~') || name == "System Volume Information" { return None } let m = e.metadata().ok()?; use std::os::unix::fs::MetadataExt; Some(Entry { name, path: e.path(), dir: m.is_dir(), size: m.len(), time: m.mtime() }) }).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))); v
}
pub fn kind(n: &str) -> Icon { match n.rsplit('.').next().unwrap_or("").to_lowercase().as_str() { "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" => Icon::Image, "html" | "htm" => Icon::Web, _ => Icon::Doc } }
pub fn human(n: u64) -> String { if n < 1024 { format!("{n} B") } else if n < 1 << 20 { format!("{} KB", n >> 10) } else { format!("{:.1} MB", n as f64 / 1048576.0) } }

#[derive(Clone, Copy, PartialEq)]
enum Act { Zip, Send, Place(usize), Row(usize), AddApp, Up, NewFolder, Open, Rename, Copy, Delete, Yes, No, Cover, Field, To(usize), Stop, Hide }
enum Ask { None, To, Delete, Name(Field, bool) }
pub struct Files { dir: PathBuf, root: usize, rows: Vec<Entry>, sel: Option<usize>, scroll: i32, hits: Hits<Act>, ask: Ask, seen: usize }
impl Files {
    pub fn new() -> Files { let mut f = Files { dir: places()[0].path.clone(), root: 0, rows: vec![], sel: None, scroll: 0, hits: Hits::default(), ask: Ask::None, seen: 0 }; f.load(); f }
    fn load(&mut self) { self.rows = list(&self.dir); if self.sel.map_or(false, |s| s >= self.rows.len()) { self.sel = None } }
    fn go(&mut self, d: PathBuf) { self.dir = d; self.sel = None; self.scroll = 0; self.load() }
    fn unzip(&mut self, z: &std::path::Path, cx: &mut Cx) { match crate::zips::extract(z) { Ok(to) => { cx.toast(format!("Unzipped into {}", to.file_name().unwrap_or_default().to_string_lossy())); self.go(to) } Err(e) => cx.toast(format!("Couldn't unzip it: {e}")) } }
    fn open(&mut self, cx: &mut Cx) { if let Some(z) = self.sel.and_then(|i| self.rows.get(i)).map(|e| e.path.clone()).filter(|p| self.dir != crate::apps::dir() && crate::zips::can_open(p)) { self.unzip(&z, cx); return } if let Some(e) = self.sel.and_then(|i| self.rows.get(i)) { if self.dir == crate::apps::dir() { if let Some(c) = crate::apps::launch(&e.path) { cx.cmds.push(c); return } } if e.dir { let p = e.path.clone(); self.go(p) } else { cx.cmds.push(Cmd::File(e.path.clone())) } } }
    /// Where something in this place could be copied: everywhere else that can be written to.
    fn others<'a>(&self, pl: &'a [Place]) -> Vec<&'a Place> { let m = std::fs::read_to_string("/proc/mounts").unwrap_or_default(); let fixed = |p: &Path| m.lines().any(|l| { let mut f = l.split(' '); f.nth(1).map(|x| x.replace("\\040", " ")) == Some(p.to_string_lossy().into()) && f.nth(1).map_or(false, |o| o.split(',').any(|o| o == "ro")) }); pl.iter().enumerate().filter(|(i, p)| *i != self.root && *i != 1 && !fixed(&p.path)).map(|x| x.1).collect() }
    fn act(&mut self, a: Act, cx: &mut Cx) {
        let pl = places(); let sel = self.sel.and_then(|i| self.rows.get(i)).map(|e| (e.name.clone(), e.path.clone(), e.dir));
        match a {
            Act::Place(i) => if let Some(p) = pl.get(i) { self.root = i; self.go(p.path.clone()) },
            Act::Up => if pl.get(self.root).map_or(false, |p| p.path != self.dir) { let p = self.dir.parent().unwrap().to_path_buf(); self.go(p) },
            Act::Open => self.open(cx), Act::NewFolder => { let mut f = Field::new("New folder"); f.all(); self.ask = Ask::Name(f, true) }
            Act::AddApp => if let Some(s) = sel { match crate::apps::add(&s.1) { Ok(a) => cx.toast(format!("{} is now in Apps and on the home screen", a.name)), Err(e) => cx.toast(format!("Couldn't add that: {e}")) } },
            Act::Rename => if let Some(s) = sel { let mut f = Field::new(&s.0); f.sel = 0; f.cur = s.0.rfind('.').filter(|_| !s.2).map_or(f.t.len(), |i| s.0[..i].chars().count()); self.ask = Ask::Name(f, false) },
            Act::Delete => if sel.is_some() { self.ask = Ask::Delete },
            Act::Copy => if let Some(s) = sel {
                let to = self.others(&pl); if JOB.lock().unwrap().busy { cx.toast("Wait for the copy that's running to finish") } else if to.is_empty() { cx.toast("Plug in another USB stick to copy to") } else if to.len() == 1 { copy_to(s.1, to[0].path.clone(), to[0].name.clone()) } else { self.ask = Ask::To }
            },
            Act::To(i) => { self.ask = Ask::None; if let (Some(s), Some(t)) = (sel, self.others(&pl).get(i)) { copy_to(s.1, t.path.clone(), t.name.clone()) } } Act::Stop => STOP.store(true, std::sync::atomic::Ordering::Relaxed), Act::Hide => JOB.lock().unwrap().line.clear(),
            Act::Send => if let Some(s) = sel.filter(|s| !s.2) { cx.cmds.push(Cmd::Share(Some(s.1))) },
            Act::Zip => if let Some(s) = sel { if crate::zips::can_open(&s.1) { self.unzip(&s.1, cx) } else { match crate::zips::make(&s.1) { Ok(z) => { self.load(); cx.toast(format!("Made {}", z.file_name().unwrap_or_default().to_string_lossy())) } Err(e) => cx.toast(format!("Couldn't make the zip: {e}")) } } },
            Act::No => self.ask = Ask::None,
            Act::Yes => {
                match std::mem::replace(&mut self.ask, Ask::None) {
                    Ask::Delete => if let Some(s) = sel { let r = if s.2 && self.dir == crate::apps::dir() { std::fs::remove_dir_all(&s.1) } else if s.2 { std::fs::remove_dir(&s.1) } else { std::fs::remove_file(&s.1) }; match r { Ok(()) => self.sel = None, Err(_) if s.2 => cx.toast("Empty the folder first"), Err(e) => cx.toast(format!("Couldn't delete: {e}")) } },
                    Ask::Name(f, new) => { let n: String = f.text().trim().chars().filter(|c| !"/\\:*?\"<>|".contains(*c)).collect(); if !n.is_empty() && !n.starts_with('.') { let p = self.dir.join(&n); if p.exists() { cx.toast("That name is already used") } else { let r = if new { std::fs::create_dir(&p) } else if let Some(s) = sel { std::fs::rename(&s.1, &p) } else { Ok(()) }; if let Err(e) = r { cx.toast(format!("Couldn't do that: {e}")) } } } }
                    Ask::None | Ask::To => {}
                } unsafe { libc::sync() } self.load();
            }
            Act::Row(_) | Act::Cover | Act::Field => {}
        }
    }
}
impl App for Files {
    fn title(&self) -> String { "Files".into() }
    fn icon(&self) -> Icon { Icon::Folder }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        let pl = places(); if let Some(g) = GO.lock().unwrap().take() { if let Some(i) = pl.iter().position(|p| p.path == g) { self.root = i; self.go(g) } } if self.root >= pl.len() || !self.dir.exists() { self.root = 0; self.go(pl[0].path.clone()) } self.seen = pl.len();
        self.hits.clear(); c.fill(a, col::paper()); let side = Rect::new(a.x, a.y, s(210), a.h); c.fill(side, col::bg());
        for (i, p) in pl.iter().enumerate() { let r = Rect::new(side.x + s(10), side.y + s(14) + s(42) * i as i32, side.w - s(20), s(38)); if i == self.root { c.round(r, s(7), col::acc_soft()) } else if cx.over(r) { c.round(r, s(7), col::hover()) } icon(c, match i { 0 => Icon::Folder, 1 => Icon::Apps, _ => if p.name.contains('(') { Icon::Drive } else { Icon::Usb } }, Rect::new(r.x + s(10), r.y + s(10), s(18), s(18)), col::acc()); c.text_fit(r.x as f32 + sf(38.0), mid(r, ui(14.0)), &p.name, ui(14.0), col::ink(), r.w as f32 - sf(46.0)); self.hits.add(r, Act::Place(i)) }
        let (free, all) = space(); if all > 0 { let gb = |n: u64| if n >= 100_000_000_000 { format!("{:.0} GB", n as f64 / 1e9) } else if n >= 1_000_000_000 { format!("{:.1} GB", n as f64 / 1e9) } else { format!("{:.0} MB", n as f64 / 1e6) }; let y = a.y + a.h - s(74); let lx = side.x + s(20); let lw = side.w - s(40); let n = drive(); let n = format!("{}{}", n[..1].to_uppercase(), &n[1..]); c.text_fit(lx as f32, y as f32 + sf(12.0), &n, ui(13.5).b(), col::ink(), lw as f32); let r = Rect::new(lx, y + s(24), lw, s(6)); c.round(r, s(3), col::line()); let used = ((all - free.min(all)) as f64 / all as f64 * lw as f64) as i32; c.round(Rect::new(r.x, r.y, used.max(s(4)), r.h), s(3), if free * 20 < all { col::bad() } else { col::acc() }); c.text_fit(lx as f32, y as f32 + sf(50.0), &format!("{} free of {}", gb(free), gb(all)), ui(12.5), col::soft(), lw as f32); }
        let x = side.x + side.w; let w = a.w - side.w; let top = Rect::new(x, a.y, w, s(54)); let mut bx = x + s(14);
        let on = self.sel.is_some(); let other = "Copy to…";
        for (t, act, en) in [("Up", Act::Up, pl[self.root].path != self.dir), ("Open", Act::Open, on), ("Rename", Act::Rename, on), (other, Act::Copy, on), ("Send", Act::Send, self.sel.and_then(|i| self.rows.get(i)).map_or(false, |e| !e.dir)), (if self.sel.and_then(|i| self.rows.get(i)).map_or(false, |e| crate::zips::can_open(&e.path)) { "Unzip" } else { "Zip" }, Act::Zip, on && self.root != 1), ("Delete", Act::Delete, on), if self.root != 1 && self.sel.and_then(|i| self.rows.get(i)).map_or(false, |e| crate::apps::can(&e.path)) { ("Add to Apps", Act::AddApp, true) } else { ("New folder", Act::NewFolder, true) }] { let bw = width(t, ui(14.0)) as i32 + s(26); let r = Rect::new(bx, top.y + s(11), bw, s(32)); if en { button(c, cx, r, t, false); self.hits.add(r, act) } else { c.boxed(r, s(6), s(1), col::line(), col::paper()); c.text(r.x as f32 + sf(13.0), mid(r, ui(14.0)), t, ui(14.0), col::faint()); } bx += bw + s(6) }
        c.fill(Rect::new(x, top.y + top.h - 1, w, 1), col::line());
        let job = { let j = JOB.lock().unwrap(); (j.line.clone(), j.done, j.busy) }; let jh = if job.0.is_empty() { 0 } else { s(58) }; if jh > 0 { let b = Rect::new(x, a.y + a.h - jh, w, jh); c.fill(b, col::panel()); let t = if job.2 { "Stop" } else { "OK" }; let bw = s(70); let k = Rect::new(b.x + b.w - bw - s(14), b.y + s(12), bw, s(34)); button(c, cx, k, t, false); self.hits.add(k, if job.2 { Act::Stop } else { Act::Hide }); c.text_fit(b.x as f32 + sf(18.0), b.y as f32 + if job.2 { sf(25.0) } else { sf(35.0) }, &job.0, ui(14.0), col::ink(), (w - bw - s(50)) as f32); if job.2 { let q = Rect::new(b.x + s(18), b.y + s(38), w - bw - s(60), s(6)); c.round(q, s(3), col::line()); c.round(Rect::new(q.x, q.y, (q.w as f32 * job.1.clamp(0.0, 1.0)) as i32, q.h), s(3), col::acc()) } }
        let body = Rect::new(x, a.y + top.h, w, a.h - top.h - jh); let rh = s(40); let old = c.push_clip(body); self.scroll = self.scroll.clamp(0, (self.rows.len() as i32 * rh + s(10) - body.h).max(0));
        if self.rows.is_empty() { c.text(x as f32 + sf(24.0), body.y as f32 + sf(44.0), if self.root == 1 { "No apps yet. Pick a web page, zip or program in another folder and choose Add to Apps." } else { "Nothing here yet. Documents you save will show up in this list." }, ui(14.0), col::soft()); }
        for (i, e) in self.rows.iter().enumerate() { let r = Rect::new(x + s(8), body.y + s(5) + i as i32 * rh - self.scroll, w - s(16), rh); if r.inter(body).empty() { continue } if self.sel == Some(i) { c.round(r, s(6), col::acc_soft()) } else if cx.over(r) { c.round(r, s(6), col::hover()) }
            icon(c, if e.dir { Icon::Folder } else { kind(&e.name) }, Rect::new(r.x + s(12), r.y + s(11), s(18), s(18)), if e.dir { col::acc() } else { col::soft() });
            let d = crate::clock::stamp(e.time); let sz = if e.dir { String::new() } else { human(e.size) };
            c.text_fit(r.x as f32 + sf(42.0), mid(r, ui(14.0)), &e.name, ui(14.0), col::ink(), r.w as f32 - sf(290.0)); c.text(r.x as f32 + r.w as f32 - sf(230.0), mid(r, ui(13.0)), &d, ui(13.0), col::soft()); c.text(r.x as f32 + r.w as f32 - sf(70.0), mid(r, ui(13.0)), &sz, ui(13.0), col::soft()); self.hits.add(r.inter(body), Act::Row(i)) }
        c.clip = old; cx.cursor = Cursor::Arrow;
        if let Ask::To = self.ask { let to = self.others(&pl); c.fill(a, 0x66101c20); self.hits.clear(); self.hits.add(a, Act::Cover); let m = Rect::new(a.x + (a.w - s(440)) / 2, a.y + s(80), s(440), s(130) + s(46) * to.len() as i32); c.round(m, s(12), col::paper()); c.text((m.x + s(24)) as f32, m.y as f32 + sf(42.0), "Copy to", ui(18.0).b(), col::ink()); for (i, p) in to.iter().enumerate() { let r = Rect::new(m.x + s(24), m.y + s(60) + s(46) * i as i32, m.w - s(48), s(40)); button(c, cx, r, &p.name, false); self.hits.add(r, Act::To(i)) } let r = Rect::new(m.x + s(24), m.y + m.h - s(54), s(100), s(36)); button(c, cx, r, "Cancel", false); self.hits.add(r, Act::No); return }
        let (t, sub, yes) = match &self.ask { Ask::None | Ask::To => return, Ask::Delete => (format!("Delete “{}”?", self.sel.and_then(|i| self.rows.get(i)).map_or("", |e| &e.name)), if self.root == 1 { "The whole app is deleted. This can't be undone." } else { "This can't be undone." }, "Delete"), Ask::Name(_, n) => (if *n { "New folder" } else { "Rename" }.to_string(), "", "OK") };
        c.fill(a, 0x66101c20); self.hits.clear(); self.hits.add(a, Act::Cover); let m = Rect::new(a.x + (a.w - s(440)) / 2, a.y + s(90), s(440), s(180)); c.round(m, s(12), col::paper());
        c.text_fit((m.x + s(24)) as f32, m.y as f32 + sf(42.0), &t, ui(18.0).b(), col::ink(), m.w as f32 - sf(48.0)); c.text((m.x + s(24)) as f32, m.y as f32 + sf(74.0), sub, ui(14.0), col::soft());
        if let Ask::Name(f, _) = &mut self.ask { let r = Rect::new(m.x + s(24), m.y + s(58), m.w - s(48), s(38)); c.boxed(r, s(6), s(1), col::acc(), col::paper()); f.draw(c, r, ui(15.0), true, "Name", cx.blink); self.hits.add(r, Act::Field) }
        let r = Rect::new(m.x + s(24), m.y + s(122), s(100), s(36)); button(c, cx, r, yes, true); self.hits.add(r, Act::Yes); let r = Rect::new(m.x + s(134), m.y + s(122), s(100), s(36)); button(c, cx, r, "Cancel", false); self.hits.add(r, Act::No);
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, clicks, right: false, shift } => { match self.hits.at(x, y) { Some(Act::Row(i)) => { self.sel = Some(i); if clicks == 2 { self.open(cx) } } Some(Act::Field) => { let r = self.hits.v.iter().find(|h| h.1 == Act::Field).unwrap().0; if let Ask::Name(f, _) = &mut self.ask { f.click(r, x, ui(15.0), shift) } } Some(a) => self.act(a, cx), None => self.sel = None } true }
            Event::Move { x, y, .. } => self.hits.hover(x, y),
            Event::Wheel { dy, .. } => { self.scroll += dy; true }
            Event::Key(k) => { if let Ask::None = self.ask { let n = self.rows.len(); match k.code { key::UP if n > 0 => self.sel = Some(self.sel.map_or(0, |s| s.saturating_sub(1))), key::DOWN if n > 0 => self.sel = Some(self.sel.map_or(0, |s| (s + 1).min(n - 1))), key::ENTER => self.open(cx), key::BACK => self.act(Act::Up, cx), key::DEL => self.act(Act::Delete, cx), key::F5 => self.load(), _ => return false } } else { match k.code { key::ENTER => self.act(Act::Yes, cx), key::ESC => self.ask = Ask::None, _ => if let Ask::Name(f, _) = &mut self.ask { f.key(k, cx); } } } true }
            Event::Tick => { let n = places().len(); let r = n != self.seen || JOB.lock().unwrap().busy || GO.lock().unwrap().is_some(); let before = self.rows.len(); self.load(); r || before != self.rows.len() }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests { use super::*;
    #[test] fn copies_whole_folders() { let d = std::env::temp_dir().join(format!("wisp-copy-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(d.join("a/b/c")).unwrap(); std::fs::create_dir_all(d.join("to")).unwrap(); std::fs::write(d.join("a/1.txt"), "one").unwrap(); std::fs::write(d.join("a/b/c/2.txt"), "two").unwrap(); std::os::unix::fs::symlink("/etc", d.join("a/link")).unwrap(); assert_eq!(copy_all(&d.join("a"), &d.join("to"), &|_, _| {}, &|| false), Ok((2, 0))); assert_eq!(std::fs::read_to_string(d.join("to/a/b/c/2.txt")).unwrap(), "two"); assert!(!d.join("to/a/link").exists()); assert_eq!(copy_all(&d.join("a"), &d.join("to"), &|_, _| {}, &|| false), Ok((2, 0))); assert!(d.join("to/a 2/1.txt").exists()); assert!(copy_all(&d.join("a"), &d.join("a/b"), &|_, _| {}, &|| false).is_err()) }
    #[test] fn drives_get_friendly_names() { for (m, k, w) in [("KINGSTON OM8PDP3512B-AA1", "SSD", "Kingston SSD"), ("SAMSUNG MZVL2512HCJQ-00B00", "SSD", "Samsung SSD"), ("WDC WD10SPZX", "drive", "WDC drive"), ("USB SanDisk 3.2Gen1", "stick", "SanDisk stick"), ("General UDisk", "stick", "USB stick"), ("CT500P3SSD8", "SSD", "internal SSD"), ("", "stick", "USB stick")] { assert_eq!(drive_name(m, k), w, "{m}") } } }
