//! Runs the full browser from memory. The stick is slow, so the browser's file is read into memory once, and its
//! logins and history live in memory too, with changes copied to the stick in the background.
use crate::{files, full, settings}; use std::collections::{HashMap, HashSet}; use std::io::{Read, Write}; use std::path::{Path, PathBuf}; use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, Mutex}; use std::time::{Duration, Instant, UNIX_EPOCH};

#[derive(Clone, PartialEq)] pub enum At { Cold, Loading, Ready, Failed }
static STATE: Mutex<At> = Mutex::new(At::Cold); static DONE: AtomicU32 = AtomicU32::new(0); static WANTED: AtomicBool = AtomicBool::new(false);
/// Only one thing may attach or detach the browser's part of the stick at a time.
pub static STICK: Mutex<()> = Mutex::new(());
type Mark = (u64, u64); static SAVED: Mutex<Option<HashMap<PathBuf, Mark>>> = Mutex::new(None);
static SAVING: Mutex<()> = Mutex::new(()); static OPEN: AtomicBool = AtomicBool::new(false);
const PACK: &str = "/ram/full.sfs"; const HOME: &str = "/ram/home"; const KEPT: &str = "/data/home"; const LIST: &str = "/data/.wisp-commit";
/// The list has to be on the same drive as the files, so inside the safe it sits with them.
fn list() -> &'static Path { Path::new(if crate::safe::open_now() { "/data/home/.wisp-commit" } else { LIST }) }
/// Things a browser rebuilds by itself, so they needn't wear out the stick.
const SKIP: [&str; 23] = [".cache", "Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache", "GraphiteDawnCache", "GrShaderCache", "ShaderCache", "Service Worker", "component_crx_cache", "Crashpad", "BrowserMetrics", "optimization_guide_model_store", "Documents", "GPUPersistentCache", "extensions_crx_cache", "OnDeviceHeadSuggestModel", "WasmTtsEngine", "OptimizationHints", "segmentation_platform", "blob_storage", "Crash Reports"];

/// Folders at the top of the home folder that stay on the stick (bound in by full-inner) rather than being copied into
/// memory: apps' own data (.var/app, Steam's 500 MB and its games) is big, and copying it would only fill memory.
const STAY: [&str; 1] = [".var"];
/// Memory in megabytes: (all of it, free for use).
fn memory() -> (u64, u64) { let t = std::fs::read_to_string("/proc/meminfo").unwrap_or_default(); let g = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).and_then(|l| l.split_whitespace().next()).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) / 1024; (g("MemTotal:"), g("MemAvailable:")) }
pub fn allowed() -> bool { settings::num("full_ram") != Some(0) && full::version().is_some() && memory().0 > 5500 }
pub fn ready() -> bool { *STATE.lock().unwrap() == At::Ready }
/// A line to show while the browser is being read in, or None when there's nothing to wait for.
pub fn waiting() -> Option<(String, f32)> { if *STATE.lock().unwrap() != At::Loading { return None } WANTED.store(true, Relaxed); let p = DONE.load(Relaxed); Some((if p < 1000 { format!("Reading the full browser into memory… {}%", p / 10) } else { "Getting your logins ready…".into() }, p as f32 / 1000.0)) }
/// Read it in, quietly unless somebody is waiting.
pub fn warm() {
    if !allowed() || files::away() { return } { let mut s = STATE.lock().unwrap(); if matches!(*s, At::Ready | At::Loading) { return } if memory().1 < 2500 { return } *s = At::Loading } DONE.store(0, Relaxed);
    std::thread::spawn(|| { let r = load(); if let Err(e) = &r { log(&format!("couldn't read it into memory: {e}")); let _ = std::fs::remove_file(format!("{PACK}.part")); } *STATE.lock().unwrap() = if r.is_ok() { At::Ready } else { At::Failed }; WANTED.store(false, Relaxed); crate::ui::wake() });
}
fn load() -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string(); let t0 = Instant::now(); full::script(&["ram"]); let _g = STICK.lock().unwrap(); let kept = full::script(&["space"]) == 0 && full::mounted(); let r = (|| {
        if !Path::new(PACK).exists() {
            let src = [PathBuf::from("/data/full.sfs"), files::home().join("wisp/full.sfs")].into_iter().find(|p| p.exists()).ok_or("it isn't in storage")?; let mut f = std::fs::File::open(&src).map_err(e)?; let size = f.metadata().map_err(e)?.len(); let part = format!("{PACK}.part"); let mut o = std::fs::File::create(&part).map_err(e)?; let mut b = vec![0u8; 1 << 20]; let mut have = 0u64;
            loop { let n = f.read(&mut b).map_err(e)?; if n == 0 { break } o.write_all(&b[..n]).map_err(e)?; have += n as u64; DONE.store((have * 1000 / size.max(1)).min(999) as u32, Relaxed); if !WANTED.load(Relaxed) { std::thread::sleep(Duration::from_millis(8)) } if files::away() { return Err("the stick was unplugged".into()) } }
            if have != size { return Err("it was only partly read".into()) } std::fs::rename(&part, PACK).map_err(e)?;
        } DONE.store(1000, Relaxed);
        if SAVED.lock().unwrap().is_none() {
            let _ = std::fs::remove_dir_all(HOME); std::fs::create_dir_all(HOME).map_err(e)?; own(Path::new(HOME)); if kept && Path::new(KEPT).exists() { recover(Path::new(KEPT), list()).map_err(e)?; tidy(Path::new(KEPT)); for (p, _) in scan(Path::new(KEPT)) { let to = Path::new(HOME).join(&p); if let Some(d) = to.parent() { dirs(Path::new(HOME), d).map_err(e)? } std::fs::copy(Path::new(KEPT).join(&p), &to).map_err(e)?; own(&to) } }
            *SAVED.lock().unwrap() = Some(scan(Path::new(HOME)));
        } Ok(()) })(); if kept { full::script(&["leave"]); } log(&format!("read into memory in {:.1} s", t0.elapsed().as_secs_f32())); r
}
fn log(m: &str) { if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/full.log") { let _ = writeln!(f, "{:.0} {m}", std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split(' ').next().and_then(|x| x.parse::<f32>().ok())).unwrap_or(0.0)); } }
fn own(p: &Path) { let _ = std::os::unix::fs::chown(p, Some(1000), Some(1000)); }
/// Make the folders down to `d`, belonging to the browser.
fn dirs(top: &Path, d: &Path) -> std::io::Result<()> { if d == top || d.exists() { return Ok(()) } if let Some(u) = d.parent() { dirs(top, u)? } std::fs::create_dir(d)?; own(d); Ok(()) }
/// Every ordinary file worth keeping, with when it changed and its size.
fn scan(top: &Path) -> HashMap<PathBuf, Mark> {
    let mut o = HashMap::new(); let mut st = vec![top.to_path_buf()];
    while let Some(d) = st.pop() { for e in std::fs::read_dir(&d).into_iter().flatten().flatten() { let n = e.file_name(); let n = n.to_string_lossy(); let Ok(m) = e.metadata() else { continue }; if m.is_dir() { if !SKIP.contains(&&*n) && !(d == top && STAY.contains(&&*n)) { st.push(e.path()) } } else if m.is_file() && !n.ends_with(".~new") && !n.starts_with("Singleton") { let t = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64); if let Ok(p) = e.path().strip_prefix(top) { o.insert(p.into(), (t, m.len())); } } } } o
}
/// Remove caches that an earlier version of Wisp kept on the stick.
fn tidy(top: &Path) { let mut st = vec![top.to_path_buf()]; while let Some(d) = st.pop() { for e in std::fs::read_dir(&d).into_iter().flatten().flatten() { if e.file_type().map_or(false, |t| t.is_dir()) { let n = e.file_name(); if SKIP.contains(&&*n.to_string_lossy()) { if n != "Documents" { let _ = std::fs::remove_dir_all(e.path()); } } else { st.push(e.path()) } } } } }
/// Finish a save that was cut short after everything had been written, or throw away one that wasn't.
fn recover(home: &Path, list: &Path) -> std::io::Result<()> {
    if let Ok(t) = std::fs::read(list) { let t = String::from_utf8_lossy(&t).to_string(); if t.ends_with("\0end") { apply(home, &t)? } std::fs::remove_file(list)? }
    let mut st = vec![home.to_path_buf()]; while let Some(d) = st.pop() { for e in std::fs::read_dir(&d).into_iter().flatten().flatten() { if e.file_type().map_or(false, |t| t.is_dir()) { st.push(e.path()) } else if e.file_name().to_string_lossy().ends_with(".~new") { let _ = std::fs::remove_file(e.path()); } } } Ok(())
}
fn fresh(p: &Path) -> PathBuf { let mut s = p.as_os_str().to_owned(); s.push(".~new"); s.into() }
fn apply(home: &Path, list: &str) -> std::io::Result<()> { for l in list.split('\0') { if let Some(p) = l.strip_prefix('+') { let p = home.join(p); let n = fresh(&p); if n.exists() { std::fs::rename(n, p)? } } else if let Some(p) = l.strip_prefix('-') { let _ = std::fs::remove_file(home.join(p)); } } Ok(()) }
/// Write a set of changes so that the stick always holds either all of them or none of them.
fn commit(from: &Path, home: &Path, list: &Path, new: &[PathBuf], gone: &[PathBuf]) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?; recover(home, list)?; let dir = std::fs::File::open(home)?; let sync = || { use std::os::fd::AsRawFd; if unsafe { libc::syncfs(dir.as_raw_fd()) } < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) } };
    for p in new { let to = home.join(p); if let Some(d) = to.parent() { dirs(home, d)? } std::fs::copy(from.join(p), fresh(&to))?; own(&fresh(&to)); } sync()?;
    let mut t = String::new(); for p in new { t += &format!("+{}\0", p.to_string_lossy()) } for p in gone { t += &format!("-{}\0", p.to_string_lossy()) } t += "\0end"; let tmp = fresh(list); std::fs::write(&tmp, &t)?; std::fs::rename(tmp, list)?; sync()?; apply(home, &t)?; sync()?; std::fs::remove_file(list)?; sync()
}
/// Holds the browser still for a moment, so that its files are copied as they were at one instant.
struct Still(Vec<i32>); impl Still { fn new() -> Still { use std::os::unix::fs::MetadataExt; let v: Vec<i32> = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| { let id = e.file_name().to_str()?.parse().ok()?; (e.metadata().ok()?.uid() == 1000 && std::fs::read_link(e.path().join("exe")).ok()?.to_string_lossy().ends_with("/chromium")).then_some(id) }).collect(); for p in &v { unsafe { libc::kill(*p, libc::SIGSTOP); } } Still(v) } }
impl Drop for Still { fn drop(&mut self) { for p in &self.0 { unsafe { libc::kill(*p, libc::SIGCONT); } } } }
/// Copy what changed to the stick. Safe to call at any time.
pub fn save() -> Result<(), String> {
    let _one = SAVING.lock().unwrap_or_else(|e| e.into_inner()); let Some(old) = SAVED.lock().unwrap().clone() else { return Ok(()) }; let home = Path::new(HOME); if scan(home) == old { return Ok(()) } if files::away() { return Err("the stick is unplugged".into()) }
    let e = |e: std::io::Error| e.to_string(); let snap = Path::new("/ram/snap"); let _ = std::fs::remove_dir_all(snap); let t0 = Instant::now();
    let (mut now, new) = { let _s = Still::new(); let now = scan(home); let new: Vec<PathBuf> = now.iter().filter(|(p, m)| old.get(*p) != Some(m)).map(|x| x.0.clone()).collect(); let mut ok = vec![]; for p in &new { let to = snap.join(p); if let Some(d) = to.parent() { std::fs::create_dir_all(d).map_err(e)? } match std::fs::copy(home.join(p), &to) { Ok(_) => ok.push(p.clone()), Err(x) if x.kind() == std::io::ErrorKind::NotFound => {} Err(x) => return Err(x.to_string()) } } (now, ok) }; let still = t0.elapsed();
    let have: HashSet<&PathBuf> = new.iter().collect(); let lost: Vec<PathBuf> = now.iter().filter(|(p, m)| old.get(*p) != Some(m) && !have.contains(p)).map(|x| x.0.clone()).collect(); for p in lost { now.remove(&p); } let gone: Vec<PathBuf> = old.keys().filter(|p| !now.contains_key(*p)).cloned().collect(); let size: u64 = new.iter().filter_map(|p| now.get(p)).map(|m| m.1).sum();
    let _g = STICK.lock().unwrap_or_else(|e| e.into_inner()); if full::script(&["space"]) != 0 || !full::mounted() { return Err("the browser's storage couldn't be opened".into()) }
    let r = commit(snap, Path::new(KEPT), list(), &new, &gone).map_err(e); full::script(&["leave"]); let _ = std::fs::remove_dir_all(snap); r?; *SAVED.lock().unwrap() = Some(now);
    log(&format!("saved {} files, {:.1} MB, held still {} ms, took {:.1} s", new.len(), size as f64 / 1e6, still.as_millis(), t0.elapsed().as_secs_f32())); Ok(())
}
/// While the browser is open, save every couple of minutes.
pub fn opened() { if OPEN.swap(true, Relaxed) { return } std::thread::spawn(|| { let (mut t, mut gap) = (Instant::now(), 45); while OPEN.load(Relaxed) { std::thread::sleep(Duration::from_secs(1)); if t.elapsed().as_secs() >= gap { gap = 120; if let Err(e) = save() { log(&format!("not saved: {e}")) } t = Instant::now() } } }); }
/// After it closes: save in the background, so Wisp is usable straight away.
pub fn closed() { OPEN.store(false, Relaxed); std::thread::spawn(|| if let Err(e) = save() { log(&format!("not saved: {e}")) }); }
/// Is there anything the stick hasn't got yet? Asked before switching off.
pub fn unsaved() -> bool { let b = SAVING.try_lock().is_err(); b || SAVED.lock().unwrap().as_ref().map_or(false, |o| *o != scan(Path::new(HOME))) }
/// Forget the copy in memory: the browser was updated or removed.
pub fn drop_pack(home: bool) { let _ = std::fs::remove_file(PACK); if home { let _ = std::fs::remove_dir_all(HOME); *SAVED.lock().unwrap() = None } *STATE.lock().unwrap() = At::Cold }

#[cfg(test)]
mod tests {
    use super::*;
    fn put(d: &Path, p: &str, t: &str) { let f = d.join(p); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, t).unwrap() } fn get(d: &Path, p: &str) -> Option<String> { std::fs::read_to_string(d.join(p)).ok() }
    fn place(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("wisp-ram-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
    #[test] fn ram_saves_all_changes() { let d = place("a"); let (s, h, l) = (d.join("s"), d.join("h"), d.join("l")); put(&h, "x/a", "1"); put(&h, "b", "1"); put(&s, "x/a", "2"); put(&s, "n/c", "3"); commit(&s, &h, &l, &["x/a".into(), "n/c".into()], &["b".into()]).unwrap(); assert_eq!((get(&h, "x/a"), get(&h, "n/c"), get(&h, "b")), (Some("2".into()), Some("3".into()), None)); assert!(!l.exists()); assert_eq!(scan(&h).len(), 2) }
    #[test] fn ram_cut_short_before_the_list() { let d = place("b"); let (h, l) = (d.join("h"), d.join("l")); put(&h, "a", "1"); put(&h, "a.~new", "half"); recover(&h, &l).unwrap(); assert_eq!((get(&h, "a"), get(&h, "a.~new")), (Some("1".into()), None)) }
    #[test] fn ram_cut_short_after_the_list() { let d = place("c"); let (h, l) = (d.join("h"), d.join("l")); put(&h, "a", "1"); put(&h, "a.~new", "2"); put(&h, "b", "2"); put(&h, "old", "1"); std::fs::write(&l, "+a\0+b\0-old\0\0end").unwrap(); recover(&h, &l).unwrap(); assert_eq!((get(&h, "a"), get(&h, "b"), get(&h, "old")), (Some("2".into()), Some("2".into()), None)); assert!(!l.exists()) }
    #[test] fn ram_damaged_list_changes_nothing() { let d = place("d"); let (h, l) = (d.join("h"), d.join("l")); put(&h, "a", "1"); put(&h, "a.~new", "2"); std::fs::write(&l, "+a\0-").unwrap(); recover(&h, &l).unwrap(); assert_eq!((get(&h, "a"), get(&h, "a.~new")), (Some("1".into()), None)) }
    #[test] fn ram_leaves_caches_out() { let d = place("e"); put(&d, "Default/Cookies", "1"); put(&d, "Default/Cache/x", "1"); put(&d, "Default/Service Worker/y", "1"); put(&d, "SingletonLock", "1"); assert_eq!(scan(&d).into_keys().collect::<Vec<_>>(), vec![PathBuf::from("Default/Cookies")]) }
}
