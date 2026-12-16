//! Full speed while someone is typing or a page is loading, and back to saving power a few seconds later.
use std::sync::{atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, Mutex, OnceLock}; use std::time::{Duration, Instant}; use std::path::PathBuf;

static UNTIL: AtomicU64 = AtomicU64::new(0); static HOLD: AtomicBool = AtomicBool::new(false); static ON: AtomicBool = AtomicBool::new(false);
static T: OnceLock<(std::thread::Thread, Instant)> = OnceLock::new();
static BATT: Mutex<Option<(u32, bool)>> = Mutex::new(None);
pub fn battery() -> Option<(u32, bool)> { *BATT.lock().unwrap() }
fn read_battery() -> Option<(u32, bool)> { for e in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten() { let r = |n: &str| std::fs::read_to_string(e.path().join(n)).unwrap_or_default().trim().to_string(); if r("type") == "Battery" && r("scope") != "Device" { if let Ok(c) = r("capacity").parse() { return Some((c, r("status") != "Discharging")) } } } None }

/// Start the helper. Battery chips can be slow to answer, so they're asked here too rather than by the desktop.
pub fn start() {
    let h = std::thread::spawn(|| { let mut was: Vec<(PathBuf, String)> = vec![]; let mut next = Instant::now(); loop {
        let t0 = match T.get() { Some(t) => t.1, None => { std::thread::park_timeout(Duration::from_millis(50)); continue } };
        let want = HOLD.load(Relaxed) || (t0.elapsed().as_millis() as u64) < UNTIL.load(Relaxed);
        if want != ON.load(Relaxed) { ON.store(want, Relaxed); if want { was = fast() } else { for (p, v) in was.drain(..) { let _ = std::fs::write(p, v); } } wifi_saving(!want) }
        if next <= Instant::now() { next = Instant::now() + Duration::from_secs(20); let b = read_battery(); *BATT.lock().unwrap() = b; let _ = std::fs::write("/run/waits.txt", crate::perf::waits() + &describe()); }
        std::thread::park_timeout(if want { Duration::from_millis(500) } else { next.saturating_duration_since(Instant::now()).max(Duration::from_millis(20)) });
    } }); let _ = T.set((h.thread().clone(), Instant::now())); h.thread().unpark()
}
/// Something is happening that a person is waiting for.
pub fn busy() { if let Some((t, t0)) = T.get() { UNTIL.store(t0.elapsed().as_millis() as u64 + 4000, Relaxed); if !ON.load(Relaxed) { t.unpark() } } }
/// Stay fast until told otherwise (while the full browser is open).
pub fn hold(on: bool) { HOLD.store(on, Relaxed); if let Some((t, _)) = T.get() { t.unpark() } }

/// Ask every processor core for its best, unless "Save battery" was chosen. Returns what to put back.
fn fast() -> Vec<(PathBuf, String)> {
    let mut old = vec![]; if crate::settings::num("cpu_mode").unwrap_or(0) != 0 { return old }
    for c in std::fs::read_dir("/sys/devices/system/cpu/cpufreq").into_iter().flatten().flatten() { let d = c.path(); let rd = |n: &str| std::fs::read_to_string(d.join(n)).unwrap_or_default().trim().to_string();
        let epp = rd("energy_performance_preference"); if !epp.is_empty() { let p = d.join("energy_performance_preference"); if std::fs::write(&p, "performance").is_ok() { old.push((p, epp)) } }
        else if rd("scaling_available_governors").split_whitespace().any(|g| g == "performance") { let g = rd("scaling_governor"); let p = d.join("scaling_governor"); if g != "performance" && std::fs::write(&p, "performance").is_ok() { old.push((p, g)) } } } old
}
/// Wi-Fi cards nap between packets to save power, which can add a tenth of a second to every answer from a website.
fn wifi_saving(on: bool) {
    #[repr(C)] struct Req { name: [u8; 16], value: i32, fixed: u8, disabled: u8, flags: u16, pad: [u8; 8] }
    for e in std::fs::read_dir("/sys/class/net").into_iter().flatten().flatten() { if !e.path().join("phy80211").exists() { continue } let n = e.file_name(); let n = n.as_encoded_bytes(); if n.len() > 15 { continue } let mut r = Req { name: [0; 16], value: 0, fixed: 0, disabled: !on as u8, flags: 0, pad: [0; 8] }; r.name[..n.len()].copy_from_slice(n);
        unsafe { let s = libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0); if s >= 0 { libc::ioctl(s, 0x8B2C as _, &mut r); libc::close(s); } } }
}
/// For the hardware report.
pub fn describe() -> String { let rd = |p: &str| std::fs::read_to_string(p).unwrap_or_default().trim().to_string(); let c = "/sys/devices/system/cpu/cpufreq/policy0/"; format!("driver {}, governor {}, preference {}, speed {} of {} MHz, sped up now: {}, battery {:?}\n", rd(&format!("{c}scaling_driver")), rd(&format!("{c}scaling_governor")), rd(&format!("{c}energy_performance_preference")), rd(&format!("{c}scaling_cur_freq")).parse::<u32>().unwrap_or(0) / 1000, rd(&format!("{c}cpuinfo_max_freq")).parse::<u32>().unwrap_or(0) / 1000, ON.load(Relaxed), battery()) }
