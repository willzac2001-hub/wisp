//! Sleep: when the lid closes, from the power menu, or after a while on battery. The PC is only put to sleep when nothing would
//! be harmed by it, and the first time on each PC is a trial: if it doesn't wake up, Wisp stops using sleep there.
use crate::{files, settings}; use std::os::fd::AsRawFd; use std::sync::{atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering::Relaxed}, Mutex}; use std::time::{Duration, Instant};
#[derive(Clone, Copy, PartialEq, Debug)] pub enum Why { Lid, Asked, Idle }
static ASK: Mutex<Option<Why>> = Mutex::new(None); static HERE: AtomicBool = AtomicBool::new(false); static LID: AtomicI32 = AtomicI32::new(-1);
/// The graphics driver comes with the full browser. Something wants it loaded: 1 asked, 2 done.
pub static DRIVER: AtomicU8 = AtomicU8::new(0); static LATER: AtomicBool = AtomicBool::new(false);
/** the lid was just opened */ pub static OPENED: AtomicBool = AtomicBool::new(false);
pub fn ask(w: Why) { *ASK.lock().unwrap() = Some(w); crate::ui::wake() }
pub fn take() -> Option<Why> { ASK.lock().unwrap().take() }
/// None if this PC has no lid.
pub fn lid() -> Option<bool> { let fd = LID.load(Relaxed); if fd < 0 { return None } let mut b = [0u8; 8]; if unsafe { libc::ioctl(fd, 0x8008451bu32 as _, b.as_mut_ptr()) } < 0 { return None } Some(b[0] & 1 == 1) }
fn find() -> Option<std::fs::File> { for e in std::fs::read_dir("/sys/class/input").ok()?.flatten() { let n = e.file_name().to_string_lossy().to_string(); if !n.starts_with("event") { continue } let sw = std::fs::read_to_string(e.path().join("device/capabilities/sw")).unwrap_or_default(); let low = sw.split_whitespace().last().and_then(|x| u64::from_str_radix(x, 16).ok()).unwrap_or(0); if low & 1 == 1 { if let Ok(f) = std::fs::File::open(format!("/dev/input/{n}")) { return Some(f) } } } None }
/// Watch the lid. It has a thread of its own, because the desktop isn't listening while the full browser has the screen.
pub fn start() { HERE.store(true, Relaxed); std::thread::Builder::new().name("lid".into()).stack_size(128 << 10).spawn(|| { loop {
    let Some(f) = (0..40).find_map(|i| { if i > 0 { std::thread::sleep(Duration::from_secs(3)) } find() }) else { return }; LID.store(f.as_raw_fd(), Relaxed); let mut b = [0u8; 24 * 16];
    loop { use std::io::Read; match (&f).read(&mut b) { Ok(n) if n >= 24 => for e in b[..n].chunks_exact(24) { let (t, c, v) = (u16::from_ne_bytes([e[16], e[17]]), u16::from_ne_bytes([e[18], e[19]]), i32::from_ne_bytes([e[20], e[21], e[22], e[23]])); if t == 5 && c == 0 { if v != 0 { ask(Why::Lid) } else { LATER.store(false, Relaxed); OPENED.store(true, Relaxed); crate::ui::wake() } } }, _ => break } } LID.store(-1, Relaxed); std::thread::sleep(Duration::from_secs(2)) } }).ok(); }
/// 0 sleep, 1 only turn the screen off, 2 nothing.
pub fn choice() -> i64 { let c = settings::num("lid").unwrap_or(0); if c == 0 && bad() { 1 } else { c } }
fn bad() -> bool { settings::get("nap_bad").map_or(false, |l| l.split(',').any(|x| x == pc())) }
/// What to do now. The text is for the screen.
#[derive(PartialEq, Debug)] pub enum Do { Nothing, Dark(Option<String>), Sleep }
pub fn decide(w: Why) -> Do {
    if w == Why::Lid { if choice() == 2 || docked() || lid() == Some(false) { return Do::Nothing } if choice() == 1 { return Do::Dark(None) } }
    if let Some(b) = busy() { if w == Why::Lid { later(true) } return if w == Why::Idle { Do::Nothing } else { Do::Dark(Some(format!("Wisp stayed awake because {b}."))) } } Do::Sleep }
/// A screen is plugged in, so a closed lid means it's being used like a desktop PC.
pub fn docked() -> bool { std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().any(|e| { let n = e.file_name().to_string_lossy().to_string(); n.contains('-') && !["eDP", "LVDS", "DSI", "Virtual", "Writeback"].iter().any(|k| n.contains(k)) && std::fs::read_to_string(e.path().join("status")).map_or(false, |s| s.trim() == "connected") }) }
/// Something that shouldn't be cut off half way.
pub fn busy() -> Option<&'static str> {
    if crate::full::STATE.lock().unwrap().busy { Some("the full browser is being downloaded") } else if crate::packs::STATE.lock().unwrap().busy.is_some() { Some("an app is being downloaded") } else if files::JOB.lock().unwrap().busy { Some("files are being copied") } else if crate::rescue::STATE.lock().unwrap().busy { Some("Rescue a PC is working on a drive") } else if crate::clone::STATE.lock().unwrap().busy || crate::host::STATE.lock().unwrap().busy { Some("Wisp is being copied") } else if crate::safe::STATE.lock().unwrap().busy { Some("your files are being encrypted") } else { None } }
/// It couldn't sleep when the lid closed; try again once whatever was going on has finished.
pub fn later(on: bool) { LATER.store(on, Relaxed) }
pub fn retry() { if LATER.load(Relaxed) && busy().is_none() { if lid() == Some(true) { LATER.store(false, Relaxed); ask(Why::Lid) } else { LATER.store(false, Relaxed) } } }

fn pc() -> String { crate::rescue::pc() }
/// Has this PC woken up properly before?
pub fn proven() -> bool { settings::get("nap_ok").map_or(false, |l| l.split(',').any(|x| x == pc())) }
fn prove() { if bad() { settings::put("nap_bad", "") } if !proven() { let mut v: Vec<String> = settings::get("nap_ok").unwrap_or_default().split(',').filter(|x| !x.is_empty()).map(|x| x.into()).collect(); v.push(pc()); settings::put("nap_ok", &v.join(",")) } settings::put("nap_try", "") }
/// At start-up: did the last try end with the PC having to be switched off?
pub fn failed() -> Option<String> { let t = settings::get("nap_try").filter(|t| !t.is_empty())?; settings::put("nap_try", ""); if t != pc() || proven() { return None } let mut v = settings::get("nap_bad").unwrap_or_default(); if !v.is_empty() { v.push(',') } settings::put("nap_bad", &(v + &pc())); Some("This PC didn't wake up from sleep last time, so closing the lid now only turns the screen off. You can change that in Settings, Power and screen.".into()) }

/// Which kind of sleep to use, given the choices Linux has ("s2idle [deep]") and whether a graphics driver is there to bring the screen back.
pub fn kind(have: &str, driver: bool) -> Result<Option<&'static str>, &'static str> { let has = |k: &str| have.split_whitespace().any(|w| w.trim_matches(['[', ']']) == k); if driver { return Ok(None) } if has("s2idle") { return Ok(Some("s2idle")) } Err("it needs a graphics driver to bring the screen back. Install the full browser, which includes one") }
/// Go to sleep, and come back when woken. Gives how long it slept.
pub fn sleep(why: Why) -> Result<Duration, String> {
    let m = "/sys/power/mem_sleep"; let have = std::fs::read_to_string(m).unwrap_or_default(); if !std::fs::read_to_string("/sys/power/state").unwrap_or_default().contains("mem") { return Err("this PC doesn't support it".into()) } if let Some(k) = kind(&have, driver())? { std::fs::write(m, k).map_err(|e| e.to_string())? }
    // Parts nothing is using, such as the drive Wisp leaves alone, would otherwise stay awake and use the battery.
    for e in std::fs::read_dir("/sys/bus/pci/devices").into_iter().flatten().flatten() { let p = e.path(); if !p.join("driver").exists() && !std::fs::read_to_string(p.join("class")).unwrap_or_default().starts_with("0x06") { let _ = std::fs::write(p.join("power/control"), "auto"); } }
    settings::put("nap_try", &pc()); settings::flush(true); unsafe { libc::sync() } let t0 = now(); let mut quick = 0;
    let r = loop { let t = now(); if let Err(e) = std::fs::write("/sys/power/state", "mem") { break Err(match e.raw_os_error() { Some(libc::EBUSY) => "something in the PC wasn't ready. Try again".into(), _ => format!("Linux couldn't do it ({e})") }) } let slept = now() - t; if why != Why::Lid || lid() != Some(true) { break Ok(Duration::from_secs_f64(now() - t0)) }
        // Woken with the lid still shut: something in the PC stirred. Go back to sleep, unless it keeps happening.
        std::thread::sleep(Duration::from_millis(1500)); if lid() != Some(true) { break Ok(Duration::from_secs_f64(now() - t0)) } if slept < 5.0 { quick += 1 } else { quick = 0 } if quick > 4 { break Err("it kept waking itself up".into()) } };
    if r.is_ok() { prove() } else { settings::put("nap_try", "") } if crate::settings::wifi_dev().is_some() { std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(800)); if crate::settings::status().1 != "COMPLETED" { crate::settings::wpa("REASSOCIATE"); } }); } crate::web::net::forget(); r }
/// Time that goes on while the PC sleeps.
fn now() -> f64 { unsafe { let mut t: libc::timespec = std::mem::zeroed(); libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t); t.tv_sec as f64 + t.tv_nsec as f64 / 1e9 } }
/// Is there a proper graphics driver, rather than only the picture the PC's firmware set up?
pub fn driver() -> bool { std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().any(|e| { let n = e.file_name().to_string_lossy().to_string(); n.starts_with("card") && !n.contains('-') && std::fs::read_link(e.path().join("device/driver")).map_or(false, |l| !l.to_string_lossy().contains("simple")) }) }
/// Ask the desktop to load the graphics driver, and wait for it. For jobs on other threads.
pub fn want_driver() -> bool { if driver() && crate::sound::ready() { return true } if !HERE.load(Relaxed) { return false } DRIVER.store(1, Relaxed); crate::ui::wake(); let t = Instant::now(); while DRIVER.load(Relaxed) != 2 && t.elapsed().as_secs() < 60 { std::thread::sleep(Duration::from_millis(100)) } driver() }
#[cfg(test)]
mod tests { use super::*; #[test] fn nap_picks_a_safe_kind() { assert_eq!(kind("s2idle [deep]", true), Ok(None)); assert_eq!(kind("s2idle [deep]", false), Ok(Some("s2idle"))); assert_eq!(kind("[s2idle]", false), Ok(Some("s2idle"))); assert!(kind("[deep]", false).is_err()) } }
