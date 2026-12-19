//! Copies this Wisp, with everything on it, to another USB stick. The other stick is erased first, so it's only ever done
//! to a USB drive that was picked by name, and never to a built-in drive or the stick Wisp is running from.
use crate::{files, full, ram, ui}; use std::io::{Read, Seek, SeekFrom, Write}; use std::path::{Path, PathBuf}; use std::sync::Mutex;

#[derive(Default, Clone)] pub struct State { pub busy: bool, pub line: String, pub done: f32 }
pub static STATE: Mutex<State> = Mutex::new(State { busy: false, line: String::new(), done: 0.0 });
#[derive(Clone, PartialEq)] pub struct Drive { pub dev: String, pub name: String, pub sectors: u64 }
impl Drive { pub fn label(&self) -> String { format!("{}, {:.0} GB", self.name, self.sectors as f64 * 512.0 / 1e9) } }
fn rd(p: impl AsRef<Path>) -> String { std::fs::read_to_string(p).unwrap_or_default().trim().to_string() }
/// The whole drive that a partition such as sda1 is on.
pub fn parent(part: &str) -> String { std::fs::canonicalize(format!("/sys/class/block/{part}")).ok().and_then(|p| p.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string())).unwrap_or_default() }
/// USB drives that Wisp could be copied to.
pub fn drives() -> Vec<Drive> {
    let us = parent(&rd("/run/stick")); if us.is_empty() || files::away() || crate::host::inside() { return vec![] }
    let mut v: Vec<Drive> = std::fs::read_dir("/sys/block").into_iter().flatten().flatten().filter_map(|e| { let dev = e.file_name().to_string_lossy().to_string(); let real = std::fs::canonicalize(e.path()).ok()?; if !dev.starts_with("sd") || dev == us || !real.to_string_lossy().contains("/usb") || rd(e.path().join("ro")) == "1" { return None } let sectors: u64 = rd(e.path().join("size")).parse().ok()?; if sectors < 2_000_000 { return None }
        let name = format!("{} {}", rd(e.path().join("device/vendor")), rd(e.path().join("device/model"))); Some(Drive { dev, name: name.split_whitespace().collect::<Vec<_>>().join(" "), sectors }) }).collect(); v.sort_by(|a, b| a.dev.cmp(&b.dev)); v
}
/// How to divide the new stick: the length of Wisp's own part, in sectors. A bigger stick gets more room for documents.
fn share(sectors: u64) -> u32 { ((sectors / 4).clamp(1_046_528, 33_554_432) / 2048 * 2048) as u32 }
/// The same for a PC's own drive, where documents can have far more room. The rest is for the full browser, apps and encrypted files.
fn share_pc(sectors: u64) -> u32 { ((sectors / 4).clamp(1_046_528, 134_217_728) / 2048 * 2048) as u32 }
/// What Linux calls a drive's partitions: sda1, but nvme0n1p1.
fn nth(dev: &str, n: u32) -> String { format!("/dev/{dev}{}{n}", if dev.ends_with(|c: char| c.is_ascii_digit()) { "p" } else { "" }) }
/// The first sector for the new stick: the same start-up code, with new partitions.
fn first(old: &[u8; 512], sectors: u64, two: bool, pc: bool) -> Result<([u8; 512], Option<(u32, u32)>), String> {
    let mut b = *old; if b[510] != 0x55 || b[511] != 0xaa || u32::from_le_bytes(b[440..444].try_into().unwrap()) != 0x5749_5350 { return Err("this isn't a standard Wisp stick".into()) } b[446..510].fill(0); let len = if pc { share_pc(sectors) } else { share(sectors) }; if 2048 + len as u64 > sectors { return Err("that stick is too small".into()) }
    b[446..454].copy_from_slice(&[0x80, 0xfe, 0xff, 0xff, if pc && crate::boot::uefi() { 0xef } else { 0x0c }, 0xfe, 0xff, 0xff]); b[454..458].copy_from_slice(&2048u32.to_le_bytes()); b[458..462].copy_from_slice(&len.to_le_bytes()); let p = if two { full::plan(&b, sectors).ok() } else { None }; if let Some((s, l)) = p { full::entry(&mut b, s, l) } Ok((b, p))
}
pub fn walk(top: &Path, skip: &dyn Fn(&Path) -> bool) -> Vec<(PathBuf, u64, bool)> { let mut o = vec![]; let mut st = vec![top.to_path_buf()]; while let Some(d) = st.pop() { let mut l: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().collect(); l.sort_by_key(|e| e.file_name()); for e in l { let p = e.path().strip_prefix(top).unwrap().to_path_buf(); let Ok(m) = e.metadata() else { continue }; if skip(&p) { continue } if m.is_dir() { o.push((p, 0, true)); st.push(e.path()) } else if m.is_file() { o.push((p, m.len(), false)) } } } o.sort_by(|a, b| a.0.cmp(&b.0)); o }
/// With an encrypted safe open, these folders show what's inside it. They must not be copied somewhere unprotected.
pub fn private(p: &Path) -> bool { p == Path::new("wisp/safe") || crate::safe::open_now() && (p.starts_with("Documents") || p.starts_with("Apps") || p.starts_with("system") && p != Path::new("system") && p != Path::new("system/settings.txt")) }
pub fn private_data(p: &Path) -> bool { p.starts_with("safe.img") || p.starts_with("safe.new") || p.starts_with("cache") || crate::safe::open_now() && p.starts_with("home") }
pub type Hash = ring::digest::Digest;
/// Copy one file, returning its checksum.
pub fn copy(a: &Path, b: &Path, on: &mut dyn FnMut(u64)) -> std::io::Result<Hash> { let mut i = std::fs::File::open(a)?; let mut o = std::fs::File::create(b)?; let mut c = ring::digest::Context::new(&ring::digest::SHA256); let mut v = vec![0; 1 << 20]; loop { let n = i.read(&mut v)?; if n == 0 { break } o.write_all(&v[..n])?; c.update(&v[..n]); on(n as u64) } Ok(c.finish()) }
pub fn sum(a: &Path, on: &mut dyn FnMut(u64)) -> std::io::Result<Hash> { let mut i = std::fs::File::open(a)?; let mut c = ring::digest::Context::new(&ring::digest::SHA256); let mut v = vec![0; 1 << 20]; loop { let n = i.read(&mut v)?; if n == 0 { break } c.update(&v[..n]); on(n as u64) } Ok(c.finish()) }
fn sh(c: &str, a: &[&str]) -> Result<(), String> { let o = std::process::Command::new(c).args(a).env("LD_LIBRARY_PATH", "/lib:/drv/tools").output().map_err(|e| e.to_string())?; if o.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("it was refused").to_string()) } }

pub fn run(d: &Drive, say: &dyn Fn(String, f32)) -> Result<(), String> { if !drives().contains(d) { return Err("that stick isn't there any more".into()) } whole(d, say, false) }
/// Erase a PC's own drive and put Wisp on it. `rescue` has already checked that it's the right one and asked twice.
pub fn onto(d: &Drive, say: &dyn Fn(String, f32)) -> Result<(), String> { if files::away() || crate::host::inside() || parent(&rd("/run/stick")) == d.dev { return Err("start Wisp from a USB stick to do this".into()) } whole(d, say, true) }
fn whole(d: &Drive, say: &dyn Fn(String, f32), pc: bool) -> Result<(), String> {
    if full::running() { return Err("close the full browser first (Super+Q in it)".into()) }
    say("Getting ready…".into(), 0.0); let _ = ram::save(); crate::settings::flush(true); let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); let _ = std::fs::write("/run/copying", ""); let r = go(d, say, pc); for m in ["/run/new/a", "/run/new/b"] { let _ = sh("umount", &[m]); } if full::mounted() { full::script(&["leave"]); }
    for n in 1..3 { if Path::new(&format!("/dev/{}{n}", d.dev)).exists() { let _ = std::fs::write(format!("/run/st.{}{n}", d.dev), ""); } } let _ = std::fs::remove_file("/run/copying"); r
}
fn go(d: &Drive, say: &dyn Fn(String, f32), pc: bool) -> Result<(), String> {
    let io = |e: std::io::Error| match e.raw_os_error() { Some(libc::ENOSPC) => "the new stick is full".to_string(), Some(libc::EIO) => "one of the sticks stopped answering".into(), _ => e.to_string() }; let home = files::home();
    let mut src = std::fs::File::open(format!("/dev/{}", parent(&rd("/run/stick")))).map_err(io)?; let mut head = vec![0u8; 2048 * 512]; src.read_exact(&mut head).map_err(io)?; if pc { let c = std::fs::read("/drv/tools/core.img").map_err(|_| "this Wisp is missing its start-up code for PCs")?; head[512..].fill(0); head[512..512 + c.len()].copy_from_slice(&c) } let old: [u8; 512] = head[..512].try_into().unwrap();
    let kept = full::script(&["space"]) == 0 && full::mounted(); let (b, two) = first(&old, d.sectors, kept || pc, pc)?; head[..512].copy_from_slice(&b);
    // Let go of the new stick if it's open in Files.
    for l in rd("/proc/mounts").lines() { let mut w = l.split(' '); if let (Some(dev), Some(at)) = (w.next(), w.next()) { if dev.starts_with(&format!("/dev/{}", d.dev)) { let at = at.replace("\\040", " "); sh("umount", &[&at]).map_err(|_| "the new stick is in use. Close anything open from it".to_string())?; } } }
    say(format!("Erasing {}…", d.name), 0.0); let dev = format!("/dev/{}", d.dev); if pc { use std::os::fd::AsRawFd; if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&dev) { let r = [0u64, d.sectors * 512]; unsafe { libc::ioctl(f.as_raw_fd(), 0x1277 as _, r.as_ptr()); } } } { let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&dev).map_err(io)?; f.seek(SeekFrom::End(-(1 << 20))).map_err(io)?; f.write_all(&vec![0; 1 << 20]).map_err(io)?; f.seek(SeekFrom::Start(0)).map_err(io)?; f.write_all(&head).map_err(io)?; f.sync_all().map_err(io)?;
        use std::os::fd::AsRawFd; let mut ok = false; for _ in 0..20 { if unsafe { libc::ioctl(f.as_raw_fd(), 0x125F as _, 0) } == 0 { ok = true; break } std::thread::sleep(std::time::Duration::from_millis(250)) } if !ok { return Err("the new stick is in use. Unplug it, plug it back in and try again".into()) } }
    let (p1, p2) = (nth(&d.dev, 1), nth(&d.dev, 2)); if pc { let _ = sh("modprobe", &["nvme"]); } for _ in 0..40 { if Path::new(&p1).exists() && (two.is_none() || Path::new(&p2).exists()) { break } std::thread::sleep(std::time::Duration::from_millis(100)) }
    fill(&p1, &p2, two.is_some(), pc, say)?;
    if pc && crate::boot::uefi() { let mut id = [0u8; 16]; id[..4].copy_from_slice(&b[440..444]); let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as u64; if let Err(e) = crate::boot::add("Wisp", 1, n(454), n(458), id, false, "\\EFI\\BOOT\\BOOTX64.EFI") { let _ = std::fs::write("/run/noentry", e); } } Ok(())
}
/// Format the new partitions and copy this Wisp onto them, then read it all back to check. `two`: there's a data partition too.
fn fill(p1: &str, p2: &str, two: bool, pc: bool, say: &dyn Fn(String, f32)) -> Result<(), String> {
    let io = |e: std::io::Error| match e.raw_os_error() { Some(libc::ENOSPC) => "the new stick is full".to_string(), Some(libc::EIO) => "one of the sticks stopped answering".into(), _ => e.to_string() }; let home = files::home(); let two: Option<()> = two.then_some(());
    sh("busybox", &["mkfs.vfat", "-n", if pc { "WISPDISK" } else { "WISP" }, &p1]).map_err(|e| format!("the new stick couldn't be prepared: {e}"))?; let (a, e) = (Path::new("/run/new/a"), Path::new("/run/new/b")); std::fs::create_dir_all(a).map_err(io)?; std::fs::create_dir_all(e).map_err(io)?; let vfat = |p: &str| sh("mount", &["-t", "vfat", "-o", "rw,noatime,utf8=1,shortname=mixed", p, "/run/new/a"]).map_err(|e| format!("the new stick couldn't be opened: {e}")); vfat(&p1)?;
    let mut jobs: Vec<(PathBuf, PathBuf, u64, bool)> = walk(&home, &|p| pc && p == Path::new("EFI/BOOT/BOOTIA32.EFI") || private(p) || p.starts_with("wisp/old") || p.starts_with("System Volume Information") || p.to_string_lossy().contains("~saving-")).into_iter().map(|(p, n, dir)| (home.join(&p), a.join(&p), n, dir)).collect();
    // So that it starts from this drive even when a Wisp stick is plugged in too.
    let uuid = if pc { let mut b = [0u8; 4]; let mut f = std::fs::File::open(&p1).map_err(io)?; f.seek(SeekFrom::Start(67)).map_err(io)?; f.read_exact(&mut b).map_err(io)?; format!("{:04X}-{:04X}", u16::from_le_bytes([b[2], b[3]]), u16::from_le_bytes([b[0], b[1]])) } else { String::new() };
    if two.is_some() { let _ = std::process::Command::new("modprobe").arg("ext4").status(); sh("/drv/tools/mke2fs", &["-q", "-F", "-t", "ext4", "-m", "0", "-L", "WISPDATA", "-E", "lazy_itable_init=1,lazy_journal_init=1", &p2]).map_err(|e| format!("the new stick couldn't be prepared: {e}"))?; sh("mount", &["-t", "ext4", "-o", "noatime,nosuid,nodev", &p2, "/run/new/b"])?;
        jobs.extend(walk(Path::new("/data"), &|p| private_data(p) || p.starts_with("lost+found") || p.ends_with("full.new") || p.to_string_lossy().contains(".~new")).into_iter().map(|(p, n, dir)| (Path::new("/data").join(&p), e.join(&p), n, dir))) }
    let total: u64 = jobs.iter().map(|j| j.2).sum::<u64>().max(1); let mut have = 0u64; let mut sums = vec![];
    for (from, to, _, dir) in &jobs { if *dir { std::fs::create_dir_all(to).map_err(io)? } else { let h = copy(from, to, &mut |n| { have += n; say(format!("Copying {:.0} of {:.0} MB", have as f64 / 1e6, total as f64 / 1e6), have as f32 / total as f32 * 0.7) }).map_err(io)?; sums.push((to.clone(), h)); } if to.starts_with(e) { use std::os::unix::fs::MetadataExt; if let Ok(m) = from.metadata() { let _ = std::os::unix::fs::chown(to, Some(m.uid()), Some(m.gid())); let _ = std::fs::set_permissions(to, m.permissions()); } } }
    if pc { std::fs::write(a.join("boot/grub/here.cfg"), format!("search --no-floppy --fs-uuid --set=root {uuid}\nset own=wisp.own={uuid}\nexport own\n")).map_err(io)?; }
    // Read it all back from the stick itself, not from memory.
    say("Finishing writing…".into(), 0.7); unsafe { libc::sync() } sh("umount", &["/run/new/a"])?; if two.is_some() { sh("umount", &["/run/new/b"])? } vfat(&p1)?; if two.is_some() { sh("mount", &["-t", "ext4", "-o", "ro", &p2, "/run/new/b"])? }
    let mut have = 0u64; for (p, h) in &sums { let g = sum(p, &mut |n| { have += n; say(format!("Checking {:.0} of {:.0} MB", have as f64 / 1e6, total as f64 / 1e6), 0.72 + have as f32 / total as f32 * 0.28) }).map_err(io)?; if g.as_ref() != h.as_ref() { return Err(format!("{} didn't copy properly, so don't rely on the new {}", p.file_name().unwrap_or_default().to_string_lossy(), if pc { "copy" } else { "stick" })) } }
    Ok(()) }

// ------------------------------------------------------------ beside Windows: Wisp in a drive's empty space, the rest untouched
/// A GPT partition type as it's stored on disk (the first three parts are little-endian).
pub fn guid(s: &str) -> [u8; 16] { let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect(); let b: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap_or(0)).collect(); let mut o = [0u8; 16]; o.copy_from_slice(&b); o[..4].reverse(); o[4..6].reverse(); o[6..8].reverse(); o }
pub fn crc32(d: &[u8]) -> u32 { let mut c = !0u32; for &b in d { c ^= b as u32; for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 } } } !c }
fn le64(b: &[u8], i: usize) -> u64 { u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) } fn le32(b: &[u8], i: usize) -> u32 { u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) }
/// A drive's GPT: its header and partition list, as read from sector 1 on.
pub struct Gpt { pub head: Vec<u8>, pub list: Vec<u8> }
impl Gpt {
    pub fn parse(b: &[u8]) -> Option<Gpt> { if b.len() < 34 * 512 || &b[512..520] != b"EFI PART" { return None } let h = b[512..512 + le32(b, 512 + 12) as usize].to_vec(); let (at, n, sz) = (le64(&h, 72) as usize, le32(&h, 80) as usize, le32(&h, 84) as usize); if sz != 128 || n == 0 || n > 1024 || b.len() < at * 512 + n * sz { return None } let list = b[at * 512..at * 512 + n * sz].to_vec(); (crc32(&list) == le32(&h, 88)).then_some(Gpt { head: h, list }) }
    fn used(&self) -> Vec<(u64, u64)> { let mut v: Vec<(u64, u64)> = self.list.chunks_exact(128).filter(|e| e[..16].iter().any(|&x| x != 0)).map(|e| (le64(e, 32), le64(e, 40))).collect(); v.sort(); v }
    /// The biggest stretch of space no partition uses: first sector and length, 1 MB aligned.
    pub fn free(&self) -> (u64, u64) { let (first, last) = (le64(&self.head, 40), le64(&self.head, 48)); let mut best = (0, 0); let mut at = first; for (a, z) in self.used().into_iter().chain([(last + 1, last + 1)]) { let s = (at + 2047) / 2048 * 2048; let e = a.min(last + 1) / 2048 * 2048; if e > s && e - s > best.1 { best = (s, e - s) } at = at.max(z + 1) } best }
    /// Put a partition in the first empty slot; returns its number (1 for the first slot).
    fn add(&mut self, kind: [u8; 16], id: [u8; 16], start: u64, len: u64, name: &str) -> Option<u32> { let i = self.list.chunks_exact(128).position(|e| e[..16].iter().all(|&x| x == 0))?; let e = &mut self.list[i * 128..i * 128 + 128]; e.fill(0); e[..16].copy_from_slice(&kind); e[16..32].copy_from_slice(&id); e[32..40].copy_from_slice(&start.to_le_bytes()); e[40..48].copy_from_slice(&(start + len - 1).to_le_bytes()); for (k, c) in name.encode_utf16().take(36).enumerate() { e[56 + k * 2..58 + k * 2].copy_from_slice(&c.to_le_bytes()) } Some(i as u32 + 1) }
    /// The two headers to write: the main one (sector 1) and the spare at the end, with their checksums.
    fn heads(&self) -> (Vec<u8>, Vec<u8>, u64, u64) { let mut a = self.head.clone(); a[88..92].copy_from_slice(&crc32(&self.list).to_le_bytes()); let (me, alt, last) = (le64(&a, 24), le64(&a, 32), le64(&a, 48)); let mut b = a.clone(); b[24..32].copy_from_slice(&alt.to_le_bytes()); b[32..40].copy_from_slice(&me.to_le_bytes()); b[72..80].copy_from_slice(&(last + 1).to_le_bytes());
        for h in [&mut a, &mut b] { h[16..20].fill(0); let c = crc32(h); h[16..20].copy_from_slice(&c.to_le_bytes()) } (a, b, le64(&self.head, 72), last + 1) }
}
fn read_gpt(dev: &str) -> Result<Gpt, String> { if !Path::new(&format!("/sys/block/{dev}")).exists() { return Err("that drive isn't there".into()) } if rd(format!("/sys/block/{dev}/queue/logical_block_size")) != "512" { return Err("this drive uses 4K sectors, which Wisp can't add to yet".into()) } let mut b = vec![0u8; 34 * 512]; std::fs::File::open(format!("/dev/{dev}")).and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?; Gpt::parse(&b).ok_or_else(|| "it doesn't use GPT, the layout Windows uses on newer PCs, so Wisp can't add to it safely".into()) }
/// The empty space Wisp could use on a drive, in bytes (0 if none, or not a GPT drive).
pub fn room(dev: &str) -> u64 { read_gpt(dev).map_or(0, |g| g.free().1 * 512) }
/// Tell the kernel about a new partition without re-reading the whole drive, which fails while Windows' partitions are known.
fn tell(dev: &str, no: u32, start: u64, len: u64) -> Result<(), String> { use std::os::fd::AsRawFd; #[repr(C)] struct P { start: i64, length: i64, pno: i32, devname: [u8; 64], volname: [u8; 64] } #[repr(C)] struct A { op: i32, flags: i32, datalen: i32, data: *mut P }
    let f = std::fs::File::open(format!("/dev/{dev}")).map_err(|e| e.to_string())?; let mut p = P { start: (start * 512) as i64, length: (len * 512) as i64, pno: no as i32, devname: [0; 64], volname: [0; 64] }; let mut a = A { op: 1, flags: 0, datalen: std::mem::size_of::<P>() as i32, data: &mut p };
    if unsafe { libc::ioctl(f.as_raw_fd(), 0x1269 as _, &mut a) } != 0 { let e = std::io::Error::last_os_error(); if e.raw_os_error() != Some(libc::EBUSY) { return Err(format!("the new partition couldn't be used: {e}")) } } Ok(()) }
pub const MIN_BESIDE: u64 = 20 << 30;
/// Put Wisp in a drive's biggest empty space: a FAT32 part for Wisp and documents, the rest for apps. Nothing else on the drive
/// is touched. Then add Wisp to the PC's start-up list, with Windows in Wisp's own start-up menu.
pub fn beside(dev: &str, say: &dyn Fn(String, f32)) -> Result<(), String> {
    // The drive Wisp is running from is fine too (its small partition is left alone), as long as it isn't already an installed Wisp.
    if files::away() || crate::host::inside() || Path::new("/run/own").exists() || Path::new("/run/disk").exists() { return Err("start Wisp from a USB stick, or its small partition, to do this".into()) }
    for m in ["vmd", "nvme", "ahci"] { let _ = sh("modprobe", &[m]); } for _ in 0..30 { if Path::new(&format!("/sys/block/{dev}")).exists() { break } std::thread::sleep(std::time::Duration::from_millis(100)) }
    if !crate::boot::uefi() { return Err("this PC was started the old way (BIOS), so Wisp can't add itself to its start-up list. Start the stick in UEFI mode".into()) } if full::running() { return Err("close the full browser first (Super+Q in it)".into()) }
    let mut g = read_gpt(dev)?; let (s, n) = g.free(); if n * 512 < MIN_BESIDE { return Err(format!("it needs at least {} GB of empty space, and the biggest is {:.0} GB. Shrink a partition in Windows' Disk Management first", MIN_BESIDE >> 30, n as f64 * 512.0 / 1e9)) }
    let a = ((n / 4).clamp(4 << 21, 64 << 21)) / 2048 * 2048; let b = (n - a) / 2048 * 2048; let mut r = [0u8; 32]; std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut r)).map_err(|e| e.to_string())?; let (mut ia, mut ib) = ([0u8; 16], [0u8; 16]); ia.copy_from_slice(&r[..16]); ib.copy_from_slice(&r[16..]); for i in [&mut ia, &mut ib] { i[7] = i[7] & 0x0f | 0x40; i[8] = i[8] & 0x3f | 0x80 }
    // An EFI system partition holds Wisp, so Windows leaves it alone and gives it no drive letter.
    let na = g.add(guid("C12A7328-F81F-11D2-BA4B-00A0C93EC93B"), ia, s, a, "Wisp").ok_or("its partition list is full")?; let nb = g.add(guid("0FC63DAF-8483-4772-8E79-3D69D8477DE4"), ib, s + a, b, "Wisp data").ok_or("its partition list is full")?;
    say("Adding Wisp's partitions…".into(), 0.0); let (h1, h2, at, at2) = g.heads(); { let mut f = std::fs::OpenOptions::new().write(true).open(format!("/dev/{dev}")).map_err(|e| e.to_string())?; let mut w = |o: u64, d: &[u8]| -> std::io::Result<()> { f.seek(SeekFrom::Start(o * 512))?; f.write_all(d) };
        let pad = |h: &[u8]| { let mut v = h.to_vec(); v.resize(512, 0); v }; w(at2, &g.list).and_then(|_| w(le64(&h2, 24), &pad(&h2))).and_then(|_| w(at, &g.list)).and_then(|_| w(1, &pad(&h1))).and_then(|_| f.sync_all()).map_err(|e| format!("the drive couldn't be written to: {e}"))?; }
    tell(dev, na, s, a)?; tell(dev, nb, s + a, b)?; let (p1, p2) = (nth(dev, na), nth(dev, nb)); for _ in 0..50 { if Path::new(&p1).exists() && Path::new(&p2).exists() { break } std::thread::sleep(std::time::Duration::from_millis(100)) }
    if !Path::new(&p1).exists() { return Err("the new partitions didn't appear. Restart from the stick and try again".into()) }
    say("Getting ready…".into(), 0.0); let _ = ram::save(); crate::settings::flush(true); let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); let _ = std::fs::write("/run/copying", ""); let r = fill(&p1, &p2, true, true, say); for m in ["/run/new/a", "/run/new/b"] { let _ = sh("umount", &[m]); } let _ = std::fs::remove_file("/run/copying"); r?;
    crate::boot::add("Wisp", na, s, a, ia, true, "\\EFI\\BOOT\\BOOTX64.EFI").map_err(|e| format!("Wisp is on the drive, but {e}. Pick it from the PC's boot menu instead"))
}
pub fn start(d: Drive) { { let mut s = STATE.lock().unwrap(); if s.busy { return } *s = State { busy: true, line: "Starting…".into(), done: 0.0 } } std::thread::spawn(move || { let r = run(&d, &|l, p| { { let mut s = STATE.lock().unwrap(); if s.line == l { return } s.line = l; s.done = p } ui::wake() }); *STATE.lock().unwrap() = State { busy: false, line: match r { Ok(()) => DONE.into(), Err(e) => format!("Couldn't copy Wisp: {e}. This stick is unchanged.") }, done: 0.0 }; ui::wake() }); }
const DONE: &str = "Copied and checked. Shut down, take the old stick out, and start from the new one.";
pub fn cli(a: &[String]) -> i32 {
    // `clone beside nvme0n1`: put Wisp in that built-in drive's empty space (Rescue a PC does the same, with more checks shown).
    if a.first().map(|s| s.as_str()) == Some("beside") { let Some(d) = a.get(1) else { println!("clone beside DRIVE, such as nvme0n1 or sda"); return 2 }; return match beside(d, &|l, _| { print!("\r{l}          "); let _ = std::io::stdout().flush(); }) { Ok(()) => { println!("\nDone. Shut down, take the stick out and switch on."); 0 } Err(e) => { eprintln!("\nWisp wasn't added: {e}."); 1 } } }
    let v = drives(); if v.is_empty() { println!("Plug in the USB stick you want Wisp on, then type clone again."); return 1 }
    let Some(d) = a.first().and_then(|n| v.iter().find(|d| d.dev == *n)) else { println!("Copies this Wisp and everything on it to another stick. Everything on that stick is erased.\n"); for d in &v { println!("  clone {}    {}", d.dev, d.label()) } return 0 };
    print!("Everything on {} will be erased. Type yes to go ahead: ", d.label()); let _ = std::io::stdout().flush(); let mut t = String::new(); let _ = std::io::stdin().read_line(&mut t); if t.trim() != "yes" { println!("Nothing was changed."); return 1 }
    match run(d, &|l, _| { print!("\r{l}          "); let _ = std::io::stdout().flush(); }) { Ok(()) => { println!("\n{DONE}"); 0 } Err(e) => { eprintln!("\nCouldn't copy Wisp: {e}."); 1 } }
}
#[cfg(test)]
mod tests { use super::*;
    fn old() -> [u8; 512] { let mut b = [7u8; 512]; b[510] = 0x55; b[511] = 0xaa; b[440..444].copy_from_slice(&0x5749_5350u32.to_le_bytes()); b }
    #[test] fn clone_divides_the_new_stick() { let (b, p) = first(&old(), 120_164_352, true, false).unwrap(); let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()); assert_eq!((b[0], b[446], b[450], n(454)), (7, 0x80, 0x0c, 2048)); let (s, l) = p.unwrap(); assert!(s >= 2048 + n(458) && s as u64 + l as u64 <= 120_164_352); assert_eq!((b[466], n(470), n(474)), (0x83, s, l)); assert_eq!(full::plan(&b, 120_164_352), Ok((s, l))) }
    #[test] fn clone_onto_a_pc() { let (b, p) = first(&old(), 1_000_215_216, true, true).unwrap(); let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap()); assert_eq!(n(458), 134_217_728); let (s, l) = p.unwrap(); assert!(s >= 2048 + n(458) && l > 800_000_000); assert_eq!((nth("nvme0n1", 1), nth("sda", 2)), ("/dev/nvme0n1p1".into(), "/dev/sda2".into())) }
    #[test] fn gpt_add_and_free() { let mut d = vec![0u8; 34 * 512]; d[512..520].copy_from_slice(b"EFI PART"); let h = &mut d[512..604]; h[8..12].copy_from_slice(&0x10000u32.to_le_bytes()); h[12..16].copy_from_slice(&92u32.to_le_bytes()); h[24..32].copy_from_slice(&1u64.to_le_bytes()); h[32..40].copy_from_slice(&999_999u64.to_le_bytes()); h[40..48].copy_from_slice(&34u64.to_le_bytes()); h[48..56].copy_from_slice(&999_966u64.to_le_bytes()); h[72..80].copy_from_slice(&2u64.to_le_bytes()); h[80..84].copy_from_slice(&128u32.to_le_bytes()); h[84..88].copy_from_slice(&128u32.to_le_bytes());
        let c = crc32(&d[1024..1024 + 128 * 128]); d[512 + 88..512 + 92].copy_from_slice(&c.to_le_bytes()); let mut g = Gpt::parse(&d).unwrap(); assert_eq!(g.free(), (2048, 997_376)); g.add(guid("C12A7328-F81F-11D2-BA4B-00A0C93EC93B"), [1; 16], 2048, 100_000 / 2048 * 2048, "Wisp").unwrap(); let f = g.free(); assert!(f.0 >= 2048 + 98_304 && f.0 % 2048 == 0); let (a, b, at, at2) = g.heads(); assert_eq!((at, at2), (2, 999_967)); assert_eq!(le64(&b, 24), 999_999); assert_eq!(le64(&b, 72), 999_967); let mut x = a.clone(); x[16..20].fill(0); assert_eq!(crc32(&x), le32(&a, 16));
        assert_eq!(guid("C12A7328-F81F-11D2-BA4B-00A0C93EC93B")[..4], [0x28, 0x73, 0x2a, 0xc1]); assert_eq!(crc32(b"123456789"), 0xCBF4_3926) }
    #[test] fn clone_small_and_wrong() { assert!(first(&old(), 1_000_000, true, false).is_err()); let (_, p) = first(&old(), 2_097_152, true, false).unwrap(); assert!(p.is_none()); assert!(first(&[0; 512], 120_164_352, true, false).is_err()) }
}
