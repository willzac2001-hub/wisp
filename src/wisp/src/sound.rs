//! Sound without the full browser open: the volume, which speakers to use, and a test sound. The sound drivers come
//! from the full browser's pack (see nap::want_driver); amixer and aplay are Alpine's, kept in /drv/tools.
use std::sync::Mutex; use std::time::{Duration, Instant};
#[derive(Clone, Debug, PartialEq)] pub struct Out { pub card: u32, pub dev: u32, pub name: String }
fn tool(t: &str, a: &[&str]) -> std::process::Command { let mut c = std::process::Command::new(format!("/drv/tools/{t}")); c.args(a).env("LD_LIBRARY_PATH", "/drv/tools").env("ALSA_CONFIG_DIR", "/drv/tools/alsa").env("ALSA_CONFIG_PATH", "/drv/tools/alsa/alsa.conf").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()); c }
/// Every place sound can go, from /proc/asound: (cards list, pcm list).
pub fn parse(cards: &str, pcm: &str) -> Vec<Out> {
    let name = |c: u32| cards.lines().find_map(|l| { let (n, r) = l.trim_start().split_once(' ')?; (n.parse::<u32>().ok()? == c).then(|| r.split_once(" - ").map_or(r, |x| x.1).trim().to_string()) }).unwrap_or_default();
    let mut v: Vec<Out> = pcm.lines().filter(|l| l.contains("playback")).filter_map(|l| { let (cd, r) = l.split_once(':')?; let (c, d) = cd.split_once('-')?; let (c, d) = (c.trim().parse().ok()?, d.trim().parse().ok()?); let id = r.split(':').next().unwrap_or("").trim().to_string(); let card = name(c); let hdmi = id.to_uppercase().contains("HDMI") || id.to_uppercase().contains("DP"); let usb = card.to_lowercase().contains("usb");
        Some(Out { card: c, dev: d, name: if hdmi { format!("TV or screen ({})", id.replace(" 0", "").trim()) } else if usb { format!("USB: {card}") } else { "Speakers and headphones".into() } }) }).collect();
    // Number the ones with the same name.
    for i in 0..v.len() { let n = v.iter().filter(|o| o.name == v[i].name).count(); if n > 1 { let k = v[..i].iter().filter(|o| o.name == v[i].name || o.name.starts_with(&format!("{} ", v[i].name))).count(); v[i].name = format!("{} {}", v[i].name, k + 1) } } v }
pub fn outs() -> Vec<Out> { parse(&std::fs::read_to_string("/proc/asound/cards").unwrap_or_default(), &std::fs::read_to_string("/proc/asound/pcm").unwrap_or_default()) }
pub fn ready() -> bool { !outs().is_empty() && std::path::Path::new("/drv/tools/amixer").exists() }
/// The one chosen in Settings, or else the built-in speakers.
pub fn chosen() -> Option<Out> { let v = outs(); let want = crate::settings::get("sound_out").unwrap_or_default(); v.iter().find(|o| format!("{},{}", o.card, o.dev) == want).or(v.iter().find(|o| !o.name.starts_with("TV"))).or(v.first()).cloned() }
/// Only set when it isn't the usual choice, for the full browser.
pub fn picked() -> String { let want = crate::settings::get("sound_out").unwrap_or_default(); if outs().iter().any(|o| format!("{},{}", o.card, o.dev) == want) { want } else { String::new() } }
static SEEN: Mutex<Option<(Instant, Option<i64>)>> = Mutex::new(None);
const CONTROLS: [&str; 4] = ["Master", "PCM", "Speaker", "Headphone"];
/// The volume, 0 to 100. Asked at most every two seconds.
pub fn volume() -> Option<i64> { if !ready() { return None } { let g = SEEN.lock().unwrap(); if let Some((t, v)) = *g { if t.elapsed() < Duration::from_secs(2) { return v } } } let c = chosen()?.card.to_string(); let v = CONTROLS.iter().find_map(|m| { let o = tool("amixer", &["-c", &c, "get", m]).output().ok()?; let t = String::from_utf8_lossy(&o.stdout).to_string(); if !o.status.success() { return None } let p: i64 = t.split('[').find_map(|x| x.strip_suffix("%]").or(x.split_once("%]").map(|y| y.0)))?.parse().ok()?; Some(if t.contains("[off]") { 0 } else { p }) }); *SEEN.lock().unwrap() = Some((Instant::now(), v)); v }
pub fn set_volume(v: i64) { let Some(o) = chosen() else { return }; let c = o.card.to_string(); let p = format!("{}%", v.clamp(0, 100)); for m in CONTROLS { if tool("amixer", &["-q", "-c", &c, "set", m, &p, if v == 0 { "mute" } else { "unmute" }]).status().map_or(false, |s| s.success()) && m == "Master" { break } } *SEEN.lock().unwrap() = Some((Instant::now(), Some(v.clamp(0, 100)))); crate::settings::put("volume", &v.clamp(0, 100).to_string()) }
/// Linux starts sound cards muted: put back the volume from last time.
pub fn restore() { if ready() { set_volume(crate::settings::num("volume").unwrap_or(60)) } }
/// A short chime, so you can hear where sound is going.
pub fn test() -> Result<(), String> { let o = chosen().ok_or("no sound card")?; if volume() == Some(0) { set_volume(40) } let d = format!("plughw:{},{}", o.card, o.dev); tool("aplay", &["-q", "-D", &d, "/drv/tools/chime.wav"]).spawn().map(|mut c| { std::thread::spawn(move || { let _ = c.wait(); }); }).map_err(|e| e.to_string()) }
#[cfg(test)]
mod tests { use super::*;
    #[test] fn sound_outs_named() { let cards = " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0x6001108000 irq 147\n 1 [Device         ]: USB-Audio - USB Audio Device\n"; let pcm = "00-00: ALC285 Analog : ALC285 Analog : playback 1 : capture 1\n00-03: HDMI 0 : HDMI 0 : playback 1\n00-07: HDMI 1 : HDMI 1 : playback 1\n01-00: USB Audio : USB Audio : playback 1 : capture 1\n";
        let v = parse(cards, pcm); assert_eq!(v.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["Speakers and headphones", "TV or screen (HDMI)", "TV or screen (HDMI 1)", "USB: USB Audio Device"]); assert_eq!((v[1].card, v[1].dev), (0, 3)); assert!(parse("", "").is_empty()) }
}
