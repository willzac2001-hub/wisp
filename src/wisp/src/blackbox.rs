//! A flight recorder. While Wisp runs it keeps the last few hundred lines of the logs on the stick (not in memory), so if
//! the PC freezes or crashes, the next start still has them. A kernel crash is also caught by the PC's own firmware
//! (efi_pstore) and picked up at the next start. The hardware report and Settings > Advanced > Gather the logs show both.
use std::path::PathBuf; use std::time::Duration;
fn dir() -> PathBuf { crate::files::home().join("system/logs") }
pub const LAST: &str = "/run/wisp-last-run.txt"; pub const CRASH: &str = "/run/wisp-crash.txt";
fn tail(f: &str, n: usize) -> String { std::fs::read_to_string(f).map(|t| { let v: Vec<&str> = t.lines().collect(); v[v.len().saturating_sub(n)..].join("\n") }).unwrap_or_default() }
fn sh(c: &str) -> String { std::process::Command::new("/bin/sh").arg("-c").arg(c).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default() }
fn snapshot() -> String {
    let mut o = format!("Wisp {}, {}, up {}\n", env!("CARGO_PKG_VERSION"), crate::clock::stamp(crate::clock::now()), tail("/proc/uptime", 1));
    for (f, n) in [("/tmp/full.log", 200), ("/tmp/flatpak.log", 80), ("/tmp/app.log", 40), ("/tmp/startup.log", 40)] { let t = tail(f, n); if !t.is_empty() { o += &format!("\n== {f}\n{t}\n") } }
    o + "\n== system messages\n" + &sh("dmesg | tail -n 150")
}
/// At start-up: keep what the last run left, fetch any crash the firmware caught, then record this run.
pub fn start() {
    std::thread::spawn(|| {
        let d = dir(); let _ = std::fs::create_dir_all(&d); let now = d.join("now.txt");
        if now.exists() { let _ = std::fs::rename(&now, d.join("last.txt")); } let _ = std::fs::copy(d.join("last.txt"), LAST);
        // a kernel crash: the firmware kept the messages; move them to the stick, and free the firmware's small space
        let _ = sh("modprobe efi_pstore 2>/dev/null; mkdir -p /sys/fs/pstore; mountpoint -q /sys/fs/pstore || mount -t pstore pstore /sys/fs/pstore 2>/dev/null");
        let mut caught = String::new(); if let Ok(r) = std::fs::read_dir("/sys/fs/pstore") { let mut v: Vec<_> = r.flatten().map(|e| e.path()).collect(); v.sort(); for p in &v { if let Ok(t) = std::fs::read_to_string(p) { caught += &format!("== {}\n{t}\n", p.display()) } } if !caught.is_empty() { let f = d.join(format!("crash {}.txt", crate::clock::stamp(crate::clock::now()).replace([':', ','], "-"))); if std::fs::write(&f, &caught).is_ok() { for p in v { let _ = std::fs::remove_file(p); } } } }
        let newest = std::fs::read_dir(&d).ok().and_then(|r| r.flatten().map(|e| e.path()).filter(|p| p.file_name().map_or(false, |n| n.to_string_lossy().starts_with("crash "))).max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()));
        if let Some(p) = newest { let _ = std::fs::copy(p, CRASH); }
        // then every 15 seconds, only when something changed, written straight through to the stick
        let mut was = 0u64;
        loop { std::thread::sleep(Duration::from_secs(15)); let s = snapshot(); let h = s.len() as u64 ^ s.bytes().rev().take(4000).fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
            if h != was { was = h; if let Ok(mut f) = std::fs::File::create(&now) { use std::io::Write; if f.write_all(s.as_bytes()).is_ok() { let _ = f.sync_all(); } } } }
    });
}
