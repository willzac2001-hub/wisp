//! Puts Wisp on this PC's own drive, in a folder inside the Linux that's already there (/wisp). No partitions are made or
//! changed and Windows isn't touched: it copies files, and adds one entry to that Linux's boot menu. It can be undone here too.
//! Internal drives stay switched off until someone presses the button to look for them.
use crate::{clone, files, full, ram, ui}; use std::path::{Path, PathBuf}; use std::sync::Mutex;

#[derive(Clone, PartialEq)] pub struct Place { pub dev: String, uuid: String, pub name: String, pub free: u64, /** Wisp is already there */ pub have: bool }
#[derive(Default, Clone)] pub struct State { pub busy: bool, pub looked: bool, pub line: String, pub done: f32, pub places: Vec<Place> }
pub static STATE: Mutex<State> = Mutex::new(State { busy: false, looked: false, line: String::new(), done: 0.0, places: vec![] });
const AT: &str = "/run/pc"; const MARK: &str = ".wisp-folder"; const BEGIN: &str = "### Wisp: added by Wisp, and removed by it too ###"; const END: &str = "### end of Wisp ###";
/// Is this Wisp running from a PC's own drive already?
pub fn inside() -> bool { folder() || Path::new("/run/own").exists() }
/// …and in a folder of another Linux there, rather than having the whole drive?
pub fn folder() -> bool { Path::new("/run/disk").exists() }
fn rd(p: impl AsRef<Path>) -> String { std::fs::read_to_string(p).unwrap_or_default() }
fn sh(c: &str, a: &[&str]) -> Result<String, String> { let o = std::process::Command::new(c).args(a).output().map_err(|e| e.to_string())?; if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into()) } else { Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("it was refused").into()) } }
fn field(l: &str, k: &str) -> String { l.split(&format!(" {k}=\"")).nth(1).and_then(|r| r.split('"').next()).unwrap_or("").into() }
fn secure() -> bool { std::fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").map_or(false, |v| v.get(4) == Some(&1)) }
/// Unmounts whatever happens.
struct Held; impl Held { fn open(p: &Place, write: bool) -> Result<Held, String> { if write { crate::rescue::read_only(&p.dev, false) } let _ = std::fs::create_dir_all(AT); let _ = sh("umount", &[AT]); sh("mount", &["-t", "ext4", "-o", if write { "rw,noatime" } else { "ro,noload" }, &format!("/dev/{}", p.dev), AT]).map_err(|e| format!("that drive couldn't be opened: {e}"))?; Ok(Held) } }
impl Drop for Held { fn drop(&mut self) { unsafe { libc::sync() } if sh("umount", &[AT]).is_err() { let _ = sh("umount", &["-l", AT]); } } }

/// Linux systems on this PC's own drives that Wisp could live in.
fn find() -> Result<Vec<Place>, String> {
    if crate::rescue::hands_off() { return Err(crate::rescue::OFF.into()) }
    for m in ["nvme", "ahci", "ext4"] { let _ = sh("modprobe", &[m]); } for _ in 0..20 { std::thread::sleep(std::time::Duration::from_millis(150)); if Path::new("/dev/nvme0n1").exists() { break } } std::thread::sleep(std::time::Duration::from_millis(600));
    let t = sh("blkid", &[])?; if t.contains("TYPE=\"swsuspend\"") { return Err("the Linux on this PC is asleep (hibernating), so its drive can't be changed safely. Start it, shut it down fully, then try again".into()) } let mut v = vec![];
    for l in t.lines().filter(|l| field(l, "TYPE") == "ext4" && field(l, "LABEL") != "WISPDATA") { let Some(dev) = l.split(':').next().and_then(|d| d.strip_prefix("/dev/")) else { continue }; let real = std::fs::canonicalize(format!("/sys/class/block/{dev}")).unwrap_or_default().to_string_lossy().to_string(); if real.contains("/usb") || real.contains("/virtual/") { continue } let uuid = field(l, "UUID"); if uuid.is_empty() || !uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') { continue }
        let mut p = Place { dev: dev.into(), uuid, name: String::new(), free: 0, have: false }; let Ok(_h) = Held::open(&p, false) else { continue }; let at = Path::new(AT); if !rd(at.join("boot/grub/grub.cfg")).contains("custom.cfg") { continue }
        p.name = rd(at.join("etc/os-release")).lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).unwrap_or("Linux").trim_matches('"').into(); p.free = full::free(at); p.have = at.join("wisp").join(MARK).exists(); v.push(p) } Ok(v)
}
/// The entry for that Linux's boot menu. After an update that never reaches the desktop, the next start uses the version before.
fn entry(uuid: &str) -> String { format!(r#"{BEGIN}
menuentry "Wisp" --class wisp {{
  insmod part_gpt
  insmod ext2
  insmod all_video
  search --no-floppy --fs-uuid --set=root {uuid}
  set gfxpayload=keep
  set trial=0
  set wk=/wisp/usb/wisp/linux
  set wi=/wisp/usb/wisp/start.img
  set wo=
  if [ -f /wisp/usb/boot/grub/grubenv ]; then load_env -f /wisp/usb/boot/grub/grubenv trial; fi
  if [ "$trial" = "2" ]; then
    if [ -f /wisp/usb/wisp/old/linux ]; then set wk=/wisp/usb/wisp/old/linux; fi
    if [ -f /wisp/usb/wisp/old/start.img ]; then set wi=/wisp/usb/wisp/old/start.img; fi
    set wo=wisp.old=1
  fi
  if [ "$trial" = "1" ]; then set trial=2; save_env -f /wisp/usb/boot/grub/grubenv trial; fi
  linux $wk quiet loglevel=0 vt.global_cursor_default=0 console=tty1 panic=10 fbcon=map:9 wisp.disk={uuid} $wo
  initrd $wi
}}
{END}
"#) }
/// The menu file without our part.
fn without(t: &str) -> String { match (t.find(BEGIN), t.find(END)) { (Some(a), Some(b)) if b > a => format!("{}{}", &t[..a], t[b + END.len()..].trim_start_matches('\n')), _ => t.into() } }
fn put(p: &Path, t: &str) -> Result<(), String> { use std::io::Write; let n = p.with_extension("cfg.wisp-new"); (|| { let mut f = std::fs::File::create(&n)?; f.write_all(t.as_bytes())?; f.sync_all()?; std::fs::rename(&n, p) })().map_err(|e: std::io::Error| format!("the boot menu couldn't be changed: {e}")) }
fn plain_dir(p: &Path) -> bool { std::fs::symlink_metadata(p).map_or(false, |m| m.is_dir()) }

fn install(p: &Place, say: &dyn Fn(String, f32)) -> Result<(), String> {
    if full::running() { return Err("close the full browser first (Super+Q in it)".into()) } if files::away() { return Err("the Wisp stick is unplugged".into()) } if secure() { return Err("Secure Boot is on, and that Linux's boot menu would refuse to start Wisp. Turn Secure Boot off in the BIOS settings first".into()) }
    say("Getting ready…".into(), 0.0); if !find()?.iter().any(|q| q.uuid == p.uuid && q.dev == p.dev) { return Err("that drive isn't there any more".into()) } let _ = ram::save(); crate::settings::flush(true); let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); let kept = full::script(&["space"]) == 0 && full::mounted();
    let r = (|| { let io = |e: std::io::Error| if e.raw_os_error() == Some(libc::ENOSPC) { "that drive is full".to_string() } else { e.to_string() }; let h = Held::open(p, true)?; let top = Path::new(AT).join("wisp"); let fresh = !top.exists(); if !fresh { return Err("there's already a folder called /wisp there".into()) }
        let home = files::home(); let mut jobs: Vec<_> = clone::walk(&home, &|p| clone::private(p) || p.starts_with("wisp/old") || p.starts_with("EFI") || p.starts_with("System Volume Information") || p.to_string_lossy().contains("~saving-") || p.to_string_lossy().contains("~arriving-")).into_iter().map(|(q, n, d)| (home.join(&q), top.join("usb").join(&q), n, d)).collect();
        if kept { jobs.extend(clone::walk(Path::new("/data"), &|p| clone::private_data(p) || p.starts_with("lost+found") || p.to_string_lossy().ends_with(".new") || p.to_string_lossy().contains(".~new")).into_iter().map(|(q, n, d)| (Path::new("/data").join(&q), top.join("data").join(&q), n, d))) } let total: u64 = jobs.iter().map(|j| j.2).sum::<u64>().max(1);
        if full::free(Path::new(AT)) < total + (3 << 30) { return Err(format!("there isn't enough free space. Wisp needs {:.1} GB, and leaves 2 GB spare for the Linux there", (total + (3u64 << 30)) as f64 / 1e9)) }
        let work = || -> Result<(), String> { for d in ["", "usb", "usb/wisp", "usb/Documents", "usb/system", "data"] { std::fs::create_dir_all(top.join(d)).map_err(io)? } std::fs::write(top.join(MARK), "This folder is Wisp. Remove it from Wisp itself (Settings, Updates), or delete it and the Wisp part of /boot/grub/custom.cfg.\n").map_err(io)?; let mut have = 0u64; let mut sums = vec![];
            for (from, to, _, dir) in &jobs { if *dir { std::fs::create_dir_all(to).map_err(io)? } else { if let Some(d) = to.parent() { std::fs::create_dir_all(d).map_err(io)? } let s = clone::copy(from, to, &mut |n| { have += n; say(format!("Copying {:.0} of {:.0} MB", have as f64 / 1e6, total as f64 / 1e6), have as f32 / total as f32 * 0.85) }).map_err(io)?; sums.push((to.clone(), s)) } let _ = std::os::unix::fs::chown(to, Some(1000), Some(1000)); }
            for d in ["usb", "usb/Documents", "usb/system", "usb/wisp"] { let _ = std::os::unix::fs::chown(top.join(d), Some(1000), Some(1000)); } say("Finishing writing…".into(), 0.85); unsafe { libc::sync() } let _ = std::fs::write("/proc/sys/vm/drop_caches", "1"); let mut have = 0u64;
            for (q, s) in &sums { let g = clone::sum(q, &mut |n| { have += n; say(format!("Checking {:.0} of {:.0} MB", have as f64 / 1e6, total as f64 / 1e6), 0.86 + have as f32 / total as f32 * 0.13) }).map_err(io)?; if g.as_ref() != s.as_ref() { return Err(format!("{} didn't copy properly", q.file_name().unwrap_or_default().to_string_lossy())) } } if !top.join("usb/wisp/start.img").exists() || !top.join("usb/wisp/linux").exists() { return Err("this Wisp is missing its own start-up files".into()) }
            let env = top.join("usb/boot/grub/grubenv"); if let Ok(t) = std::fs::read_to_string(&env) { let _ = std::fs::write(&env, t.replace("trial=1", "trial=0").replace("trial=2", "trial=0")); } unsafe { libc::sync() }
            // Only now, with everything in place and checked, does it appear in the menu.
            let cfg = Path::new(AT).join("boot/grub/custom.cfg"); let old = without(&rd(&cfg)); let gap = if old.is_empty() || old.ends_with('\n') { "" } else { "\n" }; put(&cfg, &format!("{old}{gap}{}", entry(&p.uuid))) };
        let r = work(); if r.is_err() && plain_dir(&top) { let _ = std::fs::remove_dir_all(&top); } drop(h); r })(); if kept { full::script(&["leave"]); } r
}
fn remove(p: &Place, say: &dyn Fn(String, f32)) -> Result<(), String> {
    say("Removing Wisp…".into(), 0.1); let _h = Held::open(p, true)?; let cfg = Path::new(AT).join("boot/grub/custom.cfg"); let t = rd(&cfg); if t.contains(BEGIN) { let n = without(&t); if n.trim().is_empty() { std::fs::remove_file(&cfg).map_err(|e| e.to_string())? } else { put(&cfg, &n)? } }
    let top = Path::new(AT).join("wisp"); if plain_dir(&top) && top.join(MARK).exists() { std::fs::remove_dir_all(&top).map_err(|e| format!("its folder couldn't be deleted: {e}"))? } Ok(())
}
fn job(what: &'static str, f: impl FnOnce(&dyn Fn(String, f32)) -> Result<(), String> + Send + 'static, good: &'static str) {
    { let mut s = STATE.lock().unwrap(); if s.busy { return } s.busy = true; s.line = "Starting…".into(); s.done = 0.0 }
    std::thread::spawn(move || { let r = f(&|l, d| { { let mut s = STATE.lock().unwrap(); if s.line == l { return } s.line = l; s.done = d } ui::wake() }); let v = find(); { let mut s = STATE.lock().unwrap(); s.busy = false; s.looked = true; s.places = v.clone().unwrap_or_default(); s.line = match (r, v) { (Err(e), _) | (Ok(()), Err(e)) => format!("{what}: {}.", e.trim_end_matches('.')), _ => good.into() } } ui::wake() });
}
pub fn look() { job("Wisp couldn't look", |say| { say("Looking at this PC's own drives…".into(), 0.0); Ok(()) }, "") }
pub fn start(p: Place) { job("Wisp wasn't put on this PC, and nothing was changed", move |say| install(&p, say), "Done and checked. Shut down, take the stick out, and choose Wisp in this PC's own boot menu.") }
pub fn clear(p: Place) { job("Wisp couldn't be removed", move |say| remove(&p, say), "Wisp has been removed from this PC's drive.") }
impl Place { pub fn label(&self) -> String { format!("{} ({:.0} GB free)", self.name, self.free as f64 / 1e9) } pub fn documents(&self) -> PathBuf { PathBuf::from("/wisp/usb/Documents") } }
#[cfg(test)]
mod tests { use super::*;
    #[test] fn host_menu_part_comes_out_cleanly() { let mine = "menuentry \"Mine\" {\n  true\n}\n"; let t = format!("{mine}{}", entry("12ab-34")); assert!(t.contains("wisp.disk=12ab-34 $wo")); assert_eq!(without(&t), mine); assert_eq!(without(mine), mine); let both = format!("{}{mine}", entry("1-2")); assert_eq!(without(&both), mine); assert_eq!(without(&entry("1-2")), "") }
    #[test] fn host_reads_blkid() { let l = "/dev/nvme0n1p5: LABEL=\"my disk\" UUID=\"0b5c-11\" TYPE=\"ext4\""; assert_eq!((field(l, "UUID"), field(l, "TYPE"), field(l, "LABEL")), ("0b5c-11".into(), "ext4".into(), "my disk".into())) }
}
