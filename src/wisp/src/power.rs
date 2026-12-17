//! Full speed while someone is typing or a page is loading, and back to saving power a few seconds later.
use std::sync::{atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}, Mutex, OnceLock}; use std::time::{Duration, Instant}; use std::path::PathBuf;

static UNTIL: AtomicU64 = AtomicU64::new(0); static HOLD: AtomicBool = AtomicBool::new(false); static TEST: AtomicBool = AtomicBool::new(false); static ON: AtomicBool = AtomicBool::new(false);
static T: OnceLock<(std::thread::Thread, Instant)> = OnceLock::new();
static BATT: Mutex<Option<(u32, bool)>> = Mutex::new(None);
pub fn battery() -> Option<(u32, bool)> { *BATT.lock().unwrap() }
pub fn read_battery() -> Option<(u32, bool)> { for e in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten() { let r = |n: &str| std::fs::read_to_string(e.path().join(n)).unwrap_or_default().trim().to_string(); if r("type") == "Battery" && r("scope") != "Device" { if let Ok(c) = r("capacity").parse() { return Some((c, r("status") != "Discharging")) } } } None }

/// Start the helper. Battery chips can be slow to answer, so they're asked here too rather than by the desktop.
pub fn start() {
    if let Some(n) = crate::settings::num("charge_limit") { std::thread::spawn(move || set_limit(n.clamp(40, 100) as u32)); } if crate::settings::num("cpu_mode").unwrap_or(0) != 0 { set_mode(crate::settings::num("cpu_mode").unwrap_or(0)) }
    let h = std::thread::spawn(|| { let mut was: Vec<(PathBuf, String)> = vec![]; let mut nic = Instant::now(); let mut next = Instant::now(); loop {
        let t0 = match T.get() { Some(t) => t.1, None => { std::thread::park_timeout(Duration::from_millis(50)); continue } };
        let want = HOLD.load(Relaxed) || TEST.load(Relaxed) || (t0.elapsed().as_millis() as u64) < UNTIL.load(Relaxed);
        if RESET.swap(false, Relaxed) { was.clear(); if ON.swap(false, Relaxed) { continue } } if want != ON.load(Relaxed) { ON.store(want, Relaxed); if want { was = fast() } else { for (p, v) in was.drain(..) { let _ = std::fs::write(p, v); } } wifi_saving(!want && crate::settings::num("cpu_mode") == Some(2) && battery().map_or(false, |b| !b.1)) }
        let seen = (t0.elapsed().as_millis() as u64) < WATCH.load(Relaxed); if seen { let i = gather(); let mut o = INFO.lock().unwrap(); if o.as_ref() != Some(&i) { *o = Some(i); crate::ui::wake() } }
        if nic <= Instant::now() { nic = Instant::now() + Duration::from_secs(20); if !(crate::settings::num("cpu_mode") == Some(2) && battery().map_or(false, |b| !b.1)) { wifi_saving(false) } }
        if next <= Instant::now() { next = Instant::now() + Duration::from_secs(20); let b = read_battery(); *BATT.lock().unwrap() = b; let _ = std::fs::write("/run/waits.txt", crate::perf::waits() + &describe()); }
        std::thread::park_timeout(if seen { Duration::from_millis(1500) } else if want { Duration::from_millis(500) } else { next.saturating_duration_since(Instant::now()).max(Duration::from_millis(20)) });
    } }); let _ = T.set((h.thread().clone(), Instant::now())); h.thread().unpark()
}
/// Something is happening that a person is waiting for.
pub fn busy() { if let Some((t, t0)) = T.get() { UNTIL.store(t0.elapsed().as_millis() as u64 + 4000, Relaxed); if !ON.load(Relaxed) { t.unpark() } } }
/// Stay fast until told otherwise (while the full browser is open).
pub fn hold(on: bool) { HOLD.store(on, Relaxed); if let Some((t, _)) = T.get() { t.unpark() } }

/// Full speed for as long as the speed test runs, however long each part takes.
pub fn test(on: bool) { TEST.store(on, Relaxed); if let Some((t, _)) = T.get() { t.unpark() } if on { for _ in 0..20 { if ON.load(Relaxed) || T.get().is_none() { break } std::thread::sleep(Duration::from_millis(25)) } std::thread::sleep(Duration::from_millis(300)) } }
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

// ------------------------------------------------------------ what the System page shows
#[derive(Clone, Default, PartialEq)] pub struct Bat { pub pct: u32, pub status: String, pub watts: f32, /** minutes until empty, or until full when charging */ pub mins: Option<u32>, pub health: Option<u32>, pub cycles: Option<u32>, pub full_wh: f32 }
#[derive(Clone, Default, PartialEq)] pub struct Info { pub plugged: Option<bool>, pub bat: Option<Bat>, pub temps: Vec<(String, f32)>, pub fans: Vec<(String, u32)>, pub wifi: Option<(String, i32, u32)>, pub radio: Option<bool>, pub limit: Option<u32>, pub keys: Option<(u32, u32)>, pub modes: Vec<String>, pub mode: String }
static INFO: Mutex<Option<Info>> = Mutex::new(None); static WATCH: AtomicU64 = AtomicU64::new(0); static DRAW: Mutex<f32> = Mutex::new(0.0); static RESET: AtomicBool = AtomicBool::new(false);
fn rd(p: impl AsRef<std::path::Path>) -> Option<String> { std::fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) }
fn num(p: impl AsRef<std::path::Path>) -> Option<f64> { rd(p)?.parse().ok() }
/// Tests can point this at a copy of another PC's readings.
fn list(d: &str) -> Vec<PathBuf> { let mut v: Vec<PathBuf> = std::fs::read_dir(std::env::var("WISP_SYS").map_or(d.to_string(), |r| r + d)).into_iter().flatten().flatten().map(|e| e.path()).collect(); v.sort(); v }
/// The latest readings. Asking for them keeps them fresh for a few seconds.
pub fn info() -> Info { if let Some((t, t0)) = T.get() { let n = t0.elapsed().as_millis() as u64; if WATCH.swap(n + 4000, Relaxed) < n { t.unpark() } } else { return gather() } INFO.lock().unwrap().clone().unwrap_or_default() }

fn read_bat(d: &std::path::Path) -> Option<Bat> {
    let g = |n: &str| num(d.join(n)); let pct = g("capacity")? as u32; let status = rd(d.join("status")).unwrap_or_default(); let volts = g("voltage_now").unwrap_or(0.0) / 1e6; let nominal = g("voltage_min_design").unwrap_or(volts * 1e6) / 1e6;
    // Some batteries count energy (µWh), others charge (µAh).
    let (now, full, design, rate) = match g("energy_full") { Some(f) => (g("energy_now").unwrap_or(0.0) / 1e6, f / 1e6, g("energy_full_design").unwrap_or(0.0) / 1e6, g("power_now").unwrap_or(0.0).abs() / 1e6), None => (g("charge_now").unwrap_or(0.0) / 1e6 * nominal, g("charge_full").unwrap_or(0.0) / 1e6 * nominal, g("charge_full_design").unwrap_or(0.0) / 1e6 * nominal, g("power_now").map(|p| p.abs() / 1e6).unwrap_or(g("current_now").unwrap_or(0.0).abs() / 1e6 * volts)) };
    Some(bat(pct, &status, now, full, design, rate, g("cycle_count").unwrap_or(0.0) as u32))
}
fn bat(pct: u32, status: &str, now: f64, full: f64, design: f64, rate: f64, cycles: u32) -> Bat {
    let watts = { let mut d = DRAW.lock().unwrap(); *d = if *d < 0.2 || rate < 0.2 { rate as f32 } else { *d * 0.8 + rate as f32 * 0.2 }; *d }; let left = match status { "Discharging" => now, "Charging" => full - now, _ => 0.0 };
    Bat { pct, status: status.into(), watts, mins: (watts > 0.5 && left > 0.0).then(|| (left / watts as f64 * 60.0) as u32).filter(|m| *m < 60 * 48), health: (design > 1.0 && full > 1.0).then(|| (full / design * 100.0).round().min(100.0) as u32), cycles: (cycles > 0).then_some(cycles), full_wh: full as f32 }
}
/// Everyday names for the places laptops measure. None means it isn't worth showing.
fn place(zone: &str) -> Option<&'static str> { Some(match zone { "CPUZ" | "TCPU" | "x86_pkg_temp" | "THRM" => "Processor area", "GFXZ" | "TGPU" => "Graphics area", "EXTZ" | "TAMB" => "Outer case", "LOCZ" | "TSKN" | "TZ00" | "THM0" => "Inside the case", "BATZ" | "TBAT" => "Battery", "CHGZ" => "Charger circuit", "PCHZ" | "pch_tigerlake" => "Chipset", "TMEM" => "Memory", _ => return None }) }
fn gather() -> Info {
    let mut o = Info::default();
    for p in list("/sys/class/power_supply") { match rd(p.join("type")).as_deref() { Some("Mains" | "USB") => if let Some(x) = num(p.join("online")) { o.plugged = Some(o.plugged.unwrap_or(false) || x > 0.0) }, Some("Battery") if rd(p.join("scope")).as_deref() != Some("Device") && o.bat.is_none() => { o.bat = read_bat(&p); o.limit = num(p.join("charge_control_end_threshold")).map(|x| x as u32) } _ => {} } }
    let ok = |t: f64| (5.0..130.0).contains(&t); let mut add = |n: &str, t: f64| if ok(t) && !o.temps.iter().any(|x| x.0 == n) { o.temps.push((n.into(), t as f32)) };
    for h in list("/sys/class/hwmon") { let name = rd(h.join("name")).unwrap_or_default(); let n = match name.as_str() { "coretemp" | "k10temp" | "zenpower" => "Processor", "amdgpu" | "nouveau" | "radeon" => "Graphics chip", "nvme" => "Built-in drive", n if n.starts_with("iwlwifi") || n.starts_with("mt79") || n.starts_with("ath") => "Wi-Fi card", _ => "" }; if !n.is_empty() { if let Some(t) = num(h.join("temp1_input")) { add(n, t / 1000.0) } } }
    for z in list("/sys/class/thermal").into_iter().filter(|z| z.file_name().map_or(false, |n| n.to_string_lossy().starts_with("thermal_zone"))) { let path = rd(z.join("device/path")).unwrap_or_default(); let n = path.rsplit('.').next().unwrap_or("").trim_matches('_').to_string(); let n = if n.is_empty() { rd(z.join("type")).unwrap_or_default() } else { n }; let Some(t) = num(z.join("temp")) else { continue }; let t = t / 1000.0; if n == "GFXZ" && t == 25.0 { continue } if let Some(p) = place(&n) { add(p, t) } }
    if o.temps.iter().any(|t| t.0 == "Processor") { o.temps.retain(|t| t.0 != "Processor area") }
    o.temps.sort_by_key(|t| match t.0.as_str() { "Processor" | "Processor area" => 0, "Graphics chip" | "Graphics area" => 1, _ => 2 });
    for h in list("/sys/class/hwmon") { for i in 1..5 { if let Some(r) = num(h.join(format!("fan{i}_input"))) { let n = rd(h.join(format!("fan{i}_label"))).unwrap_or(format!("Fan {}", o.fans.len() + 1)); o.fans.push((n, r as u32)) } } }
    for r in list("/sys/class/rfkill") { if rd(r.join("type")).as_deref() == Some("wlan") { o.radio = Some(rd(r.join("soft")).as_deref() != Some("1")) } }
    if o.radio != Some(false) { if let Some(s) = crate::settings::wpa("STATUS") { let g = |s: &str, k: &str| s.lines().find_map(|l| l.strip_prefix(k).map(|x| x.to_string())); if let Some(n) = g(&s, "ssid=") { let p = crate::settings::wpa("SIGNAL_POLL").unwrap_or_default(); let i = |k: &str| g(&p, k).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0); o.wifi = Some((crate::settings::plain(&n), i("RSSI="), i("LINKSPEED=").max(0) as u32)) } } }
    if let Some(l) = kbd() { o.keys = Some((num(l.join("brightness")).unwrap_or(0.0) as u32, num(l.join("max_brightness")).unwrap_or(1.0) as u32)) }
    o.modes = rd(format!("{ACPI}_choices")).map(|s| s.split_whitespace().map(|x| x.into()).collect()).unwrap_or_default(); o.mode = rd(ACPI).unwrap_or_default(); o
}
const ACPI: &str = "/sys/firmware/acpi/platform_profile";
fn kbd() -> Option<PathBuf> { list("/sys/class/leds").into_iter().find(|p| p.to_string_lossy().contains("kbd_backlight")) }
pub fn set_keys(v: u32) { if let Some(l) = kbd() { let _ = std::fs::write(l.join("brightness"), v.to_string()); } refresh() }
pub fn set_radio(on: bool) { for r in list("/sys/class/rfkill") { if rd(r.join("type")).as_deref() == Some("wlan") { let _ = std::fs::write(r.join("soft"), if on { "0" } else { "1" }); } } refresh() }
pub fn set_limit(v: u32) -> bool { let mut ok = false; for p in list("/sys/class/power_supply") { let f = p.join("charge_control_end_threshold"); if f.exists() { let s = p.join("charge_control_start_threshold"); if s.exists() { let _ = std::fs::write(&s, if v >= 100 { "0".into() } else { v.saturating_sub(5).to_string() }); } ok |= std::fs::write(&f, v.to_string()).is_ok() } } refresh(); ok }
/// Quiet (2), balanced (0) or fast (1): the processor's own preference, and the laptop's fan and heat plan if it has one.
pub fn set_mode(m: i64) {
    RESET.store(true, Relaxed); crate::settings::put("cpu_mode", &m.to_string()); crate::settings::cpu_mode(); let have: Vec<String> = rd(format!("{ACPI}_choices")).map(|s| s.split_whitespace().map(|x| x.into()).collect()).unwrap_or_default(); let want: &[&str] = match m { 1 => &["performance"], 2 => &["quiet", "low-power", "cool"], _ => &["balanced"] }; if let Some(w) = want.iter().find(|w| have.iter().any(|h| h == *w)) { let _ = std::fs::write(ACPI, w); } refresh()
}
fn refresh() { if let Some((t, t0)) = T.get() { WATCH.store(t0.elapsed().as_millis() as u64 + 4000, Relaxed); t.unpark() } }
#[cfg(test)]
mod tests { use super::*;
    // Numbers from a real HP EliteBook 840 G8 report.
    #[test] fn battery_health() { *DRAW.lock().unwrap() = 0.0; let b = bat(99, "Not charging", 3.515 * 11.55, 3.521 * 11.55, 4.59 * 11.55, 0.0, 142); assert_eq!((b.health, b.cycles, b.mins), (Some(77), Some(142), None)); *DRAW.lock().unwrap() = 0.0; let b = bat(50, "Discharging", 20.0, 40.0, 53.0, 10.0, 0); assert_eq!((b.mins, b.cycles), (Some(120), None)) }
    #[test] fn zone_names() { assert_eq!(place("CPUZ"), Some("Processor area")); assert_eq!(place("XYZ"), None) }
}
