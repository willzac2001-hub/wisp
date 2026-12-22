//! The Advanced page: for tinkerers. A start-up script of your own, every setting as plain text, the logs in one file.
use std::path::PathBuf;
pub fn script() -> PathBuf { crate::files::home().join("system/startup.sh") }
/// Makes the start-up script with a few examples in it, if there isn't one yet.
pub fn ensure_script() -> PathBuf {
    let p = script(); if !p.exists() { let _ = std::fs::create_dir_all(p.parent().unwrap()); let _ = std::fs::write(&p, "#!/bin/sh\n# Wisp runs this once each start, after the drivers are ready, when Settings > Advanced > \"Run my start-up script\" is on.\n# It runs with full control of the PC (as root), so only put things here you understand.\n# What it prints goes to /tmp/startup.log (Settings > Advanced > Gather the logs shows it).\n# Lines starting with # are notes and do nothing. Some ideas:\n#\n# echo 1 > /sys/class/leds/input0::capslock/brightness     # light a keyboard LED\n# modprobe uinput                                           # load an extra driver\n# wisp ctl page 12                                          # open a Settings page\n\necho \"start-up script ran at $(date)\"\n"); } p }
/// Called once Wisp is up.
pub fn startup() {
    if crate::settings::no_changes() || crate::settings::num("startup_script").unwrap_or(0) != 1 { return } let p = script(); if !p.exists() { return }
    std::thread::spawn(move || { let log = std::fs::File::create("/tmp/startup.log").ok(); let mut c = std::process::Command::new("/bin/sh"); c.arg(&p).env("HOME", crate::files::home());
        if let Some(l) = log { if let Ok(l2) = l.try_clone() { c.stdout(l).stderr(l2); } } if let Ok(mut ch) = c.spawn() { let _ = ch.wait(); } });
}
/// Everything worth looking at when something misbehaves, in one text file in Documents.
pub fn logs() -> PathBuf {
    let mut o = format!("Wisp {} logs, {}\n", env!("CARGO_PKG_VERSION"), crate::clock::stamp(crate::clock::now()));
    for f in [crate::blackbox::CRASH, crate::blackbox::LAST, "/tmp/startup.log", "/tmp/full.log", "/tmp/flatpak.log", "/tmp/app.log", "/tmp/python.log", "/proc/asound/cards"] { if let Ok(t) = std::fs::read_to_string(f) { let t: Vec<&str> = t.lines().collect(); o += &format!("\n== {f}\n{}\n", t[t.len().saturating_sub(300)..].join("\n")) } }
    if let Ok(x) = std::process::Command::new("/bin/sh").arg("-c").arg("dmesg | tail -n 300").output() { o += &format!("\n== system messages (last 300)\n{}", String::from_utf8_lossy(&x.stdout)) }
    let d = crate::files::home().join("Documents"); let _ = std::fs::create_dir_all(&d); let p = d.join("Wisp logs.txt"); let _ = std::fs::write(&p, o); p
}
