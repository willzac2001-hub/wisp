//! Bluetooth: headphones, keyboards, mice, game controllers, and a phone's internet. BlueZ does the work (started by
//! /bin/bt); Wisp talks to it through one `bluetoothctl` that stays open, reading what it says as things happen.
use std::io::{BufRead, Read, Write}; use std::process::{Child, ChildStdin, Command, Stdio}; use std::sync::{atomic::{AtomicU64, Ordering::Relaxed}, Mutex}; use std::time::{Duration, Instant};
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dev { pub mac: String, pub name: String, pub icon: String, pub paired: bool, pub trusted: bool, pub connected: bool, pub rssi: Option<i32>, /** can share its internet */ pub nap: bool, /** plays sound */ pub audio: bool, pub input: bool }
impl Dev {
    pub fn kind(&self) -> &'static str { let i = self.icon.as_str(); if self.audio || i.starts_with("audio") { "Headphones or speaker" } else if i == "input-keyboard" { "Keyboard" } else if i == "input-mouse" || i == "input-tablet" { "Mouse" } else if i == "input-gaming" { "Game controller" } else if i == "phone" || self.nap { "Phone" } else if i == "computer" { "Computer" } else if self.input { "Keyboard or mouse" } else { "Device" } }
    pub fn label(&self) -> String { if self.name.is_empty() { self.mac.clone() } else { self.name.clone() } }
}
/// A question from a device that's pairing.
#[derive(Clone, Debug, PartialEq)] pub enum Ask { /** do these numbers match? */ Confirm(String), /** type this on the keyboard */ Type(String) }
#[derive(Default)]
pub struct State { pub here: bool, pub ready: bool, pub on: bool, pub scanning: bool, pub devs: Vec<Dev>, pub ask: Option<Ask>, pub busy: Option<String>, pub msg: String, cur: Option<String>, scan_until: Option<Instant>, then: Vec<String> }
pub static ST: Mutex<State> = Mutex::new(State { here: false, ready: false, on: false, scanning: false, devs: Vec::new(), ask: None, busy: None, msg: String::new(), cur: None, scan_until: None, then: Vec::new() });
static IN: Mutex<Option<ChildStdin>> = Mutex::new(None); static CHILD: Mutex<Option<Child>> = Mutex::new(None);
/// Goes up whenever something changes, so the page knows to draw again.
pub static SEEN: AtomicU64 = AtomicU64::new(0);
fn changed() { SEEN.fetch_add(1, Relaxed); crate::ui::wake() }
pub fn env(c: &mut Command) -> &mut Command { c.env("LD_LIBRARY_PATH", "/drv/bt/lib:/drv/tools").env("ALSA_PLUGIN_DIR", "/drv/bt/alsa-lib").env("ALSA_CONFIG_DIR", "/drv/tools/alsa").env("ALSA_CONFIG_PATH", "/drv/tools/alsa/alsa.conf") }
pub fn here() -> bool { std::fs::read_dir("/sys/class/bluetooth").map_or(false, |d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("hci"))) }

pub fn start() { std::thread::Builder::new().name("bt".into()).spawn(|| loop {
    let h = here(); { let mut s = ST.lock().unwrap(); if s.here != h { s.here = h; changed() } }
    if h && std::path::Path::new("/run/bt.ready").exists() && CHILD.lock().unwrap().as_mut().map_or(true, |c| c.try_wait().ok().flatten().is_some()) { open(); }
    tick(); std::thread::sleep(Duration::from_secs(if h { 1 } else { 4 })) }).ok(); }
fn open() {
    let Ok(mut c) = env(&mut Command::new("/drv/bt/bin/bluetoothctl")).env("TERM", "dumb").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return };
    let out = c.stdout.take().unwrap(); *IN.lock().unwrap() = c.stdin.take(); *CHILD.lock().unwrap() = Some(c);
    { let mut s = ST.lock().unwrap(); s.ready = true; s.devs.clear(); s.ask = None; s.busy = None; }
    send("agent KeyboardDisplay"); send("default-agent"); send("show"); send("devices"); changed();
    std::thread::spawn(move || { let mut r = std::io::BufReader::new(out); let mut buf = Vec::new(); let mut b = [0u8; 4096];
        loop { let n = match r.get_mut().read(&mut b) { Ok(0) | Err(_) => break, Ok(n) => n }; buf.extend_from_slice(&b[..n]);
            while let Some(i) = buf.iter().position(|c| *c == b'\n') { let l: Vec<u8> = buf.drain(..=i).collect(); line(&clean(&String::from_utf8_lossy(&l))) }
            // Questions end without a new line.
            let t = clean(&String::from_utf8_lossy(&buf)); if t.ends_with("(yes/no):") || t.ends_with("Enter PIN code:") || t.ends_with("Enter passkey (number in 0-999999):") { line(&t); buf.clear() } }
        let _ = r.fill_buf(); ST.lock().unwrap().ready = false; changed() });
}
/// Without colours and the prompt.
pub fn clean(s: &str) -> String { let mut o = String::new(); let mut it = s.chars().peekable(); while let Some(c) = it.next() { if c == '\x1b' { if it.peek() == Some(&'[') { it.next(); while let Some(d) = it.next() { if d.is_ascii_alphabetic() { break } } } continue } if c == '\r' { o.clear(); continue } if c == '\x01' || c == '\x02' { continue } o.push(c) }
    let mut t = o.trim().to_string(); while t.starts_with('[') { match t.find("]#").or(t.find("]>")) { Some(k) if !t[..k].contains("] ") => t = t[k + 2..].trim_start().to_string(), _ => break } } t }
pub fn send(c: &str) { if let Some(i) = IN.lock().unwrap().as_mut() { let _ = writeln!(i, "{c}"); let _ = i.flush(); } }
fn mac_ok(m: &str) -> bool { m.len() == 17 && m.split(':').count() == 6 && m.split(':').all(|x| x.len() == 2 && x.chars().all(|c| c.is_ascii_hexdigit())) }
fn dev<'a>(s: &'a mut State, m: &str) -> &'a mut Dev { if let Some(i) = s.devs.iter().position(|d| d.mac == m) { return &mut s.devs[i] } s.devs.push(Dev { mac: m.into(), ..Default::default() }); s.devs.last_mut().unwrap() }
/// One line from bluetoothctl.
pub fn line(l: &str) { let mut s = ST.lock().unwrap(); parse(&mut s, l); drop(s); changed() }
pub fn parse(s: &mut State, l: &str) {
    let l = l.trim(); if l.is_empty() { return } let w: Vec<&str> = l.split_whitespace().collect();
    let tag = if l.starts_with('[') { w[0] } else { "" }; let rest: Vec<&str> = if tag.is_empty() { w.clone() } else { w[1..].to_vec() };
    // Answers to pairing questions, from the agent
    if tag == "[agent]" || l.contains("(yes/no)") || l.contains("Enter PIN code") || l.contains("Enter passkey") { let num = l.split(|c: char| !c.is_ascii_digit()).find(|x| x.len() >= 4).map(|x| x.to_string());
        if l.contains("Confirm passkey") { s.ask = num.map(Ask::Confirm) } else if l.contains("Passkey:") || l.contains("PIN code:") && !l.contains("Enter") { s.ask = num.map(Ask::Type) } else if l.contains("Enter PIN code") { drop_ask(s); send("0000") } else if l.contains("Enter passkey") { send("0") } else if l.contains("(yes/no)") { send("yes") } return }
    if rest.first() == Some(&"Controller") { if let Some(rest2) = rest.get(1) { if mac_ok(rest2) { s.cur = None; if let Some(k) = rest.get(2) { if *k == "Powered:" { s.on = rest.get(3) == Some(&"yes") } if *k == "Discovering:" { s.scanning = rest.get(3) == Some(&"yes") } } return } } }
    if rest.first() == Some(&"Device") && rest.get(1).map_or(false, |m| mac_ok(m)) { let m = rest[1].to_string();
        if tag == "[DEL]" { s.devs.retain(|d| d.mac != m || d.paired); return }
        if tag == "[CHG]" { let k = rest.get(2).copied().unwrap_or(""); let v = rest.get(3..).map(|x| x.join(" ")).unwrap_or_default(); prop(s, &m, k.trim_end_matches(':'), &v); return }
        let d = dev(s, &m); let n = rest.get(2..).map(|x| x.join(" ")).unwrap_or_default();
        if n.starts_with('(') { s.cur = Some(m) } else { if d.name.is_empty() && n.replace('-', ":") != m { d.name = n } if tag.is_empty() { s.then.push(m) } } return }
    if l.contains("Pairing successful") { if let Some(m) = s.busy.clone() { send(&format!("trust {m}")); send(&format!("connect {m}")); dev(s, &m).paired = true; save() } s.ask = None; return }
    if l.contains("Connection successful") { if let Some(m) = s.busy.take() { dev(s, &m).connected = true } s.ask = None; s.msg.clear(); save(); return }
    if l.starts_with("Failed to pair") || l.starts_with("Failed to connect") { let why = if l.contains("AuthenticationFailed") || l.contains("AuthenticationCanceled") { "the codes didn't match, or it took too long" } else if l.contains("ConnectionAttemptFailed") || l.contains("page-timeout") || l.contains("Host is down") { "it didn't answer. Make sure it's switched on and close by" } else if l.contains("AlreadyExists") { "it's already paired" } else if l.contains("br-connection-profile-unavailable") { "it doesn't offer anything Wisp can use" } else { "it said no" }; let n = s.busy.take().map(|m| dev(s, &m).label()).unwrap_or("It".into()); s.msg = format!("Couldn't {} {n}: {why}.", if l.contains("pair") { "pair with" } else { "connect to" }); s.ask = None; return }
    if l.contains("Device has been removed") { save() }
    if let Some((k, v)) = l.split_once(": ") { if !tag.is_empty() { return } match s.cur.clone() { Some(m) => prop(s, &m, k.trim(), v.trim()), None => { if k.trim() == "Powered" { s.on = v.trim() == "yes" } if k.trim() == "Discovering" { s.scanning = v.trim() == "yes" } } } return }
}
fn drop_ask(s: &mut State) { s.ask = None }
fn prop(s: &mut State, m: &str, k: &str, v: &str) { let d = dev(s, m); let yes = v.starts_with("yes"); match k {
    "Name" | "Alias" => if !v.is_empty() && v.replace('-', ":") != m { d.name = v.into() }, "Icon" => d.icon = v.into(), "UUIDs" => return prop(s, m, "UUID", v), "Paired" | "Bonded" => if k == "Paired" { d.paired = yes }, "Trusted" => d.trusted = yes, "Connected" => d.connected = yes,
    "RSSI" => d.rssi = v.rsplit('(').next().and_then(|x| x.trim_end_matches(')').parse().ok()).or(v.parse().ok()),
    "UUID" => { let u = v.to_lowercase(); if u.contains("0000110b") || u.contains("audio sink") { d.audio = true } if u.contains("00001116") || u.contains("nap") { d.nap = true } if u.contains("00001124") || u.contains("00001812") || u.contains("human interface") { d.input = true } }
    _ => {} } }
/// Keep pairings on the stick (or in the safe), so they survive a restart.
pub fn save() { std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(2)); if crate::files::away() || !std::path::Path::new("/run/bt").exists() { return } let t = "/usb/system/.bluetooth.tar"; if Command::new("tar").args(["-cf", t, "-C", "/run/bt", "."]).status().map_or(false, |s| s.success()) { let _ = std::fs::rename(t, "/usb/system/bluetooth.tar"); } }); }
fn tick() { let (scan_end, then) = { let mut s = ST.lock().unwrap(); (s.scan_until.map_or(false, |t| t.elapsed().as_secs() > 0 && Instant::now() > t), std::mem::take(&mut s.then)) }; if scan_end { ST.lock().unwrap().scan_until = None; send("scan off") } for m in then { send(&format!("info {m}")) } }

// ------------------------------------------------------------ what the page asks for
pub fn power(on: bool) { crate::settings::put("bt_on", if on { "1" } else { "0" }); send(if on { "power on" } else { "power off" }); if on { let _ = Command::new("rfkill").args(["unblock", "bluetooth"]).status(); } }
pub fn scan() { { let mut s = ST.lock().unwrap(); s.scan_until = Some(Instant::now() + Duration::from_secs(25)); s.msg.clear(); s.scanning = true } send("scan on"); changed() }
pub fn pair(m: &str) { { let mut s = ST.lock().unwrap(); s.busy = Some(m.into()); s.msg.clear() } send("scan off"); send(&format!("pair {m}")); changed() }
pub fn connect(m: &str) { { let mut s = ST.lock().unwrap(); s.busy = Some(m.into()); s.msg.clear() } send(&format!("connect {m}")); changed() }
pub fn disconnect(m: &str) { send(&format!("disconnect {m}")) }
pub fn forget(m: &str) { send(&format!("remove {m}")); ST.lock().unwrap().devs.retain(|d| d.mac != m); save(); changed() }
pub fn answer(yes: bool) { let a = ST.lock().unwrap().ask.take(); if matches!(a, Some(Ask::Confirm(_))) { send(if yes { "yes" } else { "no" }) } changed() }
/// Use a phone's mobile data over Bluetooth. The phone needs Bluetooth tethering switched on.
pub fn internet(m: &str) -> Result<(), String> { let p = format!("/org/bluez/hci0/dev_{}", m.replace(':', "_")); let o = env(&mut Command::new("/drv/bt/bin/dbus-send")).args(["--system", "--print-reply", "--reply-timeout=20000", "--dest=org.bluez", &p, "org.bluez.Network1.Connect", "string:nap"]).output().map_err(|e| e.to_string())?; if o.status.success() { Ok(()) } else { let e = String::from_utf8_lossy(&o.stderr).to_string(); Err(if e.contains("NotSupported") || e.contains("UnknownMethod") || e.contains("not supported") { "the phone isn't sharing its internet. Turn on Bluetooth tethering in its hotspot settings".into() } else if e.contains("AlreadyConnected") { "it's already connected".into() } else { e.lines().last().unwrap_or("it didn't answer").chars().take(120).collect() }) } }
/// Connected headphones and speakers.
pub fn speakers() -> Vec<Dev> { ST.lock().unwrap().devs.iter().filter(|d| d.connected && d.audio).cloned().collect() }

#[cfg(test)]
mod tests { use super::*;
    #[test] fn bt_reads_bluetoothctl() { let mut s = State::default();
        for l in ["\x1b[0;94m[bluetooth]\x1b[0m# Controller 70:9C:D1:11:22:33 (public)", "\tPowered: yes", "\tDiscovering: no", "Device 41:42:43:44:45:46 WH-1000XM4", "[\x1b[0;93mCHG\x1b[0m] Device 41:42:43:44:45:46 RSSI: 0xffffffc4 (-60)", "Device 41:42:43:44:45:46 (public)", "\tName: WH-1000XM4", "\tIcon: audio-headset", "\tPaired: yes", "\tConnected: no", "\tUUID: Audio Sink                (0000110b-0000-1000-8000-00805f9b34fb)", "[NEW] Device 5A:11:22:33:44:55 5A-11-22-33-44-55", "[NEW] Device 66:11:22:33:44:55 Pixel 8", "[CHG] Device 66:11:22:33:44:55 UUIDs: 00001116-0000-1000-8000-00805f9b34fb", "[CHG] Controller 70:9C:D1:11:22:33 Discovering: yes"] { parse(&mut s, &clean(l)) }
        assert!(s.on && s.scanning, "{} {} {:?}", s.on, s.scanning, s.devs); let h = &s.devs[0]; assert_eq!((h.name.as_str(), h.paired, h.connected, h.audio, h.rssi), ("WH-1000XM4", true, false, true, Some(-60))); assert_eq!(h.kind(), "Headphones or speaker"); assert_eq!(s.devs[1].label(), "5A:11:22:33:44:55"); assert_eq!(s.devs[2].name, "Pixel 8");
        parse(&mut s, "[CHG] Device 41:42:43:44:45:46 Connected: yes"); assert!(s.devs[0].connected); parse(&mut s, &clean("[agent] Confirm passkey 038281 (yes/no): ")); assert_eq!(s.ask, Some(Ask::Confirm("038281".into()))); parse(&mut s, "[agent] Passkey: 123456"); assert_eq!(s.ask, Some(Ask::Type("123456".into())));
        s.busy = Some("41:42:43:44:45:46".into()); parse(&mut s, "Failed to connect: org.bluez.Error.Failed br-connection-page-timeout"); assert!(s.msg.contains("didn't answer"), "{}", s.msg); parse(&mut s, "[DEL] Device 5A:11:22:33:44:55 5A-11-22-33-44-55"); assert_eq!(s.devs.len(), 2) }
}
