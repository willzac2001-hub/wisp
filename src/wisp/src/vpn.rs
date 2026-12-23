//! The VPN: a WireGuard tunnel from a provider's file (Proton VPN Free is the one we suggest), kept on whenever
//! the setting is on. The work is done by /bin/vpn (routing, DNS, the block when it drops); this is the switch,
//! the file and the status line for Settings.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The provider's file, kept with Wisp's own settings (inside the safe when it's open): it holds the private key.
pub fn file() -> PathBuf { crate::files::home().join("system/vpn.conf") }
pub fn has_file() -> bool { file().exists() }
pub fn wanted() -> bool { crate::settings::num("vpn_on") == Some(1) }
pub fn running() -> bool { Path::new("/run/vpn.on").exists() }

/// The latest line for Settings, and what the last attempt said.
pub static STATUS: Mutex<String> = Mutex::new(String::new());
pub static LAST: Mutex<String> = Mutex::new(String::new());

fn run(a: &[&str]) -> String { std::process::Command::new("/bin/vpn").args(a).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|e| format!("no {e}")) }

/// Turns it on or off now, and remembers the choice (on means on at every start and after every reconnect).
pub fn set(on: bool) { crate::settings::put("vpn_on", if on { "1" } else { "0" }); std::thread::spawn(move || { let r = if on { run(&["up", &file().to_string_lossy()]) } else { run(&["down"]) }; *LAST.lock().unwrap() = r.strip_prefix("no ").map(|s| s.to_string()).unwrap_or_default(); refresh(); crate::ui::wake() }); }

/// Keeps /run/no-clock-sync in step with the privacy settings (read by the dhcp script when it connects).
pub fn privacy() { let off = crate::settings::num("offgrid") == Some(1) || crate::settings::num("clock_sync") == Some(0); let f = Path::new("/run/no-clock-sync"); if off != f.exists() { if off { let _ = std::fs::write(f, ""); } else { let _ = std::fs::remove_file(f); } } }
/// Called every few seconds by the desktop: brings the tunnel back if it should be on (after Wi-Fi reconnects, or at start).
pub fn keep() { if wanted() && has_file() && !running() && LAST.lock().unwrap().is_empty() { std::thread::spawn(|| { let r = run(&["up", &file().to_string_lossy()]); if let Some(e) = r.strip_prefix("no ") { *LAST.lock().unwrap() = e.to_string() } refresh() }); } else if running() { std::thread::spawn(refresh); } }

pub fn refresh() { let s = run(&["status"]); let w: Vec<&str> = s.split_whitespace().collect(); let mb = |i: usize| w.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    *STATUS.lock().unwrap() = match w.first().copied() { Some("on") => format!("On, through {}. {} MB in, {} MB out.", w.get(1).unwrap_or(&"?"), mb(2), mb(3)), Some("waiting") => "Connecting… everything else is held back until it's through.".into(), Some("stale") => "Not hearing back from the VPN server. Everything is held back so nothing leaks; turn it off to go online without it.".into(), _ => "Off.".into() } }

/// Takes the newest WireGuard file from Downloads, Documents or a plugged-in stick. Returns its name, or why not.
pub fn import() -> Result<String, String> { let h = crate::files::home(); let mut dirs = vec![h.join("Downloads"), h.join("Documents"), PathBuf::from("/ram/home/Downloads")];
    if let Ok(r) = std::fs::read_dir("/media") { dirs.extend(r.flatten().map(|e| e.path())) }
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for d in dirs { let Ok(r) = std::fs::read_dir(&d) else { continue }; for e in r.flatten() { let p = e.path(); if p.extension().map_or(true, |x| x != "conf") { continue } let Ok(t) = std::fs::read_to_string(&p) else { continue }; if !(t.contains("[Interface]") && t.contains("PrivateKey") && t.contains("[Peer]")) { continue } let m = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH); if best.as_ref().map_or(true, |b| m > b.0) { best = Some((m, p)) } } }
    let (_, p) = best.ok_or("No WireGuard file found in Downloads, Documents or on a stick. Download one from your VPN provider first.")?;
    let _ = std::fs::create_dir_all(file().parent().unwrap()); std::fs::copy(&p, file()).map_err(|e| format!("Couldn't keep it: {e}"))?;
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(file(), std::fs::Permissions::from_mode(0o600)); }
    *LAST.lock().unwrap() = String::new(); if wanted() { set(true) } Ok(p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()) }

/// The server named in the file's comments (Proton writes "# NL-FREE#12"), for Settings.
pub fn server() -> Option<String> { let t = std::fs::read_to_string(file()).ok()?; let mut peer = false; for l in t.lines() { let l = l.trim(); if l == "[Peer]" { peer = true } else if peer && l.starts_with('#') { return Some(l.trim_start_matches('#').trim().to_string()) } else if l.starts_with("Endpoint") { return l.split('=').nth(1).map(|s| s.trim().to_string()) } } None }
