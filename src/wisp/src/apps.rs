//! Apps you add yourself, kept in the Apps folder on the stick: web apps and games (HTML files, or
//! folders with an index.html) and self-contained Linux programs, which run in a Terminal window.
use crate::files::{self, home}; use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq)] pub enum Kind { Web(PathBuf), /** a Python app, by its main file */ Py(PathBuf), Program(PathBuf), /** why it can't run */ No(String) }
#[derive(Clone)] pub struct AppFile { pub name: String, pub path: PathBuf, pub kind: Kind }
pub fn dir() -> PathBuf { home().join("Apps") }

/// Can this PC run the file as a program? Wisp has no shared libraries, so it must carry its own.
fn program(p: &Path) -> Option<Result<(), String>> {
    use std::io::{Read, Seek, SeekFrom}; let mut f = std::fs::File::open(p).ok()?; let mut h = [0u8; 64]; let n = f.read(&mut h).ok()?;
    if n >= 2 && &h[..2] == b"#!" { return Some(Ok(())) } if n >= 2 && &h[..2] == b"MZ" { return Some(Err("it's a Windows program, and Wisp can't run those".into())) } if n < 64 || &h[..4] != b"\x7fELF" { return None }
    if h[4] != 2 || h[18] != 62 { return Some(Err("it's made for a different kind of processor".into())) } if &h[8..11] == b"AI\x02" { return Some(Err("it's an AppImage, which needs the big desktop libraries Wisp leaves out".into())) }
    let at = u64::from_le_bytes(h[32..40].try_into().unwrap()); let (sz, cnt) = (u16::from_le_bytes([h[54], h[55]]) as u64, u16::from_le_bytes([h[56], h[57]]) as u64);
    for i in 0..cnt.min(64) { let mut e = [0u8; 56]; if f.seek(SeekFrom::Start(at + i * sz)).is_err() || f.read_exact(&mut e).is_err() { break } if u32::from_le_bytes(e[..4].try_into().unwrap()) == 3 { return Some(Err("it needs shared system libraries that Wisp doesn't have. Look for a “static” or “musl” version of it".into())) } }
    Some(Ok(()))
}
fn look(p: &Path) -> Option<Kind> {
    if p.is_dir() {
        if let Some(m) = crate::pyapp::main_of(p) { return Some(Kind::Py(m)) }
        for n in ["index.html", "index.htm"] { if p.join(n).is_file() { return Some(Kind::Web(p.join(n))) } }
        let v = files::list(p); let html: Vec<_> = v.iter().filter(|e| page(&e.path)).collect(); if html.len() == 1 { return Some(Kind::Web(html[0].path.clone())) } let dirs: Vec<_> = v.iter().filter(|e| e.dir).collect(); if dirs.len() == 1 && html.is_empty() { if let Some(k @ (Kind::Web(_) | Kind::Py(_))) = look(&dirs[0].path) { return Some(k) } }
        let want = p.file_name()?.to_string_lossy().to_lowercase(); let mut runs: Vec<(PathBuf, Result<(), String>)> = v.iter().filter(|e| !e.dir).filter_map(|e| program(&e.path).map(|r| (e.path.clone(), r))).collect(); runs.sort_by_key(|r| (r.1.is_err(), !want.starts_with(&r.0.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()))); return runs.into_iter().next().map(|(p, r)| match r { Ok(()) => Kind::Program(p), Err(e) => Kind::No(e) })
    }
    if p.extension().map_or(false, |e| e.eq_ignore_ascii_case("py") || e.eq_ignore_ascii_case("pyw")) { return Some(Kind::Py(p.into())) } if page(p) { return Some(Kind::Web(p.into())) } program(p).map(|r| match r { Ok(()) => Kind::Program(p.into()), Err(e) => Kind::No(e) })
}
fn page(p: &Path) -> bool { p.extension().map_or(false, |e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")) }
pub fn list() -> Vec<AppFile> { files::list(&dir()).into_iter().filter_map(|e| Some(AppFile { name: if e.dir { e.name.clone() } else { e.path.file_stem()?.to_string_lossy().to_string() }, kind: look(&e.path)?, path: e.path })).collect() }
pub fn find(n: &str) -> Option<AppFile> { let v = list(); v.iter().find(|a| a.name.eq_ignore_ascii_case(n)).or_else(|| v.iter().find(|a| a.name.to_lowercase().starts_with(&n.to_lowercase()))).cloned() }
/// Could this be added as an app?
pub fn can(p: &Path) -> bool { p.extension().map_or(false, |e| e.eq_ignore_ascii_case("zip")) || look(p).is_some() }

fn copy(from: &Path, to: &Path, left: &mut u64) -> Result<(), String> {
    if from.is_dir() { std::fs::create_dir_all(to).map_err(|e| e.to_string())?; for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() { if e.file_type().map_or(true, |t| t.is_symlink()) { continue } copy(&e.path(), &to.join(e.file_name()), left)? } return Ok(()) }
    let n = std::fs::metadata(from).map_err(|e| e.to_string())?.len(); if n > *left { return Err("there isn't enough room in storage".into()) } *left -= n; std::fs::copy(from, to).map(|_| ()).map_err(|e| e.to_string())
}
pub fn unzip(b: &[u8], to: &Path, left: &mut u64) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).map_err(|_| "that zip file is damaged")?; if z.len() > 20000 { return Err("that zip has too many files in it".into()) }
    for i in 0..z.len() { let mut f = z.by_index(i).map_err(|e| e.to_string())?; let Some(n) = f.enclosed_name() else { continue }; if n.starts_with("__MACOSX") { continue } let p = to.join(n); if f.is_dir() { std::fs::create_dir_all(&p).map_err(|e| e.to_string())?; continue } if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(|e| e.to_string())? }
        let mut o = std::fs::File::create(&p).map_err(|e| e.to_string())?; let n = std::io::copy(&mut std::io::Read::take(&mut f, *left + 1), &mut o).map_err(|e| e.to_string())?; if n > *left { return Err("there isn't enough room in storage".into()) } *left -= n } Ok(())
}
pub fn room() -> u64 { let mut s: libc::statvfs = unsafe { std::mem::zeroed() }; let p = std::ffi::CString::new(home().to_string_lossy().as_bytes()).unwrap(); if unsafe { libc::statvfs(p.as_ptr(), &mut s) } == 0 { (s.f_bavail as u64 * s.f_frsize as u64).saturating_sub(16 << 20) } else { 0 } }
/// Copy a file, folder or zip into Apps. Returns the new app.
pub fn add(p: &Path) -> Result<AppFile, String> {
    if files::away() { return Err("Wisp's storage is unplugged".into()) } let zip = p.extension().map_or(false, |e| e.eq_ignore_ascii_case("zip")); if !zip { match look(p) { None => return Err("that isn't an app. Wisp can add Python apps, HTML files, folders or zips with either in, and self-contained Linux programs".into()), Some(Kind::No(e)) => return Err(e), _ => {} } }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?; let n = if zip || p.is_dir() { p.file_stem() } else { p.file_name() }.unwrap_or_default().to_string_lossy().to_string(); let to = files::free_name(&dir(), &n); let mut left = room();
    let r = if zip { std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| unzip(&b, &to, &mut left)) } else { copy(p, &to, &mut left) }; unsafe { libc::sync() }
    let kind = r.and_then(|_| match look(&to) { Some(Kind::No(e)) => Err(e), Some(k) => Ok(k), None => Err("there's no Python file, HTML page or runnable program in it".into()) }); match kind { Ok(kind) => Ok(AppFile { name: if to.is_dir() { to.file_name() } else { to.file_stem() }.unwrap_or_default().to_string_lossy().into(), path: to, kind }), Err(e) => { remove(&to); Err(e) } }
}
pub fn remove(p: &Path) -> bool { p.starts_with(dir()) && p != dir() && if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.is_ok() }
/// `apps` in the Terminal.
pub fn cli(a: &[String]) -> i32 {
    let rest = a.get(1..).unwrap_or(&[]).join(" "); let r: Result<String, String> = match a.first().map(|s| s.as_str()) {
        None | Some("list") => { let v = list(); if v.is_empty() { Ok("No apps yet. Add one with: apps add FILE   (or a web address, or a zip)".into()) } else { Ok(v.iter().map(|a| format!("{:<28} {}", a.name, match &a.kind { Kind::Web(_) => "web app".into(), Kind::Py(_) => "Python app".into(), Kind::Program(_) => "program".into(), Kind::No(e) => format!("can't run: {e}") })).collect::<Vec<_>>().join("\n")) } }
        Some("add") if !rest.is_empty() => { if rest.starts_with("http") { (|| { let r = crate::web::net::get(&rest, None, None, "*/*", 200 << 20)?; if r.status >= 400 { return Err(format!("the site answered with an error ({})", r.status)) } let mut n: String = r.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| r.url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("").into()); n.retain(|c| !"/\\:*?\"<>|".contains(c)); if n.is_empty() || n.starts_with('.') { n = "app".into() } if r.mime.contains("html") && !n.contains(".htm") { n += ".html" } let d = std::path::PathBuf::from(format!("/tmp/apps-{}", std::process::id())); std::fs::create_dir_all(&d).map_err(|e| e.to_string())?; let p = d.join(n); let r = std::fs::write(&p, &r.body).map_err(|e| e.to_string()).and_then(|_| add(&p)); let _ = std::fs::remove_dir_all(&d); r })() } else { add(Path::new(&rest)) }.map(|a| format!("Added {}. It's on the home screen, or type: apps run {}", a.name, a.name)) }
        Some("run") if !rest.is_empty() => match find(&rest) { Some(a) => match a.kind { Kind::No(e) => Err(e), _ => return crate::ctl::send(&format!("app {}", a.path.display())) }, None => Err(format!("there's no app called '{rest}'")) },
        Some("remove") if !rest.is_empty() => match find(&rest) { Some(a) if a.name.eq_ignore_ascii_case(&rest) => if remove(&a.path) { Ok(format!("Removed {}", a.name)) } else { Err("it couldn't be removed".into()) }, _ => Err(format!("there's no app called '{rest}'")) },
        _ => Ok("apps                    list your apps\napps add FILE           add an HTML file, a folder, a zip or a self-contained program\napps add https://…      download and add\napps run NAME           start one\napps remove NAME        delete one".into()) };
    match r { Ok(t) => { println!("{t}"); 0 } Err(e) => { eprintln!("Couldn't do that: {e}."); 1 } }
}
pub fn launch(p: &Path) -> Option<crate::ui::Cmd> { use crate::ui::Cmd; Some(match look(p)? { Kind::Web(p) => Cmd::AppPage(p), Kind::Py(p) => Cmd::Py(p), Kind::Program(p) => Cmd::Program(p), Kind::No(e) => Cmd::Toast(format!("Can't run that: {e}")) }) }
