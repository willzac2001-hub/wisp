//! Passwords: the lock screen, and the encrypted safe that documents, settings, Wi-Fi and logins can be kept in.
//! The locking away itself is done by cryptsetup, in its standard format (see src/system/safe). This part moves files in
//! and out carefully: the originals are only deleted after a restart has shown that the password really opens the safe.
use crate::{clone, files, full, gfx::*, ram, settings, ui, ui::*}; use std::io::{Seek, Write}; use std::path::{Path, PathBuf}; use std::sync::{mpsc, Mutex}; use std::time::{Duration, Instant};

const FLAG: &str = "wisp/safe"; const OPEN: &str = "/run/safe.open"; const LATER: &str = "/run/safe.later";
/// What goes in the safe: where it's normally seen, and its name inside.
const TREES: [(&str, &str); 4] = [("/usb/Documents", "Documents"), ("/usb/Apps", "Apps"), ("/usb/system", "system"), ("/data/home", "home")];
/// Everyday choices the lock screen needs. Only these are ever kept outside the safe.
const PLAIN: [&str; 12] = ["theme", "scale", "wall", "keyboard", "caps", "zone", "clock12", "ptr", "scroll", "pad_tap", "pad_natural", "lefty"];
pub const LEAST: usize = 4; pub const LEAST_SAFE: usize = 8;

fn flag() -> String { std::fs::read_to_string(files::home().join(FLAG)).unwrap_or_default().trim().into() }
/// Is there a safe in use? One that was only just made doesn't count until the next start.
pub fn exists() -> bool { files::home().join(FLAG).exists() && !Path::new(LATER).exists() }
pub fn open_now() -> bool { Path::new(OPEN).exists() }
/// Everything is still locked away.
pub fn shut() -> bool { exists() && !open_now() }
/// Run the helper, giving it text on its standard input.
fn ask(a: &[&str], text: &str) -> i32 { use std::process::*; let Ok(mut c) = Command::new("/bin/safe").args(a).stdin(Stdio::piped()).stdout(Stdio::null()).spawn() else { return 1 }; if let Some(mut i) = c.stdin.take() { let _ = i.write_all(text.as_bytes()); } c.wait().ok().and_then(|s| s.code()).unwrap_or(1) }

// ------------------------------------------------------------ the lock screen's own check
fn lock_file() -> PathBuf { files::home().join("system/lock") }
const TURNS: u32 = 600_000;
fn hash(pw: &str, salt: &[u8], n: u32) -> [u8; 32] { let mut o = [0; 32]; ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA256, std::num::NonZeroU32::new(n.max(1)).unwrap(), salt, pw.as_bytes(), &mut o); o }
fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
fn unhex(s: &str) -> Vec<u8> { s.as_bytes().chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect() }
fn line(pw: &str) -> Result<String, String> { use ring::rand::SecureRandom; let mut salt = [0u8; 16]; ring::rand::SystemRandom::new().fill(&mut salt).map_err(|_| "this PC couldn't make a random number")?; Ok(format!("wisp-lock 1 {TURNS} {} {}\n", hex(&salt), hex(&hash(pw, &salt, TURNS)))) }
fn matches(t: &str, pw: &str) -> bool { let f: Vec<&str> = t.split_whitespace().collect(); if f.len() != 5 || f[0] != "wisp-lock" { return false } let (Ok(n), salt, want) = (f[2].parse::<u32>(), unhex(f[3]), unhex(f[4])) else { return false }; ring::pbkdf2::verify(ring::pbkdf2::PBKDF2_HMAC_SHA256, std::num::NonZeroU32::new(n.max(1)).unwrap(), &salt, pw.as_bytes(), &want).is_ok() }
/// Kept in memory, so that the lock still works with the stick unplugged and can't be got round by changing the file.
static KNOWN: Mutex<Option<String>> = Mutex::new(None);
pub fn load() { let t = std::fs::read_to_string(lock_file()).ok().filter(|t| t.starts_with("wisp-lock")); *KNOWN.lock().unwrap() = t; }
pub fn has_password() -> bool { KNOWN.lock().unwrap().is_some() }
fn right(pw: &str) -> bool { let t = KNOWN.lock().unwrap().clone(); t.map_or(false, |t| matches(&t, pw)) }
fn keep(pw: &str) -> Result<(), String> { let t = line(pw)?; files::write_safe(&lock_file(), t.as_bytes())?; *KNOWN.lock().unwrap() = Some(t); Ok(()) }

// ------------------------------------------------------------ moving files in and out
fn junk(p: &Path) -> bool { let n = p.file_name().unwrap_or_default().to_string_lossy().to_string(); n.starts_with("~saving-") || n.starts_with(DOOMED) || n.starts_with("~arriving-") || n.ends_with(".~new") || n == "speed-test.tmp" || n == "System Volume Information" || p.starts_with(".cache") }
fn io(e: std::io::Error) -> String { match e.raw_os_error() { Some(libc::ENOSPC) => "there isn't enough room".into(), Some(libc::EIO) => "the drive stopped answering".into(), _ => e.to_string() } }
/// Copy a file, with its date, so that it's either all there or not there at all.
fn bring(a: &Path, b: &Path, on: &mut dyn FnMut(u64)) -> Result<clone::Hash, String> {
    if let Some(d) = b.parent() { std::fs::create_dir_all(d).map_err(io)? } let t = b.with_file_name(format!("{}.~new", b.file_name().unwrap_or_default().to_string_lossy())); let h = clone::copy(a, &t, on).map_err(io)?;
    let f = std::fs::OpenOptions::new().write(true).open(&t).map_err(io)?; if let Ok(m) = a.metadata().and_then(|m| m.modified()) { let _ = f.set_modified(m); } f.sync_all().map_err(io)?; drop(f); std::fs::rename(&t, b).map_err(io)?; Ok(h)
}
fn same(a: &Path, b: &Path) -> bool { let (Ok(x), Ok(y)) = (a.metadata(), b.metadata()) else { return false }; y.is_file() && x.len() == y.len() && matches!((clone::sum(a, &mut |_| {}), clone::sum(b, &mut |_| {})), (Ok(x), Ok(y)) if x.as_ref() == y.as_ref()) }
/// Write over files before deleting them, so that ordinary undelete tools find nothing. Each one is renamed first, and
/// that's saved to the drive before anything is blanked: if the power goes halfway, a blanked file can't pass for a real one.
fn wipe(v: &[PathBuf]) {
    let mut n = 0; let v: Vec<PathBuf> = v.iter().filter_map(|p| { if doomed(p) { return Some(p.clone()) } let to = loop { n += 1; let t = p.with_file_name(format!("{DOOMED}{n}.tmp")); if !t.exists() { break t } }; std::fs::rename(p, &to).ok().map(|_| to) }).collect(); unsafe { libc::sync() }
    let z = vec![0u8; 1 << 20]; for p in &v { if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(p) { let mut n = f.metadata().map_or(0, |m| m.len()); let _ = f.rewind(); while n > 0 { let k = n.min(z.len() as u64) as usize; if f.write_all(&z[..k]).is_err() { break } n -= k as u64 } } } unsafe { libc::sync() } for p in &v { let _ = std::fs::remove_file(p); }
}
const DOOMED: &str = "~wiping-";
fn doomed(p: &Path) -> bool { p.file_name().map_or(false, |n| n.to_string_lossy().starts_with(DOOMED)) }
/// Take everything in `from` into `to`, then clear `from`. Nothing is deleted until it's been compared with its copy.
/// `first`: these are the originals, so they win over an earlier copy. Otherwise they're new arrivals, and both are kept.
fn settle(from: &Path, to: &Path, first: bool, say: &mut dyn FnMut(u64)) -> Result<usize, String> {
    let mut done = vec![]; let mut dirs = vec![]; let mut came = 0;
    for (p, _, dir) in clone::walk(from, &|_| false) { let a = from.join(&p); if dir { dirs.push(a); continue } if junk(&p) { done.push(a); continue } let mut b = to.join(&p);
        if !same(&a, &b) { if b.exists() && !first { b = files::free_name(b.parent().unwrap(), &b.file_name().unwrap().to_string_lossy()) } bring(&a, &b, say)?; if !same(&a, &b) { return Err(format!("{} didn't copy properly", p.display())) } came += 1 } done.push(a) }
    unsafe { libc::sync() } wipe(&done); dirs.sort(); for d in dirs.iter().rev() { let _ = std::fs::remove_dir(d); } unsafe { libc::sync() } Ok(came)
}
/// Copy whole folders and read every file back to check it.
fn copy_all(v: &[(PathBuf, PathBuf)], say: &dyn Fn(String, f32)) -> Result<(), String> {
    let mut jobs = vec![]; for (a, b) in v { std::fs::create_dir_all(b).map_err(io)?; for (p, n, dir) in clone::walk(a, &junk) { if dir { std::fs::create_dir_all(b.join(&p)).map_err(io)? } else { jobs.push((a.join(&p), b.join(&p), n)) } } }
    let all = jobs.iter().map(|j| j.2).sum::<u64>().max(1); let mb = |n: u64| n as f64 / 1e6; let mut have = 0; let mut sums = vec![];
    for (a, b, _) in &jobs { match bring(a, b, &mut |n| { have += n; say(format!("Copying {:.0} of {:.0} MB", mb(have), mb(all)), have as f32 / all as f32 * 0.6) }) { Ok(h) => sums.push((b.clone(), h)), Err(_) if !a.exists() => {} Err(e) => return Err(format!("{}: {e}", a.file_name().unwrap_or_default().to_string_lossy())) } }
    unsafe { libc::sync() } let _ = std::fs::write("/proc/sys/vm/drop_caches", "1"); let mut have = 0;
    for (b, h) in &sums { let g = clone::sum(b, &mut |n| { have += n; say(format!("Checking {:.0} of {:.0} MB", mb(have), mb(all)), 0.6 + have as f32 / all as f32 * 0.35) }).map_err(io)?; if g.as_ref() != h.as_ref() { return Err(format!("{} didn't copy properly", b.file_name().unwrap_or_default().to_string_lossy())) } } Ok(())
}
fn size(p: &Path) -> u64 { clone::walk(p, &junk).iter().map(|x| (x.1 + 8191) / 4096 * 4096).sum() }

// ------------------------------------------------------------ opening, at the start or when the stick comes back
#[derive(Debug, PartialEq)] enum Bad { Wrong, Other(String) }
static LINE: Mutex<String> = Mutex::new(String::new());
fn note(t: &str) { { let mut l = LINE.lock().unwrap(); if *l == t { return } *l = t.into() } ui::wake() }
/// Returns a message to show on the desktop, if there's something to tell.
fn unlock(pw: &str) -> Result<Option<String>, Bad> {
    let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); let o = |t: &str| Err(Bad::Other(t.into())); note("Opening…");
    match ask(&["open"], pw) { 0 => {} 2 => return Err(Bad::Wrong), 4 => return o("The encrypted file is missing from this stick."), 5 => return o("It opened, but what's inside couldn't be read. Try once more, or restart."), _ => return o("It couldn't be opened. Check that the stick is plugged in, then try again.") }
    let inside = |n: &str| Path::new("/safe").join(n); let how = flag(); let mut msg = None; let f = files::home().join(FLAG);
    if how == "off" { note("Moving your files back out…"); match take_out(&|t, _| note(&t)) { Ok(()) => { if ask(&["drop"], "") == 0 { settings::load(); load(); return Ok(Some("Your files aren't encrypted any more. The password still locks the screen.".into())) } return o("Your files were moved out, but the encrypted copy couldn't be deleted.") } Err(e) => { let _ = std::fs::write(&f, "ok\n"); msg = Some(format!("Encryption is still on, because the files couldn't be moved out: {e}.")) } } }
    let first = how == "new" || how == "part"; if first { let _ = std::fs::write(&f, "part\n"); unsafe { libc::sync() } note("Deleting the old, unprotected copies…") } let mut came = 0; let mut bad = None;
    for (out, n) in TREES { let (out, to) = (Path::new(out), inside(n)); if !out.exists() { continue }
        if first || n == "Documents" || n == "Apps" { match settle(out, &to, first, &mut |_| {}) { Ok(k) => came += k, Err(e) => { bad = Some(e); break } } }
        // Anything else found outside was left by an older Wisp, or by a move that was cut short.
        else { let v: Vec<PathBuf> = clone::walk(out, &|p| n == "system" && p == Path::new("settings.txt")).into_iter().filter(|x| !x.2).map(|x| out.join(x.0)).collect(); if !v.is_empty() { wipe(&v) } } }
    // From here on the copies inside are the ones in use, so an original must never replace them again.
    if first { let _ = std::fs::remove_dir_all("/data/cache"); let _ = std::fs::remove_file("/data/.wisp-commit"); if std::fs::write(&f, "ok\n").is_err() { ask(&["close"], ""); return o("The stick couldn't be written to. Nothing was lost. Restart and try again.") } unsafe { libc::sync() } }
    if let Some(e) = bad { msg = Some(format!("Some files couldn't be moved into the encrypted part: {e}. They're still where they were, and Wisp will try again next time.")) } else if came > 0 && !first { msg = Some(format!("{came} new {} from outside moved into your encrypted Documents.", if came == 1 { "file" } else { "files" })) }
    if ask(&["bind"], "") != 0 { ask(&["close"], ""); return o("It opened, but couldn't be put in place. Restart and try again.") }
    settings::load(); load(); if !right(pw) { let _ = keep(pw); } plain(); Ok(msg)
}
fn take_out(say: &dyn Fn(String, f32)) -> Result<(), String> {
    let v: Vec<_> = TREES.iter().map(|(o, n)| (Path::new("/safe").join(n), PathBuf::from(o))).collect(); for at in ["/usb", "/data"] { let need: u64 = v.iter().filter(|x| x.1.starts_with(at)).map(|x| size(&x.0)).sum(); if x_free(at) < need + (32 << 20) { return Err("there isn't enough room outside".into()) } }
    copy_all(&v, say)?; std::os::unix::fs::chown("/data/home", Some(1000), Some(1000)).map_err(io)
}
fn x_free(p: &str) -> u64 { full::free(Path::new(p)) }
/// Keep a copy of the look and keyboard choices where the lock screen can read them.
pub fn plain() { let d = Path::new("/run/outer"); if !open_now() || !d.join("settings.txt").parent().map_or(false, |p| p.exists()) { return } let t: String = PLAIN.iter().filter_map(|k| settings::get(k).map(|v| format!("{k}={v}\n"))).collect(); if std::fs::read_to_string(d.join("settings.txt")).ok().as_deref() != Some(&t) { let n = d.join("settings.new"); if std::fs::write(&n, &t).is_ok() { let _ = std::fs::rename(n, d.join("settings.txt")); } } }

// ------------------------------------------------------------ jobs started from Settings
#[derive(Default, Clone)] pub struct State { pub busy: bool, pub line: String, pub bad: bool, pub done: f32, /** finished, and waiting for a restart */ pub ready: bool }
pub static STATE: Mutex<State> = Mutex::new(State { busy: false, line: String::new(), bad: false, done: 0.0, ready: false });
fn job(f: impl FnOnce(&dyn Fn(String, f32)) -> Result<(String, bool), String> + Send + 'static) {
    { let mut s = STATE.lock().unwrap(); if s.busy || s.ready { return } *s = State { busy: true, line: "Starting…".into(), ..Default::default() } }
    std::thread::spawn(move || { let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&|l, d| { { let mut s = STATE.lock().unwrap(); if s.line == l { return } s.line = l; s.done = d } ui::wake() }))).unwrap_or(Err("something went wrong".into())); *STATE.lock().unwrap() = match r { Ok((line, ready)) => State { line, ready, ..Default::default() }, Err(e) => State { line: format!("{}.", e.trim_end_matches('.')), bad: true, ..Default::default() } }; ui::wake() });
}
fn sure(pw: &str) -> Result<(), String> { if right(pw) { Ok(()) } else { Err("That isn't your current password".into()) } }
/// A password for the lock screen only.
pub fn set(pw: String) { job(move |_| { keep(&pw)?; Ok(("Password set. Super+L locks the screen.".into(), false)) }) }
pub fn clear(pw: String) { job(move |_| { sure(&pw)?; std::fs::remove_file(lock_file()).map_err(io)?; *KNOWN.lock().unwrap() = None; Ok(("The password is off.".into(), false)) }) }
pub fn change(old: String, new: String) { job(move |say| { sure(&old)?; if open_now() { say("Changing it. This takes a few seconds…".into(), 0.0); if files::away() { return Err("The stick is unplugged".into()) } if ask(&["change"], &format!("{old}\n{new}")) != 0 { return Err("The password couldn't be changed, so the old one still works".into()) } } keep(&new)?; Ok(("Password changed.".into(), false)) }) }
/// Ask for the safe to be emptied at the next start, when nothing else is using the files.
pub fn turn_off(pw: String) { job(move |_| { sure(&pw)?; let need: u64 = size(Path::new("/safe/Documents")) + size(Path::new("/safe/Apps")) + size(Path::new("/safe/system")); if need + (64 << 20) > x_free("/usb") { return Err(format!("There isn't enough room to move your files out. They need {:.0} MB", need as f64 / 1e6)) } std::fs::write(files::home().join(FLAG), "off\n").map_err(io)?; unsafe { libc::sync() } Ok(("Ready. Restart and type your password one more time, and your files will be moved out.".into(), true)) }) }
pub fn encrypt(pw: String) { job(move |say| {
    if has_password() { sure(&pw)? }
    if full::running() { return Err("Close the full browser first (Super+Q in it)".into()) } if files::away() { return Err("The stick is unplugged".into()) } if full::STATE.lock().unwrap().busy || clone::STATE.lock().unwrap().busy || crate::host::STATE.lock().unwrap().busy { return Err("Wisp is busy installing or copying something. Try again when that's finished".into()) } if let Some((p, false)) = crate::power::battery() { if p < 25 { return Err("The battery is low. Plug in first".into()) } }
    say("Getting ready…".into(), 0.0); settings::flush(true); ram::save()?; let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); if !(full::script(&["space"]) == 0 && full::mounted()) { full::make_space().map_err(|e| if e == "small" { "This stick is too small for the encrypted part".into() } else { e })?; if !(full::script(&["space"]) == 0 && full::mounted()) { return Err("The space for it couldn't be opened".into()) } }
    let r = (|| { let need: u64 = TREES.iter().map(|t| size(Path::new(t.0))).sum(); let free = x_free("/data"); let cap = capacity(free, crate::host::inside()); if cap < need + need / 8 + (128 << 20) { return Err(format!("There isn't enough room. It needs {:.1} GB free", (need + need / 8 + (700 << 20)) as f64 / 1e9)) }
        say("Making the encrypted part…".into(), 0.01); match ask(&["make", &(cap >> 20).to_string()], &pw) { 0 => {} 2 => return Err("This PC couldn't make it. It needs about 300 MB of free memory".into()), _ => return Err("The encrypted part couldn't be made".into()) }
        let v: Vec<_> = TREES.iter().map(|(o, n)| (PathBuf::from(o), Path::new("/run/safe.new").join(n))).collect(); copy_all(&v, say)?; std::fs::create_dir_all("/run/safe.new/system").map_err(io)?; std::fs::write("/run/safe.new/system/lock", line(&pw)?).map_err(io)?; say("Checking the password…".into(), 0.97); if ask(&["seal"], &pw) != 0 { return Err("The finished copy couldn't be checked".into()) } Ok(()) })();
    if let Err(e) = r { ask(&["undo"], ""); full::script(&["leave"]); return Err(format!("Nothing was changed. {e}")) } *KNOWN.lock().unwrap() = Some(line(&pw)?); Ok(("Done. Restart now and type your password. Once it has opened, the old copies are deleted.".into(), true)) }) }
/// How big the safe may grow. It only takes up as much as is in it.
fn capacity(free: u64, pc: bool) -> u64 { if pc { (free / 2).min(64 << 30) } else { free.saturating_sub((free / 10).max(600 << 20)) } }

// ------------------------------------------------------------ the lock screen
#[derive(Clone, Copy, PartialEq)] enum Act { Field, Go, Forgot, Erase, Back, Off, Show }
/// Shown over everything until the right password is typed.
pub struct Lock { field: Field, /** the encrypted safe has to be opened, not just the screen */ pub safe: bool, msg: String, wait: Option<mpsc::Receiver<Result<Option<String>, Bad>>>, tries: u32, until: Option<Instant>, forgot: bool, hits: Hits<Act>, wall: Option<(usize, i32, i32, Image)> }
pub enum Done { Not, Open(Option<String>), Off }
impl Lock {
    pub fn new() -> Lock { let _ = std::fs::write("/run/locked", ""); let _ = std::fs::write("/proc/sys/kernel/sysrq", "0"); hold(true); Lock { field: Field { secret: true, ..Default::default() }, safe: shut(), msg: String::new(), wait: None, tries: 0, until: None, forgot: false, hits: Hits::default(), wall: None } }
    fn go(&mut self) {
        if self.wait.is_some() || self.until.map_or(false, |t| Instant::now() < t) { return } let t = self.field.text(); if t.is_empty() { return } let (tx, rx) = mpsc::channel(); self.msg.clear(); self.wait = Some(rx); LINE.lock().unwrap().clear();
        if self.forgot { self.msg = if t.trim().eq_ignore_ascii_case("erase") { let first = flag() == "new"; std::thread::spawn(move || { note("Deleting…"); let r = ask(&["drop"], ""); settings::load(); load(); let _ = tx.send(if r == 0 { Ok(Some(if first { "The encrypted copy has been deleted. These are your original files." } else { "The encrypted files have been deleted. Wisp is starting fresh." }.into())) } else { Err(Bad::Other("It couldn't be deleted.".into())) }); ui::wake() }); String::new() } else { self.wait = None; "Type the word erase to delete them.".into() }; return }
        let safe = self.safe; std::thread::spawn(move || { let r = std::panic::catch_unwind(|| if safe { unlock(&t) } else if right(&t) { Ok(None) } else { Err(Bad::Wrong) }).unwrap_or(Err(Bad::Other("Something went wrong. Try again.".into()))); let _ = tx.send(r); ui::wake() });
    }
    pub fn warn(&mut self, t: &str) { self.msg = t.into() }
    /// Has it been answered?
    pub fn poll(&mut self) -> Done {
        let Some(rx) = &self.wait else { return Done::Not }; let r = match rx.try_recv() { Ok(r) => r, Err(mpsc::TryRecvError::Empty) => return Done::Not, Err(_) => Err(Bad::Other("Something went wrong. Try again.".into())) }; self.wait = None;
        match r { Ok(m) => { let _ = std::fs::remove_file("/run/locked"); hold(false); Done::Open(m) } Err(Bad::Wrong) => { self.tries += 1; self.field = Field { secret: self.field.secret, ..Default::default() }; self.msg = "That isn't right. Try again.".into(); if self.tries >= 5 { let n = (5u64 << (self.tries - 5).min(5)).min(120); self.until = Some(Instant::now() + Duration::from_secs(n)); } Done::Not } Err(Bad::Other(e)) => { self.msg = e; Done::Not } }
    }
    pub fn event(&mut self, e: Event, cx: &mut Cx) -> Done {
        match e {
            Event::Key(k) if self.wait.is_none() => match k.code { key::ENTER => self.go(), key::ESC => { self.field = Field { secret: !self.forgot, ..Default::default() }; self.msg.clear(); self.forgot = false; self.field.secret = true } _ if k.is('c') || k.is('x') || k.is('v') => {} _ => { self.msg.clear(); self.field.key(k, cx); } },
            Event::Down { x, y, right: false, .. } => match self.hits.at(x, y) { Some(Act::Go) => self.go(), Some(Act::Show) => self.field.secret = !self.field.secret, Some(Act::Forgot) if self.wait.is_none() => { self.forgot = true; self.msg.clear(); self.field = Field::default() } Some(Act::Erase) => self.go(), Some(Act::Back) if self.wait.is_none() => { self.forgot = false; self.msg.clear(); self.field = Field { secret: true, ..Default::default() } } Some(Act::Off) if self.wait.is_none() => return Done::Off, _ => {} },
            Event::Move { x, y, .. } => { cx.cursor = Cursor::Arrow; self.hits.hover(x, y); } _ => {} } self.poll()
    }
    pub fn draw(&mut self, c: &mut Canvas, cx: &mut Cx) {
        self.hits.clear(); let (w, h) = (c.w, c.h); if self.wall.as_ref().map_or(true, |x| (x.0, x.1, x.2) != (col::index(), w, h)) { self.wall = Some((col::index(), w, h, col::wallpaper(w, h, &col::THEMES[col::index()]))) } if let Some(x) = &self.wall { c.blit(&x.3, 0, 0) } c.fill(c.full(), 0x66101c20); let centre = |c: &mut Canvas, y: f32, t: &str, f: Font, k: u32| { c.text((w as f32 - width(t, f)) / 2.0, y, t, f, k); };
        let y = (h / 2 - s(170)).max(s(10)); centre(c, y as f32 + sf(58.0), &crate::clock::hm(), ui(58.0), 0xffffffff); centre(c, y as f32 + sf(88.0), &crate::clock::date(), ui(16.0), 0xffe6eef0);
        let bw = s(400).min(w - s(20)); let b = Rect::new((w - bw) / 2, y + s(112), bw, s(if self.forgot { 250 } else { 186 })); c.round(b, s(14), col::paper()); let x = b.x + s(24); let iw = b.w - s(48); let mut yy = b.y + s(36);
        c.text(x as f32, yy as f32, if self.forgot { "Forgotten your password?" } else if self.safe { "Unlock your files" } else { "Wisp is locked" }, ui(17.0).b(), col::ink()); yy += s(12);
        if self.forgot { for l in if flag() == "new" { ["This is the first time, so your original files are still here.", "You can delete the encrypted copy and use those.", "Type erase to go ahead."] } else { ["Nobody can open the files without it, Wisp included.", "You can delete the encrypted files and start fresh.", "This can't be undone. Type erase to go ahead."] } { yy += s(20); c.text(x as f32, yy as f32, l, ui(13.5), col::soft()); } yy += s(14) }
        let left = self.until.map_or(0, |t| t.saturating_duration_since(Instant::now()).as_millis().div_ceil(1000)); let busy = self.wait.is_some(); let f = ui(15.0); let r = Rect::new(x, yy, iw, s(40)); c.boxed(r, s(7), s(1), col::acc(), col::paper()); if busy { let t = LINE.lock().unwrap().clone(); c.text_fit(r.x as f32 + sf(10.0), mid(r, f), if t.is_empty() { "Checking…" } else { &t }, f, col::soft(), iw as f32 - sf(20.0)); } else { self.field.draw(c, Rect::new(r.x, r.y, r.w - if self.forgot { 0 } else { s(58) }, r.h), f, true, if self.forgot { "erase" } else { "Password" }, cx.blink); self.hits.add(r, Act::Field); if !self.forgot { let q = Rect::new(r.x + r.w - s(56), r.y, s(52), r.h); let t = if self.field.secret { "Show" } else { "Hide" }; c.text((q.x + q.w) as f32 - width(t, ui(13.0)) - sf(8.0), mid(q, ui(13.0)), t, ui(13.0), col::acc()); self.hits.add(q, Act::Show) } } yy += s(52);
        if left > 0 { c.text(x as f32, yy as f32 + sf(22.0), &format!("Too many tries. Wait {left} s."), ui(13.5), col::bad()); } else if !self.msg.is_empty() { c.text_fit(x as f32, (b.y + b.h) as f32 - sf(12.0), &self.msg, ui(13.0), col::bad(), iw as f32); }
        let t = if self.forgot { "Delete them" } else { "Unlock" }; let q = Rect::new(b.x + b.w - s(24) - s(116), yy, s(116), s(36)); if !busy && left == 0 { button(c, cx, q, t, true); self.hits.add(q, if self.forgot { Act::Erase } else { Act::Go }); }
        if !busy && left == 0 { if self.forgot { let q = Rect::new(x, yy, s(80), s(36)); button(c, cx, q, "Back", false); self.hits.add(q, Act::Back) } else if self.safe { let t = "Forgotten it?"; let q = Rect::new(x, yy, width(t, ui(13.5)) as i32 + s(8), s(36)); c.text(x as f32, mid(q, ui(13.5)), t, ui(13.5), col::acc()); self.hits.add(q, Act::Forgot) } }
        let t = "Shut down"; let tw = width(t, ui(14.0)) as i32 + s(52); let q = Rect::new((w - tw) / 2, h - s(60), tw, s(36)); if cx.over(q) { c.round(q, s(18), 0x33ffffff) } icon(c, Icon::Power, Rect::new(q.x + s(14), q.y + s(10), s(16), s(16)), 0xffffffff); c.text(q.x as f32 + sf(38.0), mid(q, ui(14.0)), t, ui(14.0), 0xffffffff); self.hits.add(q, Act::Off);
    }
}
/// While locked, stop Ctrl+Alt+F2 and the like from showing the full browser's screen.
fn hold(on: bool) { unsafe { let t = libc::open(c"/dev/tty0".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC); if t >= 0 { libc::ioctl(t, if on { 0x560B } else { 0x560C } as _, 0); libc::close(t); } } }

/// Watches the keyboard, mouse and trackpad while the full browser has the screen: for Super+L, and for nobody being there.
pub struct Watch { fds: Vec<i32>, sup: bool, pub last: Instant, looked: Instant }
impl Watch {
    pub fn new() -> Watch { let mut w = Watch { fds: vec![], sup: false, last: Instant::now(), looked: Instant::now() }; w.find(); w }
    fn find(&mut self) { self.shut(); for e in std::fs::read_dir("/dev/input").into_iter().flatten().flatten() { if !e.file_name().to_string_lossy().starts_with("event") { continue } let Ok(p) = std::ffi::CString::new(e.path().to_string_lossy().as_bytes()) else { continue }; let fd = unsafe { libc::open(p.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC) }; if fd >= 0 { self.fds.push(fd) } } self.looked = Instant::now() }
    fn shut(&mut self) { for f in self.fds.drain(..) { unsafe { libc::close(f); } } }
    /// True when Super+L has just been pressed.
    pub fn locked(&mut self) -> bool { let mut hit = false; if self.looked.elapsed().as_secs() >= 5 { self.find() }
        for fd in &self.fds { loop { let mut ev = [libc::input_event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, type_: 0, code: 0, value: 0 }; 64]; let r = unsafe { libc::read(*fd, ev.as_mut_ptr() as _, std::mem::size_of_val(&ev)) }; if r <= 0 { break } for e in &ev[..r as usize / std::mem::size_of::<libc::input_event>()] { if e.type_ == 0 || e.type_ == 4 { continue } self.last = Instant::now(); if e.type_ == 1 { match e.code { 125 | 126 => self.sup = e.value != 0, 38 if e.value == 1 && self.sup => hit = true, _ => {} } } } } } hit }
    /// Nobody has touched anything for long enough, and nothing is playing.
    pub fn left(&mut self) -> bool { let n = after(); if n == 0 { return false } if self.last.elapsed().as_secs() < n { return false } if playing() { self.last = Instant::now() - Duration::from_secs(n.saturating_sub(20)); return false } true }
}
impl Drop for Watch { fn drop(&mut self) { self.shut() } }
/// Seconds of nobody being there before it locks by itself. 0 for never.
pub fn after() -> u64 { if has_password() { settings::num("lock_after").unwrap_or(10).max(0) as u64 * 60 } else { 0 } }
/// Is sound coming out? Then somebody is probably watching something.
pub fn playing() -> bool { (0..4).any(|c| std::fs::read_dir(format!("/proc/asound/card{c}")).into_iter().flatten().flatten().filter(|e| { let n = e.file_name(); let n = n.to_string_lossy(); n.starts_with("pcm") && n.ends_with('p') }).any(|e| std::fs::read_to_string(e.path().join("sub0/status")).map_or(false, |t| t.contains("RUNNING")))) }

#[cfg(test)]
mod tests { use super::*;
    fn place(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("wisp-safe-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d } fn put(d: &Path, p: &str, t: &str) { let f = d.join(p); std::fs::create_dir_all(f.parent().unwrap()).unwrap(); std::fs::write(f, t).unwrap() } fn get(d: &Path, p: &str) -> Option<String> { std::fs::read_to_string(d.join(p)).ok() }
    #[test] fn safe_password_check() { let t = line("correct horse é").unwrap(); assert!(matches(&t, "correct horse é")); assert!(!matches(&t, "correct horse e")); assert!(!matches(&t, "")); assert!(!matches("wisp-lock 1 600000", "")); assert!(!matches("", "")); assert_ne!(t, line("correct horse é").unwrap()) }
    #[test] fn safe_first_start_takes_the_originals() { let d = place("a"); let (o, i) = (d.join("o"), d.join("i")); put(&o, "a.txt", "newer"); put(&o, "sub/b.txt", "same"); put(&o, "~saving-3.tmp", "junk"); put(&i, "a.txt", "older"); put(&i, "sub/b.txt", "same"); settle(&o, &i, true, &mut |_| {}).unwrap(); assert_eq!((get(&i, "a.txt"), get(&i, "sub/b.txt"), get(&i, "~saving-3.tmp")), (Some("newer".into()), Some("same".into()), None)); assert!(clone::walk(&o, &|_| false).is_empty()) }
    #[test] fn safe_new_arrivals_keep_both() { let d = place("b"); let (o, i) = (d.join("o"), d.join("i")); put(&o, "a.txt", "from the stick"); put(&o, "c.txt", "c"); put(&i, "a.txt", "mine"); assert_eq!(settle(&o, &i, false, &mut |_| {}), Ok(2)); assert_eq!((get(&i, "a.txt"), get(&i, "a 2.txt"), get(&i, "c.txt")), (Some("mine".into()), Some("from the stick".into()), Some("c".into()))); assert!(clone::walk(&o, &|_| false).is_empty()) }
    #[test] fn safe_blanked_files_never_win() { let d = place("e"); let (o, i) = (d.join("o"), d.join("i")); put(&o, "~wiping-1.tmp", "\0\0\0\0"); put(&o, "b.txt", "b"); put(&i, "a.txt", "good"); for first in [true, false] { settle(&o, &i, first, &mut |_| {}).unwrap(); assert_eq!(clone::walk(&i, &|_| false).len(), 2); assert_eq!((get(&i, "a.txt"), get(&i, "b.txt")), (Some("good".into()), Some("b".into()))) } assert!(clone::walk(&o, &|_| false).is_empty()) }
    #[test] fn safe_nothing_lost_when_it_cant_copy() { let d = place("c"); let (o, i) = (d.join("o"), d.join("i")); put(&o, "x/a.txt", "precious"); put(&i, "x", "a file in the way"); assert!(settle(&o, &i, true, &mut |_| {}).is_err()); assert_eq!(get(&o, "x/a.txt"), Some("precious".into())) }
    #[test] fn safe_copies_keep_dates() { let d = place("d"); let (o, i) = (d.join("o"), d.join("i")); put(&o, "a/b.txt", "hello"); let t = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000); std::fs::File::options().write(true).open(o.join("a/b.txt")).unwrap().set_modified(t).unwrap(); copy_all(&[(o.clone(), i.clone())], &|_, _| {}).unwrap(); assert_eq!(get(&i, "a/b.txt"), Some("hello".into())); assert_eq!(i.join("a/b.txt").metadata().unwrap().modified().unwrap(), t); assert!(same(&o.join("a/b.txt"), &i.join("a/b.txt"))) }
    #[test] fn safe_size() { assert_eq!(capacity(300 << 30, true), 64 << 30); assert_eq!(capacity(10 << 30, true), 5 << 30); assert_eq!(capacity(1 << 30, false), (1 << 30) - (600 << 20)); assert_eq!(capacity(1 << 20, false), 0) }
}
