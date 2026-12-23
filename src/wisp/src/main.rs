//! Wisp: one small program that is the whole desktop. It draws straight to the screen memory the
//! PC's firmware sets up, so it needs no graphics driver and works on practically any machine.
/// Much quicker than the C library's own for web pages, which make and drop millions of small things.
#[global_allocator] static HEAP: mimalloc::MiMalloc = mimalloc::MiMalloc;
mod advanced; mod nettest; mod vpn; mod askai; mod ai; mod bugout; mod maps; mod blackbox; mod zips; mod apps; mod boot; mod browser; mod clock; mod ctl; mod perf; mod term; mod theme; mod update; mod desktop; mod docx; mod files; mod full; mod flathub; mod gfx; mod power; mod clone; mod ram; mod system; mod input; mod settings; mod share; mod packs; mod host; mod drm; mod safe; mod rescue; mod night; mod net; mod code; mod pyapp; mod xview; mod games; mod sound; mod bt; mod hot; mod nap; mod wobble; mod ui; mod web; mod writer;
use desktop::*; use gfx::*; use ui::*;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

pub struct Screen { fd: i32, len: usize, pub w: i32, pub h: i32, stride: usize, bpp: usize, mem: *mut u8, shadow: Vec<u32>, cur: Option<Rect>, rgb: (u32, u32, u32, u32, u32, u32), drm: Option<drm::Drm>, /** night light: what's set, and what to do to each pixel if the graphics chip can't */ night: u32, mix: Option<(u32, u32)> }
impl Screen {
    pub fn open() -> Option<Screen> { if let Some(d) = drm::Drm::open() { return Some(Screen { fd: -1, len: 0, w: d.w, h: d.h, stride: d.stride, bpp: 4, mem: d.mem, shadow: vec![0xff000001; (d.w * d.h) as usize], cur: None, rgb: (16, 8, 8, 8, 0, 8), drm: Some(d), night: 0, mix: None }) } unsafe {
        let fd = libc::open(c"/dev/fb0".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC); if fd < 0 { return None }
        let mut v = [0u32; 40]; let mut f = [0u8; 80]; if libc::ioctl(fd, 0x4600 as _, v.as_mut_ptr()) < 0 || libc::ioctl(fd, 0x4602 as _, f.as_mut_ptr()) < 0 { return None }
        let (w, h, bpp) = (v[0] as i32, v[1] as i32, v[6] as usize / 8); let rgb = (v[8], v[9], v[11], v[12], v[14], v[15]);
        let len = u32::from_ne_bytes(f[24..28].try_into().unwrap()) as usize; let stride = u32::from_ne_bytes(f[48..52].try_into().unwrap()) as usize;
        if bpp < 2 || w < 320 { return None } let mem = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0); if mem == libc::MAP_FAILED { return None }
        Some(Screen { fd, len, w, h, stride, bpp, mem: mem as *mut u8, shadow: vec![0xff000001; (w * h) as usize], cur: None, rgb, drm: None, night: 0, mix: None })
    } }
    /// Ask the driver to show our picture again after another program had the screen.
    fn wake(&self) { if self.drm.is_some() { return } unsafe { let mut v = [0u32; 40]; if libc::ioctl(self.fd, 0x4600 as _, v.as_mut_ptr()) >= 0 { v[4] = 0; v[5] = 0; v[21] = 128; libc::ioctl(self.fd, 0x4601 as _, v.as_mut_ptr()); } libc::ioctl(self.fd, 0x4611 as _, 0); } }
    fn set_night(&mut self, k: u32) { if k == self.night { return } self.night = k; let m = night::mix(k); let was = self.mix; self.mix = if self.drm.as_ref().map_or(false, |d| d.night(m)) || k == 0 { None } else { Some(m) }; if self.mix != was { for p in &mut self.shadow { *p = !*p } } }
    fn put(&self, x: i32, y: i32, px: &[u32]) { if let Some(m) = self.mix { let v: Vec<u32> = px.iter().map(|p| night::tint(*p, m)).collect(); self.send(x, y, &v) } else { self.send(x, y, px) } }
    fn send(&self, x: i32, y: i32, px: &[u32]) { unsafe {
        let d = self.mem.add(y as usize * self.stride + x as usize * self.bpp); let (ro, rl, go, gl, bo, bl) = self.rgb;
        if self.bpp == 4 && ro == 16 { std::ptr::copy_nonoverlapping(px.as_ptr() as *const u8, d, px.len() * 4) }
        else { for (i, p) in px.iter().enumerate() { let v = (p >> 16 & 255) >> (8 - rl.min(8)) << ro | (p >> 8 & 255) >> (8 - gl.min(8)) << go | (p & 255) >> (8 - bl.min(8)) << bo; std::ptr::copy_nonoverlapping(v.to_le_bytes().as_ptr(), d.add(i * self.bpp), self.bpp) } }
    } }
    /// Copy only the rows that changed, then put the mouse pointer on top.
    pub fn show(&mut self, c: &Canvas) {
        let w = self.w as usize; let dirty_cur = self.cur;
        for y in 0..self.h as usize { let n = &c.px[y * w..(y + 1) * w]; let o = &self.shadow[y * w..(y + 1) * w]; if n != o {
            let a = n.iter().zip(o).position(|(a, b)| a != b).unwrap(); let b = w - n.iter().rev().zip(o.iter().rev()).position(|(a, b)| a != b).unwrap(); self.put(a as i32, y as i32, &n[a..b]); self.shadow[y * w + a..y * w + b].copy_from_slice(&n[a..b]) } }
        self.cur = dirty_cur; if let Some(d) = &self.drm { d.changed() }
    }
    /// Draw everything again next time, because something else may have been on the screen.
    fn again(&mut self) { for p in &mut self.shadow { *p = !*p } }
    /// Clean up where the pointer was, leaving alone what the new one covers. Done after drawing it, so it never blinks out.
    fn tidy(&self, old: Option<Rect>, v: Rect) { let Some(r) = old.map(|r| r.inter(Rect::new(0, 0, self.w, self.h))) else { return }; let part = |x0: i32, x1: i32, yy: i32| if x1 > x0 { let o = (yy * self.w + x0) as usize; self.put(x0, yy, &self.shadow[o..o + (x1 - x0) as usize]) }; for yy in r.y..r.y + r.h { if v.h > 0 && yy >= v.y && yy < v.y + v.h { part(r.x, (r.x + r.w).min(v.x), yy); part(r.x.max(v.x + v.w), r.x + r.w, yy) } else { part(r.x, r.x + r.w, yy) } } }
    fn pointer(&mut self, x: i32, y: i32, k: Cursor) {
        let full = Rect::new(0, 0, self.w, self.h);
        let old = self.cur.take();
        let (sz, hx, hy) = (s(22), match k { Cursor::Arrow => s(1), Cursor::Text | Cursor::Hand => s(8), _ => s(11) }, match k { Cursor::Text => s(9), Cursor::Arrow | Cursor::Hand => s(1), _ => s(11) }); let r = Rect::new(x - hx, y - hy, sz, sz); let v = r.inter(full); if v.empty() { self.tidy(old, Rect::new(0, 0, 0, 0)); if let Some(d) = &self.drm { d.changed() } return }
        // paint the pointer on a small copy of what's beneath
        let mut t = Canvas::new(sz, sz); for yy in v.y..v.y + v.h { for xx in v.x..v.x + v.w { t.px[((yy - r.y) * sz + xx - r.x) as usize] = self.shadow[(yy * self.w + xx) as usize] } }
        let z = sz as f32 / 22.0; let mut l = |a: f32, b: f32, c: f32, d: f32, th: f32, col: u32| t.line(a * z, b * z, c * z, d * z, th * z, col);
        match k {
            Cursor::Text => for (th, c) in [(3.6, 0xffffffff), (1.5, 0xff101010)] { l(8., 2., 8., 17., th, c); l(5., 2., 11., 2., th, c); l(5., 17., 11., 17., th, c) },
            Cursor::Arrow => { for i in 0..12 { let q = i as f32; l(1.5, 1.5 + q, 1.5 + q * 0.75, 1.5 + q, 4.0, 0xffffffff) } l(6., 11., 9., 17.5, 5.0, 0xffffffff); for i in 0..24 { let q = i as f32 / 2.0; l(1.7, 2.0 + q, 1.7 + q * 0.68, 2.0 + q, 0.9, 0xff101010) } l(5., 10., 8.6, 17.0, 2.6, 0xff101010) }
            Cursor::Wide | Cursor::Tall | Cursor::Back | Cursor::Slash => { let (ux, uy) = match k { Cursor::Wide => (1.0f32, 0.0f32), Cursor::Tall => (0.0, 1.0), Cursor::Back => (0.707, 0.707), _ => (0.707, -0.707) }; for (th, c) in [(4.4, 0xffffffff), (1.8, 0xff101010)] { let p = |a: f32, b: f32| (11.0 + ux * a - uy * b, 11.0 + uy * a + ux * b); let mut g = |a: (f32, f32), b: (f32, f32)| l(a.0, a.1, b.0, b.1, th, c); g(p(-8.0, 0.0), p(8.0, 0.0)); for e in [-1.0, 1.0] { g(p(8.0 * e, 0.0), p(4.5 * e, 3.5)); g(p(8.0 * e, 0.0), p(4.5 * e, -3.5)) } } }
            Cursor::Hand => for (th, c) in [(5.0, 0xffffffff), (2.4, 0xff101010)] { l(8., 2.5, 8., 12., th, c); l(8., 9., 15., 10., th, c); l(15., 10., 14., 17., th, c); l(14., 17., 8., 17., th, c); l(8., 17., 4., 11., th, c) },
        }
        for yy in v.y..v.y + v.h { let o = ((yy - r.y) * sz + v.x - r.x) as usize; self.put(v.x, yy, &t.px[o..o + v.w as usize]) } self.cur = Some(v); self.tidy(old, v); if let Some(d) = &self.drm { d.changed() }
    }
}
impl Drop for Screen { fn drop(&mut self) { if self.drm.is_some() { return } unsafe { libc::munmap(self.mem as _, self.len); libc::close(self.fd); } } }
/// Stop the text console drawing over us.
fn quiet_console() { unsafe { let t = libc::open(c"/dev/tty1".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC); if t >= 0 { libc::ioctl(t, 0x5606 as _, 1); libc::ioctl(t, 0x4B3A as _, 1); libc::close(t); } } }
/// Switch to one of the PC's separate full-screen sessions: 1 is Wisp, 2 is the full browser. False if it wouldn't let go.
fn screen_no(n: i32) -> bool { if n != 1 { unsafe { let t = libc::open(c"/dev/tty1".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC); if t >= 0 { libc::ioctl(t, 0x4B3A as _, 0); libc::close(t); } } } // Linux won't switch away from a screen marked as drawing for itself
    unsafe { let t = libc::open(c"/dev/tty0".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC); if t < 0 { return false } libc::ioctl(t, 0x5606 as _, n); let mut ok = false; for _ in 0..60 { let mut v = [0u16; 3]; if libc::ioctl(t, 0x5603 as _, v.as_mut_ptr()) == 0 && v[0] as i32 == n { ok = true; break } std::thread::sleep(Duration::from_millis(50)) } libc::close(t); ok } }
/// Let Linux use the text console for a moment, which it wants while going to sleep.
fn text_console(on: bool) { unsafe { let t = libc::open(c"/dev/tty1".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC); if t >= 0 { libc::ioctl(t, 0x4B3A as _, if on { 0 } else { 1 }); libc::close(t); } } if !on { quiet_console() } }
/// The start-up sound has played.
static STOPPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn auto_scale(h: i32) -> u32 { if h >= 2000 { 200 } else if h >= 1500 { 150 } else if h >= 1300 { 125 } else { 100 } }

fn run() -> i32 {
    settings::load(); clock::set_zone(settings::num("zone").unwrap_or(0) as usize);
    if let Some(i) = settings::get("theme").and_then(|t| theme::find(&t)) { theme::choose(i) }
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("art") => { let t = &theme::THEMES[2]; let im = theme::wallpaper(1920, 1080, t); let b: Vec<u8> = im.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect(); let _ = image::save_buffer(format!("{}/bg.png", args[2]), &b, 1920, 1080, image::ColorType::Rgb8); let c = t.acc_soft; let _ = image::save_buffer(format!("{}/sel_c.png", args[2]), &[(c >> 16) as u8, (c >> 8) as u8, c as u8].repeat(64), 8, 8, image::ColorType::Rgb8); return 0 }
        Some("claude") => return askai::cli(&args[2..]), Some(w @ ("grid" | "sun")) => return bugout::cli(w, &args[2..]), Some("splash") => return boot::splash(), Some("update") => return update::cli(&args[2..]), Some("full") => return full::cli(&args[2..]), Some("clone") => return clone::cli(&args[2..]), Some("report") => return match boot::report() { Ok(p) => { println!("Saved {}", p.display()); 0 } Err(e) => { eprintln!("{e}"); 1 } },
        Some("apps") => return apps::cli(&args[2..]), Some("bench") => return perf::cli(&args[2..]), Some("stress") => return perf::stress_cli(&args[2..]), Some("info") => { print!("{}", perf::info()); return 0 } Some("ctl") => return ctl::send(&args[2..].join(" ")),
        Some("themes") => { for t in &theme::THEMES { println!("{} {}", if t.name == theme::THEMES[theme::index()].name { "*" } else { " " }, t.name) } return 0 } _ => {} }
    if args.get(1).map_or(false, |a| a == "--headless") { SCALE.store(settings::num("scale").unwrap_or(100) as u32, Relaxed); return headless(&args[2], &args[3]) }
    let Some(mut scr) = Screen::open() else { eprintln!("Wisp: this PC's firmware gave us no usable screen."); return 1 };
    SCALE.store(settings::num("scale").map(|v| v as u32).filter(|v| (50..=400).contains(v)).unwrap_or(auto_scale(scr.h)), Relaxed);
    let pipe = unsafe { let mut p = [0i32; 2]; libc::pipe2(p.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC); set_wake(p[1]); p[0] };
    quiet_console(); safe::load();
    settings::apply_all(); settings::LATER.store(true, Relaxed); power::start(); ctl::listen(); net::watch::start(); net::radio::start(); nap::start(); bt::start(); settings::watch();
    let mut size = (scr.w, scr.h); let mut inp = input::Input::new(scr.w, scr.h); let mut c = Canvas::new(scr.w, scr.h); let mut d = Desktop::new(); if settings::no_changes() { std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(4)); ctl::push("say Started without your changes: settings are as they come and nothing you change now is kept. Restart normally to get yours back."); crate::ui::wake() }); } else { std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(20)); boot::save_menu() }); } /* brings the boot menu in step with the settings (a new default wait included), once things are quiet */  d.cx.mouse = (inp.pos.0 as i32, inp.pos.1 as i32); let mut open: Option<std::sync::mpsc::Receiver<Option<String>>> = None;
    let (mut redraw, mut tick, mut blink, mut typed, mut moved) = (true, Instant::now(), Instant::now(), None::<Instant>, None::<Duration>);
    let (mut frame, mut lit) = (Instant::now(), true);
    loop {
        // Something wants the graphics driver, which needs the screen to be let go of for a moment.
        if nap::DRIVER.load(Relaxed) == 1 { if !(nap::driver() && sound::ready()) && d.full.is_none() && open.is_none() { let f = ui(18.0); let t = "Getting the graphics chip ready…"; c.clip = c.full(); c.fill(c.clip, theme::bg()); c.text((size.0 as f32 - width(t, f)) / 2.0, size.1 as f32 / 2.0, t, f, theme::ink()); scr.show(&c); drop(scr); full::script(&["gpu"]); let mut tries = 0; scr = loop { if let Some(s) = Screen::open() { break s } tries += 1; if tries > 100 { return 11 } std::thread::sleep(Duration::from_millis(100)) }; scr.wake(); quiet_console(); if size != (scr.w, scr.h) { size = (scr.w, scr.h); c = Canvas::new(scr.w, scr.h); if settings::num("scale").unwrap_or(0) == 0 { SCALE.store(auto_scale(scr.h), Relaxed) } } redraw = true } sound::restore(); if !STARTED.swap(true, Relaxed) { sound::chirp("start"); advanced::startup(); blackbox::start() } nap::DRIVER.store(2, Relaxed); }
        if nap::OPENED.swap(false, Relaxed) && d.lit() { redraw = true }
        if let Some(w) = nap::take() { match nap::decide(w) { nap::Do::Nothing => {} nap::Do::Dark(m) => { if let Some(m) = m { d.say(m) } if w == nap::Why::Lid { d.darken() } redraw = true }
            nap::Do::Sleep => { d.lock_now(); if !nap::driver() && full::version().is_some() && !files::away() && open.is_none() && nap::DRIVER.swap(1, Relaxed) != 2 { nap::ask(w); continue } if ram::unsaved() && !files::away() && !d.locked_safe() { let _ = ram::save(); }
                d.draw(&mut c); scr.show(&c); settings::light_up(false); if !nap::driver() { c.clip = c.full(); c.fill(c.clip, 0xff000000); scr.show(&c); text_console(true) } let r = nap::sleep(w); text_console(false); scr.wake(); scr.again(); settings::light_up(true); lit = true; std::thread::sleep(Duration::from_millis(120)); inp.read(size); d.woke(); match r { Ok(_) => {} Err(e) => { d.say(format!("This PC couldn't go to sleep: {e}.")); if nap::lid() == Some(true) { d.darken() } } } redraw = true; tick = Instant::now() } } }
        if d.asleep() == lit { lit = !lit; settings::light_up(lit) }
        let n = night::want(); if n != scr.night { scr.set_night(n); redraw = true }
        if redraw && d.moving() && frame.elapsed().as_millis() < 14 { redraw = false } // a moving window is drawn at a steady 60 a second, however often the mouse reports
        if redraw { let t = Instant::now(); frame = t; d.draw(&mut c); let m = t.elapsed(); scr.show(&c); perf::DRAW_US.store(m.as_micros() as u32, Relaxed); perf::SHOW_US.store((t.elapsed() - m).as_micros() as u32, Relaxed); perf::note_boot(); if !d.asleep() { scr.pointer(d.cx.mouse.0, d.cx.mouse.1, d.cx.cursor) } redraw = false } if let Some(t) = typed.take() { perf::typed(t.elapsed()) } if let Some(t) = moved.take() { perf::page("pointer to screen", t) }
        if d.exit.is_some() && !STOPPING.swap(true, Relaxed) { sound::play_wait("off") }
        if let Some(e) = d.exit { if let Some(r) = open.take() { full::tell("quit"); let _ = r.recv_timeout(Duration::from_secs(12)); } if !d.locked_safe() && ram::unsaved() && !files::away() { let f = ui(18.0); let t = "Saving the full browser's logins and history…"; c.clip = Rect::new(0, 0, size.0, size.1); c.fill(c.clip, theme::bg()); c.text((size.0 as f32 - width(t, f)) / 2.0, size.1 as f32 / 2.0, t, f, theme::ink()); scr.show(&c); let _ = ram::save(); } settings::flush(true); return if e == Exit::Off { 10 } else { 11 } }
        // The full browser closed while Wisp was showing.
        if let Some(r) = &open { match r.try_recv() { Ok(m) => { open = None; if let Some(m) = m { d.say(m) } redraw = true; continue } Err(std::sync::mpsc::TryRecvError::Disconnected) => open = None, _ => {} } }
        if let Some(url) = d.full.take() {
            // The full browser has a screen of its own (number 2). Hand over, wait for it to close or for Super+Tab, and take the screen back.
            let mut say = |t: &str, p: f32| { let f = ui(18.0); c.clip = Rect::new(0, 0, size.0, size.1); c.fill(c.clip, theme::bg()); c.text((size.0 as f32 - width(t, f)) / 2.0, size.1 as f32 / 2.0, t, f, theme::ink()); if p > 0.0 { let r = Rect::new(size.0 / 2 - s(130), size.1 / 2 + s(24), s(260), s(6)); c.round(r, s(3), theme::line()); c.round(Rect::new(r.x, r.y, (r.w as f32 * p) as i32, r.h), s(3), theme::acc()) } else { let (t, f) = ("Super+Tab brings you back to Wisp and keeps it open. Super+Q closes it.", ui(14.0)); c.text((size.0 as f32 - width(t, f)) / 2.0, size.1 as f32 / 2.0 + sf(34.0), t, f, theme::soft()); } scr.show(&c) };
            if open.is_none() { ram::warm(); while let Some((t, p)) = ram::waiting() { say(&t, p); std::thread::sleep(Duration::from_millis(60)) } say("Opening the full browser…", 0.0) }
            if let Some(a) = url.strip_prefix("app:").map(|a| a.split(':').next().unwrap_or(a)) { say("Getting it ready…", 0.0); if let Err(e) = packs::ready(a) { d.say(e + "."); redraw = true; continue } }
            if open.is_some() { if let Some(w) = url.strip_prefix("app:").and_then(packs::site) { full::tell(&format!("web {w}")); } else if let Some(a) = url.strip_prefix("app:").map(|a| a.split(':').next().unwrap_or(a)) { if full::script(&["app", a]) != 0 { d.say("That couldn't be opened beside the full browser. Close the browser and try again.".into()); redraw = true; continue } full::tell(&format!("app {a}")); } else if url == "browser" { full::tell("browser"); } else if !url.is_empty() { full::tell(&format!("open {}", full::clean(&url))); } }
            // a Flathub app: the screen shows a page for it (above), and Flatpak opens it there once the screen is up
            if let Some(id) = url.strip_prefix("app:flatpak:").filter(|i| flathub::good_id(i)) { let id = id.to_string(); std::thread::spawn(move || { let log = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/flatpak.log").ok(); use std::io::Write; let mut log = log; if let Some(l) = log.as_mut() { let _ = writeln!(l, "== open {id} {}", crate::clock::stamp(crate::clock::now())); } let mut c = std::process::Command::new("/bin/full"); c.args(["fp", "run", &id]).stdin(std::process::Stdio::null()); if let Some(l) = log.as_ref().and_then(|l| l.try_clone().ok()) { if let Ok(l2) = l.try_clone() { c.stdout(l).stderr(l2); } } let t0 = std::time::Instant::now(); let st = c.status(); if let Some(l) = log.as_mut() { let _ = writeln!(l, "-- {id} ended ({}) after {} s", st.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string()), t0.elapsed().as_secs()); } }); }
            full::note(&url); drop(scr); drop(inp); let back = open.is_some(); screen_no(2); if back { input::nudge() } power::hold(true);
            if !back { let (tx, rx) = std::sync::mpsc::channel(); std::thread::spawn(move || { let m = full::session(&url); let _ = tx.send(m); wake() }); open = Some(rx) }
            full::clip_in(d.cx.clip.clone());
            let mut flip = full::Flip::default(); let mut watch = safe::Watch::new(); let mut tell = night::Tell::new(); let (mut seen, mut due, mut go) = (String::new(), Instant::now(), String::new()); let m = loop {
                if Instant::now() >= due { full::status(&mut seen); tell.tick(); due = Instant::now() + Duration::from_secs(1) }
                match open.as_ref().unwrap().recv_timeout(Duration::from_millis(50)) { Ok(m) => { open = None; screen_no(1); break m } Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => { open = None; screen_no(1); break Some("The full browser stopped unexpectedly.".into()) } _ => {} }
                if safe::has_password() && (watch.locked() || watch.left()) && screen_no(1) { go = "lock".into(); break None }
                if nap::DRIVER.load(Relaxed) == 1 { nap::DRIVER.store(2, Relaxed) }
                if let Some(w) = nap::take() { if nap::decide(w) == nap::Do::Sleep { if safe::has_password() { if screen_no(1) { nap::ask(w); break None } } else { if ram::unsaved() && !files::away() { let _ = ram::save(); } if let Err(e) = nap::sleep(w) { d.say(format!("This PC couldn't go to sleep: {e}.")) } } } }
                if let Some(k) = flip.pressed().and_then(|w| if let Some(k) = w.strip_prefix("vol ") { full::vol_key(k); full::status(&mut seen); due = Instant::now() + Duration::from_secs(1); None } else { Some(w) }) { let w = k; if let Some(t) = full::clip_out() { d.cx.clip = t } if screen_no(1) { go = w; break None } }
            }; power::hold(false); quiet_console();
            let mut tries = 0; scr = loop { if let Some(s) = Screen::open() { break s } tries += 1; if tries > 100 { return 11 } std::thread::sleep(Duration::from_millis(100)) }; scr.wake();
            if size != (scr.w, scr.h) { size = (scr.w, scr.h); c = Canvas::new(scr.w, scr.h); if settings::num("scale").unwrap_or(0) == 0 { SCALE.store(auto_scale(scr.h), Relaxed) } } inp = input::Input::new(scr.w, scr.h); d.cx.mouse = (inp.pos.0 as i32, inp.pos.1 as i32); d.back(m); match go.as_str() { "pc" => d.cx.cmds.push(Cmd::Perf(2)), "net" => d.cx.cmds.push(Cmd::SetPage(1)), "lock" => d.lock_now(), _ => {} } d.run_cmds(); redraw = true; tick = Instant::now(); continue
        }
        let mut p: Vec<libc::pollfd> = inp.fds().into_iter().chain([pipe]).map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
        let moving = d.moving(); let due = frame + Duration::from_millis(15); let wait = if redraw { 0 } else if moving { due.saturating_duration_since(Instant::now()).as_millis() as i32 } else { (tick + Duration::from_millis(1000)).min(blink + Duration::from_millis(550)).saturating_duration_since(Instant::now()).as_millis() as i32 + 1 };
        unsafe { libc::poll(p.as_mut_ptr(), p.len() as _, wait); }
        let before = (d.cx.mouse, d.cx.cursor); let round = Instant::now(); let evs = input::merge(inp.read(size)); if evs.iter().any(|e| matches!(e, Event::Key(_) | Event::Down { .. } | Event::Wheel { .. })) { power::busy() } let t0 = Instant::now(); let key = evs.iter().any(|e| matches!(e, Event::Key(k) if k.ch.is_some())); for e in evs { redraw |= d.event(e, size) } if key { typed = Some(t0) }
        let mut b = [0u8; 256]; if unsafe { libc::read(pipe, b.as_mut_ptr() as _, 256) } > 0 { redraw |= d.event(Event::Tick, size) }
        if tick.elapsed().as_millis() >= 1000 { tick = Instant::now(); inp.tick(); redraw |= d.tick() } if blink.elapsed().as_millis() >= 550 { blink = Instant::now(); redraw |= d.blink() }
        if d.moving() && frame.elapsed().as_millis() >= 14 { redraw = true }
        if !redraw && before != (d.cx.mouse, d.cx.cursor) { scr.pointer(d.cx.mouse.0, d.cx.mouse.1, d.cx.cursor) }
        if before.0 != d.cx.mouse { moved = inp.late() } let t = round.elapsed(); if t.as_millis() > 15 { perf::page("busy, not looking", t) }
    }
}
/// Run without a screen from a script of clicks and keys, saving screenshots. Used for testing.
fn headless(size: &str, script: &str) -> i32 {
    let pipe = unsafe { let mut p = [0i32; 2]; libc::pipe2(p.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC); set_wake(p[1]); p[0] }; let take_wake = || { let mut b = [0u8; 256]; unsafe { libc::read(pipe, b.as_mut_ptr() as _, 256) > 0 } };
    ctl::listen(); net::watch::start(); let (w, h) = size.split_once('x').unwrap(); let (w, h) = (w.parse().unwrap(), h.parse().unwrap()); let mut c = Canvas::new(w, h); let mut d = Desktop::new(); let sz = (w, h);
    for l in std::fs::read_to_string(script).unwrap().lines() {
        let (cmd, a) = l.split_once(' ').unwrap_or((l, "")); let n: Vec<i32> = a.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        match cmd {
            "type" => for ch in a.chars() { d.event(Event::Key(Key { code: if ch == ' ' { 57 } else { 200 }, ch: Some(ch), ctrl: false, shift: false, alt: false }), sz); },
            // Types at a steady pace like a person, and reports how long each letter took to show.
            "pace" => { let mut v: Vec<f64> = vec![]; let t0 = Instant::now(); for (i, ch) in a.chars().enumerate() { let due = t0 + Duration::from_millis(i as u64 * 110); while Instant::now() < due { std::thread::sleep(Duration::from_millis(3)); if take_wake() && d.event(Event::Tick, sz) { d.draw(&mut c) } } let k = Key { code: if ch == ' ' { 57 } else { 200 }, ch: Some(ch), ctrl: false, shift: false, alt: false }; d.event(Event::Key(k), sz); d.draw(&mut c); v.push((Instant::now() - due).as_secs_f64() * 1e3); d.event(Event::KeyUp(k.code), sz); } v.sort_by(f64::total_cmp); println!("typing: middle {:.0} ms, worst {:.0} ms, over 50 ms: {} of {}", v[v.len() / 2], v[v.len() - 1], v.iter().filter(|x| **x > 50.0).count(), v.len()) }
            "key" => { let mut k = Key { code: 200, ch: None, ctrl: false, shift: false, alt: false }; for p in a.split('+') { match p { "print" => k.code = 99, "volup" => k.code = 115, "ctrl" => k.ctrl = true, "shift" => k.shift = true, "alt" => k.alt = true, "enter" => k.code = key::ENTER, "esc" => k.code = key::ESC, "back" => k.code = key::BACK, "del" => k.code = key::DEL, "tab" => k.code = key::TAB, "up" => k.code = key::UP, "down" => k.code = key::DOWN, "left" => k.code = key::LEFT, "right" => k.code = key::RIGHT, "home" => k.code = key::HOME, "end" => k.code = key::END, "pgdn" => k.code = key::PGDN, "pgup" => k.code = key::PGUP, "super" => k.code = 125, p => k.ch = p.chars().next() } } d.event(Event::Key(k), sz); d.event(Event::KeyUp(k.code), sz); }
            "click" | "dclick" => { d.draw(&mut c); d.event(Event::Move { x: n[0], y: n[1], drag: false }, sz); d.event(Event::Down { x: n[0], y: n[1], right: false, clicks: 1, shift: false }, sz); d.event(Event::Up { x: n[0], y: n[1] }, sz); if cmd == "dclick" { d.draw(&mut c); d.event(Event::Down { x: n[0], y: n[1], right: false, clicks: 2, shift: false }, sz); d.event(Event::Up { x: n[0], y: n[1] }, sz); } }
            "rclick" => { d.draw(&mut c); d.event(Event::Down { x: n[0], y: n[1], right: true, clicks: 1, shift: false }, sz); d.event(Event::Up { x: n[0], y: n[1] }, sz); }
            "drag" => { d.draw(&mut c); d.event(Event::Move { x: n[0], y: n[1], drag: false }, sz); d.event(Event::Down { x: n[0], y: n[1], right: false, clicks: 1, shift: false }, sz); d.event(Event::Move { x: n[2], y: n[3], drag: true }, sz); if n.len() > 4 { d.draw(&mut c); continue } d.event(Event::Up { x: n[2], y: n[3] }, sz); }
            // Let a dragged window go, after moving it there a bit at a time like a hand would.
            "carry" => { for k in 1..=n[4] { d.event(Event::Move { x: n[0] + (n[2] - n[0]) * k / n[4], y: n[1] + (n[3] - n[1]) * k / n[4], drag: true }, sz); std::thread::sleep(Duration::from_millis(16)); d.draw(&mut c) } }
            "hold" => { d.draw(&mut c); d.event(Event::Move { x: n[0], y: n[1], drag: false }, sz); d.event(Event::Down { x: n[0], y: n[1], right: false, clicks: 1, shift: false }, sz); }
            "let" => { d.event(Event::Up { x: n[0], y: n[1] }, sz); } "settle" => { let t = Instant::now(); let mut k = 0; while d.moving() && t.elapsed().as_secs() < 5 { std::thread::sleep(Duration::from_millis(12)); d.draw(&mut c); k += 1 } println!("settled after {} ms, {k} pictures", t.elapsed().as_millis()) }
            "sup" => { d.event(Event::Key(Key { code: 125, ch: None, ctrl: false, shift: false, alt: false }), sz); let (code, ch) = match a { "left" => (key::LEFT, None), "right" => (key::RIGHT, None), "up" => (key::UP, None), "down" => (key::DOWN, None), a => (200, a.chars().next()) }; d.event(Event::Key(Key { code, ch, ctrl: false, shift: false, alt: false }), sz); d.event(Event::KeyUp(125), sz); }
            "where" => println!("{}", d.places()), "ctl" => { ctl::push(a); d.event(Event::Tick, sz); }
            "move" => { d.draw(&mut c); d.event(Event::Move { x: n[0], y: n[1], drag: false }, sz); }
            "wheel" => { d.draw(&mut c); d.event(Event::Wheel { x: w / 2, y: h / 2, dy: n[0] }, sz); }
            "wait" => { let t = Instant::now(); while (t.elapsed().as_millis() as i32) < n[0] { std::thread::sleep(Duration::from_millis(30)); if d.event(Event::Tick, sz) { d.draw(&mut c) } } }
            "open" => { d.cx.cmds.push(Cmd::File(a.into())); d.run_cmds() } "web" => { d.cx.cmds.push(Cmd::Web(a.into())); d.run_cmds() }
            "lap" => { thread_local! { static T: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }; } T.with(|t| { if let Some(x) = t.get() { println!("lap {} {:.1} ms", a, x.elapsed().as_secs_f64() * 1000.0) } t.set(Some(Instant::now())) }) }
            "time" => { let t = Instant::now(); for _ in 0..20 { d.draw(&mut c) } println!("draw {:.2} ms", t.elapsed().as_secs_f64() * 50.0) }
            "shot" => { d.cx.blink = true; d.draw(&mut c); let b: Vec<u8> = c.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect(); image::save_buffer(a, &b, w as u32, h as u32, image::ColorType::Rgb8).unwrap() }
            _ => {}
        }
        d.draw(&mut c); if d.exit.is_some() { return 0 }
    } 0
}
fn main() {
    // A roomy stack: deeply nested web pages are laid out recursively. Only used pages cost memory.
    let r = std::thread::Builder::new().stack_size(64 << 20).spawn(run).unwrap().join(); std::process::exit(r.unwrap_or(3))
}
