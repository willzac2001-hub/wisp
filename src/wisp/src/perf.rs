//! "Performance": live graphs of what the PC is doing, and a speed test that gives the same jobs to every PC.
use crate::gfx::*; use crate::ui::*;
use std::collections::{HashMap, VecDeque}; use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, Arc, Mutex}; use std::time::{Duration, Instant};

/// Time spent drawing the last picture and copying it to the screen, in microseconds.
pub static DRAW_US: AtomicU32 = AtomicU32::new(0); pub static SHOW_US: AtomicU32 = AtomicU32::new(0);
fn read(p: &str) -> String { std::fs::read_to_string(p).unwrap_or_default() }
fn word(s: &str, i: usize) -> u64 { s.split_whitespace().nth(i).and_then(|v| v.parse().ok()).unwrap_or(0) }
pub fn boot_secs() -> Option<f32> { read("/tmp/boot-time").trim().parse().ok() }
/// Called once when the first picture is on screen.
pub fn note_boot() { if !std::path::Path::new("/tmp/boot-time").exists() { let _ = std::fs::write("/tmp/boot-time", read("/proc/uptime").split(' ').next().unwrap_or("")); } }
/// What "in use" is made of, in MB: (programs, the copy of the stick kept in memory, cache Linux gives back when asked).
/// The copy is what the RAM disk at /ram holds (memory mode); it isn't a program, so it never shows in the list of programs.
pub fn mem_split() -> (u64, u64, u64) { let t = read("/proc/meminfo"); let g = |k: &str| t.lines().find(|l| l.starts_with(k)).map_or(0, |l| word(l, 1)) / 1024; let used = g("MemTotal:").saturating_sub(g("MemAvailable:"));
    let copy = { let mut s: libc::statvfs = unsafe { std::mem::zeroed() }; let c = std::ffi::CString::new("/ram").unwrap(); if std::fs::read_to_string("/proc/mounts").map_or(false, |m| m.lines().any(|l| l.split(' ').nth(1) == Some("/ram"))) && unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0 { (s.f_blocks - s.f_bfree) as u64 * s.f_frsize as u64 >> 20 } else { 0 } };
    (used.saturating_sub(copy), copy.min(used), (g("Cached:") + g("Buffers:") + g("SReclaimable:")).saturating_sub(g("Shmem:"))) }
fn mem() -> (u64, u64) { let t = read("/proc/meminfo"); let g = |k: &str| t.lines().find(|l| l.starts_with(k)).map_or(0, |l| word(l, 1)) / 1024; (g("MemTotal:").saturating_sub(g("MemAvailable:")), g("MemTotal:")) }
fn cpu() -> (u64, u64) { let t = read("/proc/stat"); let l = t.lines().next().unwrap_or(""); let v: Vec<u64> = l.split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect(); let all: u64 = v.iter().sum(); (all - v.get(3).unwrap_or(&0) - v.get(4).unwrap_or(&0), all) }
fn net() -> (u64, u64) { read("/proc/net/dev").lines().skip(2).filter_map(|l| l.split_once(':')).filter(|(n, _)| n.trim() != "lo").fold((0, 0), |a, (_, r)| (a.0 + word(r, 0), a.1 + word(r, 8))) }
fn disk() -> (u64, u64) { let us = read("/run/stick"); let us = us.trim(); read("/proc/diskstats").lines().filter(|l| { let n = l.split_whitespace().nth(2).unwrap_or(""); if us.is_empty() { !n.starts_with("loop") && !n.starts_with("ram") && !n.ends_with(|c: char| c.is_ascii_digit()) } else { n == us } }).fold((0, 0), |a, l| (a.0 + word(l, 5) * 512, a.1 + word(l, 9) * 512)) }
fn temp() -> Option<f32> {
    let mut best: Option<f32> = None; let mut t = |p: std::path::PathBuf| if let Ok(v) = std::fs::read_to_string(p).unwrap_or_default().trim().parse::<f32>() { let v = v / 1000.0; if (5.0..130.0).contains(&v) && best.map_or(true, |b| v > b) { best = Some(v) } };
    for e in std::fs::read_dir("/sys/class/hwmon").into_iter().flatten().flatten() { let n = std::fs::read_to_string(e.path().join("name")).unwrap_or_default(); if matches!(n.trim(), "coretemp" | "k10temp") { t(e.path().join("temp1_input")) } }
    if best.is_none() { let mut t = |p: std::path::PathBuf| if let Ok(v) = std::fs::read_to_string(p).unwrap_or_default().trim().parse::<f32>() { let v = v / 1000.0; if (5.0..130.0).contains(&v) && best.map_or(true, |b| v > b) { best = Some(v) } }; for e in std::fs::read_dir("/sys/class/thermal").into_iter().flatten().flatten() { t(e.path().join("temp")) } } best
}
fn ghz() -> Option<f32> { let k: f32 = read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq").trim().parse().ok()?; Some(k / 1e6) }
/// The graphics card as it is right now. Each driver shows different things, so anything may be missing.
#[derive(Default, Clone)]
pub struct Gpu { pub name: String, pub driver: String, pub busy: Option<f32>, pub temp: Option<f32>, pub mhz: Option<u32>, pub watts: Option<f32>, pub vram: Option<(u64, u64)>, pub fan: Option<u32>, rc6: Option<u64> }
pub fn gpu_name(v: &str, d: &str) -> String {
    let known = match (v, d) { ("0x10de", "0x2882") | ("0x10de", "0x2808") => "NVIDIA GeForce RTX 4060", ("0x10de", "0x2803") | ("0x10de", "0x2805") => "NVIDIA GeForce RTX 4060 Ti", ("0x10de", "0x2786") => "NVIDIA GeForce RTX 4070", ("0x10de", "0x2504") | ("0x10de", "0x2503") => "NVIDIA GeForce RTX 3060", ("0x10de", "0x2487") => "NVIDIA GeForce RTX 3060 Ti", ("0x10de", "0x1f08") | ("0x10de", "0x1f03") => "NVIDIA GeForce RTX 2060", ("0x8086", "0x9a49") | ("0x8086", "0xa7a0") | ("0x8086", "0x46a6") => "Intel Iris Xe", _ => "" };
    if !known.is_empty() { return known.into() } format!("{} graphics", match v { "0x10de" => "NVIDIA", "0x1002" => "AMD", "0x8086" => "Intel", "0x1af4" | "0x1234" | "0x15ad" => "Virtual", _ => "Other" }) }
/// The main graphics card: the one the screen started on, else the first.
fn gpu_dev() -> Option<std::path::PathBuf> { let mut v: Vec<_> = std::fs::read_dir("/sys/bus/pci/devices").ok()?.flatten().map(|e| e.path()).filter(|d| read(&d.join("class").to_string_lossy()).starts_with("0x03")).collect(); v.sort_by_key(|d| read(&d.join("boot_vga").to_string_lossy()).trim() != "1"); v.into_iter().next() }
pub fn gpu(prev: Option<&Gpu>, dt: f32) -> Option<Gpu> {
    let d = gpu_dev()?; let f = |n: &str| read(&d.join(n).to_string_lossy()).trim().to_string(); let num = |n: &str| f(n).parse::<u64>().ok();
    let mut g = Gpu { name: gpu_name(&f("vendor"), &f("device")), driver: std::fs::read_link(d.join("driver")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_default(), ..Default::default() };
    if let Some(h) = std::fs::read_dir(d.join("hwmon")).ok().and_then(|mut r| r.next()).and_then(|e| e.ok()).map(|e| e.path()) { let h = |n: &str| read(&h.join(n).to_string_lossy()).trim().parse::<f64>().ok(); g.temp = h("temp1_input").map(|v| (v / 1000.0) as f32); g.watts = h("power1_average").or(h("power1_input")).map(|v| (v / 1e6) as f32).filter(|w| *w > 0.0); g.fan = h("fan1_input").map(|v| v as u32) }
    // how busy: AMD says it; Intel says how long it slept (rc6), so busy is the rest; NVIDIA's open driver doesn't say
    g.busy = num("gpu_busy_percent").map(|v| v as f32 / 100.0);
    let card = std::fs::read_dir(d.join("drm")).ok().and_then(|r| r.flatten().map(|e| e.path()).find(|p| p.file_name().map_or(false, |n| n.to_string_lossy().starts_with("card"))));
    if let Some(c) = &card { let r = |n: &str| read(&c.join(n).to_string_lossy()).trim().parse::<u64>().ok(); g.rc6 = r("gt/gt0/rc6_residency_ms").or(r("power/rc6_residency_ms")); if g.busy.is_none() { if let (Some(a), Some(b)) = (prev.and_then(|p| p.rc6), g.rc6) { if dt > 0.0 { g.busy = Some((1.0 - b.saturating_sub(a) as f32 / (dt * 1000.0)).clamp(0.0, 1.0)) } } } g.mhz = r("gt_act_freq_mhz").or(r("gt_cur_freq_mhz")).map(|v| v as u32).filter(|v| *v > 0) }
    if g.mhz.is_none() { g.mhz = f("pp_dpm_sclk").lines().find(|l| l.ends_with('*')).and_then(|l| l.split_whitespace().nth(1)).and_then(|m| m.trim_end_matches("Mhz").trim_end_matches("MHz").parse().ok()) }
    if let (Some(u), Some(t)) = (num("mem_info_vram_used"), num("mem_info_vram_total")) { if t > 0 { g.vram = Some((u >> 20, t >> 20)) } }
    Some(g) }
pub fn gpu_line() -> String { match gpu(None, 0.0) { None => "none found".into(), Some(g) if g.driver.is_empty() => format!("{} – no driver running, the processor draws the screen", g.name), Some(g) => format!("{} – driver {}", g.name, g.driver) } }
pub fn cpu_name() -> String { read("/proc/cpuinfo").lines().find(|l| l.starts_with("model name")).and_then(|l| l.split_once(':')).map_or("Unknown processor".into(), |x| x.1.replace("(R)", "").replace("(TM)", "").replace(" CPU", "").split_whitespace().collect::<Vec<_>>().join(" ")) }
pub fn pc_name() -> String { let g = |n: &str| read(&format!("/sys/class/dmi/id/{n}")).trim().to_string(); let (v, p) = (g("sys_vendor"), g("product_name")); let t = if p.starts_with(&v) { p } else { format!("{v} {p}") }; let t = t.trim().to_string(); if t.is_empty() { "This PC".into() } else { t } }
pub fn cores() -> usize { std::thread::available_parallelism().map_or(1, |n| n.get()) }
fn rate(b: f32) -> String { if b < 1024.0 { "0 KB/s".into() } else if b < 1048576.0 { format!("{:.0} KB/s", b / 1024.0) } else { format!("{:.1} MB/s", b / 1048576.0) } }

// ------------------------------------------------------------ speed test
pub struct Test { key: &'static str, name: &'static str, unit: &'static str, /** result on the machine Wisp was built on, which scores 1000 */ base: f64 }
pub const TESTS: [Test; 9] = [
    Test { key: "cpu1", name: "Processor, one core", unit: "M numbers sorted/s", base: 77.0 }, Test { key: "cpun", name: "Processor, all cores", unit: "M numbers sorted/s", base: 154.0 }, Test { key: "mem", name: "Memory copying", unit: "GB/s", base: 9.3 },
    Test { key: "draw", name: "Drawing", unit: "pictures/s", base: 1715.0 }, Test { key: "doc", name: "Word documents", unit: "pages laid out/s", base: 6600.0 }, Test { key: "web", name: "Web pages", unit: "K elements/s", base: 167.0 },
    Test { key: "write", name: "Saving to storage", unit: "MB/s", base: 0.0 }, Test { key: "read", name: "Reading storage", unit: "MB/s", base: 0.0 },
    Test { key: "gpu", name: "Graphics chip, 3D", unit: "pictures/s", base: 0.0 } ];
/// What the graphics chip calls itself, once the test has met it.
pub static CHIP: Mutex<String> = Mutex::new(String::new());
fn chip(n: &str) -> String { n.split(" (").next().unwrap_or(n).replace("(R)", "").replace("(TM)", "").replace("Mesa ", "").trim().to_string() }
pub type Results = HashMap<&'static str, f64>;
/// Keep doing a job for about `ms`, then report how much got done per second.
fn per_sec(ms: u64, mut job: impl FnMut() -> f64) -> f64 { job(); let t = Instant::now(); let mut n = 0.0; loop { n += job(); let e = t.elapsed(); if e >= Duration::from_millis(ms) { return n / e.as_secs_f64() } } }
fn sort_job(seed: &mut u32, v: &mut Vec<u32>) -> f64 { for x in v.iter_mut() { *seed ^= *seed << 13; *seed ^= *seed >> 17; *seed ^= *seed << 5; *x = *seed } v.sort_unstable(); std::hint::black_box(&v); v.len() as f64 / 1e6 }
pub fn run(key: &str) -> Result<f64, String> { Ok(match key {
    "cpu1" => { let (mut s, mut v) = (12345, vec![0u32; 1 << 16]); per_sec(1000, || sort_job(&mut s, &mut v)) }
    "cpun" => { let h: Vec<_> = (0..cores()).map(|i| std::thread::spawn(move || { let (mut s, mut v) = (999 + i as u32 * 77, vec![0u32; 1 << 16]); per_sec(1000, || sort_job(&mut s, &mut v)) })).collect(); h.into_iter().map(|h| h.join().unwrap_or(0.0)).sum() }
    "mem" => { let n = if mem().1 < 700 { 8 << 20 } else { 32 << 20 }; let a = vec![7u8; n]; let mut b = vec![1u8; n]; per_sec(800, || { b.copy_from_slice(std::hint::black_box(&a)); std::hint::black_box(&b); n as f64 / 1e9 }) }
    "draw" => { let mut c = Canvas::new(1280, 720); let mut i = 0; per_sec(1000, || { i += 1; scene(&mut c, Rect::new(0, 0, 1280, 720), i, 1.0); 1.0 }) }
    "doc" => crate::writer::bench(1000), "web" => { let h: String = (0..1200).map(|i| format!("<div class=r><h3>Heading {i}</h3><p>Some <b>bold</b> and <a href=#>linked</a> text that is long enough to wrap onto another line on a normal page width, which is the slow part of laying things out.</p></div>")).collect(); let h = format!("<!doctype html><style>.r{{display:flex;gap:8px;padding:4px}}.r h3{{width:120px}}.r:nth-child(odd){{background:#eee}} a{{color:#05a}} p{{flex:1;margin:0}}</style>{h}"); use crate::web::*; let (im, vals) = (HashMap::new(), HashMap::new()); per_sec(1000, || { let d = dom::Dom::parse(&h, false); let mut s = css::Sheet::default(); s.add(css::DEFAULT, 1200.0, 800.0, true); s.add(&d.text(d.find("style").unwrap()), 1200.0, 800.0, false); let (p, r) = layout::Page::new(&d, &s, 1200.0, 800.0, &im, &vals); std::hint::black_box(paint::paint(&p, r).len()); d.n.iter().filter(|n| n.elem()).count() as f64 / 1e3 }) }
    "write" | "read" => { use std::io::{Read, Write}; use std::os::fd::AsRawFd; let p = crate::files::home().join("system/speed-test.tmp"); let _ = std::fs::create_dir_all(p.parent().unwrap()); let n = 16 << 20; let e = |e: std::io::Error| e.to_string();
        let w = (|| { let mut b = vec![0u8; n]; let mut s = 4242u32; for x in b.chunks_mut(4) { s ^= s << 13; s ^= s >> 17; s ^= s << 5; x.copy_from_slice(&s.to_le_bytes()) } let t = Instant::now(); let mut f = std::fs::File::create(&p)?; f.write_all(&b)?; f.sync_all()?; Ok(t.elapsed()) })(); let w: Duration = match w { Ok(w) => w, Err(x) => { let _ = std::fs::remove_file(&p); return Err(e(x)) } };
        let r = if key == "read" { (|| { let mut f = std::fs::File::open(&p)?; unsafe { libc::posix_fadvise(f.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED); } let t = Instant::now(); let mut b = vec![0u8; 1 << 20]; while f.read(&mut b)? > 0 {} Ok(t.elapsed()) })().map_err(e) } else { Ok(w) }; let _ = std::fs::remove_file(&p); n as f64 / 1e6 / r?.as_secs_f64() }
    // Drawn out of sight, with the drivers that come with the full browser.
    "gpu" => { if crate::full::version().is_none() { return Err("needs the full browser installed, because the graphics drivers come with it".into()) } if !crate::nap::want_driver() { return Err("Wisp has no graphics driver for this PC".into()) } crate::full::script(&["gputest"]); let t = read("/run/gputest"); let l = t.lines().last().unwrap_or("").to_string(); if let Some(r) = l.strip_prefix("ok ") { let (v, n) = r.split_once(' ').unwrap_or((r, "")); *CHIP.lock().unwrap() = chip(n); v.parse().map_err(|_| "no result".to_string())? } else { return Err(if l.starts_with("soft") { "this PC's graphics chip can't do 3D in Wisp".into() } else { l.strip_prefix("no ").unwrap_or("it stopped before the end").to_string() }) } }
    _ => return Err("no such test".into()) }) }
/// 1000 means "as fast as the machine Wisp was built on". The stick and screen are left out so PCs compare fairly.
pub fn score(r: &Results) -> u32 { let v: Vec<f64> = TESTS.iter().filter(|t| t.base > 0.0).filter_map(|t| r.get(t.key).map(|x| (x / t.base).max(1e-6).ln())).collect(); if v.is_empty() { 0 } else { ((v.iter().sum::<f64>() / v.len() as f64).exp() * 1000.0).round() as u32 } }
fn num(v: f64) -> String { if v >= 100.0 { format!("{v:.0}") } else if v >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") } }
fn log_file() -> std::path::PathBuf { crate::files::places()[0].path.join("Wisp speed tests.csv") }
pub fn save(r: &Results, boot: Option<f32>) -> Result<(), String> {
    let p = log_file(); let mut t = std::fs::read_to_string(&p).unwrap_or_default(); let q = |s: String| format!("\"{}\"", s.replace('"', "'"));
    let head = format!("Date,PC,Processor,Cores,Memory MB,Score,Start-up seconds,Screen frames/s,{}\r\n", TESTS.iter().map(|t| format!("{} ({})", t.name.replace(',', ""), t.unit)).collect::<Vec<_>>().join(",")) ; if t.is_empty() { t = head } else if let Some((h, rest)) = t.split_once("\r\n") { if h != head.trim_end() && head.starts_with(h) { t = format!("{head}{rest}") } } if !t.ends_with('\n') { t.push_str("\r\n") }
    let d = crate::clock::stamp(crate::clock::now()).replace(',', ""); t += &format!("{d},{},{},{},{},{},{},{},{}\r\n", q(pc_name()), q(cpu_name()), cores(), mem().1, score(r), boot.map_or(String::new(), |b| format!("{b:.1}")), r.get("screen").map_or(String::new(), |v| num(*v)), TESTS.iter().map(|t| r.get(t.key).map_or(String::new(), |v| num(*v))).collect::<Vec<_>>().join(",")); crate::files::write_safe(&p, t.as_bytes())
}
/// Past runs, newest first: date, PC, score.
fn history() -> Vec<(String, String, u32)> { let mut v: Vec<_> = std::fs::read_to_string(log_file()).unwrap_or_default().lines().skip(1).filter_map(|l| { let f = cells(l); Some((f.first()?.clone(), f.get(1)?.clone(), f.get(5)?.parse().ok()?)) }).collect(); v.reverse(); v }
fn cells(l: &str) -> Vec<String> { let mut o = vec![String::new()]; let mut q = false; for c in l.chars() { match c { '"' => q = !q, ',' if !q => o.push(String::new()), c => o.last_mut().unwrap().push(c) } } o }
/// A busy made-up picture: boxes and text, different every time.
fn scene(c: &mut Canvas, a: Rect, i: i32, k: f32) {
    c.fill(a, col::bg()); for n in 0..24 { let x = a.x + (n * 97 + i * (3 + n % 5)) % a.w.max(1); let y = a.y + (n * 61 + i * (1 + n % 3)) % a.h.max(1); c.round(Rect::new(x - 40, y - 20, 150, 70), 10, col::THEMES[(n % 6) as usize].acc) }
    let f = Font::new(SANS, 14.0 * k); for n in 0..20 { c.text(a.x as f32 + 20.0, a.y as f32 + (30 + n * 34) as f32, "The quick brown fox jumps over the lazy dog while the screen is redrawn again and again 0123456789", f, col::ink()); }
}
pub fn info() -> String { let m = mem(); let mut o = format!("PC          {}\nProcessor   {} ({} cores)\nGraphics    {}\nMemory      {} of {} MB in use (programs {}, copy of the stick {}; cache {} more)\n", pc_name(), cpu_name(), cores(), gpu_line(), m.0, m.1, mem_split().0, mem_split().1, mem_split().2); if let Some(t) = temp() { o += &format!("Temperature {t:.0} C\n") } if let Some((b, plug)) = crate::power::battery().or_else(crate::power::read_battery) { o += &format!("Battery     {b}%{}\n", if plug { ", plugged in" } else { "" }) } if let Some(b) = boot_secs() { o += &format!("Start-up    {b:.1} s from kernel to desktop\n") } let u = word(&read("/proc/uptime").replace('.', " "), 0); o + &format!("Running for {}h {}m\nWisp        {}\n", u / 3600, u / 60 % 60, env!("CARGO_PKG_VERSION")) }
/// `bench` on the command line.
pub fn cli(only: &[String]) -> i32 { let mut r = Results::new(); let all = only.is_empty(); if !all && !only.iter().any(|o| TESTS.iter().any(|t| t.key == o)) { eprintln!("Tests: {}", TESTS.iter().map(|t| t.key).collect::<Vec<_>>().join(" ")); return 2 } if all { println!("{}\n{}, {} cores\n", pc_name(), cpu_name(), cores()) }
    for t in TESTS.iter().filter(|t| all || only.iter().any(|o| o == t.key)) { use std::io::Write; print!("{:<24}", t.name); let _ = std::io::stdout().flush(); match run(t.key) { Ok(v) => { println!("{:>9} {}", num(v), t.unit); r.insert(t.key, v); } Err(e) => println!("  skipped: {e}") } }
    if all { println!("\nScore {}   (1000 = the machine Wisp was built on)", score(&r)); match save(&r, boot_secs()) { Ok(()) => println!("Added to Documents/Wisp speed tests.csv"), Err(e) => println!("Couldn't save: {e}") } } 0 }

// ------------------------------------------------------------ the window
#[derive(Clone, Copy, PartialEq)] enum Act { Tab(u8), Run, Open, Stress(u8), StopStress, OpenStress }
#[derive(Default)] struct Job { now: Option<usize>, got: Results, err: Vec<String>, done: bool }
pub struct Perf { hits: Hits<Act>, tab: u8, last: Option<Instant>, c0: (u64, u64), n0: (u64, u64), d0: (u64, u64), g: [VecDeque<f32>; 5], gpu: Option<Gpu>, net: (f32, f32), disk: (f32, f32), temp: Option<f32>, ghz: Option<f32>, pt: HashMap<i32, u64>, procs: Vec<(String, f32, u64)>, job: Arc<Mutex<Job>>, stop: Arc<AtomicBool>, running: bool, frames: Option<(Instant, u32)>, res: Option<Results>, hist: Vec<(String, String, u32)>, msg: String, pc: crate::system::Page, stress: Arc<Mutex<Stress>> }
/// Which tab to show next, for a window that may already be open.
pub static GO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);
impl Perf {
    pub fn new(tab: u8) -> Perf { let mut p = Perf { hits: Hits::default(), tab, last: None, c0: cpu(), n0: net(), d0: disk(), g: Default::default(), gpu: None, net: (0., 0.), disk: (0., 0.), temp: None, ghz: None, pt: HashMap::new(), procs: vec![], job: Default::default(), stop: Default::default(), running: false, frames: None, res: None, hist: history(), msg: String::new(), pc: Default::default(), stress: STRESS.clone() }; p.sample(); p }
    fn sample(&mut self) -> bool {
        let dt = match self.last { Some(t) if t.elapsed().as_millis() < 900 => return false, Some(t) => t.elapsed().as_secs_f32(), None => 0.0 }; self.last = Some(Instant::now());
        let (c, n, d) = (cpu(), net(), disk()); let tot = c.1.saturating_sub(self.c0.1); let per = |a: u64, b: u64| if dt > 0.0 { a.saturating_sub(b) as f32 / dt } else { 0.0 };
        if dt > 0.0 { let m = mem(); self.net = (per(n.0, self.n0.0), per(n.1, self.n0.1)); self.disk = (per(d.0, self.d0.0), per(d.1, self.d0.1)); let v = [if tot > 0 { c.0.saturating_sub(self.c0.0) as f32 / tot as f32 } else { 0.0 }, m.0 as f32 / m.1.max(1) as f32, self.net.0 + self.net.1, self.disk.0 + self.disk.1]; for (q, v) in self.g.iter_mut().zip(v) { q.push_back(v); if q.len() > 60 { q.pop_front(); } } }
        (self.c0, self.n0, self.d0) = (c, n, d); self.temp = temp(); self.ghz = ghz(); self.gpu = gpu(self.gpu.as_ref(), dt); if dt > 0.0 { let b = self.gpu.as_ref().and_then(|g| g.busy).unwrap_or(0.0); let q = &mut self.g[4]; q.push_back(b); if q.len() > 60 { q.pop_front(); } }
        // busiest programs; kernel helpers have no memory of their own and are left out
        let mut pt = HashMap::new(); let mut ps = vec![]; for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() { let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<i32>().ok()) else { continue }; let t = read(&format!("/proc/{pid}/stat")); let Some((a, b)) = t.rsplit_once(')') else { continue }; let (u, rss) = (word(b, 11) + word(b, 12), word(b, 21) * 4 / 1024); pt.insert(pid, u); if word(b, 21) == 0 { continue } let n = a.split_once('(').map_or("", |x| x.1).to_string(); let was = self.pt.get(&pid).copied().unwrap_or(u); ps.push((n, if tot > 0 { (u - was.min(u)) as f32 / tot as f32 } else { 0.0 }, rss)) }
        self.pt = pt; ps.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.2.cmp(&a.2))); ps.truncate(6); self.procs = ps; true
    }
    fn start(&mut self) { if self.running { return } self.running = true; self.res = None; self.msg.clear(); self.job = Default::default(); self.stop = Default::default(); let (j, st) = (self.job.clone(), self.stop.clone());
        let r = std::thread::Builder::new().stack_size(32 << 20).spawn(move || { struct Fast; impl Drop for Fast { fn drop(&mut self) { crate::power::test(false) } } let _fast = Fast; crate::power::test(true); for (i, t) in TESTS.iter().enumerate() { if st.load(Relaxed) { return } j.lock().unwrap().now = Some(i); wake(); let r = std::panic::catch_unwind(|| run(t.key)).unwrap_or(Err("failed".into())); let mut j = j.lock().unwrap(); match r { Ok(v) => { j.got.insert(t.key, v); } Err(e) => j.err.push(format!("{}: {e}", t.name)) } } let mut j = j.lock().unwrap(); j.now = None; j.done = true; drop(j); wake() }); if r.is_err() { self.running = false; self.msg = "The test couldn't start: not enough memory.".into() } }
    fn finish(&mut self, fps: f64) { let mut j = self.job.lock().unwrap(); let mut r = std::mem::take(&mut j.got); r.insert("screen", fps); self.msg = j.err.join(". "); drop(j); if let Err(e) = save(&r, boot_secs()) { self.msg += &format!(" Result not saved: {e}") } self.res = Some(r); self.running = false; self.hist = history() }
    fn graph(&self, c: &mut Canvas, r: Rect, i: usize, title: &str, val: &str, sub: &str) {
        c.round(r, s(10), col::panel()); c.text(r.x as f32 + sf(14.0), r.y as f32 + sf(24.0), title, ui(13.0), col::soft()); let f = ui(20.0).b(); c.text(r.x as f32 + sf(14.0), r.y as f32 + sf(50.0), val, f, col::ink()); let w = width(val, f); c.text_fit(r.x as f32 + sf(24.0) + w, r.y as f32 + sf(49.0), sub, ui(12.5), col::soft(), r.w as f32 - w - sf(36.0));
        let g = Rect::new(r.x + s(14), r.y + s(62), r.w - s(28), r.h - s(76)); if g.h < s(16) { return } c.fill(Rect::new(g.x, g.y + g.h, g.w, 1), col::line()); c.fill(Rect::new(g.x, g.y, g.w, 1), col::line()); let d = &self.g[i]; let top = if i < 2 || i == 4 { 1.0 } else { d.iter().copied().fold(102400.0, f32::max) * 1.1 };
        let p = |n: usize| (g.x as f32 + g.w as f32 * (59 - (d.len() - 1 - n)) as f32 / 59.0, (g.y + g.h) as f32 - g.h as f32 * (d[n] / top).min(1.0));
        for n in 1..d.len() { let (a, b) = (p(n - 1), p(n)); for x in a.0 as i32..b.0 as i32 { let y = a.1 + (b.1 - a.1) * (x as f32 - a.0) / (b.0 - a.0); c.fill(Rect::new(x, y as i32, 1, g.y + g.h - y as i32), 0x30000000 | col::acc() & 0xffffff) } } for n in 1..d.len() { let (a, b) = (p(n - 1), p(n)); c.line(a.0, a.1, b.0, b.1, sf(1.8), col::acc()) }
    }
}
impl Drop for Perf { fn drop(&mut self) { self.stop.store(true, Relaxed) } }
impl Perf {
    fn draw_stress(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        let st = self.stress.lock().unwrap(); let (left, mut y, w) = (a.x, a.y, a.w); let f = ui(13.0);
        if st.running {
            let bar = Rect::new(left, y + s(12), (w - s(140)).max(s(100)), s(10)); c.round(bar, s(5), col::line()); c.round(Rect::new(bar.x, bar.y, (bar.w as u32 * st.pct.min(100) / 100) as i32, bar.h), s(5), col::acc());
            let b = Rect::new(bar.x + bar.w + s(16), y, s(110), s(36)); button(c, cx, b, "Stop", false); self.hits.add(b, Act::StopStress);
            let mins = st.started.map_or(0, |t| t.elapsed().as_secs()); c.text_fit(left as f32, (y + s(46)) as f32, &format!("{}%   {}   ({}:{:02} so far. Leave the PC alone, plugged in if you can.)", st.pct, st.step, mins / 60, mins % 60), f, col::soft(), w as f32); y += s(66);
        } else {
            let b = Rect::new(left, y, s(170), s(38)); button(c, cx, b, "Quick test", true); self.hits.add(b, Act::Stress(0)); let b2 = Rect::new(left + s(182), y, s(170), s(38)); button(c, cx, b2, "Full test", false); self.hits.add(b2, Act::Stress(1));
            c.text_fit((b2.x + b2.w + s(16)) as f32, mid(b, f), "Quick takes about 2 minutes, full about 7.", f, col::soft(), (w - b2.x + left - b2.w - s(16)).max(0) as f32); y += s(66);
            for l in ["Works the processor, memory and graphics chip as hard as they go, then all of them together", "to see whether the PC slows down as it heats up. Results are saved to Documents as a report."] { c.text_fit(left as f32, y as f32, l, f, col::soft(), w as f32); y += s(20) }
            if let Some(p) = &st.saved { y += s(6); let n = p.file_name().and_then(|n| n.to_str()).unwrap_or(""); let b = Rect::new(left, y, s(150), s(32)); button(c, cx, b, "Open the report", false); self.hits.add(b, Act::OpenStress); c.text_fit((b.x + b.w + s(12)) as f32, mid(b, f), &format!("Saved as Documents/{n}"), f, col::soft(), (w - b.w - s(12)) as f32); y += s(44) }
            if !st.err.is_empty() { c.text_fit(left as f32, (y + s(4)) as f32, &st.err, f, col::bad(), w as f32); y += s(26) }
            y += s(6);
        }
        // results on the left, the running notes on the right (or below on a narrow window)
        let wide = w > s(820); let lw = if wide { w * 11 / 20 } else { w }; let rh = s(27); let mut yy = y;
        for (i, (name, v, unit)) in st.rows.iter().enumerate() { if yy + rh > a.y + a.h { break } let r = Rect::new(left, yy, lw, rh); let sub = name.starts_with(' '); if !sub && i % 2 == 0 { c.round(r, s(5), col::panel()) } let ff = if name.starts_with("Processor score") || name.starts_with("Graphics score") { f.b() } else { f };
            c.text_fit(r.x as f32 + sf(if sub { 24.0 } else { 10.0 }), mid(r, ff), name.trim(), ff, if sub { col::soft() } else { col::ink() }, (lw * 13 / 20) as f32); let e = c.text((r.x + lw * 13 / 20) as f32, mid(r, ff), v, ff.b(), col::ink()); c.text(e + sf(6.0), mid(r, ui(12.0)), unit, ui(12.0), col::soft()); yy += rh }
        let (lx, mut ly, lww) = if wide { (left + lw + s(24), y, w - lw - s(24)) } else { (left, yy + s(12), w) }; let fm = Font::new(MONO, 12.0 * crate::ui::sf(1.0)); let lh = s(18); let room = ((a.y + a.h - ly) / lh).max(0) as usize;
        for l in st.log.iter().skip(st.log.len().saturating_sub(room)) { c.text_fit(lx as f32, (ly + lh - s(4)) as f32, l, fm, col::soft(), lww as f32); ly += lh }
    }
}

// ------------------------------------------------------------ stress test: src/gpu/bench.c, run inside the full browser's pack by `full bench`
/// While it runs, the PC stays at full speed and doesn't go to sleep.
pub static STRESSING: AtomicBool = AtomicBool::new(false);
#[derive(Default)] pub struct Stress { pub running: bool, pub pct: u32, pub step: String, pub rows: Vec<(String, String, String)>, pub log: Vec<String>, pub saved: Option<std::path::PathBuf>, pub err: String, pid: i32, stopped: bool, started: Option<Instant> }
static STRESS: std::sync::LazyLock<Arc<Mutex<Stress>>> = std::sync::LazyLock::new(Default::default);
fn stress_start(mode: u8) { { let mut s = STRESS.lock().unwrap(); if s.running { return } *s = Stress { running: true, started: Some(Instant::now()), step: "Starting…".into(), ..Default::default() }; } STRESSING.store(true, Relaxed);
    std::thread::spawn(move || { crate::power::test(true); let r = stress_run(if mode == 0 { "quick" } else { "full" }, None, |_| wake()); crate::power::test(false); STRESSING.store(false, Relaxed); let mut s = STRESS.lock().unwrap(); s.running = false; match r { Ok(p) => s.saved = Some(p), Err(e) => s.err = if s.stopped { "Stopped.".into() } else { e } } drop(s); wake() }); }
fn stress_stop() { let mut s = STRESS.lock().unwrap(); if s.running && s.pid > 0 { s.stopped = true; unsafe { libc::kill(-s.pid, libc::SIGTERM); } } }
fn safe_name(t: &str) -> String { t.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else if c == ':' { '-' } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ") }
/// Runs the test, telling `each` about every line, and saves the report to Documents (a .txt to read and a .json with everything).
pub fn stress_run(mode: &str, secs: Option<u32>, mut each: impl FnMut(&str)) -> Result<std::path::PathBuf, String> {
    if crate::full::version().is_none() { return Err("The stress test needs the full browser installed, because the graphics drivers come with it.".into()) }
    use std::io::BufRead; use std::os::unix::process::CommandExt; use std::process::Stdio;
    let mut cmd = std::process::Command::new("/bin/full"); cmd.arg("bench").arg(mode); if let Some(s) = secs { cmd.arg(s.to_string()); }
    let mut ch = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0).spawn().map_err(|e| format!("The stress test couldn't start: {e}"))?; STRESS.lock().unwrap().pid = ch.id() as i32;
    let mut it = std::io::BufReader::new(ch.stdout.take().unwrap()).lines(); let (mut json, mut text) = (None, Vec::<String>::new());
    while let Some(Ok(l)) = it.next() { if l == "@json" { json = it.next().and_then(|x| x.ok()); continue }
        { let mut s = STRESS.lock().unwrap(); let (k, rest) = l.split_once(' ').unwrap_or((&l, ""));
          match k { "P" => { let (p, w) = rest.split_once(' ').unwrap_or((rest, "")); s.pct = p.parse().unwrap_or(s.pct); if !w.is_empty() { s.step = w.into() } }
            "R" => { let (_key, r) = rest.split_once(' ').unwrap_or(("", rest)); let (v, r) = r.split_once(' ').unwrap_or((r, "")); let (unit, name) = r.split_once('|').unwrap_or(("", r)); let v = v.parse::<f64>().map_or(v.to_string(), num); text.push(format!("{:<46} {:>9} {}", name, v, unit)); s.rows.push((name.into(), v, unit.into())); }
            "L" => { text.push(rest.into()); s.log.push(rest.into()); if s.log.len() > 400 { s.log.drain(..100); } } _ => {} } }
        each(&l) }
    let st = ch.wait().map_err(|e| e.to_string())?; let json = json.ok_or_else(|| if st.success() { "The stress test stopped without a result.".to_string() } else { format!("The stress test stopped early ({st}).") })?;
    let dir = crate::files::places()[0].path.clone(); let name = safe_name(&format!("Wisp stress test {} {}", crate::clock::stamp(crate::clock::now()), pc_name()));
    let head = format!("Wisp stress test, {} test, {}
{}
{}, {} threads
Wisp {}

", mode, crate::clock::stamp(crate::clock::now()), pc_name(), cpu_name(), cores(), env!("CARGO_PKG_VERSION"));
    crate::files::write_safe(&dir.join(format!("{name}.json")), json.as_bytes())?; let t = dir.join(format!("{name}.txt")); crate::files::write_safe(&t, (head + &text.join("\r\n") + "\r\n").as_bytes())?; Ok(t) }
/// `wisp stress [quick|full] [seconds of the long run]` in a terminal.
pub fn stress_cli(a: &[String]) -> i32 { let mode = a.first().map_or("quick", |m| if m == "full" { "full" } else { "quick" }); let secs = a.get(1).and_then(|s| s.parse().ok());
    println!("Wisp stress test ({mode}). Leave the PC alone; Ctrl+C stops it.\n"); let mut last = String::new();
    match stress_run(mode, secs, |l| { use std::io::Write; let (k, r) = l.split_once(' ').unwrap_or((l, "")); match k { "P" => { let w = r.split_once(' ').map_or("", |x| x.1); if !w.is_empty() && w != last { last = w.into(); print!("\r\x1b[K... {w}"); let _ = std::io::stdout().flush(); } } "R" => { let (_, r) = r.split_once(' ').unwrap_or(("", r)); let (v, r) = r.split_once(' ').unwrap_or((r, "")); let (u, n) = r.split_once('|').unwrap_or(("", r)); println!("\r\x1b[K{:<46} {:>9} {}", n, v.parse::<f64>().map_or(v.to_string(), num), u) } "L" => println!("\r\x1b[K{r}"), _ => {} } }) {
        Ok(p) => { println!("\nSaved to {}", p.display()); 0 } Err(e) => { eprintln!("\n{e}"); 1 } } }
impl App for Perf {
    fn title(&self) -> String { "Performance".into() }
    fn icon(&self) -> Icon { Icon::Gauge }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        cx.cursor = Cursor::Arrow; self.hits.clear(); let go = GO.swap(255, Relaxed); if go < 4 { self.tab = go }
        // last part of the speed test: redraw the real screen as fast as it will go
        if let Some((t, n)) = self.frames { if t.elapsed().as_millis() < 1500 { scene(c, a, n as i32, sf(1.0)); let m = Rect::new(a.x + a.w / 2 - s(130), a.y + a.h / 2 - s(24), s(260), s(48)); c.round(m, s(24), col::bar()); let f = ui(15.0); let tx = "Measuring screen speed…"; c.text(m.x as f32 + (m.w as f32 - width(tx, f)) / 2.0, mid(m, f), tx, f, col::bar_txt()); self.frames = Some((t, n + 1)); wake(); return } self.frames = None; self.finish(n as f64 / t.elapsed().as_secs_f64()) }
        c.fill(a, col::paper()); let pad = s(20); let mut x = a.x + pad; for (i, t) in [(2usize, "This PC"), (0, "Live"), (1, "Speed test"), (3, "Stress test")] { let f = ui(14.0); let w = width(t, f) as i32 + s(32); let r = Rect::new(x, a.y + s(14), w, s(34)); let on = self.tab == i as u8; c.boxed(r, s(17), s(1), if on { col::acc() } else { col::line() }, if on { col::acc_soft() } else if cx.over(r) { col::hover() } else { col::paper() }); c.text(r.x as f32 + sf(16.0), mid(r, f), t, f, col::ink()); self.hits.add(r, Act::Tab(i as u8)); x += w + s(8) }
        let y = a.y + s(62); let w = a.w - 2 * pad; let left = a.x + pad;
        if self.tab == 3 { self.draw_stress(c, Rect::new(left, y, w, a.y + a.h - y - s(12)), cx); return }
        if self.tab == 2 { self.pc.draw(c, Rect::new(left, y, w, a.h - s(62)), cx, (self.g[0].back().copied().unwrap_or(0.0), self.ghz), mem()); return }
        if self.tab == 0 {
            let n = if self.gpu.is_some() { 5 } else { 4 }; let cols = if n == 5 && w > s(860) { 3 } else { 2 }; let rows = (n + cols - 1) / cols; let procs = a.h > s(220) + rows * s(150); let gh = ((a.h - s(62) - s(12) - if procs { s(196) } else { 0 }) / rows - s(6)).min(s(230)); let gw = (w - s(12) * (cols - 1)) / cols; let m = mem(); let last = |i: usize| self.g[i].back().copied().unwrap_or(0.0); let mut sub = vec![]; if let Some(g) = self.ghz { sub.push(format!("{g:.1} GHz")) } if let Some(t) = self.temp { sub.push(format!("{t:.0} °C")) } if sub.is_empty() { sub.push(format!("{} cores", cores())) }
            let at = |i: i32| Rect::new(left + (gw + s(12)) * (i % cols), y + (gh + s(12)) * (i / cols), gw, gh); self.graph(c, at(0), 0, "Processor", &format!("{:.0}%", last(0) * 100.0), &sub.join(", ")); let (pr, cp, ca) = mem_split(); let _ = ca; self.graph(c, at(1), 1, "Memory", &format!("{} MB", m.0), &if cp > 0 { format!("of {} · programs {pr} · stick copy {cp}", m.1) } else { format!("of {} · programs {pr} · cache {ca}", m.1) }); self.graph(c, at(2), 2, "Network", &rate(self.net.0), &format!("down, {} up", rate(self.net.1))); self.graph(c, at(3), 3, crate::files::drive(), &rate(self.disk.0), &format!("read, {} written", rate(self.disk.1)));
            if let Some(g) = &self.gpu { let mut sub = vec![]; if g.driver.is_empty() { sub.push("no driver: the processor draws the screen".to_string()) } else { if let Some(m) = g.mhz { sub.push(format!("{m} MHz")) } if let Some(t) = g.temp { sub.push(format!("{t:.0} °C")) } if let Some(p) = g.watts { sub.push(format!("{p:.0} W")) } if let Some((u, t)) = g.vram { sub.push(format!("{u} of {t} MB")) } if let Some(f) = g.fan { sub.push(format!("fan {f} rpm")) } if sub.is_empty() { sub.push(format!("driver {}", g.driver)) } }
                let val = if g.driver.is_empty() { "Off".to_string() } else { g.busy.map_or("–".into(), |b| format!("{:.0}%", b * 100.0)) }; self.graph(c, at(4), 4, &g.name, &val, &sub.join(", ")); }
            if procs { let mut yy = y + rows * (gh + s(12)) + s(16); let f = ui(13.0); let (c1, c2) = ((left + w / 2) as f32, (left + w * 3 / 4) as f32); for (t, x) in [("Busiest programs", left as f32 + sf(4.0)), ("Processor", c1), ("Memory", c2)] { c.text(x, yy as f32, t, f.b(), col::soft()); } for p in &self.procs { yy += s(24); let n = match p.0.as_str() { "wisp" => "Wisp desktop", "busybox" | "init" => "System helper", n => n }; c.text_fit(left as f32 + sf(4.0), yy as f32, n, f, col::ink(), w as f32 / 2.0 - sf(20.0)); c.text(c1, yy as f32, &format!("{:.0}%", p.1 * 100.0), f, col::ink()); c.text(c2, yy as f32, &format!("{} MB", p.2), f, col::ink()); } }
            return
        }
        let b = Rect::new(left, y, s(190), s(38)); if self.running { c.boxed(b, s(6), s(1), col::line(), col::panel()); c.text(b.x as f32 + sf(16.0), mid(b, ui(14.0)), "Testing…", ui(14.0), col::soft()); } else { button(c, cx, b, "Run speed test", true); self.hits.add(b, Act::Run) }
        let note = if self.running { "Leave the PC alone for about 20 seconds." } else { "Takes about 20 seconds. Close other windows first for a fair result." }; c.text_fit((b.x + b.w + s(16)) as f32, mid(b, ui(13.0)), note, ui(13.0), col::soft(), (w - b.w - s(16)) as f32);
        let job = self.job.lock().unwrap(); let wide = a.w > s(900); let lw = if wide { w * 3 / 5 } else { w }; let mut yy = y + s(58); let rh = s(34); let got = self.res.as_ref().unwrap_or(&job.got);
        let mut rows: Vec<(&str, &str, &str, f64)> = TESTS.iter().map(|t| (t.key, t.name, t.unit, t.base)).collect(); rows.push(("screen", "This screen", "frames/s", 0.0));
        let chip = CHIP.lock().unwrap().clone(); for (i, (key, name, unit, base)) in rows.into_iter().enumerate() { let r = Rect::new(left, yy, lw, rh); let f = ui(13.5); if i % 2 == 0 { c.round(r, s(5), col::panel()) } c.text(r.x as f32 + sf(10.0), mid(r, f), name, f, col::ink()); let vx = r.x + lw * 2 / 5;
            match got.get(key) { Some(v) => { let t = num(*v); let e = c.text(vx as f32, mid(r, f), &t, f.b(), col::ink()); let e = c.text(e + sf(6.0), mid(r, ui(12.0)), unit, ui(12.0), col::soft()); if key == "gpu" { c.text_fit(e + sf(10.0), mid(r, ui(12.0)), &chip, ui(12.0), col::soft(), (r.x + r.w) as f32 - e - sf(18.0)); } if base > 0.0 { let bw = s(90); let bar = Rect::new(r.x + r.w - bw - s(10), r.y + rh / 2 - s(4), bw, s(8)); c.round(bar, s(4), col::line()); c.round(Rect::new(bar.x, bar.y, ((v / base / 2.0).min(1.0) * bw as f64) as i32, bar.h), s(4), col::acc()); c.fill(Rect::new(bar.x + bw / 2, bar.y - s(2), s(1), bar.h + s(4)), col::soft()) } } None => { let t = if job.now == Some(i) { "testing…" } else { "–" }; c.text(vx as f32, mid(r, f), t, f, col::faint()); } } yy += rh }
        if !self.msg.is_empty() { yy += s(20); c.text_fit(left as f32 + sf(10.0), yy as f32, &self.msg, ui(12.5), col::bad(), lw as f32); }
        if wide { let x = left + lw + s(28); let rw = w - lw - s(28); let mut yy = y + s(58); let card = Rect::new(x, yy, rw, s(112)); c.round(card, s(10), col::panel()); let sc = self.res.as_ref().map(score).or(self.hist.first().map(|h| h.2)); c.text(x as f32 + sf(16.0), yy as f32 + sf(26.0), if self.res.is_some() { "Score" } else { "Last score" }, ui(13.0), col::soft()); let v = sc.map_or("–".into(), |s| s.to_string()); let e = c.text(x as f32 + sf(16.0), yy as f32 + sf(66.0), &v, ui(38.0).b(), col::acc()); if self.res.is_some() && self.hist.len() > 1 { let prev = self.hist[1].2.max(1); let d = (sc.unwrap_or(0) as f64 / prev as f64 - 1.0) * 100.0; c.text(e + sf(12.0), yy as f32 + sf(64.0), &format!("{d:+.0}% on the run before"), ui(12.5), col::soft()); }
            c.text_fit(x as f32 + sf(16.0), yy as f32 + sf(94.0), &boot_secs().map_or("1000 = the machine Wisp was built on".into(), |b| format!("Started up in {b:.1} s. 1000 = Wisp's build machine")), ui(12.0), col::soft(), rw as f32 - sf(32.0)); yy += card.h + s(30);
            if !self.hist.is_empty() { let f = ui(13.0); c.text(x as f32 + sf(4.0), yy as f32, "Earlier runs", f.b(), col::soft()); for h in self.hist.iter().take(7) { yy += s(25); if yy > a.y + a.h - s(60) { break } let e = c.text(x as f32 + sf(4.0), yy as f32, &h.2.to_string(), f.b(), col::ink()).max(x as f32 + sf(54.0)); c.text_fit(e + sf(8.0), yy as f32, &format!("{}  {}", h.0, h.1), ui(12.0), col::soft(), (x + rw) as f32 - e - sf(8.0)); } let r = Rect::new(x, yy + s(16), s(150), s(32)); button(c, cx, r, "Open the full list", false); self.hits.add(r, Act::Open) } }
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        if self.tab == 2 && !matches!(e, Event::Tick | Event::Key(_) | Event::KeyUp(_)) { let on_tab = match e { Event::Down { x, y, .. } | Event::Move { x, y, .. } => self.hits.at(x, y).is_some(), _ => false }; if !on_tab { return self.pc.event(&e, cx) } }
        match e { Event::Tick => { if self.frames.is_some() { return true } if self.tab == 3 && STRESS.lock().unwrap().running { self.sample(); return true } let r = self.sample(); if self.running && self.job.lock().unwrap().done { self.job.lock().unwrap().done = false; self.frames = Some((Instant::now(), 0)); return true } r && self.tab != 1 || self.running || self.tab == 2 }
            Event::Down { x, y, right: false, .. } => { match self.hits.at(x, y) { Some(Act::Tab(t)) => self.tab = t, Some(Act::Run) => self.start(), Some(Act::Open) => cx.cmds.push(Cmd::File(log_file())), Some(Act::Stress(m)) => stress_start(m), Some(Act::StopStress) => stress_stop(), Some(Act::OpenStress) => { if let Some(p) = STRESS.lock().unwrap().saved.clone() { cx.cmds.push(Cmd::File(p)) } } None => {} } true } Event::Move { x, y, .. } => self.hits.hover(x, y), Event::Key(k) => match k.code { key::TAB => { self.tab = match self.tab { 2 => 0, 0 => 1, 1 => 3, _ => 2 }; true } key::ENTER if self.tab == 1 => { self.start(); true } _ => false }, _ => false }
    }
}

// ------------------------------------------------------------ what people actually wait for, for the hardware report
static WAITS: std::sync::Mutex<Vec<(&'static str, Vec<f32>)>> = std::sync::Mutex::new(vec![]);
/// Note how long something took. Only times are kept, never addresses or what was typed.
pub fn page(what: &'static str, t: std::time::Duration) { let mut w = WAITS.lock().unwrap(); let ms = t.as_secs_f32() * 1e3; let i = w.iter().position(|x| x.0 == what).unwrap_or_else(|| { w.push((what, vec![])); w.len() - 1 }); let v = &mut w[i].1; if v.len() >= 2000 { v.drain(..1000); } v.push(ms) }
pub fn typed(t: std::time::Duration) { page("typing to screen", t) }
pub fn waits() -> String { let w = WAITS.lock().unwrap(); if w.is_empty() { return "nothing yet\n".into() } let mut o = String::new(); for (n, v) in w.iter() { let mut s = v.clone(); s.sort_by(f32::total_cmp); let at = |p: f32| s[((s.len() - 1) as f32 * p) as usize]; o += &format!("{n:<18} {:>5} times, usually {:.0} ms, slow ones {:.0} ms, worst {:.0} ms\n", s.len(), at(0.5), at(0.9), at(1.0)) } o }
