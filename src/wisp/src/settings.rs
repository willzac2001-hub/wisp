//! Settings (screen size, keyboard, time zone) and Wi-Fi.
use crate::gfx::*;
use crate::ui::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

static STORE: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
fn file() -> std::path::PathBuf { crate::files::home().join("system/settings.txt") }
pub fn load() { if let Ok(t) = std::fs::read_to_string(file()) { *STORE.lock().unwrap() = t.lines().filter_map(|l| l.split_once('=')).map(|(a, b)| (a.trim().into(), b.trim().into())).collect() } }
pub fn get(k: &str) -> Option<String> { STORE.lock().unwrap().get(k).cloned() }
pub fn num(k: &str) -> Option<i64> { get(k)?.parse().ok() }
static UNSAVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The desktop saves settings in the background, because a slow stick would hold everything up.
pub static LATER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn put(k: &str, v: &str) { use std::sync::atomic::Ordering::Relaxed; STORE.lock().unwrap().insert(k.into(), v.into()); if LATER.load(Relaxed) { if !UNSAVED.swap(true, Relaxed) { std::thread::spawn(|| flush(false)); } } else { flush(true) } }
static WRITING: Mutex<()> = Mutex::new(());
/// Write the settings out. If the stick is unplugged they wait in memory until it's back.
pub fn flush(force: bool) { use std::sync::atomic::Ordering::Relaxed; let _one = WRITING.lock(); if !UNSAVED.swap(false, Relaxed) && !force { return } let t: String = STORE.lock().unwrap().iter().map(|(a, b)| format!("{a}={b}\n")).collect(); if crate::files::write_safe(&file(), t.as_bytes()).is_err() { UNSAVED.store(true, Relaxed) } else { crate::safe::plain() } }

// ------------------------------------------------------------ Wi-Fi, by talking to wpa_supplicant's control socket
pub fn wifi_dev() -> Option<String> { std::fs::read_dir("/sys/class/net").ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| std::path::Path::new(&format!("/run/wpa/{n}")).exists()) }
pub fn wpa(cmd: &str) -> Option<String> {
    use std::os::unix::net::UnixDatagram; use std::sync::atomic::*; static N: AtomicU32 = AtomicU32::new(0);
    let dev = wifi_dev()?; let me = format!("/run/wisp-wpa-{}", N.fetch_add(1, Ordering::Relaxed)); let _ = std::fs::remove_file(&me);
    let s = UnixDatagram::bind(&me).ok()?; let r = (|| { s.connect(format!("/run/wpa/{dev}")).ok()?; s.set_read_timeout(Some(std::time::Duration::from_secs(3))).ok()?; s.send(cmd.as_bytes()).ok()?; let mut b = vec![0; 65536]; let n = s.recv(&mut b).ok()?; Some(String::from_utf8_lossy(&b[..n]).to_string()) })();
    let _ = std::fs::remove_file(&me); r
}
/// wpa_supplicant prints odd bytes in names as \xNN.
pub fn plain(s: &str) -> String { let b = s.as_bytes(); let mut o = vec![]; let mut i = 0; while i < b.len() { if b[i] == b'\\' && i + 1 < b.len() { match b[i + 1] { b'x' if i + 3 < b.len() => { o.push(u8::from_str_radix(&s[i + 2..i + 4], 16).unwrap_or(b'?')); i += 4; continue } c => { o.push(c); i += 2; continue } } } o.push(b[i]); i += 1 } String::from_utf8_lossy(&o).into() }
#[derive(Clone, PartialEq)]
pub struct Net { pub name: String, pub dbm: i32, pub lock: bool, pub ent: bool, pub sae_only: bool }
fn scan() -> Vec<Net> {
    let mut v: Vec<Net> = vec![];
    for l in wpa("SCAN_RESULTS").unwrap_or_default().lines().skip(1) { let f: Vec<&str> = l.splitn(5, '\t').collect(); if f.len() < 5 || f[4].is_empty() || f[4].starts_with("\\x00") { continue } let n = Net { name: plain(f[4]), dbm: f[2].parse().unwrap_or(-90), lock: f[3].contains("WPA") || f[3].contains("WEP") || f[3].contains("RSN"), ent: f[3].contains("EAP") && !f[3].contains("PSK"), sae_only: f[3].contains("SAE") && !f[3].contains("PSK") }; match v.iter_mut().find(|x| x.name == n.name) { Some(x) => if n.dbm > x.dbm { *x = n }, None => v.push(n) } }
    v.sort_by(|a, b| b.dbm.cmp(&a.dbm)); v
}
pub fn status() -> (Option<String>, String) { let s = wpa("STATUS").unwrap_or_default(); let g = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).map(|s| s.to_string()); let st = g("wpa_state=").unwrap_or_default(); (g("ssid=").map(|s| plain(&s)), st) }
/// True when some network card has an address on a real network.
pub fn online() -> bool { std::fs::read_to_string("/proc/net/route").map_or(false, |t| t.lines().skip(1).any(|l| l.split_whitespace().nth(1) == Some("00000000"))) }
fn join(n: &Net, pass: &str) -> Result<(), String> {
    let hexs = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>(); let ok = |c: String| match wpa(&c) { Some(r) if r.starts_with("OK") => Ok(()), _ => Err("Wi-Fi didn't accept those details".to_string()) };
    for l in wpa("LIST_NETWORKS").unwrap_or_default().lines().skip(1) { let f: Vec<&str> = l.split('\t').collect(); if f.len() > 1 && plain(f[1]) == n.name { wpa(&format!("REMOVE_NETWORK {}", f[0])); } }
    let id = wpa("ADD_NETWORK").ok_or("Wi-Fi isn't responding")?; let id = id.trim().to_string(); ok(format!("SET_NETWORK {id} ssid {}", hexs(&n.name)))?;
    if n.lock { if pass.len() < 8 { wpa(&format!("REMOVE_NETWORK {id}")); return Err("Wi-Fi passwords have at least 8 characters".into()) } let p: String = pass.chars().filter(|c| *c != '"').collect(); if p != pass { return Err("Passwords containing \" aren't supported yet".into()) }
        if n.sae_only { ok(format!("SET_NETWORK {id} key_mgmt SAE"))?; ok(format!("SET_NETWORK {id} ieee80211w 2"))?; ok(format!("SET_NETWORK {id} sae_password \"{pass}\""))? } else { ok(format!("SET_NETWORK {id} key_mgmt WPA-PSK WPA-PSK-SHA256"))?; ok(format!("SET_NETWORK {id} ieee80211w 1"))?; ok(format!("SET_NETWORK {id} psk \"{pass}\""))? }
    } else { ok(format!("SET_NETWORK {id} key_mgmt NONE"))? }
    // The one chosen last wins when several saved ones are in range.
    let pri = num("wifi_pri").unwrap_or(0) + 1; put("wifi_pri", &pri.to_string()); let _ = ok(format!("SET_NETWORK {id} priority {pri}"));
    ok(format!("SELECT_NETWORK {id}"))?; wpa("ENABLE_NETWORK all"); *PICKED.lock().unwrap() = Some(std::time::Instant::now()); Ok(())
}
static PICKED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// Can we reach the internet, rather than only the Wi-Fi box?
pub fn internet() -> bool { use std::net::{SocketAddr, TcpStream}; ["1.1.1.1:443", "8.8.8.8:443", "9.9.9.9:443"].iter().any(|a| TcpStream::connect_timeout(&a.parse::<SocketAddr>().unwrap(), std::time::Duration::from_secs(4)).is_ok()) }
/// Saved networks that are in range right now: (id, name).
fn saved_here() -> Vec<(String, String)> { let near: Vec<String> = scan().into_iter().map(|n| n.name).collect(); wpa("LIST_NETWORKS").unwrap_or_default().lines().skip(1).filter_map(|l| { let f: Vec<&str> = l.split('\t').collect(); (f.len() > 1).then(|| (f[0].to_string(), plain(f[1]))) }).filter(|(_, n)| near.contains(n)).collect() }
/// A saved network that lets you join but has no internet (a work or guest Wi-Fi, say) is left for another saved one in range.
/// It's set aside for ten minutes, and only when something else is there to use instead.
pub fn watch() { std::thread::Builder::new().name("wifi-watch".into()).stack_size(256 << 10).spawn(|| { let mut bad = 0u32; let mut aside: Vec<(String, std::time::Instant)> = vec![]; let mut was = String::new(); let mut n = 0u32; loop { std::thread::sleep(std::time::Duration::from_secs(2));
    // Moved to another network so quickly that the card never looked unplugged: ask the new one for an address, or the old one is kept and nothing gets through.
    if let Some(d) = wifi_dev() { let s = wpa("STATUS").unwrap_or_default(); let now = if s.contains("wpa_state=COMPLETED") { s.lines().find_map(|l| l.strip_prefix("ssid=")).unwrap_or("").to_string() } else { String::new() }; if !now.is_empty() && !was.is_empty() && now != was { let _ = std::fs::write(format!("/run/card.{d}"), "0\n"); } if !now.is_empty() { was = now } }
    n += 1; if n % 5 != 0 { continue }
    if !aside.is_empty() && aside.iter().all(|a| a.1.elapsed().as_secs() >= 600) { aside.clear(); wpa("BSSID_IGNORE clear"); wpa("BLACKLIST clear"); }
    if crate::hot::on().is_some() || wifi_dev().is_none() { bad = 0; continue } let s = wpa("STATUS").unwrap_or_default(); let g = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).map(|x| x.to_string());
    if g("wpa_state=").as_deref() != Some("COMPLETED") || PICKED.lock().unwrap().map_or(false, |t| t.elapsed().as_secs() < 180) { bad = 0; continue }
    // A cable or phone over USB doing the work is fine too.
    if internet() { bad = 0; continue } bad += 1; if bad < 5 { continue } bad = 0;
    let (Some(id), Some(name)) = (g("id="), g("ssid=").map(|x| plain(&x))) else { continue }; let others: Vec<(String, String)> = saved_here().into_iter().filter(|(i, _)| *i != id && !aside.iter().any(|a| a.0 == *i)).collect(); if others.is_empty() { continue }
    // Ignore its Wi-Fi boxes for a while (wpa_supplicant forgets this when it restarts, and never saves it).
    let mut boxes: Vec<String> = g("bssid=").into_iter().collect(); for l in wpa("SCAN_RESULTS").unwrap_or_default().lines().skip(1) { let f: Vec<&str> = l.splitn(5, '\t').collect(); if f.len() == 5 && plain(f[4]) == name { boxes.push(f[0].to_string()) } }
    for b in boxes { if !wpa(&format!("BSSID_IGNORE {b}")).map_or(false, |r| r.starts_with("OK")) { wpa(&format!("BLACKLIST {b}")); } }
    aside.push((id, std::time::Instant::now())); wpa("REASSOCIATE"); *crate::net::NOTE.lock().unwrap() = Some(format!("“{name}” had no internet, so Wisp moved to another saved Wi-Fi in range."));
    crate::ui::wake() } }).ok(); }

// ------------------------------------------------------------ the Settings window
#[derive(Clone, Copy, PartialEq)]
enum Act { /** Bluetooth and hotspot: what to do, and to which device */ Bt(u8, u8), Page(usize), Set(usize, usize), Theme(usize), Net(usize), Connect, Cancel, Rescan, Forget, PwField, Show, Do(u8), Src, Word(usize), Sec(u8), SecShow }
/// One choice of several, saved under `key`. The first number is the default.
struct Opt { page: usize, title: &'static str, key: &'static str, def: i64, vals: &'static [(&'static str, i64)], note: &'static str }
const ONOFF: &[(&str, i64)] = &[("On", 1), ("Off", 0)];
const SPEED: &[(&str, i64)] = &[("Slowest", 1), ("Slow", 2), ("Normal", 3), ("Fast", 4), ("Fastest", 5)];
const PAGES: [(&str, Icon); 14] = [("Appearance", Icon::Image), ("Wi-Fi and network", Icon::Web), ("Trackpad and mouse", Icon::Pad), ("Keyboard", Icon::Keys), ("Documents", Icon::Doc), ("Browser", Icon::Search), ("Screen and power", Icon::Power), ("Date and time", Icon::Clock), ("Boot menu", Icon::Menu), ("Updates", Icon::Reload), ("About", Icon::Gear), ("Password and security", Icon::Lock), ("Sound", Icon::Sound), ("Bluetooth", Icon::Bt)];
/// The order they're listed in.
const ORDER: [usize; 14] = [0, 1, 13, 2, 3, 4, 5, 6, 12, 11, 7, 8, 9, 10];
fn beside(p: usize, d: usize) -> usize { let i = ORDER.iter().position(|x| *x == p).unwrap_or(0); ORDER[(i + d) % ORDER.len()] }
const OPTS: &[Opt] = &[
    Opt { page: 0, title: "Size of everything", key: "scale", def: 0, vals: &[("100%", 100), ("125%", 125), ("150%", 150), ("175%", 175), ("200%", 200)], note: "" },
    Opt { page: 0, title: "Home screen picture", key: "wall", def: 1, vals: &[("Hills", 1), ("Plain colour", 0)], note: "" },
    Opt { page: 0, title: "Recent documents on the home screen", key: "recent", def: 1, vals: ONOFF, note: "" },
    Opt { page: 0, title: "Show the date next to the clock", key: "bardate", def: 0, vals: ONOFF, note: "" },
    Opt { page: 0, title: "New windows open", key: "win_open", def: 0, vals: &[("Full size", 0), ("As a smaller window", 1)], note: "Drag a window by its title bar. The sides of the screen put it side by side with another, and the top makes it full size." },
    Opt { page: 0, title: "Wobbly windows", key: "wobble", def: 1, vals: ONOFF, note: "Windows bend like jelly when you drag them." },
    Opt { page: 0, title: "Title bar on full-size windows", key: "titles", def: 1, vals: ONOFF, note: "Off gives more room. The Windows key with Down makes a window smaller again." },
    Opt { page: 6, title: "Night light", key: "night", def: 0, vals: &[("Off", 0), ("In the evening", 2), ("Always on", 1)], note: "Warmer colours with less blue light, easier on the eyes at night. It works in the full browser too." },
    Opt { page: 6, title: "How warm", key: "night_level", def: 2, vals: &[("A little", 1), ("Warm", 2), ("Very warm", 3)], note: "" },
    Opt { page: 6, title: "Evening starts at", key: "night_from", def: 20, vals: &[("6 pm", 18), ("7 pm", 19), ("8 pm", 20), ("9 pm", 21), ("10 pm", 22)], note: "It ends at 7 in the morning." },
    Opt { page: 2, title: "Pointer speed", key: "ptr", def: 3, vals: SPEED, note: "" },
    Opt { page: 2, title: "Scrolling speed", key: "scroll", def: 3, vals: SPEED, note: "" },
    Opt { page: 2, title: "Tap to click", key: "pad_tap", def: 1, vals: ONOFF, note: "One finger clicks, two fingers right-click." },
    Opt { page: 2, title: "Tap and drag", key: "pad_drag", def: 1, vals: ONOFF, note: "Tap, then touch again straight away and slide: it holds the button down, to drag windows and select text." },
    Opt { page: 2, title: "Two-finger scrolling moves", key: "pad_natural", def: 1, vals: &[("The page, like a phone", 1), ("The scroll bar, like a wheel", 0)], note: "" },
    Opt { page: 2, title: "Three-finger swipes", key: "pad_swipe", def: 1, vals: ONOFF, note: "Left or right switches window, up goes to the home screen." },
    Opt { page: 2, title: "Ignore the trackpad while typing", key: "pad_typing", def: 1, vals: ONOFF, note: "" },
    Opt { page: 2, title: "Main mouse button", key: "lefty", def: 0, vals: &[("Left", 0), ("Right", 1)], note: "" },
    Opt { page: 2, title: "Reverse the mouse wheel", key: "mouse_natural", def: 0, vals: ONOFF, note: "" },
    Opt { page: 3, title: "Layout", key: "keyboard", def: 0, vals: &[("UK", 0), ("US", 1)], note: "" },
    Opt { page: 3, title: "Delay before a held key repeats", key: "rep_delay", def: 400, vals: &[("Short", 250), ("Normal", 400), ("Long", 600)], note: "" },
    Opt { page: 3, title: "Repeat speed", key: "rep_rate", def: 30, vals: &[("Slow", 15), ("Normal", 30), ("Fast", 50)], note: "" },
    Opt { page: 3, title: "Caps Lock key acts as", key: "caps", def: 0, vals: &[("Caps Lock", 0), ("Ctrl", 1), ("Esc", 2)], note: "" },
    Opt { page: 4, title: "Font for new documents", key: "doc_font", def: 0, vals: &[("Calibri", 0), ("Arial", 1), ("Times New Roman", 2), ("Cambria", 3)], note: "" },
    Opt { page: 4, title: "Text size for new documents", key: "doc_size", def: 11, vals: &[("10", 10), ("11", 11), ("12", 12), ("14", 14)], note: "" },
    Opt { page: 4, title: "Paper for new documents", key: "doc_paper", def: 0, vals: &[("A4", 0), ("US Letter", 1)], note: "" },
    Opt { page: 4, title: "Save automatically", key: "autosave", def: 0, vals: &[("Off", 0), ("Every minute", 60), ("Every 5 minutes", 300)], note: "Works once a document has a name. It saves over the same file." },
    Opt { page: 4, title: "Zoom when a document opens", key: "doc_zoom", def: 100, vals: &[("80%", 80), ("100%", 100), ("125%", 125), ("150%", 150)], note: "" },
    Opt { page: 5, title: "Search with", key: "search", def: 0, vals: &[("DuckDuckGo", 0), ("Mojeek", 1), ("Wikipedia", 2)], note: "" },
    Opt { page: 5, title: "Run JavaScript", key: "web_js", def: 1, vals: ONOFF, note: "Many sites need it. Without it pages load faster. The JS button switches it for one site." },
    Opt { page: 5, title: "Load pictures", key: "web_pics", def: 1, vals: ONOFF, note: "Turning this off saves data and makes pages load faster." },
    Opt { page: 5, title: "Page size", key: "web_zoom", def: 100, vals: &[("90%", 90), ("100%", 100), ("110%", 110), ("125%", 125), ("150%", 150)], note: "Used for newly opened pages." },
    Opt { page: 5, title: "Always use the simple reading view", key: "web_simple", def: 0, vals: ONOFF, note: "" },
    Opt { page: 5, title: "Bar at the bottom of the full browser", key: "full_bar", def: 1, vals: ONOFF, note: "Wi-Fi, battery, the time and a way back to Wisp. Takes effect the next time it opens." },
    Opt { page: 5, title: "Keep the full browser ready in memory", key: "full_ram", def: 1, vals: ONOFF, note: "It opens and runs much faster. Uses about 350 MB, on PCs with 6 GB or more. Takes effect after a restart." },
    Opt { page: 12, title: "Load graphics and sound drivers when Wisp starts", key: "drivers_boot", def: 1, vals: ONOFF, note: "Brightness, sound and deep sleep need them. They come with the full browser. Starting takes a few seconds longer." },
    Opt { page: 6, title: "Turn the screen black after", key: "blank", def: 10, vals: &[("Never", 0), ("2 min", 2), ("5 min", 5), ("10 min", 10), ("30 min", 30)], note: "Any key or movement brings it back." },
    Opt { page: 6, title: "When the lid is closed", key: "lid", def: 0, vals: &[("Sleep", 0), ("Turn the screen off", 1), ("Do nothing", 2)], note: "Nothing happens while another screen is plugged in." },
    Opt { page: 6, title: "On battery, sleep when not used for", key: "sleep_idle", def: 0, vals: &[("Never", 0), ("15 min", 15), ("30 min", 30), ("1 hour", 60)], note: "It stays awake while sound is playing or a Python app is running." },
    Opt { page: 6, title: "The PC's power button", key: "power_key", def: 0, vals: &[("Shuts down", 0), ("Asks first", 1), ("Does nothing", 2), ("Sleep", 3)], note: "" },
    Opt { page: 6, title: "Processor", key: "cpu_mode", def: 0, vals: &[("Balanced", 0), ("Fastest", 1), ("Save battery", 2)], note: "Does nothing on PCs that manage this themselves." },
    Opt { page: 7, title: "Clock", key: "clock12", def: 0, vals: &[("24-hour", 0), ("12-hour", 1)], note: "" },
    Opt { page: 8, title: "Show the boot menu for", key: "boot_wait", def: 5, vals: &[("Skip it", 0), ("3 seconds", 3), ("5 seconds", 5), ("10 seconds", 10), ("Until I choose", -1)], note: "With Skip it, hold Shift or tap Esc while starting to see the menu." },
    Opt { page: 8, title: "Start this if I don't choose", key: "boot_pick", def: 0, vals: &[("Wisp", 0), ("Whatever I used last", 1), ("Windows", 2), ("Linux", 3)], note: "" },
    Opt { page: 9, title: "Check for updates once a day", key: "update_auto", def: 1, vals: ONOFF, note: "It only tells you. Nothing installs until you say so." },
];
/// Every page and choice by name, with its page, for the search box on the home screen.
pub fn titles() -> Vec<(&'static str, usize)> { PAGES.iter().enumerate().map(|(i, p)| (p.0, i)).chain([("Install Wisp on this PC", 9), ("Copy Wisp to another stick", 9), ("Encrypt my files", 11), ("Lock screen", 11), ("Brightness", 6), ("Volume", 12), ("Speakers and headphones", 12), ("Headphones", 13), ("Game controller", 13), ("Phone's internet", 13), ("Hotspot", 1), ("Wi-Fi without a router", 1)]).chain(OPTS.iter().map(|o| (o.title, o.page))).collect() }
fn val(o: &Opt) -> i64 { if o.key == "scale" { SCALE.load(std::sync::atomic::Ordering::Relaxed) as i64 } else if o.key == "lid" { crate::nap::choice() } else { num(o.key).unwrap_or(o.def) } }
pub fn cpu_mode() { let m = num("cpu_mode").unwrap_or(0); let (gov, epp): (&[&str], &str) = match m { 1 => (&["performance"], "performance"), 2 => (&["powersave"], "power"), _ => (&["schedutil", "ondemand", "powersave"], "balance_performance") };
    for c in std::fs::read_dir("/sys/devices/system/cpu").into_iter().flatten().flatten() { let d = c.path().join("cpufreq"); let have = std::fs::read_to_string(d.join("scaling_available_governors")).unwrap_or_default(); if let Some(g) = gov.iter().find(|g| have.split_whitespace().any(|h| h == **g)) { let _ = std::fs::write(d.join("scaling_governor"), g); } let _ = std::fs::write(d.join("energy_performance_preference"), epp); } }
/// Apply saved choices that live outside the desktop.
pub fn apply_all() { if num("cpu_mode").unwrap_or(0) != 0 { cpu_mode() } }
fn light() -> Option<std::path::PathBuf> { std::fs::read_dir("/sys/class/backlight").ok()?.flatten().next().map(|e| e.path()) }
/// Switch the screen's own light off while nothing is shown.
pub fn light_up(on: bool) { if let Some(d) = light() { let _ = std::fs::write(d.join("bl_power"), if on { "0" } else { "4" }); } }
pub fn brightness() -> Option<i64> { let d = light()?; let g = |n: &str| std::fs::read_to_string(d.join(n)).ok()?.trim().parse::<i64>().ok(); Some(g("brightness")? * 100 / g("max_brightness")?.max(1)) }
pub fn set_brightness(p: i64) { if let Some(d) = light() { if let Some(m) = std::fs::read_to_string(d.join("max_brightness")).ok().and_then(|m| m.trim().parse::<i64>().ok()) { let _ = std::fs::write(d.join("brightness"), (p.clamp(5, 100) * m / 100).max(1).to_string()); } } }

pub struct Settings { hits: Hits<Act>, page: usize, nets: Vec<Net>, ask: Option<(Net, Field)>, st: (Option<String>, String), msg: String, ticks: u32, trying: u32, scroll: i32, tall: i32, src: Field, src_on: bool, /** the password page: what it's asking for, and what's typed */ sec: u8, words: [Field; 3], word: usize, up: crate::update::Shared, drives: Vec<crate::clone::Drive>, /** devices in the order they were drawn */ bt: Vec<String>, hot: String }
fn words() -> [Field; 3] { std::array::from_fn(|_| Field { secret: true, ..Default::default() }) }
impl Settings {
    /// Which of the three boxes (current, new, new again) this step needs.
    fn asks(&self) -> &'static [usize] { match self.sec { 1 => &[1, 2], 2 => &[0, 1, 2], 3..=5 => &[0], _ => &[] } }
    /// 10: lock the screen only. 11: encrypt as well. 12: go ahead with what was asked.
    fn secure(&mut self, n: u8, cx: &mut Cx) {
        use crate::safe; if n < 10 { self.sec = n; self.words = words(); self.word = self.asks().first().copied().unwrap_or(0); self.msg.clear(); return } if n == 20 { cx.cmds.push(Cmd::Reboot); return } if n == 21 { safe::STATE.lock().unwrap().line.clear(); return }
        let [old, new, again] = [0, 1, 2].map(|i| self.words[i].text()); let least = if n == 11 || self.sec == 2 && safe::open_now() { safe::LEAST_SAFE } else { safe::LEAST };
        if self.sec <= 2 { if new.chars().count() < least { self.msg = format!("Use at least {least} characters. Four random words are strong and easy to remember."); return } if new != again { self.msg = "Those two don't match. Type the new password again.".into(); self.words[2] = Field { secret: self.words[2].secret, ..Default::default() }; self.word = 2; return } }
        if self.sec == 4 && old.chars().count() < safe::LEAST_SAFE { self.msg = format!("That password is too short to protect files. Change it to one of at least {} characters first.", safe::LEAST_SAFE); return }
        match (self.sec, n) { (1, 11) => safe::encrypt(new), (1, _) => safe::set(new), (2, _) => safe::change(old, new), (3, _) => safe::clear(old), (4, _) => safe::encrypt(old), (5, _) => safe::turn_off(old), _ => return } self.sec = 0; self.words = words(); self.msg.clear();
    }
    pub fn new(up: crate::update::Shared) -> Settings { wpa("SCAN"); let mut s = Settings { bt: vec![], hot: String::new(), hits: Hits::default(), page: 0, nets: vec![], ask: None, st: (None, String::new()), msg: String::new(), ticks: 0, trying: 0, scroll: 0, tall: 0, src: Field::new(&get("update_from").unwrap_or_default()), src_on: false, sec: 0, words: words(), word: 0, up, drives: vec![] }; s.refresh(); s }
    pub fn at(mut self, p: usize) -> Settings { self.page = p; self }
    fn refresh(&mut self) { self.nets = scan(); self.st = status() }
    fn connect(&mut self) { if let Some((n, f)) = self.ask.take() { match join(&n, &f.text()) { Ok(()) => { self.msg = format!("Connecting to {}…", n.name); self.trying = 1; self.ask = Some((n, f)); self.ask.as_mut().unwrap().1.secret = true } Err(e) => { self.msg = e; self.ask = Some((n, f)) } } } }
    fn keep_src(&mut self) { if self.src_on { self.src_on = false; put("update_from", self.src.text().trim()) } }
    fn act(&mut self, a: Act, cx: &mut Cx) {
        if a != Act::Src { self.keep_src() }
        match a {
            Act::Page(p) => { self.page = p; self.scroll = 0; self.msg.clear(); self.sec = 0; self.words = words() }
            Act::Word(i) => self.word = i, Act::Sec(n) => self.secure(n, cx), Act::SecShow => { let s = !self.words[1].secret; for w in &mut self.words { w.secret = s } }
            Act::Set(i, j) => { let o = &OPTS[i]; let v = o.vals[j].1; put(o.key, &v.to_string()); match o.key { "lid" => put("nap_bad", ""), "scale" => SCALE.store(v as u32, std::sync::atomic::Ordering::Relaxed), "cpu_mode" => cpu_mode(), "boot_wait" | "boot_pick" => crate::boot::save_menu(), _ => {} } }
            Act::Net(i) => if let Some(n) = self.nets.get(i).cloned() { self.msg.clear(); if n.ent { self.msg = "This network needs a work or school login, which isn't supported yet.".into() } else { let l = n.lock; self.ask = Some((n, Field { secret: true, ..Default::default() })); if !l { self.connect() } } },
            Act::Connect => self.connect(), Act::Cancel => { self.ask = None; self.msg.clear(); self.trying = 0 } Act::Rescan => { wpa("SCAN"); self.msg = "Looking for networks…".into() }
            Act::Forget => { if let Some(id) = wpa("STATUS").and_then(|s| s.lines().find_map(|l| l.strip_prefix("id=").map(|s| s.to_string()))) { wpa(&format!("REMOVE_NETWORK {id}")); wpa("SAVE_CONFIG"); } self.refresh() }
            Act::Theme(i) => cx.cmds.push(Cmd::Theme(i)), Act::Show => if let Some((_, f)) = &mut self.ask { f.secret = !f.secret }, Act::PwField => {} Act::Src => self.src_on = true,
            Act::Bt(k, i) => { let m = self.bt.get(i as usize).cloned().unwrap_or_default(); match k { 0 => crate::bt::power(true), 1 => crate::bt::power(false), 2 => crate::bt::scan(), 3 => crate::bt::pair(&m), 4 => crate::bt::connect(&m), 5 => crate::bt::disconnect(&m), 6 => crate::bt::forget(&m), 7 => { cx.toast("Asking the phone…"); std::thread::spawn(move || { let r = crate::bt::internet(&m); let mut s = crate::bt::ST.lock().unwrap(); s.msg = match r { Ok(()) => "Connected to the phone's internet.".into(), Err(e) => format!("Couldn't use its internet: {e}.") }; drop(s); crate::ui::wake() }); } 8 => crate::bt::answer(true), 9 => crate::bt::answer(false),
                10 => { self.hot = "Starting…".into(); match crate::hot::start() { Ok(t) => self.hot = t, Err(e) => self.hot = format!("Couldn't start it: {e}.") } } _ => { crate::hot::stop(); self.hot.clear(); wpa("SCAN"); } } }
            Act::Do(n) => match n {
                0..=10 if self.page == 7 => { put("zone", &n.to_string()); crate::clock::set_zone(n as usize) }
                20 => { let _ = std::process::Command::new("/bin/sh").arg("-c").arg("timeout 15 ntpd -n -q -p pool.ntp.org -p time.cloudflare.com").spawn().map(|mut c| std::thread::spawn(move || { let _ = c.wait(); })); cx.toast("Asking the internet for the time…") }
                160..=170 if self.page == 12 => crate::full::set_volume((n as i64 - 160) * 10), 175..=190 if self.page == 12 => { if let Some(o) = crate::sound::outs().get(n as usize - 175) { put("sound_out", &o.key()); let _ = crate::sound::test(); } } 195 if self.page == 12 => if let Err(e) = crate::sound::test() { cx.toast(format!("Couldn't play it: {e}")) }, 196 if matches!(self.page, 6 | 12) => { crate::nap::DRIVER.store(1, std::sync::atomic::Ordering::Relaxed); crate::ui::wake() }
                21 => { let _ = std::fs::remove_file(crate::files::home().join("system/bookmarks.txt")); cx.toast("Bookmarks cleared") }
                160 => crate::full::start(), 161 => cx.cmds.push(Cmd::Full(String::new())), 162 => self.msg = "full".into(), 163 => { self.msg.clear(); cx.toast(crate::full::remove(false)) } 164 => { self.msg.clear(); cx.toast(crate::full::remove(true)) } 165 => self.msg.clear(),
                192 => crate::host::look(), n @ 182..=185 => if let Some(d) = crate::host::STATE.lock().unwrap().places.get(n as usize - 182) { self.msg = format!("host {}", d.dev) }, n @ 186..=189 => if let Some(d) = crate::host::STATE.lock().unwrap().places.get(n as usize - 186) { self.msg = format!("unhost {}", d.dev) },
                n @ (190 | 191) => { let d = self.msg.split_once(' ').and_then(|(_, n)| crate::host::STATE.lock().unwrap().places.iter().find(|d| d.dev == n).cloned()); if let Some(d) = d { if n == 190 { crate::host::start(d) } else { crate::host::clear(d) } } self.msg.clear() }
                n @ 170..=178 => if let Some(d) = self.drives.get(n as usize - 170) { self.msg = format!("clone {}", d.dev) }, 180 => { if let Some(d) = self.msg.strip_prefix("clone ").and_then(|n| self.drives.iter().find(|d| d.dev == n)) { crate::clone::start(d.clone()) } self.msg.clear() }
                n @ 60..=62 if self.page == 1 => cx.cmds.push(Cmd::Net(n - 60)),
                30 => crate::update::start(&self.up, false), 31 => crate::update::start(&self.up, true), 32 => cx.cmds.push(Cmd::Reboot), 33 => match crate::update::go_back() { Ok(v) => { self.up.lock().unwrap().ready = true; self.up.lock().unwrap().line = format!("Version {v} will start next time. Restart to use it.") } Err(e) => cx.toast(e) },
                40 => match crate::boot::report() { Ok(_) => cx.toast("Saved “Wisp hardware report” in Documents"), Err(e) => cx.toast(format!("Couldn't save it: {e}")) }, 41 => cx.cmds.push(Cmd::Perf(0)),
                42 => self.msg = "reset".into(), 43 => { let keep = ["update_from", "hands_off", "full_version"].map(|k| (k, get(k))).into_iter().chain(crate::packs::KNOWN.iter().map(|a| a.id).map(|i| format!("app_{i}")).map(|k| { let v = get(&k); (&*Box::leak(k.into_boxed_str()), v) })).collect::<Vec<_>>(); STORE.lock().unwrap().clear(); for (k, v) in keep { if let Some(v) = v { put(k, &v) } } cx.cmds.push(Cmd::Theme(0)); crate::clock::set_zone(0); crate::boot::save_menu(); self.msg.clear(); cx.toast("Settings are back to how they started") }
                200..=230 => put("lock_after", &(n as i64 - 200).to_string()), 50..=150 => set_brightness(n as i64 - 50), _ => {} }
        }
    }
}
fn what_goes() -> &'static str { if crate::safe::open_now() { "Wisp, its apps and the full browser are copied. Your encrypted files, Wi-Fi passwords and logins stay here." } else { "Documents, settings, Wi-Fi and the full browser are copied from this stick." } }
struct Pen<'a> { c: &'a mut Canvas, cx: &'a Cx, hits: &'a mut Hits<Act>, x: i32, y: i32, w: i32 }
impl Pen<'_> {
    fn head(&mut self, t: &str) { self.c.text(self.x as f32, self.y as f32 + sf(16.0), t, ui(15.0).b(), col::ink()); self.y += s(28) }
    fn text(&mut self, t: &str, k: u32) { let f = ui(13.5); let mut x = self.x as f32; self.y += s(14); for w in t.split(' ') { let n = width(w, f); if x + n > (self.x + self.w) as f32 { x = self.x as f32; self.y += s(20) } x = self.c.text(x, self.y as f32, w, f, k) + advance(' ', f) } self.y += s(12) }
    fn chips(&mut self, v: Vec<(String, Act, bool)>) { let f = ui(14.0); let mut x = self.x; for (t, a, on) in v { let w = width(&t, f) as i32 + s(28); if x + w > self.x + self.w { x = self.x; self.y += s(40) } let r = Rect::new(x, self.y, w, s(34)); self.c.boxed(r, s(17), s(1), if on { col::acc() } else { col::line() }, if on { col::acc_soft() } else if self.cx.over(r) { col::hover() } else { col::paper() }); self.c.text(r.x as f32 + sf(14.0), mid(r, f), &t, f, col::ink()); self.hits.add(r, a); x += w + s(8) } self.y += s(44) }
    fn button(&mut self, t: &str, a: Act, main: bool) { let w = width(t, ui(14.0)) as i32 + s(36); let r = Rect::new(self.x, self.y, w, s(36)); button(self.c, self.cx, r, t, main); self.hits.add(r, a); self.y += s(46) }
}
impl App for Settings {
    fn title(&self) -> String { "Settings".into() }
    fn icon(&self) -> Icon { Icon::Gear }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        c.fill(a, col::paper()); self.hits.clear(); cx.cursor = Cursor::Arrow; let narrow = a.w < s(760); let sw = if narrow { s(54) } else { s(216) }; let side = Rect::new(a.x, a.y, sw, a.h); c.fill(side, col::bg()); let ih = s(40).min((a.h - s(16)) / PAGES.len() as i32);
        for (row, i) in ORDER.into_iter().enumerate() { let (t, ic) = &PAGES[i]; let r = Rect::new(side.x + s(8), side.y + s(8) + ih * row as i32, sw - s(16), ih - s(2)); if i == self.page { c.round(r, s(7), col::acc_soft()) } else if cx.over(r) { c.round(r, s(7), col::hover()) } icon(c, *ic, Rect::new(r.x + s(10), r.y + (r.h - s(17)) / 2, s(17), s(17)), col::acc()); if !narrow { c.text(r.x as f32 + sf(38.0), mid(r, ui(14.0)), t, ui(14.0), col::ink()); } self.hits.add(r, Act::Page(i)) }
        let body = Rect::new(a.x + sw, a.y, a.w - sw, a.h); let old = c.push_clip(body); self.scroll = self.scroll.clamp(0, (self.tall - body.h).max(0)); let cxr: &Cx = cx; let first = self.hits.v.len(); let x = body.x + s(30);
        let asks = self.asks();
        let mut p = Pen { c, cx: cxr, hits: &mut self.hits, x, y: body.y + s(20) - self.scroll, w: (body.w - s(60)).min(s(620)) };
        p.c.text(x as f32, p.y as f32 + sf(20.0), PAGES[self.page].0, ui(24.0).b(), col::ink()); p.y += s(44);
        match self.page {
            0 => { p.head("Theme"); let per = if p.w > s(440) { 3 } else { 2 }; let tw = (p.w - s(10) * (per - 1)) / per; let th = s(84); let y = p.y; let c = &mut *p.c;
                for (i, t) in col::THEMES.iter().enumerate() { let i = i as i32; let r = Rect::new(x + (tw + s(10)) * (i % per), y + (th + s(10)) * (i / per), tw, th); let on = col::index() == i as usize; c.boxed(r, s(9), if on { s(3) } else { s(1) }, if on { col::acc() } else { col::line() }, t.sky[1]); let q = r.inset(if on { s(3) } else { s(1) }); c.fill(Rect::new(q.x, q.y + q.h / 2, q.w, q.h / 2 - s(30)), t.sky[3]); c.round(Rect::new(q.x + q.w - s(24), q.y + s(8), s(13), s(13)), s(7), t.orb); c.round(Rect::new(q.x + s(9), q.y + s(9), s(44), s(26)), s(4), t.paper); c.fill(Rect::new(q.x + s(15), q.y + s(16), s(24), s(3)), t.ink); c.fill(Rect::new(q.x + s(15), q.y + s(24), s(16), s(4)), t.acc); let b = Rect::new(q.x, q.y + q.h - s(28), q.w, s(28)); c.round(b, s(7), t.bar); c.fill(Rect::new(b.x, b.y, b.w, s(8)), t.bar); c.text(b.x as f32 + sf(10.0), mid(b, ui(13.0)), t.name, ui(13.0), t.bar_txt); p.hits.add(r, Act::Theme(i as usize)) }
                p.y += (col::THEMES.len() as i32 + per - 1) / per * (th + s(10)) + s(16) }
            1 => { let link = |n: &str| std::fs::read_link(format!("/sys/class/net/{n}/device/driver")).ok().and_then(|l| l.file_name().map(|x| x.to_string_lossy().to_string())).unwrap_or_default(); let wired = std::fs::read_dir("/sys/class/net").ok().and_then(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n != "lo" && !std::path::Path::new(&format!("/sys/class/net/{n}/phy80211")).exists() && std::fs::read_to_string(format!("/sys/class/net/{n}/carrier")).map_or(false, |s| s.trim() == "1"))); let on = online();
                let how = wired.as_deref().map(|n| if n.starts_with("bnep") { "your phone, over Bluetooth" } else if ["rndis_host", "cdc_ether", "cdc_ncm", "ipheth", "cdc_mbim", "qmi_wwan"].contains(&link(n).as_str()) { "your phone's USB cable" } else { "a network cable" });
                let line = match (&self.st.0, how, on) { (_, Some(h), true) => format!("Connected through {h}"), (_, Some(h), false) => format!("Using {h}, waiting for an address…"), (Some(n), _, true) if self.st.1 == "COMPLETED" => format!("Connected to {n}"), (Some(n), _, _) if self.st.1 == "COMPLETED" => format!("Joined {n}, waiting for an address…"), _ => "Not connected".into() }; p.text(&line, if on { col::acc() } else { col::soft() }); p.chips(vec![("Where my data goes".into(), Act::Do(60), false), ("Is it safe?".into(), Act::Do(61), false), ("Signal and speed".into(), Act::Do(62), false)]);
                if wifi_dev().is_none() { p.text("No Wi-Fi card found, or its driver isn't included. A network cable, or a phone with USB or Bluetooth tethering, will work.", col::soft()) } else {
                    let mut v = vec![("Scan again".to_string(), Act::Rescan, false)]; if self.st.1 == "COMPLETED" { v.push(("Forget this Wi-Fi".into(), Act::Forget, false)) } p.chips(v);
                    if let Some((n, fd)) = &mut self.ask { let f = ui(14.0); let r = Rect::new(x, p.y, p.w, s(124)); p.c.round(r, s(8), col::bg()); p.c.text_fit((x + s(14)) as f32, r.y as f32 + sf(26.0), &format!("Password for {}", n.name), f.b(), col::ink(), p.w as f32 - sf(28.0)); let t = Rect::new(x + s(14), r.y + s(38), p.w - s(98), s(34)); p.c.boxed(t, s(5), s(1), col::acc(), col::paper()); fd.draw(p.c, t, f, true, "", cxr.blink); p.hits.add(t, Act::PwField); let r2 = Rect::new(t.x + t.w + s(8), t.y, s(62), t.h); button(p.c, cxr, r2, if fd.secret { "Show" } else { "Hide" }, false); p.hits.add(r2, Act::Show); let r2 = Rect::new(x + s(14), r.y + s(82), s(90), s(32)); button(p.c, cxr, r2, "Connect", true); p.hits.add(r2, Act::Connect); let r2 = Rect::new(x + s(112), r.y + s(82), s(80), s(32)); button(p.c, cxr, r2, "Cancel", false); p.hits.add(r2, Act::Cancel); p.y += s(134) }
                    if !self.msg.is_empty() { p.text(&self.msg, col::ink()) }
                    for (i, n) in self.nets.iter().enumerate() { let f = ui(14.0); let r = Rect::new(x, p.y, p.w, s(38)); if cxr.over(r) { p.c.round(r, s(6), col::hover()) } let bars = if n.dbm > -55 { 4 } else if n.dbm > -67 { 3 } else if n.dbm > -78 { 2 } else { 1 }; for b in 0..4 { let bh = s(4 + 4 * b); p.c.fill(Rect::new(r.x + s(10 + 6 * b), r.y + s(28) - bh, s(4), bh), if b < bars { col::acc() } else { col::line() }) } let me = self.st.0.as_deref() == Some(&n.name) && self.st.1 == "COMPLETED"; p.c.text_fit(r.x as f32 + sf(46.0), mid(r, f), &n.name, if me { f.b() } else { f }, col::ink(), p.w as f32 - sf(140.0)); p.c.text((r.x + r.w) as f32 - sf(82.0), mid(r, ui(12.0)), if me { "connected" } else if n.lock { "password" } else { "open" }, ui(12.0), col::soft()); p.hits.add(r, Act::Net(i)); p.y += s(38) }
                    if self.nets.is_empty() { p.text("Looking for networks…", col::soft()) } } }
            _ => {} }
        if self.page == 13 { let bs = crate::bt::ST.lock().unwrap(); self.bt.clear();
            if !bs.here { p.text("This PC has no Bluetooth, or its driver isn't included. A small USB Bluetooth adapter works too.", col::soft()) } else if !bs.ready { p.text("Starting Bluetooth…", col::soft()) } else {
                p.chips(vec![("On".into(), Act::Bt(0, 0), bs.on), ("Off".into(), Act::Bt(1, 0), !bs.on)]); p.y += s(6);
                if let Some(a) = &bs.ask { let (q, yn) = match a { crate::bt::Ask::Confirm(n) => (format!("Does the device show {n}?"), true), crate::bt::Ask::Type(n) => (format!("Type {n} on the keyboard, then press Enter."), false) }; let r = Rect::new(p.x, p.y, p.w, s(if yn { 92 } else { 52 })); p.c.round(r, s(8), col::bg()); p.c.text((r.x + s(14)) as f32, r.y as f32 + sf(30.0), &q, ui(15.0).b(), col::ink()); p.y += s(46); if yn { p.x += s(14); p.chips(vec![("Yes, it matches".into(), Act::Bt(8, 0), false), ("No".into(), Act::Bt(9, 0), false)]); p.x -= s(14) } p.y += s(14) }
                if !bs.msg.is_empty() { p.text(&bs.msg, col::ink()); p.y += s(6) }
                if bs.on { let mine: Vec<&crate::bt::Dev> = bs.devs.iter().filter(|d| d.paired).collect(); if !mine.is_empty() { p.head("Your devices") }
                    for d in mine { let i = self.bt.len() as u8; self.bt.push(d.mac.clone()); let busy = bs.busy.as_deref() == Some(&d.mac); p.text(&format!("{}  ·  {}{}", d.label(), d.kind(), if d.connected { ", connected" } else if busy { ", connecting…" } else { "" }), if d.connected { col::acc() } else { col::ink() }); let mut v = vec![if d.connected { ("Disconnect".to_string(), Act::Bt(5, i), false) } else { ("Connect".to_string(), Act::Bt(4, i), false) }]; if d.nap { v.push(("Use its internet".into(), Act::Bt(7, i), false)) } v.push(("Forget".into(), Act::Bt(6, i), false)); p.chips(v); p.y += s(4) }
                    p.head("Add a device"); p.text("Put it in pairing mode: usually by holding its power or Bluetooth button until a light flashes.", col::soft()); p.y += s(6); if bs.scanning { p.text("Looking…", col::acc()) } else { p.button("Find devices", Act::Bt(2, 0), true); p.y += s(10) }
                    let mut near: Vec<&crate::bt::Dev> = bs.devs.iter().filter(|d| !d.paired && !d.name.is_empty()).collect(); near.sort_by_key(|d| -d.rssi.unwrap_or(-100));
                    for d in near.into_iter().take(14) { let i = self.bt.len() as u8; self.bt.push(d.mac.clone()); let busy = bs.busy.as_deref() == Some(&d.mac); p.chips(vec![(format!("{}{}", d.label(), if busy { "  (pairing…)" } else { "" }), Act::Bt(3, i), busy)]) }
                    p.y += s(6); p.text("Headphones show up on the Sound page once connected. A phone can share its mobile data if Bluetooth tethering is on in its hotspot settings.", col::soft()) } }
            p.y += s(20) }
        if self.page == 1 && std::fs::read_dir("/sys/class/net").map_or(false, |d| d.flatten().any(|e| e.path().join("phy80211").exists())) { p.y += s(10); p.head("Wisp's own Wi-Fi (no router needed)"); let on = crate::hot::on().is_some(); p.chips(vec![("On".into(), Act::Bt(10, 0), on), ("Off".into(), Act::Bt(11, 0), !on)]); if on { let (n, pw) = crate::hot::names(); p.text(&format!("Network “{n}”, password {pw}. {} joined. Open Send files to swap files with them.", match crate::hot::joined() { 0 => "Nothing has".to_string(), 1 => "1 device has".into(), k => format!("{k} devices have") }), col::acc()) } else { p.text("Phones and other PCs can join Wisp directly when there's no router or internet, then use Send files. Wisp leaves your usual Wi-Fi while it's on.", col::soft()) } if !self.hot.is_empty() && !on { p.text(&self.hot, col::ink()) } p.y += s(14) }
        if self.page == 7 { p.head("Time zone"); let z = num("zone").unwrap_or(0); p.chips(crate::clock::ZONES.iter().enumerate().map(|(i, t)| (t.0.to_string(), Act::Do(i as u8), z == i as i64)).collect()) }
        if self.page == 6 { match brightness() { Some(b) => { p.head("Brightness"); p.chips([10, 25, 40, 55, 70, 85, 100].iter().map(|v| (format!("{v}%"), Act::Do(50 + *v as u8), (b - v).abs() < 8)).collect()) } None if crate::full::version().is_some() && !crate::nap::driver() => { p.head("Brightness"); p.text("Brightness needs the graphics driver, which isn't loaded yet.", col::soft()); p.y += s(8); p.button("Load it now", Act::Do(196), true); p.y += s(14) } None => p.text("This screen's brightness can't be changed from Wisp. Try the PC's own brightness keys.", col::soft()) } }
        if self.page == 12 { if crate::sound::ready() { let v = crate::full::volume().unwrap_or(0); p.head("Volume"); p.chips((0..=10).map(|k| (if k == 0 { "Off".to_string() } else { format!("{}%", k * 10) }, Act::Do(160 + k as u8), (v - k * 10).abs() < 5)).collect()); p.y += s(6); let outs = crate::sound::outs(); let cur = crate::sound::chosen(); p.head("Play sound through"); p.chips(outs.iter().take(16).enumerate().map(|(i, o)| (o.name.clone(), Act::Do(175 + i as u8), Some(o) == cur.as_ref())).collect()); p.text("Headphones take over from the speakers by themselves when plugged in.", col::soft()); p.y += s(10); p.button("Play a test sound", Act::Do(195), false); p.y += s(20) }
            else if crate::full::version().is_some() { p.text("The sound drivers aren't loaded yet. Wisp loads them a few seconds after it starts.", col::soft()); p.y += s(8); p.button("Load them now", Act::Do(196), true); p.y += s(20) } else { p.text("Sound drivers come with the full browser. Install it in Settings, Browser, then sound works everywhere.", col::soft()); p.y += s(20) } }
        for (i, o) in OPTS.iter().enumerate().filter(|o| o.1.page == self.page) { let v = val(o); p.head(o.title); p.chips(o.vals.iter().enumerate().map(|(j, t)| (t.0.to_string(), Act::Set(i, j), t.1 == v)).collect()); if !o.note.is_empty() { p.y -= s(8); p.text(o.note, col::soft()) } p.y += s(6) }
        match self.page {
            2 => { p.head("What Wisp has found"); let v = crate::input::FOUND.lock().unwrap().clone(); for d in &v { p.text(d, col::soft()) } if !v.iter().any(|d| d.starts_with("Trackpad")) { p.text("No trackpad found. On a laptop, save a hardware report from the About page: it shows which part is missing.", col::bad()) } }
            5 => { p.button("Clear bookmarks", Act::Do(21), false); p.y += s(10); p.head("Full browser"); let st = crate::full::STATE.lock().unwrap().clone(); let have = crate::full::version();
                if st.busy { p.text(&st.line, col::ink()); let r = Rect::new(x, p.y, p.w.min(s(420)), s(8)); p.c.round(r, s(4), col::line()); p.c.round(Rect::new(r.x, r.y, (r.w as f32 * st.done) as i32, r.h), s(4), col::acc()); p.y += s(24) } else {
                    match &have { Some(v) => { p.text(&format!("Chromium {v} is installed. Leave it with Super+Q, or by closing its window."), col::ink()); if let Some(n) = crate::full::waiting() { p.text(&format!("Chromium {n} is out. Updates fix security holes, so it's worth getting."), col::ink()) } if !st.line.is_empty() { p.text(&st.line, col::ink()) } }
                        None => { p.text("Chromium, for sites Wisp's own browser can't manage, such as video and big web apps. It's about 330 MB, isn't loaded until you open it, and needs a newer PC with 2 GB of memory or more.", col::soft()); p.text(if crate::host::inside() { "Logins are saved in Wisp's folder on this PC. Unless you encrypt your files (Password and security), anyone who can use this PC could use them." } else { "Installing uses the empty space at the end of the Wisp stick. Anything kept there outside Wisp would be lost. Your documents aren't touched. Logins are saved on the stick. Unless you encrypt your files (Password and security), anyone with the stick could use them." }, col::soft()); if !st.line.is_empty() { p.text(&st.line, col::ink()) } } }
                    if self.msg == "full" { p.text("Delete its logins and history as well?", col::ink()); p.chips(vec![("Delete everything".into(), Act::Do(164), false), ("Keep the logins".into(), Act::Do(163), false), ("Cancel".into(), Act::Do(165), false)]) }
                    else if have.is_some() { p.button("Open full browser", Act::Do(161), true); p.chips(vec![("Update it".into(), Act::Do(160), false), ("Delete it".into(), Act::Do(162), false)]) } else { p.button("Install full browser", Act::Do(160), true) } } }
            7 => p.button("Set the clock from the internet", Act::Do(20), false),
            8 => p.text("The menu also lists Windows and Linux when they are on this PC. Choosing one starts it as normal. If Windows ever asks for a BitLocker key after starting this way, start it from the PC's own menu instead.", col::soft()),
            9 => { if crate::host::inside() { p.head("On this PC's own drive"); p.text(&format!("Wisp is running from this PC's {}, so no stick is needed.{}", crate::files::drive().trim_start_matches("internal "), if crate::host::folder() { " To remove it, start Wisp from a stick and come back to this page." } else { " It has the whole drive." }), col::soft()); p.y += s(14) } else { let q = crate::host::STATE.lock().unwrap().clone(); p.head("Put Wisp on this PC's own drive"); if q.busy { p.text(&q.line, col::ink()); let r = Rect::new(x, p.y, p.w.min(s(420)), s(8)); p.c.round(r, s(4), col::line()); p.c.round(Rect::new(r.x, r.y, (r.w as f32 * q.done) as i32, r.h), s(4), col::acc()); p.y += s(24) } else {
                if !q.line.is_empty() { p.text(&q.line, col::ink()) }
                if let Some(d) = self.msg.strip_prefix("host ").and_then(|n| q.places.iter().find(|d| d.dev == n)) { p.text(&format!("This adds a folder called /wisp to {} and a Wisp entry to its boot menu. No partitions are changed, and Windows isn't touched. {}", d.name, what_goes()), col::ink()); p.chips(vec![("Copy Wisp to this PC".into(), Act::Do(190), false), ("Cancel".into(), Act::Do(165), false)]) }
                else if let Some(d) = self.msg.strip_prefix("unhost ").and_then(|n| q.places.iter().find(|d| d.dev == n)) { p.text(&format!("This deletes Wisp from {}, including any documents saved there ({}). The Wisp on this stick stays.", d.name, d.documents().display()), col::bad()); p.chips(vec![("Delete Wisp from this PC".into(), Act::Do(191), false), ("Cancel".into(), Act::Do(165), false)]) }
                else if !q.looked { p.text("It starts and runs much faster there. It goes in a folder inside the Linux you already have, such as Linux Mint, so there's nothing to partition. Wisp won't look at this PC's drives until you press this.", col::soft()); p.chips(vec![("Look for Linux on this PC".into(), Act::Do(192), false)]) }
                else if q.places.is_empty() { p.text("No Linux was found that Wisp can live in. It needs one that isn't encrypted, on an ordinary (ext4) drive, with the usual GRUB boot menu.", col::soft()); p.chips(vec![("Look again".into(), Act::Do(192), false)]) }
                else { p.chips(q.places.iter().take(4).enumerate().map(|(i, d)| if d.have { (format!("Remove Wisp from {}", d.name), Act::Do(186 + i as u8), false) } else { (d.label(), Act::Do(182 + i as u8), false) }).collect()) } } p.y += s(14) }
                let q = crate::clone::STATE.lock().unwrap().clone(); if crate::host::inside() {} else { p.head("Copy Wisp to another stick"); } if crate::host::inside() {} else if q.busy { p.text(&q.line, col::ink()); let r = Rect::new(x, p.y, p.w.min(s(420)), s(8)); p.c.round(r, s(4), col::line()); p.c.round(Rect::new(r.x, r.y, (r.w as f32 * q.done) as i32, r.h), s(4), col::acc()); p.y += s(24) } else {
                if !q.line.is_empty() { p.text(&q.line, col::ink()) } if let Some(d) = self.msg.strip_prefix("clone ").and_then(|n| self.drives.iter().find(|d| d.dev == n)) { p.text(&format!("Everything on {} will be erased, and it can't be undone. {}", d.label(), what_goes()), col::bad()); p.chips(vec![(format!("Erase {} and copy Wisp", d.name), Act::Do(180), false), ("Cancel".into(), Act::Do(165), false)]) }
                else if self.drives.is_empty() { p.text("For example a faster or bigger one. Plug in the other USB stick and it will appear here.", col::soft()) } else { p.text("Choose the stick to copy to. You'll be asked again before anything is erased.", col::soft()); p.chips(self.drives.iter().take(8).enumerate().map(|(i, d)| (d.label(), Act::Do(170 + i as u8), false)).collect()) } } p.y += s(14);
                let g = self.up.lock().unwrap().clone(); p.head("Get updates from"); let r = Rect::new(x, p.y, p.w.min(s(420)), s(36)); p.c.boxed(r, s(6), s(1), if self.src_on { col::acc() } else { col::line() }, col::paper()); self.src.draw(p.c, r, ui(14.0), self.src_on, "yourname/wisp", cxr.blink); p.hits.add(r, Act::Src); p.y += s(42); p.text("A GitHub project, or a full https:// address. Only use one you trust: updates have full control of the PC.", col::soft()); p.y += s(8);
                p.text(&format!("This is version {}. {}", crate::update::VERSION, g.line), col::ink()); if let Some(n) = &g.news { if !n.notes.is_empty() { p.text(&n.notes, col::soft()) } } if g.busy { let r = Rect::new(x, p.y + s(6), p.w.min(s(420)), s(8)); p.c.round(r, s(4), col::line()); p.c.round(Rect::new(r.x, r.y, (r.w as f32 * g.done) as i32, r.h), s(4), col::acc()); p.y += s(30) } else { p.y += s(6); if g.ready { p.button("Restart now", Act::Do(32), true) } else if g.news.is_some() { p.button("Download and install", Act::Do(31), true) } else { p.button("Check now", Act::Do(30), true) } }
                if let (Some(v), false) = (crate::update::previous(), g.busy || g.ready) { p.button(&format!("Go back to version {}", v.trim()), Act::Do(33), false) } }
            11 => { use crate::safe; let q = safe::STATE.lock().unwrap().clone(); let (safe, has) = (safe::open_now(), safe::has_password()); let where_ = if crate::host::inside() { "drive" } else { "stick" };
                if q.busy { p.head(if q.done > 0.0 { "Encrypting your files" } else { "One moment" }); p.text(&q.line, col::ink()); let r = Rect::new(x, p.y, p.w.min(s(420)), s(8)); p.c.round(r, s(4), col::line()); p.c.round(Rect::new(r.x, r.y, (r.w as f32 * q.done) as i32, r.h), s(4), col::acc()); p.y += s(24); if q.done > 0.0 { p.text(&format!("If this is interrupted, nothing is lost: your files stay where they are until you've restarted.{}", if crate::host::inside() { "" } else { " Leave the stick in." }), col::soft()) } }
                else if q.ready { p.head("Restart to finish"); p.text(&q.line, col::ink()); p.button("Restart now", Act::Sec(20), true) }
                else if self.sec == 0 {
                    if !q.line.is_empty() { p.text(&q.line, if q.bad { col::bad() } else { col::ink() }); p.y += s(8) }
                    p.head(if safe { "Your files are encrypted" } else if has { "The screen has a password" } else { "No password yet" });
                    p.text(&if safe { format!("Documents, apps, settings, Wi-Fi passwords and the full browser's logins are locked away on this {where_}. Without your password nobody can read them, even in another PC.") } else if has { format!("It stops someone using Wisp while you're away. It doesn't protect the {where_} itself: in another PC, your files can still be read.") } else { format!("Anyone who picks up this {where_} can use Wisp and read your files. A password can lock the screen, and it can encrypt your files too.") }, col::soft()); p.y += s(6);
                    if !has && !safe { p.button("Choose a password", Act::Sec(1), true) } else { if !safe { p.button("Encrypt my files too", Act::Sec(4), true) } let mut v = vec![("Change the password".to_string(), Act::Sec(2), false)]; v.push(if safe { ("Stop encrypting".into(), Act::Sec(5), false) } else { ("Remove the password".into(), Act::Sec(3), false) }); p.chips(v); p.y += s(6);
                        let o = num("lock_after").unwrap_or(10); p.head("Lock by itself after"); p.chips([("Never", 0i64), ("1 min", 1), ("5 min", 5), ("10 min", 10), ("30 min", 30)].iter().map(|v| (v.0.to_string(), Act::Do(200 + v.1 as u8), o == v.1)).collect()); p.y -= s(8); p.text("Super+L locks it straight away. It won't lock by itself while sound is playing.", col::soft()) }
                    if safe && !crate::host::inside() { p.y += s(6); p.head("Using the stick in other PCs"); p.text("Your documents won't show up there now. You can still copy files into the Documents folder on the stick: Wisp moves them into the encrypted part the next time it starts.", col::soft()) }
                } else {
                    p.head(match self.sec { 1 => "Choose a password", 2 => "Change the password", 3 => "Remove the password", 4 => "Encrypt my files", _ => "Stop encrypting" });
                    if self.sec == 1 || self.sec == 4 { p.text("If you encrypt your files and forget the password, nobody can get them back, not even Wisp. Write it down somewhere safe, and keep a copy of anything you couldn't bear to lose.", col::bad()); p.y += s(4) } if self.sec == 5 { p.text(&format!("After a restart, your files are moved out and can be read by anyone who has this {where_}. The password will still lock the screen."), col::soft()); p.y += s(4) }
                    for i in asks { p.text(match i { 0 => if self.sec == 2 { "Current password" } else { "Your password" }, 1 => "New password", _ => "The same again" }, col::soft()); let r = Rect::new(x, p.y - s(4), p.w.min(s(360)), s(36)); p.c.boxed(r, s(6), s(1), if self.word == *i { col::acc() } else { col::line() }, col::paper()); self.words[*i].draw(p.c, r, ui(14.0), self.word == *i, "", cxr.blink); p.hits.add(r, Act::Word(*i)); p.y += s(40) }
                    if !self.msg.is_empty() { p.text(&self.msg, col::bad()) } p.y += s(4); if self.sec == 1 { p.button("Lock and encrypt my files", Act::Sec(11), true); p.y -= s(4) } else { p.button(match self.sec { 2 => "Change it", 3 => "Remove it", 4 => "Encrypt my files", _ => "Stop encrypting" }, Act::Sec(12), true) }
                    let mut v = vec![]; if self.sec == 1 { v.push(("Only lock the screen".to_string(), Act::Sec(10), false)) } v.push((if self.words[1].secret { "Show what I type" } else { "Hide it" }.into(), Act::SecShow, false)); v.push(("Cancel".into(), Act::Sec(0), false)); p.chips(v) } }
            10 => { for l in crate::perf::info().lines() { p.text(l, col::soft()) } p.text(&format!("Screen      {} x {}", p.c.w, p.c.h), col::soft()); p.y += s(10); p.button("Save hardware report", Act::Do(40), false); p.y -= s(6); p.text("Lists this PC's parts and drivers in a text file, for sorting out things that don't work.", col::soft()); p.y += s(8); p.button("Open Performance", Act::Do(41), false); if self.msg == "reset" { p.button("Yes, reset every setting", Act::Do(43), true) } else { p.button("Reset all settings", Act::Do(42), false) } }
            _ => {} }
        self.tall = p.y + self.scroll - body.y + s(30); for h in &mut self.hits.v[first..] { h.0 = h.0.inter(body) }
        if self.tall > body.h { let t = (body.h * body.h / self.tall).max(s(36)); let r = Rect::new(body.x + body.w - s(11), body.y + (body.h - t) * self.scroll / (self.tall - body.h).max(1), s(7), t); c.round(r, s(4), col::faint()) } c.clip = old;
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        match e {
            Event::Wheel { dy, .. } => { self.scroll = (self.scroll + dy).clamp(0, self.tall); true }
            Event::Down { x, y, shift, right: false, .. } => { match self.hits.at(x, y) { Some(Act::Word(i)) => { let r = self.hits.v.iter().find(|h| h.1 == Act::Word(i)).unwrap().0; self.word = i; self.words[i].click(r, x, ui(14.0), shift) } Some(f @ (Act::PwField | Act::Src)) => { let r = self.hits.v.iter().find(|h| h.1 == f).unwrap().0; if f == Act::Src { self.src_on = true; self.src.click(r, x, ui(14.0), shift) } else if let Some((_, f)) = &mut self.ask { f.click(r, x, ui(14.0), shift) } } Some(a) => self.act(a, cx), None => self.keep_src() } true }
            Event::Move { x, y, .. } => self.hits.hover(x, y),
            Event::Key(k) => { if self.src_on { match k.code { key::ENTER | key::ESC | key::TAB => self.keep_src(), _ => { self.src.key(k, cx); } } return true } if self.page == 11 && self.sec > 0 { let v = self.asks(); let at = v.iter().position(|i| *i == self.word).unwrap_or(0); match k.code { key::ESC => self.secure(0, cx), key::TAB => self.word = v[(at + if k.shift { v.len() - 1 } else { 1 }) % v.len()], key::ENTER if at + 1 < v.len() => self.word = v[at + 1], key::ENTER => if self.sec != 1 { self.secure(12, cx) }, _ => { self.msg.clear(); self.words[self.word].key(k, cx); } } return true } if let (Some((_, f)), 1) = (&mut self.ask, self.page) { match k.code { key::ENTER => self.connect(), key::ESC => self.act(Act::Cancel, cx), _ => { f.key(k, cx); } } return true } match k.code { key::DOWN => self.act(Act::Page(beside(self.page, 1)), cx), key::UP => self.act(Act::Page(beside(self.page, ORDER.len() - 1)), cx), key::PGDN => self.scroll += s(300), key::PGUP => self.scroll = (self.scroll - s(300)).max(0), _ => return false } true }
            Event::Tick => {
                if self.page == 9 { self.drives = crate::clone::drives(); } if self.page != 1 && self.trying == 0 { return matches!(self.page, 5 | 9 | 10 | 11 | 12 | 13) } self.ticks += 1; self.refresh();
                if self.trying > 0 { self.trying += 1; let want = self.ask.as_ref().map(|a| a.0.name.clone()); if self.st.1 == "COMPLETED" && self.st.0 == want { self.trying = 0; self.ask = None; self.msg = "Connected. This network will be remembered.".into(); wpa("SAVE_CONFIG"); } else if self.trying > 18 { self.trying = 0; self.msg = "Couldn't connect. Check the password and try again.".into() } }
                else if self.ticks % 15 == 0 && self.ask.is_none() { wpa("SCAN"); } else if self.msg.starts_with("Looking") && self.ticks % 4 == 0 { self.msg.clear() } true
            }
            _ => false,
        }
    }
}
