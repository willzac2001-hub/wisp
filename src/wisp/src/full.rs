//! The optional full browser: Chromium in a file of its own, for sites our browser can't manage. It's only
//! read from the stick while it's open. This part downloads it, makes room for it, and starts it.
use crate::{files, settings, ui}; use std::io::{Read, Seek, SeekFrom, Write}; use std::path::{Path, PathBuf}; use std::sync::Mutex;

#[derive(Default, Clone)] pub struct State { pub busy: bool, pub line: String, pub done: f32 }
pub static STATE: Mutex<State> = Mutex::new(State { busy: false, line: String::new(), done: 0.0 });
struct News { version: String, kernel: String, size: u64, hash: String }
fn kernel() -> String { std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().into() }
pub fn version() -> Option<String> { settings::get("full_version").filter(|v| !v.is_empty()) }
/// A newer one seen by the daily look, if any.
pub fn waiting() -> Option<String> { settings::get("full_new").filter(|v| !v.is_empty() && version().map_or(false, |h| h != *v)) }
fn short(v: &str) -> &str { v.split('.').next().unwrap_or(v) }

fn check() -> Result<News, String> {
    let r = crate::web::net::get(&format!("{}/full.txt", crate::update::base_for("full-browser")?), None, None, "text/plain", 1 << 16)?; if r.status == 404 { return Err("The full browser hasn't been published at your update address yet".into()) } if r.status != 200 { return Err(format!("the download address answered with error {}", r.status)) } if !r.url.starts_with("https://") { return Err("the download address sent us somewhere insecure".into()) }
    let t = String::from_utf8_lossy(&r.body).to_string(); if t.lines().next() != Some("wisp-full 1") { return Err("that address doesn't hold a full browser".into()) } let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string(); let f = get("file full.sfs "); let (z, h) = f.split_once(' ').ok_or("the download list is damaged")?;
    if h.len() != 64 || get("version ").is_empty() { return Err("the download list is damaged".into()) } Ok(News { version: get("version "), kernel: get("kernel "), size: z.parse().map_err(|_| "the download list is damaged")?, hash: h.to_lowercase() })
}
/// Quiet daily look, only if it's installed: browsers need their security fixes.
pub fn look() { if version().is_some() { std::thread::spawn(|| if let Ok(n) = check() { settings::put("full_new", &n.version); ui::wake() }); } }

pub fn script(a: &[&str]) -> i32 { std::process::Command::new("/bin/full").args(a).status().ok().and_then(|s| s.code()).unwrap_or(1) }
pub fn mounted() -> bool { std::fs::read_to_string("/proc/mounts").map_or(false, |m| m.lines().any(|l| l.split(' ').nth(1) == Some("/data"))) }
pub fn free(p: &Path) -> u64 { let mut s: libc::statvfs = unsafe { std::mem::zeroed() }; let c = std::ffi::CString::new(p.to_string_lossy().as_bytes()).unwrap(); if unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { 0 } }

/// Turn the unused part of the Wisp stick into extra space. Only ever done to a stick that carries Wisp's own mark,
/// with nothing but Wisp's one partition on it.
pub fn make_space() -> Result<(), String> {
    if crate::host::folder() { return if script(&["space"]) == 0 && mounted() { Ok(()) } else { Err("Wisp's folder on this PC couldn't be opened".into()) } }
    // Already there: an installed Wisp (beside Windows, or a whole drive) has its data partition from the start.
    if script(&["space"]) == 0 && mounted() { return Ok(()) }
    let part = std::fs::read_to_string("/run/stick").unwrap_or_default().trim().to_string(); if part.is_empty() || files::away() { return Err("the Wisp stick isn't plugged in".into()) }
    let sys = std::fs::canonicalize(format!("/sys/class/block/{part}")).map_err(|e| e.to_string())?; let disk = sys.parent().and_then(|p| p.file_name()).ok_or("no disk")?.to_string_lossy().to_string(); if std::fs::read_to_string(sys.join("partition")).unwrap_or_default().trim() != "1" { return Err("this isn't a standard Wisp stick".into()) }
    let sectors: u64 = std::fs::read_to_string(format!("/sys/class/block/{disk}/size")).ok().and_then(|s| s.trim().parse().ok()).ok_or("can't tell how big the stick is")?;
    let io = |e: std::io::Error| format!("couldn't set up the stick: {e}"); let mut f = std::fs::OpenOptions::new().read(true).write(true).open(format!("/dev/{disk}")).map_err(io)?; let mut b = [0u8; 512]; f.read_exact(&mut b).map_err(io)?;
    let (start, len) = plan(&b, sectors)?; let dev = format!("/dev/{disk}{}2", if disk.ends_with(|c: char| c.is_ascii_digit()) { "p" } else { "" });
    let fresh = b[462..478].iter().all(|x| *x == 0) || blank(&dev); if b[462..478].iter().all(|x| *x == 0) {
        let _ = std::fs::write(files::home().join("system/stick-before.bin"), b); entry(&mut b, start, len); f.seek(SeekFrom::Start(0)).map_err(io)?; f.write_all(&b).map_err(io)?; f.sync_all().map_err(io)?;
    }
    if !Path::new(&dev).exists() { add(&f, start as i64 * 512, len as i64 * 512, 2).map_err(io)?; for _ in 0..20 { if Path::new(&dev).exists() { break } std::thread::sleep(std::time::Duration::from_millis(100)) } }
    if script(&["space"]) == 0 && mounted() { return Ok(()) }
    if !fresh { return Err("the browser's part of the stick is damaged. To start it afresh, type this in the Terminal: full remove all".into()) }
    let o = std::process::Command::new("/drv/tools/mke2fs").env("LD_LIBRARY_PATH", "/drv/tools").args(["-q", "-F", "-t", "ext4", "-m", "0", "-L", "WISPDATA", "-E", "lazy_itable_init=1,lazy_journal_init=1", &dev]).output().map_err(io)?; if !o.status.success() { return Err(format!("couldn't prepare the stick: {}", String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("unknown problem"))) }
    if script(&["space"]) == 0 && mounted() { Ok(()) } else { Err("couldn't open the new space on the stick".into()) }
}
/// Nothing there yet, for example because setting up was interrupted or it was wiped.
fn blank(dev: &str) -> bool { let mut b = vec![0u8; 4096]; std::fs::File::open(dev).and_then(|mut f| f.read_exact(&mut b)).is_ok() && b.iter().all(|x| *x == 0) }
/// Wipe the start of a damaged extra space, so the next install makes a new one.
fn wipe() { let us = std::fs::read_to_string("/run/stick").unwrap_or_default().trim().trim_end_matches(|c: char| c.is_ascii_digit()).to_string(); let us = if us.is_empty() { us } else { format!("/dev/{us}") }; let Ok(o) = std::process::Command::new("/bin/blkid").output() else { return }; if let Some(d) = String::from_utf8_lossy(&o.stdout).lines().find(|l| l.contains("LABEL=\"WISPDATA\"") && !us.is_empty() && l.starts_with(&us)).and_then(|l| l.split(':').next()) { if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(d) { let _ = f.write_all(&[0u8; 8192]); let _ = f.sync_all(); } } }
/// Where the extra space goes: (first sector, length). Refuses anything that isn't plainly a Wisp stick with free room.
pub fn plan(b: &[u8; 512], sectors: u64) -> Result<(u32, u32), String> {
    let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()); if b[510] != 0x55 || b[511] != 0xaa || n(440) != 0x5749_5350 { return Err("this isn't a standard Wisp stick".into()) } if b[478..510].iter().any(|x| *x != 0) { return Err("the stick has other partitions on it, so Wisp left it alone".into()) }
    let end = n(454) as u64 + n(458) as u64; if n(454) == 0 || end > sectors { return Err("this isn't a standard Wisp stick".into()) } if b[462..478].iter().any(|x| *x != 0) { let (s, l) = (n(470) as u64, n(474) as u64); if b[466] == 0x83 && s >= end && s + l <= sectors { return Ok((s as u32, l as u32)) } return Err("the stick has another partition on it, so Wisp left it alone".into()) }
    let start = (end + 2047) / 2048 * 2048; let len = sectors.min(u32::MAX as u64).saturating_sub(start) / 2048 * 2048; if len < 2 << 20 { return Err("small".into()) } Ok((start as u32, len as u32))
}
pub fn entry(b: &mut [u8; 512], start: u32, len: u32) { b[462..478].copy_from_slice(&[0, 0xfe, 0xff, 0xff, 0x83, 0xfe, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0]); b[470..474].copy_from_slice(&start.to_le_bytes()); b[474..478].copy_from_slice(&len.to_le_bytes()) }
/// Tell the kernel about a partition without it having to re-read a disk that's in use.
fn add(f: &std::fs::File, start: i64, len: i64, no: i32) -> std::io::Result<()> {
    #[repr(C)] struct Part { start: i64, len: i64, no: i32, dev: [u8; 64], vol: [u8; 64] } #[repr(C)] struct Arg { op: i32, flags: i32, len: i32, data: *mut libc::c_void } use std::os::fd::AsRawFd;
    let mut p = Part { start, len, no, dev: [0; 64], vol: [0; 64] }; let mut a = Arg { op: 1, flags: 0, len: std::mem::size_of::<Part>() as i32, data: &mut p as *mut _ as _ }; if unsafe { libc::ioctl(f.as_raw_fd(), 0x1269 as _, &mut a) } < 0 { let e = std::io::Error::last_os_error(); if e.raw_os_error() != Some(libc::EBUSY) { return Err(e) } } Ok(())
}

fn install(say: &dyn Fn(String, f32)) -> Result<String, String> {
    say("Looking for the full browser…".into(), 0.0); let n = check()?; if n.kernel != kernel() { return Err(format!("it was made for a different version of Wisp. {}", if crate::update::check().map_or(false, |u| crate::update::newer(&u.version, crate::update::VERSION)) { "Update Wisp first, then try again" } else { "On GitHub, run “Publish full browser” again" })) }
    say("Making room…".into(), 0.0); let _g = crate::ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); let roomy = match make_space() { Ok(()) => true, Err(e) if e == "small" => false, Err(e) => return Err(e) }; let dir: PathBuf = if roomy { "/data".into() } else { files::home().join("wisp") }; let p = dir.join("full.sfs");
    if !roomy && version().is_some() { let _ = std::fs::remove_file(&p); } if free(&dir) < n.size + (8 << 20) { return Err(format!("there isn't enough room in storage. It needs about {} MB", n.size >> 20)) }
    let t = dir.join("full.new"); let r = crate::update::fetch(&format!("{}/full.sfs", crate::update::base_for("full-browser")?), &t, n.size, &n.hash, &|have| say(format!("Downloading {:.0} of {:.0} MB", have as f64 / 1e6, n.size as f64 / 1e6), have as f32 / n.size as f32)); if let Err(e) = r { let _ = std::fs::remove_file(&t); return Err(e) }
    std::fs::rename(&t, &p).map_err(|e| e.to_string())?; unsafe { libc::sync() } settings::put("full_version", &n.version); settings::put("full_new", ""); Ok(format!("The full browser (Chromium {}) is ready", short(&n.version)))
}
/// Download or update it in the background; progress is in STATE.
pub fn start() { { let mut s = STATE.lock().unwrap(); if s.busy { return } if running() { s.line = "Close the full browser first (Super+Q in it), then try again.".into(); return } *s = State { busy: true, line: "Starting…".into(), done: 0.0 } } std::thread::spawn(|| { let r = install(&|l, d| { { let mut s = STATE.lock().unwrap(); s.line = l; s.done = d } ui::wake() }); { let _g = crate::ram::STICK.lock(); if mounted() { script(&["leave"]); } } if r.is_ok() { crate::ram::drop_pack(false); crate::ram::warm() } *STATE.lock().unwrap() = State { busy: false, line: match r { Ok(t) => t + ".", Err(e) => format!("Couldn't get the full browser: {}.", e.trim_end_matches('.')) }, done: 0.0 }; ui::wake() }); }
/// Delete the browser, and with `all` the logins and history it kept.
pub fn remove(all: bool) -> String { if STATE.lock().unwrap().busy { return "It's busy downloading".into() } if running() { return "Close the full browser first".into() } crate::ram::drop_pack(all); let _g = crate::ram::STICK.lock(); let sp = script(&["space"]) == 0 && mounted(); if sp { let _ = std::fs::remove_file("/data/full.sfs"); if all { let _ = std::fs::remove_dir_all("/data/home"); } script(&["leave"]); } else if all { wipe() } let _ = std::fs::remove_file(files::home().join("wisp/full.sfs")); settings::put("full_version", ""); settings::put("full_new", ""); if all { "The full browser and everything it kept are deleted" } else { "The full browser is deleted. Its logins are kept in case you want it again" }.into() }
/// Addresses go through small scripts, so anything a script could misread is left out.
pub fn clean(u: &str) -> String { u.chars().filter(|c| !c.is_whitespace() && !c.is_control() && !"\"'`$\\*?[]".contains(*c)).collect() }
/// The child process that shows it. Wisp must have let go of the screen and keyboard.
pub fn open(url: &str) -> std::io::Result<std::process::Child> {
    let app = url.strip_prefix("app:").map(|a| a.split(':').next().unwrap_or(a)).and_then(crate::packs::known).map_or(String::new(), |a| crate::packs::site(a.id).map_or(a.id.into(), |w| format!("web:{w}")));
    let z = crate::clock::ZONES.get(settings::num("zone").unwrap_or(0) as usize).map_or("Europe/London", |z| z.2); let url: String = if url.starts_with("http://") || url.starts_with("https://") { clean(url) } else { String::new() };
    std::process::Command::new("/bin/full").arg("run").env("WISP_DARK", if settings::num("full_dark") == Some(1) { "1" } else { "" }).env("WISP_SEARCH", search_policy()).env("WISP_APP", app).env("WISP_FLAGS", url).env("WISP_RAM", if crate::ram::ready() { "1" } else { "" }).env("TZ", z).env("WISP_SOUND", crate::sound::picked()).env("WISP_SCALE", ((full_scale() + 99) / 100).to_string()).env("WISP_ZOOM", { let s = full_scale(); let w = (s + 99) / 100 * 100; if s == w { String::new() } else { format!("{:.2}", s as f64 / w as f64) } }).env("WISP_LAYOUT", if settings::num("keyboard").unwrap_or(0) == 1 { "us" } else { "gb" }).env("WISP_NATURAL", if settings::num("pad_natural").unwrap_or(1) == 1 { "enabled" } else { "disabled" }).env("WISP_BAR", if settings::num("full_bar").unwrap_or(1) == 0 { "invisible" } else { "dock" }).env("WISP_BAR_BG", format!("{:06x}", crate::theme::bar() & 0xffffff)).env("WISP_BAR_FG", format!("{:06x}", crate::theme::bar_txt() & 0xffffff)).env("WISP_BAR_HI", format!("{:06x}", crate::theme::bar_hi() & 0xffffff)).spawn()
}
/// What was last opened there, for the button that goes back to it.
static SHOWN: Mutex<&str> = Mutex::new("Full browser");
pub fn note(url: &str) { if let Some(a) = url.strip_prefix("app:") { if let Some(a) = crate::packs::known(a) { *SHOWN.lock().unwrap() = a.name } } else if !url.is_empty() || !running() { *SHOWN.lock().unwrap() = "Full browser" } }
pub fn shown() -> &'static str { *SHOWN.lock().unwrap() }
static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn running() -> bool { RUNNING.load(std::sync::atomic::Ordering::Relaxed) }
/// The browser's home folder, seen from here.
fn den() -> &'static str { if Path::new("/ram/home").exists() { "/ram/home" } else if mounted() { "/data/home" } else { "/tmp/fullhome/home" } }
/// Open one of the two pipes shared with the browser's side. Nothing else is accepted in its place.
fn pipe(name: &str, flags: i32) -> Option<std::fs::File> { use std::os::unix::fs::{FileTypeExt, OpenOptionsExt}; let f = std::fs::OpenOptions::new().read(flags == 0).write(flags != 0).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC).open(format!("{}/{name}", den())).ok()?; f.metadata().ok()?.file_type().is_fifo().then_some(f) }
/// Ask the open browser to do something: "open ADDRESS", "volume 40" or "quit".
/// Copy and paste between Wisp and the full browser (and apps open beside it): Wisp's clipboard goes in when the browser is shown,
/// and the browser's comes back when you return to Wisp.
pub fn clip_in(t: String) { if t.is_empty() { return } std::thread::spawn(move || { use std::os::unix::fs::OpenOptionsExt;
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open("/run/wisp-clip") { let _ = f.write_all(t.as_bytes()); } else { return }
    for _ in 0..60 { if script(&["clip", "in"]) == 0 { break } std::thread::sleep(std::time::Duration::from_millis(500)) } let _ = std::fs::remove_file("/run/wisp-clip"); }); }
pub fn clip_out() -> Option<String> { let _ = std::fs::remove_file("/run/wisp-clip-out"); if script(&["clip", "out"]) != 0 { return None } let t = std::fs::read_to_string("/run/wisp-clip-out").ok()?; let _ = std::fs::remove_file("/run/wisp-clip-out"); (!t.is_empty()).then_some(t) }
pub fn tell(m: &str) -> bool { pipe(".wisp-in", 1).map_or(false, |mut f| f.write_all(format!("{}\n", m.replace('\n', " ")).as_bytes()).is_ok()) }
/// What the bar at the bottom of the full browser shows, one thing a line: Wi-Fi, battery, clock. It's kept in memory, where
/// the browser's side can read it but not change it.
/// Shown on the browser's bar for a few seconds after the volume changes there.
pub static VOL_SHOWN: std::sync::Mutex<Option<(i64, std::time::Instant)>> = std::sync::Mutex::new(None);
/// A volume key pressed in the browser: Wisp changes it (so Bluetooth headphones work too) and the bar shows the new level.
pub fn vol_key(k: &str) { let Some(v) = volume() else { return }; static HUSH: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(40); let n = match k { "up" => (v + 5).min(100), "down" => (v - 5).max(0), _ => if v > 0 { HUSH.store(v, std::sync::atomic::Ordering::Relaxed); 0 } else { HUSH.load(std::sync::atomic::Ordering::Relaxed).max(20) } }; set_volume(n); *VOL_SHOWN.lock().unwrap() = Some((n, std::time::Instant::now())) }
pub fn status(was: &mut String) {
    let i = crate::power::info(); let net = match &i.wifi { Some((n, d, _)) => format!("{n}{}", if *d != 0 && *d < -75 { " (weak)" } else { "" }), None => if settings::online() { "Online".into() } else { "Offline".into() } };
    let net: String = net.chars().filter(|c| !c.is_control()).take(24).collect(); let bat = i.bat.as_ref().map_or(String::new(), |b| format!("{}%{}", b.pct, if b.status == "Charging" { " charging" } else { "" })); let vol = match *VOL_SHOWN.lock().unwrap() { Some((v, t)) if t.elapsed().as_secs() < 3 => if v == 0 { "Sound off".to_string() } else { format!("Volume {v}%{}", if crate::sound::is_bt() { " (Bluetooth)" } else { "" }) }, _ => String::new() }; let t = format!("{net}\n{bat}\n{}   {}\n{vol}\n", crate::clock::date(), crate::clock::hm());
    if t != *was { let _ = std::fs::write("/etc/wisp-status.new", &t).and_then(|_| std::fs::rename("/etc/wisp-status.new", "/etc/wisp-status")); *was = t }
}
/// Listens for Super+Tab, or a click on the bar, in the browser. The answer is what to show: "flip", "pc" or "net".
#[derive(Default)] pub struct Flip(Option<std::fs::File>);
impl Flip { pub fn pressed(&mut self) -> Option<String> { use std::os::unix::fs::MetadataExt; let now = std::fs::symlink_metadata(format!("{}/.wisp-out", den())).ok().map(|m| (m.dev(), m.ino()));
        // The browser's side makes a new pipe each time it opens, so never go on listening to an old one.
        if self.0.as_ref().and_then(|f| f.metadata().ok()).map(|m| (m.dev(), m.ino())) != now { self.0 = pipe(".wisp-out", 0) } let mut b = [0u8; 64]; match self.0.as_mut()?.read(&mut b) { Ok(n) if n > 0 => Some(String::from_utf8_lossy(&b[..n]).lines().last().unwrap_or("").to_string()), _ => None } } }
pub fn volume() -> Option<i64> { if !running() || crate::sound::is_bt() { if let Some(v) = crate::sound::volume() { return Some(v) } } if !Path::new("/ram/home").exists() { return None } Some(std::fs::read_to_string("/ram/home/.wisp-volume").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(60).clamp(0, 100)) }
pub fn set_volume(v: i64) { if crate::sound::is_bt() { crate::sound::set_volume(v); return } if running() && tell(&format!("volume {v}")) { return } if crate::sound::ready() { crate::sound::set_volume(v) } if !Path::new("/ram/home").exists() { return } let p = "/ram/home/.wisp-volume"; let _ = std::fs::remove_file(p); if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(p) { let _ = write!(f, "{v}"); let _ = std::os::unix::fs::chown(p, Some(1000), Some(1000)); } }
/// Show it and wait until it closes.
pub fn session(url: &str) -> Option<String> {
    let ram = crate::ram::ready(); RUNNING.store(true, std::sync::atomic::Ordering::Relaxed); if !ram && crate::ram::save().is_ok() { crate::ram::drop_pack(true) } if ram { crate::ram::opened() } let _g = if ram { None } else { Some(crate::ram::STICK.lock()) };
    let m = match open(url).and_then(|mut k| k.wait()) { Ok(s) => problem(s.code().unwrap_or(9)), Err(e) => Some(format!("Couldn't start the full browser: {e}")) }; RUNNING.store(false, std::sync::atomic::Ordering::Relaxed); if ram { crate::ram::closed() } m
}
/// Chromium's managed-policy file for the search engine chosen in Settings, or empty for Chromium's own choice.
/// A policy (rather than Chromium's settings) is something Chromium never resets, after an update or otherwise.
pub fn search_policy() -> String { let mut kv: Vec<String> = vec![];
    if settings::num("full_quiet").unwrap_or(1) == 1 { for k in ["MetricsReportingEnabled", "UrlKeyedAnonymizedDataCollectionEnabled", "SearchSuggestEnabled", "AlternateErrorPagesEnabled", "SpellCheckServiceEnabled", "TranslateEnabled", "BackgroundModeEnabled", "PromotionalTabsEnabled", "ShoppingListEnabled", "FeedbackSurveysEnabled", "UserFeedbackAllowed"] { kv.push(format!("\"{k}\":false")) } kv.push("\"NetworkPredictionOptions\":2".into()); }
    let e = match settings::num("full_search").unwrap_or(0) { 1 => Some(("Brave", "brave", "https://search.brave.com/search?q={searchTerms}", "https://search.brave.com/api/suggest?q={searchTerms}")), 2 => Some(("DuckDuckGo", "duckduckgo.com", "https://duckduckgo.com/?q={searchTerms}", "https://duckduckgo.com/ac/?q={searchTerms}&type=list")), 3 => Some(("Google", "google.com", "https://www.google.com/search?q={searchTerms}", "https://www.google.com/complete/search?client=chrome&q={searchTerms}")), 4 => Some(("Bing", "bing.com", "https://www.bing.com/search?q={searchTerms}", "https://www.bing.com/osjson.aspx?query={searchTerms}")), 5 => Some(("Startpage", "startpage.com", "https://www.startpage.com/do/search?q={searchTerms}", "")), 6 => Some(("Ecosia", "ecosia.org", "https://www.ecosia.org/search?q={searchTerms}", "https://ac.ecosia.org/autocomplete?q={searchTerms}&type=list")), _ => None };
    if let Some((n, k, u, s)) = e { kv.push("\"DefaultSearchProviderEnabled\":true".into()); kv.push(format!("\"DefaultSearchProviderName\":\"{n}\"")); kv.push(format!("\"DefaultSearchProviderKeyword\":\"{k}\"")); kv.push(format!("\"DefaultSearchProviderSearchURL\":\"{u}\"")); if !s.is_empty() { kv.push(format!("\"DefaultSearchProviderSuggestURL\":\"{s}\"")) } }
    if kv.is_empty() { String::new() } else { format!("{{{}}}", kv.join(",")) } }
pub fn problem(code: i32) -> Option<String> { match code { 0 => None, 3 => Some("The full browser has no graphics driver for this PC yet. Save a hardware report (About page) so it can be added.".into()), 4 => Some("The full browser was made for another version of Wisp. Update it in Settings, Browser.".into()), 5 => Some("The full browser isn't installed, or Wisp's storage is unplugged.".into()), c => Some(format!("The full browser stopped unexpectedly ({c}). A hardware report will include what went wrong.")) } }
pub fn cli(a: &[String]) -> i32 {
    match a.first().map(|s| s.as_str()) {
        Some("install" | "update") => { let r = install(&|l, _| { print!("\r{l}          "); let _ = std::io::stdout().flush(); }); if mounted() { script(&["leave"]); } crate::ctl::send("reload"); match r { Ok(t) => { println!("\n{t}."); 0 } Err(e) => { eprintln!("\nCouldn't get it: {}.", e.trim_end_matches('.')); 1 } } }
        Some("remove") => { println!("{}.", remove(a.get(1).map_or(false, |x| x == "all"))); crate::ctl::send("reload"); 0 }
        Some(u) if u.contains('.') => crate::ctl::send(&format!("full {}", if u.contains("://") { u.into() } else { format!("https://{u}") })), None => crate::ctl::send("full"),
        _ => { println!("full                 open the full browser (Chromium)\nfull example.com     open a site in it\nfull install         download it (about 330 MB)\nfull update          get the newest version\nfull remove          delete it (full remove all: its logins too)"); 0 } }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn disk(p1: (u32, u32)) -> [u8; 512] { let mut b = [0u8; 512]; b[510] = 0x55; b[511] = 0xaa; b[440..444].copy_from_slice(&0x5749_5350u32.to_le_bytes()); b[450] = 0xc; b[454..458].copy_from_slice(&p1.0.to_le_bytes()); b[458..462].copy_from_slice(&p1.1.to_le_bytes()); b }
    #[test] fn uses_only_free_space() { let b = disk((2048, 1046528)); assert_eq!(plan(&b, 61440000), Ok((1048576, 61440000 - 1048576))); assert_eq!(plan(&b, 1048576), Err("small".into())); assert!(plan(&b, 100000).is_err()) }
    #[test] fn leaves_other_disks_alone() { let mut b = disk((2048, 1046528)); b[440] = 1; assert!(plan(&b, 61440000).is_err()); let mut b = disk((2048, 1046528)); b[466] = 7; b[470] = 1; assert!(plan(&b, 61440000).is_err()); let mut b = disk((2048, 1046528)); b[482] = 0x83; assert!(plan(&b, 61440000).is_err()); assert!(plan(&[0; 512], 61440000).is_err()) }
    #[test] fn finds_its_own_again() { let mut b = disk((2048, 1046528)); let (s, l) = plan(&b, 61440000).unwrap(); entry(&mut b, s, l); assert_eq!(plan(&b, 61440000), Ok((s, l))); assert!(b[478..510].iter().all(|x| *x == 0)) }
}

/// How big the full browser and its apps draw: Settings > Screen and power > Size of full apps, else Wisp's own size.
fn full_scale() -> i32 { match crate::settings::num("full_scale").unwrap_or(0) { s @ 100..=400 => s as i32, _ => crate::ui::SCALE.load(std::sync::atomic::Ordering::Relaxed) as i32 }.clamp(100, 400) }
