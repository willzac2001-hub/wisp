//! Things to do with starting up: the loading screen, the boot menu's settings, and the hardware report.
use crate::gfx::*; use crate::settings; use crate::theme; use std::path::PathBuf;

fn grub() -> PathBuf { crate::files::home().join("boot/grub") }
/// The boot menu keeps a few values in a fixed-size file it can also write to itself.
pub fn set_env(k: &str, v: &str) {
    let p = grub().join("grubenv"); if !grub().exists() { return } let t = std::fs::read_to_string(&p).unwrap_or_default();
    let mut l: Vec<String> = t.lines().filter(|l| l.contains('=') && !l.starts_with('#') && !l.starts_with(&format!("{k}="))).map(|s| s.into()).collect(); l.push(format!("{k}={v}")); let mut o = format!("# GRUB Environment Block\n{}\n", l.join("\n")); if o.len() > 1024 { return } while o.len() < 1024 { o.push('#') }
    if o != t { let _ = std::fs::write(&p, o); if let Ok(f) = std::fs::File::open(&p) { let _ = f.sync_all(); } }
}
const VARS: &str = "/sys/firmware/efi/efivars"; const GUID: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
fn var(n: &str) -> Option<Vec<u8>> { std::fs::read(format!("{VARS}/{n}-{GUID}")).ok().filter(|v| v.len() >= 6).map(|v| v[4..].to_vec()) }
/// Other systems the PC's firmware knows how to start: (its number, a friendly name).
pub fn others() -> Vec<(u16, String)> {
    let u = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]); let here = var("BootCurrent").map(|v| u(&v, 0)); let order: Vec<u16> = var("BootOrder").unwrap_or_default().chunks_exact(2).map(|c| u(c, 0)).collect(); let mut out: Vec<(u16, String)> = vec![];
    for n in order { if Some(n) == here { continue } let Some(v) = var(&format!("Boot{n:04X}")) else { continue }; if v.len() < 8 || v[0] & 1 == 0 { continue } let t: Vec<u16> = v[6..].chunks_exact(2).map(|c| u(c, 0)).take_while(|c| *c != 0).collect(); let d = String::from_utf16_lossy(&t); let l = d.to_lowercase();
        let name = if l.contains("windows") { "Windows".to_string() } else if l.contains("mint") { "Linux Mint".into() } else if l.trim() == "ubuntu" { "Linux Mint or Ubuntu".into() } else if ["debian", "fedora", "opensuse", "pop!_os", "arch", "manjaro", "grub"].iter().any(|x| l.contains(x)) { d.trim().into() } else { continue }; if !out.iter().any(|o| o.1 == name) && out.len() < 3 { out.push((n, name)) } } out
}
/// Ask the firmware to start entry `n` next time, once only.
/// Can this PC be told to open its own settings at the next start?
pub fn has_firmware() -> bool { std::fs::read(format!("{VARS}/OsIndicationsSupported-{GUID}")).map_or(false, |b| b.len() > 4 && b[4] & 1 == 1) }
/// Ask for them. The caller then restarts.
pub fn to_firmware() -> Result<(), String> {
    if !has_firmware() { return Err("This PC can't open its settings from here. Tap its key (often F2, F10 or Del) as it starts.".into()) }
    let p = format!("{VARS}/OsIndications-{GUID}"); let was = std::fs::read(&p).ok().filter(|b| b.len() == 12).map_or(0, |b| u64::from_le_bytes(b[4..12].try_into().unwrap())); let mut b = vec![7, 0, 0, 0]; b.extend((was | 1).to_le_bytes());
    // Linux guards some firmware variables against accidents. Lift that for this one only.
    if let Ok(f) = std::fs::File::open(&p) { use std::os::fd::AsRawFd; let mut v: libc::c_long = 0; unsafe { if libc::ioctl(f.as_raw_fd(), 0x8008_6601u32 as _, &mut v) == 0 && v & 0x10 != 0 { v &= !0x10; libc::ioctl(f.as_raw_fd(), 0x4008_6602u32 as _, &v); } } }
    std::fs::write(&p, b).map_err(|e| format!("This PC wouldn't allow it ({e}). Tap its settings key as it starts instead."))
}
pub fn uefi() -> bool { std::path::Path::new(VARS).join(format!("BootOrder-{GUID}")).exists() }
/// Does the firmware's start-up list mention this file?
pub fn knows(file: &str) -> bool { let want: Vec<u8> = file.to_lowercase().encode_utf16().flat_map(|c| c.to_le_bytes()).collect(); var("BootOrder").unwrap_or_default().chunks_exact(2).any(|c| var(&format!("Boot{:04X}", u16::from_le_bytes([c[0], c[1]]))).map_or(false, |v| { let v = v.to_ascii_lowercase(); v.windows(want.len()).any(|w| w == want) })) }
/// What the firmware stores for one thing it can start: a name, which partition, and which file on it.
fn entry(name: &str, part: u32, start: u64, size: u64, id: [u8; 16], gpt: bool, file: &str) -> Vec<u8> {
    let wide = |t: &str| t.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>(); let mut p = vec![4, 1, 42, 0]; p.extend(part.to_le_bytes()); p.extend(start.to_le_bytes()); p.extend(size.to_le_bytes()); p.extend(id); p.extend(if gpt { [2, 2] } else { [1, 1] }); let f = wide(file); p.extend([4, 4]); p.extend((f.len() as u16 + 4).to_le_bytes()); p.extend(f); p.extend([0x7f, 0xff, 4, 0]);
    let mut o = 1u32.to_le_bytes().to_vec(); o.extend((p.len() as u16).to_le_bytes()); o.extend(wide(name)); o.extend(p); o
}
/// Add something to the top of the firmware's start-up list.
pub fn add(name: &str, part: u32, start: u64, size: u64, id: [u8; 16], gpt: bool, file: &str) -> Result<(), String> {
    let no = |e: std::io::Error| format!("this PC's firmware didn't allow it: {e}"); let put = |n: &str, v: &[u8]| { let mut b = vec![7, 0, 0, 0]; b.extend(v); std::fs::write(format!("{VARS}/{n}-{GUID}"), b).map_err(no) };
    let n = (0..0x200u16).find(|n| !std::path::Path::new(&format!("{VARS}/Boot{n:04X}-{GUID}")).exists()).ok_or("this PC's start-up list is full")?; put(&format!("Boot{n:04X}"), &entry(name, part, start, size, id, gpt, file))?; let mut o = n.to_le_bytes().to_vec(); o.extend(var("BootOrder").unwrap_or_default()); put("BootOrder", &o)
}
pub fn next(n: u16) -> Result<(), String> { let mut b = vec![7, 0, 0, 0]; b.extend(n.to_le_bytes()); std::fs::write(format!("{VARS}/BootNext-{GUID}"), b).map_err(|e| format!("This PC didn't allow it: {e}")) }
pub fn env(k: &str) -> Option<String> { std::fs::read_to_string(grub().join("grubenv")).ok()?.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|s| s.into()) }
/// If we only got here because the boot menu gave up on a new version, put the old one back for good.
pub fn settle() -> Option<String> { if std::fs::read_to_string("/proc/cmdline").unwrap_or_default().contains("wisp.old") && env("trial").as_deref() == Some("2") { if crate::update::go_back().is_ok() { let _ = std::fs::remove_dir_all(crate::files::home().join("wisp/old")); return Some("The last update didn't start properly, so the version before it is back.".into()) } } set_env("trial", "0"); None }
/// Pass the Boot menu page's choices on to the boot loader.
/// Screen sizes for the start-up menu to try, best first; GRUB uses the first one the graphics card offers.
pub fn res_list(n: i64) -> &'static str { match n { 1 => "3840x2160x32,2560x1600x32,2560x1440x32,1920x1200x32,1920x1080x32,1680x1050x32,1600x900x32,1366x768x32,1280x1024x32,1024x768x32,auto", 2 => "3840x2160x32,3840x2160,auto", 3 => "2560x1440x32,2560x1440,auto", 4 => "1920x1080x32,1920x1080,auto", 5 => "1366x768x32,1366x768,auto", _ => "" } }
pub fn save_menu() { set_env("res", res_list(settings::num("boot_res").unwrap_or(0))); set_env("wait", &settings::num("boot_wait").unwrap_or(5).to_string()); set_env("pick", ["wisp", "last", "windows", "linux"][settings::num("boot_pick").unwrap_or(0).clamp(0, 3) as usize]) }

/// The loading screen: runs on its own while the system starts, until it is stopped.
pub fn splash() -> i32 {
    let Some(mut scr) = crate::Screen::open() else { return 1 }; let t = &theme::THEMES[2]; let (w, h) = (scr.w, scr.h); let k = h as f32 / 800.0; let wall = theme::wallpaper(w, h, t); let mut c = Canvas::new(w, h); let t0 = std::time::Instant::now(); let mut shown = 0f32;
    loop {
        let say = std::fs::read_to_string("/run/splash").unwrap_or_default(); let (goal, msg) = say.trim().split_once(' ').map(|(a, b)| (a.parse::<f32>().unwrap_or(0.0) / 100.0, b.to_string())).unwrap_or((0.1, "Starting".into())); let warn = msg.starts_with('!'); let msg = msg.trim_start_matches('!');
        shown += (goal - shown) * 0.18; shown = shown.max(0.02); let e = t0.elapsed().as_secs_f32(); c.blit(&wall, 0, 0); let cx = w as f32 / 2.0; let cy = h as f32 * 0.40;
        // a wisp: three soft curls drifting over the name
        for n in 0..3 { let f = n as f32; let mut last: Option<(f32, f32)> = None; for i in 0..40 { let u = i as f32 / 39.0; let x = cx + (u - 0.5) * 190.0 * k; let y = cy - (86.0 + 13.0 * f) * k + (u * 6.0 + e * (1.5 + f * 0.35) + f * 1.3).sin() * 9.0 * k * (1.0 - (u - 0.5).abs()); let a = ((std::f32::consts::PI * u).sin() * (230.0 - 60.0 * f)) as u32; if let Some(l) = last { c.line(l.0, l.1, x, y, (3.2 - f * 0.7) * k, a << 24 | t.acc & 0xffffff) } last = Some((x, y)) } }
        let f = Font::new(SERIF, 64.0 * k); c.text(cx - width("Wisp", f) / 2.0, cy, "Wisp", f, t.ink);
        let (bw, bh) = ((260.0 * k) as i32, (5.0 * k).max(3.0) as i32); let r = Rect::new(w / 2 - bw / 2, (cy + 54.0 * k) as i32, bw, bh); c.round(r, bh / 2, 0x55000000 | t.ink & 0xffffff); c.round(Rect::new(r.x, r.y, (bw as f32 * shown) as i32, bh), bh / 2, t.acc);
        let f = Font::new(SANS, 15.0 * k); let mut y = cy + 92.0 * k; for l in msg.split('|') { c.text(cx - width(l, f) / 2.0, y, l, f, if warn { 0xffffc08a } else { t.soft }); y += 23.0 * k }
        scr.show(&c); std::thread::sleep(std::time::Duration::from_millis(45));
    }
}
/// Everything useful for working out why some hardware isn't behaving, saved to Documents.
pub fn report() -> Result<PathBuf, String> {
    let run = |c: &str| std::process::Command::new("/bin/sh").arg("-c").arg(c).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default(); let mut o = format!("Wisp {} hardware report, {}\n\n{}", crate::update::VERSION, crate::clock::stamp(crate::clock::now()), crate::perf::info());
    for (t, c) in [("Bluetooth", "ls /sys/class/bluetooth; tail -n 15 /run/bt.log 2>/dev/null; LD_LIBRARY_PATH=/drv/bt/lib timeout 3 /drv/bt/bin/bluetoothctl show 2>&1 | head -n 12; ls /run/hotspot.* 2>/dev/null"), ("Crash caught last time (from the PC's firmware)", "cat /run/wisp-crash.txt 2>/dev/null | tail -n 120"), ("Before the last restart", "cat /run/wisp-last-run.txt 2>/dev/null"), ("Flathub apps", "tail -n 80 /tmp/flatpak.log 2>/dev/null; for d in /data/flatpak /disk/data/flatpak /safe/flatpak; do [ -d $d/app ] && echo \"installed in $d: $(ls $d/app | tr '\\n' ' ')\"; done"), ("Steam's own logs", "for h in /data/home /ram/home /tmp/fullhome /disk/data/home; do s=$h/.var/app/com.valvesoftware.Steam; [ -d $s ] || continue; echo \"in $h: $(du -sm $s 2>/dev/null | cut -f1) MB\"; for f in .local/share/Steam/logs/bootstrap_log.txt .local/share/Steam/logs/console_log.txt .local/share/Steam/logs/stderr.txt .local/share/Steam/logs/cef_log.txt; do [ -f $s/$f ] && { echo \"-- $f\"; tail -n 40 $s/$f; }; done; done"), ("X11 apps check", "cat /run/wisp/xcheck 2>/dev/null; for p in $(pidof sway); do cat /proc/$p/root/run/wisp/xcheck 2>/dev/null; ls -la /proc/$p/root/tmp/.X11-unix 2>/dev/null; done; pgrep -a Xwayland"), ("Sound", "tail -n 20 /tmp/sound.log 2>/dev/null; LD_LIBRARY_PATH=/drv/bt/lib timeout 3 /drv/bt/bin/bluealsactl list-pcms 2>&1 | head; cat /proc/asound/pcm 2>/dev/null; for c in /proc/asound/card[0-9]*; do n=${c##*card}; LD_LIBRARY_PATH=/drv/tools ALSA_CONFIG_PATH=/drv/tools/alsa/alsa.conf /drv/tools/amixer -c $n contents 2>/dev/null | grep -A2 -E \"Jack|IEC958 Playback Switch\" | grep -E \"name=|: values\" | head -n 24; done; cat /ram/home/.asoundrc /home/wisp/.asoundrc 2>/dev/null"), ("Sleep and graphics", "cat /sys/power/state /sys/power/mem_sleep /run/screen /run/gputest 2>/dev/null; dmesg | grep -iE 'PM: suspend|sleep state|amdgpu.*(error|fail)|i915.*(error|fail)' | tail -n 20; cat /sys/devices/system/cpu/amd_pstate/status 2>/dev/null; ls /sys/module | grep -E 'cpufreq|pstate'"), ("Speed", "cat /run/waits.txt 2>/dev/null; echo; cat /etc/resolv.conf"), ("Power and sensors", "cat /sys/firmware/acpi/platform_profile_choices /sys/firmware/acpi/platform_profile 2>/dev/null; grep -s '' /sys/class/power_supply/*/uevent /sys/class/power_supply/*/charge_control* /sys/class/hwmon/*/name /sys/class/hwmon/*/*_input /sys/class/hwmon/*/*_label /sys/class/thermal/*/type /sys/class/thermal/*/temp /sys/class/thermal/*/device/path /sys/class/leds/*kbd*/max_brightness /sys/class/rfkill/*/type /sys/class/rfkill/*/soft | grep -vi serial; head -n 30 /proc/meminfo; df -m /ram /tmp 2>/dev/null; du -sm /ram/home 2>/dev/null"), ("Full browser", "cat /sys/module/firmware_class/parameters/path; ls -l /dev/dri 2>/dev/null; tail -n 150 /tmp/full.log 2>/dev/null; for p in $(pidof sway); do echo '(still open)'; grep -v Page-flip /proc/$p/root/run/wisp/log | tail -n 60; break; done; dmesg | grep -iE 'amdgpu|i915|nouveau|xe |drm|snd|sof' | tail -n 80"), ("Pointing devices and keyboards", "cat /proc/bus/input/devices | grep -E '^(N|P|B: (PROP|ABS|KEY))'"), ("Trackpad bus (I2C)", "for d in /sys/bus/i2c/devices/*; do echo \"$(basename $d) $(cat $d/name 2>/dev/null) driver=$(basename $(readlink $d/driver 2>/dev/null) 2>/dev/null)\"; done"), ("Cards (PCI)", "for d in /sys/bus/pci/devices/*; do echo \"$(basename $d) $(cat $d/vendor):$(cat $d/device) class=$(cat $d/class) driver=$(basename $(readlink $d/driver 2>/dev/null) 2>/dev/null)\"; done"), ("USB", "lsusb"), ("Network cards", "for d in /sys/class/net/*; do echo \"$(basename $d) $(cat $d/operstate) $(basename $(readlink $d/device/driver 2>/dev/null) 2>/dev/null)\"; done"), ("Screen", "cat /run/screen 2>/dev/null; cat /sys/class/graphics/fb0/name /sys/class/graphics/fb0/virtual_size; ls /sys/class/backlight"), ("Drivers loaded", "lsmod | awk '{print $1}' | sort | tr '\\n' ' '"), ("Devices waiting for a driver", "cat /sys/kernel/debug/devices_deferred 2>/dev/null"), ("System messages", "dmesg | grep -viE 'serial|uuid' | sed -E 's/([0-9a-f]{2}:){5}[0-9a-f]{2}/(address hidden)/Ig' | tail -n 900")] { o += &format!("\n== {t}\n{}", run(c)) }
    let p = crate::files::places()[0].path.join("Wisp hardware report.txt"); crate::files::write_safe(&p, o.as_bytes())?; Ok(p)
}
