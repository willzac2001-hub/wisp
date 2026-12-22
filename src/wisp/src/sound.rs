//! Sound without the full browser open: the volume, which speakers to use, and a test sound. The sound drivers come
//! from the full browser's pack (see nap::want_driver); amixer and aplay are Alpine's, kept in /drv/tools.
use std::sync::Mutex; use std::time::{Duration, Instant};
#[derive(Clone, Debug, PartialEq)] pub struct Out { pub card: u32, pub dev: u32, pub name: String, /** Bluetooth headphones, by their address */ pub bt: Option<String> }
impl Out { pub fn key(&self) -> String { match &self.bt { Some(m) => format!("bt:{m}"), None => format!("{},{}", self.card, self.dev) } } fn alsa(&self) -> String { match &self.bt { Some(m) => format!("bluealsa:DEV={m},PROFILE=a2dp"), None => format!("plughw:{},{}", self.card, self.dev) } } }
fn tool(t: &str, a: &[&str]) -> std::process::Command { let mut c = std::process::Command::new(format!("/drv/tools/{t}")); c.args(a).env("LD_LIBRARY_PATH", "/drv/tools").env("ALSA_CONFIG_DIR", "/drv/tools/alsa").env("ALSA_CONFIG_PATH", "/drv/tools/alsa/alsa.conf").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()); c }
/// Every place sound can go, from /proc/asound: (cards list, pcm list).
pub fn parse(cards: &str, pcm: &str) -> Vec<Out> {
    let name = |c: u32| cards.lines().find_map(|l| { let (n, r) = l.trim_start().split_once(' ')?; (n.parse::<u32>().ok()? == c).then(|| r.split_once(" - ").map_or(r, |x| x.1).trim().to_string()) }).unwrap_or_default();
    let mut v: Vec<Out> = pcm.lines().filter(|l| l.contains("playback")).filter_map(|l| { let (cd, r) = l.split_once(':')?; let (c, d) = cd.split_once('-')?; let (c, d) = (c.trim().parse().ok()?, d.trim().parse().ok()?); let id = r.split(':').next().unwrap_or("").trim().to_string(); let card = name(c); if card.contains("Loopback") { return None } let hdmi = id.to_uppercase().contains("HDMI") || id.to_uppercase().contains("DP"); let usb = card.to_lowercase().contains("usb");
        Some(Out { card: c, dev: d, bt: None, name: if hdmi { format!("TV or screen ({})", id.replace(" 0", "").trim()) } else if usb { format!("USB: {card}") } else { "Speakers and headphones".into() } }) }).collect();
    // Number the ones with the same name.
    for i in 0..v.len() { let n = v.iter().filter(|o| o.name == v[i].name).count(); if n > 1 { let k = v[..i].iter().filter(|o| o.name == v[i].name || o.name.starts_with(&format!("{} ", v[i].name))).count(); v[i].name = format!("{} {}", v[i].name, k + 1) } } v }
/// Is a screen plugged into this HDMI/DisplayPort output? None if the card doesn't say.
fn jack(card: u32, dev: u32) -> Option<bool> { let o = tool("amixer", &["-c", &card.to_string(), "cget", &format!("iface=CARD,name='HDMI/DP,pcm={dev} Jack'")]).output().ok()?; let s = String::from_utf8_lossy(&o.stdout); if s.contains(": values=on") { Some(true) } else if s.contains(": values=off") { Some(false) } else { None } }
/// A screen's sound starts switched off (the "IEC958" switches), and nothing else turns it on. Each output has one.
pub fn screen_sound_on(card: u32) { for i in 0..8 { let _ = tool("amixer", &["-q", "-c", &card.to_string(), "set", &format!("IEC958,{i}"), "unmute"]).status(); } }
static OUTS: Mutex<Option<(Instant, Vec<Out>)>> = Mutex::new(None);
pub fn outs() -> Vec<Out> { if let Some((t, v)) = &*OUTS.lock().unwrap() { if t.elapsed() < Duration::from_secs(3) { return v.clone() } } let v = outs_now(); *OUTS.lock().unwrap() = Some((Instant::now(), v.clone())); v }
fn outs_now() -> Vec<Out> { let mut v = parse(&std::fs::read_to_string("/proc/asound/cards").unwrap_or_default(), &std::fs::read_to_string("/proc/asound/pcm").unwrap_or_default()); v.retain_mut(|o| { if !o.name.starts_with("TV") { return true } match jack(o.card, o.dev) { Some(false) => false, Some(true) => { o.name = o.name.replace("TV or screen", "Your screen"); o.name = format!("{} – plugged in", o.name); true } None => true } }); for d in crate::bt::speakers() { v.push(Out { card: 0, dev: 0, name: format!("Bluetooth: {}", d.label()), bt: Some(d.mac) }) } v }
pub fn ready() -> bool { !outs().is_empty() && std::path::Path::new("/drv/tools/amixer").exists() }
/// The one chosen in Settings, or else the built-in speakers.
pub fn chosen() -> Option<Out> { let v = outs(); let want = crate::settings::get("sound_out").unwrap_or_default(); v.iter().find(|o| o.key() == want).or(v.iter().find(|o| !o.name.starts_with("TV") && !o.name.starts_with("Your screen"))).or(v.first()).cloned() }
/// Only set when it isn't the usual choice, for the full browser.
pub fn picked() -> String { let want = crate::settings::get("sound_out").unwrap_or_default(); let Some(o) = outs().into_iter().find(|o| o.key() == want) else { return String::new() }; match &o.bt { None => o.key(), Some(m) => relay(m).map(|c| format!("{c},0")).unwrap_or_default() } }
static RELAY: Mutex<Option<(String, std::process::Child)>> = Mutex::new(None);
/// Programs that can only play to a sound card (the full browser) play to a pretend one, and this passes it on to the headphones.
fn relay(m: &str) -> Option<u32> {
    let card = |s: &str| s.lines().find(|l| l.contains("[Loopback")).and_then(|l| l.trim_start().split(' ').next()?.parse().ok()); let mut c = card(&std::fs::read_to_string("/proc/asound/cards").unwrap_or_default());
    if c.is_none() { let _ = std::process::Command::new("modprobe").args(["snd-aloop", "pcm_substreams=1"]).status(); std::thread::sleep(Duration::from_millis(400)); c = card(&std::fs::read_to_string("/proc/asound/cards").unwrap_or_default()) } let c = c?;
    let mut r = RELAY.lock().unwrap(); if let Some((was, ch)) = r.as_mut() { if was == m && ch.try_wait().ok().flatten().is_none() { return Some(c) } let _ = ch.kill(); let _ = ch.wait(); }
    let ch = crate::bt::env(&mut std::process::Command::new("/drv/bt/bin/alsaloop")).args(["-C", &format!("hw:{c},1,0"), "-P", &format!("bluealsa:DEV={m},PROFILE=a2dp"), "-r", "48000", "-c", "2", "-f", "S16_LE", "-t", "120000", "-S", "2"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok()?; *r = Some((m.into(), ch)); Some(c) }
static SEEN: Mutex<Option<(Instant, Option<i64>)>> = Mutex::new(None);
const CONTROLS: [&str; 4] = ["Master", "PCM", "Speaker", "Headphone"];
/// The volume, 0 to 100. Asked at most every two seconds.
pub fn volume() -> Option<i64> { if !ready() { return None } { let g = SEEN.lock().unwrap(); if let Some((t, v)) = *g { if t.elapsed() < Duration::from_secs(2) { return v } } } let o = chosen()?; let v = controls(&o).iter().find_map(|(dv, m)| { let mut a: Vec<&str> = dv.iter().map(|s| s.as_str()).collect(); a.extend(["get", m.as_str()]); let o = bt_tool("amixer", &a).output().ok()?; let t = String::from_utf8_lossy(&o.stdout).to_string(); if !o.status.success() { return None } let p: i64 = t.split('[').find_map(|x| x.strip_suffix("%]").or(x.split_once("%]").map(|y| y.0)))?.parse().ok()?; Some(if t.contains("[off]") { 0 } else { p }) }); *SEEN.lock().unwrap() = Some((Instant::now(), v)); v }
fn bt_tool(t: &str, a: &[&str]) -> std::process::Command { let mut c = tool(t, a); crate::bt::env(&mut c); c }
/// Which mixer controls to try, and where.
fn controls(o: &Out) -> Vec<(Vec<String>, String)> { match &o.bt { None => CONTROLS.iter().map(|m| (vec!["-c".to_string(), o.card.to_string()], m.to_string())).collect(), Some(m) => { let d = vec!["-D".to_string(), format!("bluealsa:DEV={m}")]; let out = bt_tool("amixer", &["-D", &format!("bluealsa:DEV={m}"), "scontrols"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default(); out.lines().filter_map(|l| l.split('\'').nth(1)).filter(|n| n.contains("A2DP")).map(|n| (d.clone(), n.to_string())).collect() } } }
pub fn set_volume(v: i64) { let Some(o) = chosen() else { return }; let p = format!("{}%", v.clamp(0, 100)); for (dv, m) in controls(&o) { let mut a: Vec<&str> = dv.iter().map(|s| s.as_str()).collect(); a.extend(["-q", "set", m.as_str(), &p, if v == 0 { "mute" } else { "unmute" }]); if bt_tool("amixer", &a).status().map_or(false, |s| s.success()) && (m == "Master" || o.bt.is_some()) { break } } *SEEN.lock().unwrap() = Some((Instant::now(), Some(v.clamp(0, 100)))); crate::settings::put("volume", &v.clamp(0, 100).to_string()) }
/// Linux starts sound cards muted: put back the volume from last time.
pub fn restore() { let mut seen = vec![]; for o in outs() { if o.bt.is_none() && (o.name.starts_with("TV") || o.name.starts_with("Your screen")) && !seen.contains(&o.card) { seen.push(o.card); screen_sound_on(o.card) } } if ready() { set_volume(crate::settings::num("volume").unwrap_or(60)) } }
pub fn is_bt() -> bool { chosen().map_or(false, |o| o.bt.is_some()) }
/// Wisp's own sounds (src/system/sfx.py): "start", "off", "note", "plug", "unplug", "error". Quiet when they're switched off,
/// the volume is at zero, or there's no sound card yet.
pub fn play(name: &str) -> Option<std::process::Child> { use crate::settings::num; if num("sounds").unwrap_or(1) == 0 || name == "start" && num("sound_start").unwrap_or(1) == 0 || !ready() || volume() == Some(0) { return None }
    let p = format!("/drv/tools/sfx/{name}.wav"); if !std::path::Path::new(&p).exists() { return None } let o = chosen()?; bt_tool("aplay", &["-q", "--buffer-time=200000", "--period-time=50000", "-D", &o.alsa(), &p]).spawn().ok() }
/// Play one and let it run on by itself.
pub fn chirp(name: &str) { if let Some(mut c) = play(name) { std::thread::spawn(move || { let _ = c.wait(); }); } }
/// Play one and wait for it to finish (up to 2 seconds), for shutting down.
pub fn play_wait(name: &str) { if let Some(mut c) = play(name) { for _ in 0..40 { if c.try_wait().ok().flatten().is_some() { return } std::thread::sleep(Duration::from_millis(50)) } let _ = c.kill(); } }
/// A short chime, so you can hear where sound is going.
pub fn test() -> Result<(), String> { let o = chosen().ok_or("no sound card")?; if volume() == Some(0) { set_volume(40) } let d = o.alsa(); { let mut c = bt_tool("aplay", &["-q", "--buffer-time=200000", "--period-time=50000", "-D", &d, "/drv/tools/chime.wav"]); if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/sound.log") { use std::io::Write; let mut f = f; let _ = writeln!(f, "== test sound to {} ({d})", o.name); c.stderr(f); } c }.spawn().map(|mut c| { std::thread::spawn(move || { let _ = c.wait(); }); }).map_err(|e| e.to_string()) }
#[cfg(test)]
mod tests { use super::*;
    #[test] fn sound_outs_named() { let cards = " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0x6001108000 irq 147\n 1 [Device         ]: USB-Audio - USB Audio Device\n"; let pcm = "00-00: ALC285 Analog : ALC285 Analog : playback 1 : capture 1\n00-03: HDMI 0 : HDMI 0 : playback 1\n00-07: HDMI 1 : HDMI 1 : playback 1\n01-00: USB Audio : USB Audio : playback 1 : capture 1\n";
        let v = parse(cards, pcm); assert_eq!(v.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["Speakers and headphones", "TV or screen (HDMI)", "TV or screen (HDMI 1)", "USB: USB Audio Device"]); assert_eq!((v[1].card, v[1].dev), (0, 3)); assert_eq!(v[1].key(), "0,3"); assert!(parse(" 2 [Loopback       ]: Loopback - Loopback\n", "02-00: Loopback PCM : Loopback PCM : playback 8 : capture 8\n").is_empty()); assert!(parse("", "").is_empty()) }
}
