//! Self-update. Fetches a small list from the update address, downloads only the parts that changed,
//! checks every one, and swaps them in, keeping the old ones so you can go back.
use crate::settings; use std::io::{Read, Write}; use std::path::PathBuf; use std::sync::{Arc, Mutex}; use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const PARTS: [&str; 3] = ["start.img", "linux", "drivers.sfs"];
#[derive(Clone)] pub struct News { pub version: String, pub notes: String, files: Vec<(String, u64, String)> }
#[derive(Default, Clone)] pub struct State { pub busy: bool, pub line: String, pub done: f32, pub news: Option<News>, pub ready: bool }
pub type Shared = Arc<Mutex<State>>;
fn dir() -> PathBuf { crate::files::home().join("wisp") }
/// "owner/repo" means that GitHub project's newest release; a full https address is used as it is.
fn base() -> Result<String, String> { base_for("") }
/// The same for a fixed release, such as "full-browser".
pub fn base_for(tag: &str) -> Result<String, String> {
    let s = settings::get("update_from").unwrap_or_default(); let s = s.trim().trim_end_matches('/').trim_start_matches("https://github.com/").trim_end_matches(".git").to_string();
    if s.is_empty() { return Err("No update address is set yet. Add it in Settings, Updates (for example yourname/wisp).".into()) }
    if s.starts_with("https://") { return Ok(if tag.is_empty() { s } else { format!("{s}/{tag}") }) } if s.contains("://") { return Err("The update address must start with https://".into()) }
    let ok = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)); match s.split('/').collect::<Vec<_>>()[..] { [o, r] if ok(o) && ok(r) => Ok(if tag.is_empty() { format!("https://github.com/{o}/{r}/releases/latest/download") } else { format!("https://github.com/{o}/{r}/releases/download/{tag}") }), _ => Err("The update address should look like yourname/wisp".into()) }
}
fn nums(v: &str) -> Vec<u32> { v.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect() }
pub fn newer(a: &str, b: &str) -> bool { nums(a) > nums(b) }
pub fn check() -> Result<News, String> {
    let r = crate::web::net::get(&format!("{}/update.txt", base()?), None, None, "text/plain", 1 << 16)?; if r.status == 404 { return Err("Nothing has been published at that address yet.".into()) } if r.status != 200 { return Err(format!("The update address answered with error {}.", r.status)) } if !r.url.starts_with("https://") { return Err("The update address sent us somewhere insecure.".into()) }
    let t = String::from_utf8_lossy(&r.body).to_string(); if t.lines().next() != Some("wisp-update 1") { return Err("That address doesn't hold a Wisp update.".into()) }
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string(); let mut files = vec![];
    for l in t.lines().filter_map(|l| l.strip_prefix("file ")) { let f: Vec<&str> = l.split_whitespace().collect(); if let [n, z, h] = f[..] { if !PARTS.contains(&n) || h.len() != 64 { return Err("The update list is damaged.".into()) } files.push((n.into(), z.parse().map_err(|_| "The update list is damaged.")?, h.to_lowercase())) } }
    if files.is_empty() || get("version ").is_empty() { return Err("The update list is damaged.".into()) } Ok(News { version: get("version "), notes: get("notes "), files })
}
pub fn hash(p: &std::path::Path) -> Option<String> { let mut f = std::fs::File::open(p).ok()?; let mut c = ring::digest::Context::new(&ring::digest::SHA256); let mut b = vec![0; 1 << 18]; loop { let n = f.read(&mut b).ok()?; if n == 0 { break } c.update(&b[..n]) } Some(c.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect()) }
/// Download one file and check it. `on` hears how much has arrived. The caller deletes `p` if this fails.
pub fn fetch(url: &str, p: &std::path::Path, size: u64, want: &str, on: &dyn Fn(u64)) -> Result<(), String> {
    let e = |e: std::io::Error| format!("Couldn't save the update: {e}"); let name = url.rsplit('/').next().unwrap_or(url);
    let mut r = crate::web::net::big().get(url).call().map_err(|e| format!("The download failed: {e}"))?; if r.status().as_u16() != 200 { return Err(format!("{name} is missing from the update (error {}).", r.status().as_u16())) }
    let mut f = std::fs::File::create(p).map_err(e)?; let mut c = ring::digest::Context::new(&ring::digest::SHA256); let mut s = r.body_mut().with_config().limit(size + 1).reader(); let mut b = vec![0; 1 << 17]; let mut have = 0u64;
    loop { let k = s.read(&mut b).map_err(|e| format!("The download stopped: {e}"))?; if k == 0 { break } f.write_all(&b[..k]).map_err(e)?; c.update(&b[..k]); have += k as u64; on(have) }
    f.sync_all().map_err(e)?; let h: String = c.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect(); if have != size || h != want { return Err(format!("{name} arrived damaged, so nothing was changed. Try again.")) } Ok(())
}
/// Like fetch, for big downloads on weak connections: keeps what has arrived in `p` and carries on from there with a
/// Range request when the connection drops ("peer disconnected"), up to 30 times, even across restarts of Wisp.
/// Checked against the size and SHA-256 at the end, as fetch is.
pub fn fetch_resume(url: &str, p: &std::path::Path, size: u64, want: &str, on: &dyn Fn(u64)) -> Result<(), String> {
    let name = url.rsplit('/').next().unwrap_or(url).split('?').next().unwrap_or(url); let e = |e: std::io::Error| format!("Couldn't save {name}: {e}"); let mut last = String::new();
    for _try in 0..30 {
        let have = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0); if have > size { let _ = std::fs::remove_file(p); continue }
        if have == size { break }
        let r = crate::web::net::big().get(url).header("Range", &format!("bytes={have}-")).call();
        let mut r = match r { Ok(r) => r, Err(x) => { last = x.to_string(); std::thread::sleep(std::time::Duration::from_secs(3)); continue } };
        let st = r.status().as_u16(); let from = if st == 206 { have } else if st == 200 { 0 } else { return Err(format!("{name} isn't available (error {st}).")) };
        let mut f = std::fs::OpenOptions::new().create(true).write(true).append(from > 0).truncate(from == 0).open(p).map_err(e)?;
        let mut s = r.body_mut().with_config().limit(size - from + 1).reader(); let mut b = vec![0; 1 << 17]; let mut got = from; on(got);
        loop { match s.read(&mut b) { Ok(0) => break, Ok(k) => { f.write_all(&b[..k]).map_err(e)?; got += k as u64; on(got) } Err(x) => { last = x.to_string(); break } } }
        f.sync_all().map_err(e)?; if got < size { std::thread::sleep(std::time::Duration::from_secs(2)) }
    }
    let have = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0); if have != size { return Err(format!("The download kept stopping ({last}). Press the button again: it carries on from {} MB.", have >> 20)) }
    if hash(p).as_deref() != Some(want) { let _ = std::fs::remove_file(p); return Err(format!("{name} arrived damaged, so it was thrown away. Try again.")) } Ok(())
}
pub fn install(n: &News, say: &dyn Fn(String, f32)) -> Result<(), String> { put(n, say, true) }
/// keep: move what's replaced into old/ (the version to go back to). A reinstall doesn't, so going back still works.
fn put(n: &News, say: &dyn Fn(String, f32), keep: bool) -> Result<(), String> {
    let d = dir(); let e = |e: std::io::Error| format!("Couldn't save the update: {e}"); if !d.join("start.img").exists() { return Err("This isn't running from a Wisp stick or drive.".into()) }
    say("Checking what changed…".into(), 0.0); let todo: Vec<_> = n.files.iter().filter(|f| hash(&d.join(&f.0)).as_deref() != Some(&f.2)).collect(); let total: u64 = todo.iter().map(|f| f.1).sum(); let mut got = 0u64; if todo.is_empty() { return Err("Those parts are already installed. Restart to use them.".into()) }
    for (name, size, want) in todo.iter().copied() {
        let p = d.join(format!("new-{name}")); let r = fetch(&format!("{}/{name}", base()?), &p, *size, want, &|have| say(format!("Downloading {:.1} of {:.1} MB", (got + have) as f64 / 1e6, total as f64 / 1e6), (got + have) as f32 / total.max(1) as f32)); if r.is_ok() { got += size }
        if let Err(x) = r { for f in PARTS { let _ = std::fs::remove_file(d.join(format!("new-{f}"))); } return Err(x) }
    }
    // Everything is here and checked. Swap it in, keeping what it replaces.
    say("Installing…".into(), 1.0); if !keep { for f in &todo { std::fs::rename(d.join(format!("new-{}", f.0)), d.join(&f.0)).map_err(e)? } unsafe { libc::sync() } return Ok(()) }
    say("Installing…".into(), 1.0); let old = d.join("old"); std::fs::create_dir_all(&old).map_err(e)?; for f in PARTS { let _ = std::fs::remove_file(old.join(f)); }
    for f in &todo { std::fs::rename(d.join(&f.0), old.join(&f.0)).map_err(e)?; std::fs::rename(d.join(format!("new-{}", f.0)), d.join(&f.0)).map_err(e)? }
    let _ = std::fs::write(old.join("version.txt"), VERSION); crate::boot::set_env("trial", "1"); unsafe { libc::sync() } Ok(())
}
/// The version before, unless it's too old to know about the encrypted files: it would look as if they had gone.
pub fn previous() -> Option<String> { earlier().filter(|v| !(crate::safe::open_now() || crate::safe::exists()) || { let mut n = v.trim().split('.').map(|x| x.parse::<u32>().unwrap_or(0)); (n.next().unwrap_or(0), n.next().unwrap_or(0)) >= (0, 12) }) }
fn earlier() -> Option<String> { let d = dir().join("old"); if PARTS.iter().any(|f| d.join(f).exists()) { Some(std::fs::read_to_string(d.join("version.txt")).unwrap_or("older".into())) } else { None } }
/// Put the previous version back (and keep this one as the "previous").
pub fn go_back() -> Result<String, String> { let v = previous().ok_or("There's no earlier version to go back to.")?; let (d, o) = (dir(), dir().join("old")); let e = |e: std::io::Error| e.to_string(); for f in PARTS { if o.join(f).exists() { let t = d.join(format!("swap-{f}")); std::fs::rename(d.join(f), &t).map_err(e)?; std::fs::rename(o.join(f), d.join(f)).map_err(e)?; std::fs::rename(&t, o.join(f)).map_err(e)? } } let _ = std::fs::write(o.join("version.txt"), VERSION); crate::boot::set_env("trial", "0"); unsafe { libc::sync() } Ok(v.trim().into()) }
/// Check, or check and install, on a background thread.
/// Puts this version's files back from the release, for when something seems broken after an update. Parts that are
/// already right (same SHA-256) aren't downloaded again, so it's quick when nothing is damaged.
pub fn reinstall(s: &Shared) {
    { let mut g = s.lock().unwrap(); if g.busy { return } g.busy = true; g.done = 0.0; g.line = "Checking this version's files…".into() } let s = s.clone();
    std::thread::spawn(move || {
        let r = check().and_then(|n| { if newer(&n.version, VERSION) { return Ok(format!("Version {} is out: press Install to get it instead.", n.version)) } if n.version.trim() != VERSION { return Err(format!("The newest published version is {}, not this one ({VERSION}), so it can't be put back from there.", n.version)) }
            let s2 = s.clone(); match put(&n, &move |l, d| { let mut g = s2.lock().unwrap(); g.line = l; g.done = d; drop(g); crate::ui::wake() }, false) { Err(x) if x.starts_with("Those parts") => return Ok("All of this version's files are fine, so nothing needed putting back.".into()), r => r? } s.lock().unwrap().ready = true; Ok(format!("Version {VERSION} is put back. Restart to use it.")) });
        let mut g = s.lock().unwrap(); g.busy = false; g.line = match r { Ok(t) | Err(t) => t }; drop(g); crate::ui::wake()
    });
}
pub fn start(s: &Shared, install_it: bool) {
    { let mut g = s.lock().unwrap(); if g.busy { return } g.busy = true; g.done = 0.0; g.line = "Looking for updates…".into() } let s = s.clone();
    std::thread::spawn(move || {
        let r = check().and_then(|n| if !newer(&n.version, VERSION) { s.lock().unwrap().news = None; Ok(format!("You have the newest version ({VERSION}).")) } else if !install_it { let t = format!("Version {} is available.", n.version); s.lock().unwrap().news = Some(n); Ok(t) } else { let s2 = s.clone(); install(&n, &move |l, d| { let mut g = s2.lock().unwrap(); g.line = l; g.done = d; drop(g); crate::ui::wake() })?; let mut g = s.lock().unwrap(); g.ready = true; g.news = None; Ok(format!("Version {} is installed. Restart to use it.", n.version)) });
        let mut g = s.lock().unwrap(); g.busy = false; g.line = match r { Ok(t) | Err(t) => t }; drop(g); crate::ui::wake()
    });
}
pub fn cli(a: &[String]) -> i32 {
    let r = match a.first().map(|s| s.as_str()) {
        Some("from") => { let v = a.get(1).cloned().unwrap_or_default(); settings::put("update_from", &v); base().map(|b| format!("Updates will come from {b}")) } Some("back") => go_back().map(|v| format!("Version {v} will start next time. Restart with: reboot")),
        Some("check") => check().map(|n| if newer(&n.version, VERSION) { format!("Version {} is available (you have {VERSION}).\n{}\nInstall with: update", n.version, n.notes) } else { format!("You have the newest version ({VERSION}).") }),
        None => check().and_then(|n| if !newer(&n.version, VERSION) { Ok(format!("You have the newest version ({VERSION}).")) } else { println!("Version {}: {}", n.version, n.notes); install(&n, &|l, _| { print!("\r{l}          "); let _ = std::io::stdout().flush(); })?; Ok(format!("\nVersion {} is installed. Restart to use it: reboot", n.version)) }),
        _ => Err("Use: update | update check | update back | update from yourname/wisp".into()) };
    match r { Ok(t) => { println!("{t}"); 0 } Err(t) => { eprintln!("\n{t}"); 1 } }
}
/// Quiet look once a day, if the person wants it.
pub fn daily(s: &Shared) { if settings::num("offgrid") == Some(1) { return } if settings::num("update_auto").unwrap_or(1) == 1 && base().is_ok() && crate::clock::now() / 86400 != settings::num("update_day").unwrap_or(0) { settings::put("update_day", &(crate::clock::now() / 86400).to_string()); start(s, false); crate::full::look() } }
/// "Tell me as soon as a new version is out": every 10 minutes, a quick look at the published version number only
/// (a few hundred bytes), and a note once per new version. Nothing is downloaded or installed.
pub static NEWS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
pub fn often() {
    use std::sync::atomic::{AtomicI64, Ordering::Relaxed}; static LAST: AtomicI64 = AtomicI64::new(0);
    if settings::num("offgrid") == Some(1) || settings::num("update_often").unwrap_or(0) != 1 || base().is_err() { return } let now = crate::clock::now(); if now.saturating_sub(LAST.load(Relaxed)) < 600 { return } LAST.store(now, Relaxed);
    std::thread::spawn(|| { if let Ok(n) = check() { if newer(&n.version, env!("CARGO_PKG_VERSION")) && settings::get("update_told").as_deref() != Some(n.version.as_str()) { settings::put("update_told", &n.version); *NEWS.lock().unwrap() = Some(format!("Wisp {} is ready. Settings, Updates installs it.", n.version)); crate::ui::wake() } } });
}
pub fn timeout() -> Duration { Duration::from_secs(1800) }
