//! "Flathub apps": search Flathub, install, open and remove desktop apps with Flatpak. Flatpak itself comes as an optional
//! add-on (build-flatpak.sh) and runs through `full fp`, so the apps show in the full browser's screen.
use crate::gfx::*; use crate::ui::*; use std::sync::{Arc, Mutex};

#[derive(Clone, Default)] pub struct Hit { pub id: String, pub name: String, pub summary: String, pub dev: String }
#[derive(Clone, Copy, PartialEq)] enum Js { Wait, Run, Done, Fail }
#[derive(Clone)] struct Job { what: &'static str, id: String, st: Js, line: String }
#[derive(Default)] struct St { hits: Vec<Hit>, mine: Vec<Hit>, jobs: Vec<Job>, running: bool, pid: i32, cancel: bool, err: String, searching: bool, looked: bool }
static ST: std::sync::LazyLock<Arc<Mutex<St>>> = std::sync::LazyLock::new(Default::default);

/// Shown before anything is searched for.
const POPULAR: [(&str, &str, &str); 10] = [("com.valvesoftware.Steam", "Steam", "Games, with Proton to play Windows games"), ("com.mojang.Minecraft", "Minecraft", "The official Minecraft launcher"), ("org.prismlauncher.PrismLauncher", "Prism Launcher", "Minecraft with mods, and several versions side by side"),
    ("com.discordapp.Discord", "Discord", "Chat, voice and video with friends"), ("com.spotify.Client", "Spotify", "Music and podcasts"), ("com.visualstudio.code", "Visual Studio Code", "Microsoft's code editor"), ("com.obsproject.Studio", "OBS Studio", "Record and stream your screen"),
    ("org.gimp.GIMP", "GIMP", "Edit photos and pictures"), ("org.libreoffice.LibreOffice", "LibreOffice", "Documents, spreadsheets and slides"), ("org.videolan.VLC", "VLC", "Plays almost any video or music file")];
/// Flatpak app names only: letters, digits, dots, dashes and underscores, as they go through scripts.
pub fn good_id(id: &str) -> bool { id.len() < 200 && id.contains('.') && id.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) }
fn fp(args: &[&str]) -> std::process::Command { let mut c = std::process::Command::new("/bin/full"); c.arg("fp").args(args).stdin(std::process::Stdio::null()); c }

// ------------------------------------------------------------ a small JSON reader, for Flathub's answers
#[derive(Debug, Clone, PartialEq)] pub enum J { Null, B(bool), N(f64), S(String), A(Vec<J>), O(Vec<(String, J)>) }
impl J { pub fn get(&self, k: &str) -> Option<&J> { if let J::O(v) = self { v.iter().find(|x| x.0 == k).map(|x| &x.1) } else { None } } pub fn s(&self) -> String { if let J::S(s) = self { s.clone() } else { String::new() } } }
pub fn json(t: &str) -> Option<J> { let b: Vec<char> = t.chars().collect(); let mut i = 0; let v = val(&b, &mut i)?; Some(v) }
fn ws(b: &[char], i: &mut usize) { while *i < b.len() && b[*i].is_whitespace() { *i += 1 } }
fn val(b: &[char], i: &mut usize) -> Option<J> { ws(b, i); match *b.get(*i)? {
    '{' => { *i += 1; let mut v = vec![]; loop { ws(b, i); if b.get(*i) == Some(&'}') { *i += 1; break } let J::S(k) = val(b, i)? else { return None }; ws(b, i); if b.get(*i) != Some(&':') { return None } *i += 1; v.push((k, val(b, i)?)); ws(b, i); match b.get(*i)? { ',' => *i += 1, '}' => { *i += 1; break } _ => return None } } Some(J::O(v)) }
    '[' => { *i += 1; let mut v = vec![]; loop { ws(b, i); if b.get(*i) == Some(&']') { *i += 1; break } v.push(val(b, i)?); ws(b, i); match b.get(*i)? { ',' => *i += 1, ']' => { *i += 1; break } _ => return None } } Some(J::A(v)) }
    '"' => { *i += 1; let mut s = String::new(); loop { let c = *b.get(*i)?; *i += 1; match c { '"' => break, '\\' => { let e = *b.get(*i)?; *i += 1; match e { 'n' => s.push('\n'), 't' => s.push('\t'), 'r' => {} 'b' | 'f' => {} 'u' => { let h: String = b.get(*i..*i + 4)?.iter().collect(); *i += 4; let mut n = u32::from_str_radix(&h, 16).ok()?;
            if (0xD800..0xDC00).contains(&n) && b.get(*i) == Some(&'\\') && b.get(*i + 1) == Some(&'u') { let l: String = b.get(*i + 2..*i + 6)?.iter().collect(); if let Ok(l) = u32::from_str_radix(&l, 16) { *i += 6; n = 0x10000 + ((n - 0xD800) << 10) + (l.wrapping_sub(0xDC00) & 0x3ff) } } s.push(char::from_u32(n).unwrap_or('?')) } e => s.push(e) } } c => s.push(c) } } Some(J::S(s)) }
    't' => { *i += 4; Some(J::B(true)) } 'f' => { *i += 5; Some(J::B(false)) } 'n' => { *i += 4; Some(J::Null) }
    _ => { let st = *i; while *i < b.len() && (b[*i].is_ascii_digit() || "+-.eE".contains(b[*i])) { *i += 1 } if *i == st { return None } b[st..*i].iter().collect::<String>().parse().ok().map(J::N) } } }

// ------------------------------------------------------------ the work, each in a thread of its own
fn search(q: String) { { let mut s = ST.lock().unwrap(); s.searching = true; s.err.clear(); } wake(); std::thread::spawn(move || {
    let body = format!("{{\"query\":\"{}\"}}", q.replace('\\', "").replace('"', "")); let r = crate::web::net::get("https://flathub.org/api/v2/search", Some(&body), None, "application/json", 4 << 20);
    let mut s = ST.lock().unwrap(); s.searching = false; match r { Ok(r) if r.status == 200 => { let hits = json(&String::from_utf8_lossy(&r.body)).and_then(|j| j.get("hits").cloned()); s.hits = match hits { Some(J::A(v)) => v.iter().filter(|h| h.get("type").map_or(true, |t| t.s() == "desktop-application")).map(|h| Hit { id: h.get("app_id").map(J::s).unwrap_or_default(), name: h.get("name").map(J::s).unwrap_or_default(), summary: h.get("summary").map(J::s).unwrap_or_default(), dev: h.get("developer_name").map(J::s).unwrap_or_default() }).filter(|h| good_id(&h.id)).take(30).collect(), _ => vec![] }; if s.hits.is_empty() { s.err = "Nothing found on Flathub for that.".into() } }
        Ok(r) => s.err = format!("Flathub answered with error {}.", r.status), Err(e) => s.err = e } drop(s); wake() }); }
fn refresh() { std::thread::spawn(|| { let o = fp(&["list", "--app", "--columns=application,name"]).output(); let mut s = ST.lock().unwrap(); s.looked = true; if let Ok(o) = o { if o.status.success() { s.mine = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| { let (id, n) = l.split_once('\t').unwrap_or((l, l)); good_id(id.trim()).then(|| Hit { id: id.trim().into(), name: n.trim().into(), ..Default::default() }) }).collect(); crate::settings::put("flathub_mine", &s.mine.iter().map(|h| format!("{}\t{}", h.id, h.name.replace(['\t', '|'], " "))).collect::<Vec<_>>().join("|")); } } drop(s); wake() }); }
/// An installed app's own icon at `px` pixels, from what Flatpak puts in its exports folder (PNG sizes only), kept in
/// ~/system/icons too so it still shows when Wisp's extra space isn't attached. None: fall back to the plain icon.
pub fn app_icon(id: &str, px: u32) -> Option<Arc<Image>> {
    static ICONS: Mutex<Vec<(String, u32, Option<Arc<Image>>)>> = Mutex::new(vec![]);
    if let Some(e) = ICONS.lock().unwrap().iter().find(|e| e.0 == id && e.1 == px) { return e.2.clone() }
    let cache = std::path::PathBuf::from("/usb/system/icons").join(format!("{id}.png")); let mut data = None;
    'find: for base in ["/data/flatpak", "/disk/data/flatpak"] { for sz in ["128x128", "256x256", "64x64", "512x512", "96x96", "48x48"] { if let Ok(d) = std::fs::read(format!("{base}/exports/share/icons/hicolor/{sz}/apps/{id}.png")) { let _ = std::fs::create_dir_all("/usb/system/icons"); if std::fs::read(&cache).ok().as_deref() != Some(&d[..]) { let _ = std::fs::write(&cache, &d); } data = Some(d); break 'find } } }
    let im = data.or_else(|| std::fs::read(&cache).ok()).and_then(|d| Image::decode(&d)).map(|i| Arc::new(i.scaled(px as usize, px as usize)));
    let mut v = ICONS.lock().unwrap(); if v.len() > 64 { v.clear() } v.push((id.to_string(), px, im.clone())); im }
/// The installed Flathub apps, for the Apps window: (id, name). Remembered between starts, so they show at once (and with no network);
/// looked up afresh the first time it's asked each run, and after every install or removal (refresh above).
pub fn mine() -> Vec<(String, String)> { use std::sync::atomic::{AtomicBool, Ordering::Relaxed}; static ASKED: AtomicBool = AtomicBool::new(false);
    if crate::packs::version("flatpak").is_none() { return vec![] } if !ASKED.swap(true, Relaxed) { refresh() }
    let s = ST.lock().unwrap(); if s.looked { return s.mine.iter().map(|h| (h.id.clone(), if h.name.is_empty() { h.id.clone() } else { h.name.clone() })).collect() } drop(s);
    crate::settings::get("flathub_mine").unwrap_or_default().split('|').filter_map(|e| { let (i, n) = e.split_once('\t')?; good_id(i).then(|| (i.to_string(), n.to_string())) }).collect() }
/// Install or remove, showing flatpak's progress line by line.
/// The download queue: Install, Update all and Remove add a job; one runs at a time (several at once only slows them all
/// down, and on mobile data makes each likelier to fail). A job that stops moving for 2 minutes is stopped and marked
/// failed, so nothing hangs for ever; Retry starts it again (Flatpak keeps what it already fetched). Everything is
/// also written to /tmp/flatpak.log, so the hardware report shows what went wrong.
fn work(what: &'static str, id: String) {
    { let mut s = ST.lock().unwrap(); if s.jobs.iter().any(|j| j.id == id && j.what == what && matches!(j.st, Js::Wait | Js::Run)) { return }
      s.jobs.retain(|j| !(j.id == id && matches!(j.st, Js::Done | Js::Fail))); s.jobs.push(Job { what, id, st: Js::Wait, line: "Waiting its turn".into() }); if s.running { return } s.running = true; }
    wake(); std::thread::spawn(runner);
}
/// The first other USB stick plugged in (Wisp shows them under /media), for copying apps.
fn usb_stick() -> Option<String> { let mut v: Vec<String> = std::fs::read_dir("/media").ok()?.flatten().filter(|e| e.path().is_dir()).map(|e| e.path().to_string_lossy().into_owned()).collect(); v.sort(); v.into_iter().find(|p| std::fs::read_to_string("/proc/mounts").map_or(false, |m| m.lines().any(|l| l.split(' ').nth(1) == Some(p.as_str())))) }
fn log(t: &str) { use std::io::Write; if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/tmp/flatpak.log") { let _ = writeln!(f, "{t}"); } }
fn runner() { loop {
    let job = { let mut s = ST.lock().unwrap(); match s.jobs.iter_mut().find(|j| j.st == Js::Wait) { Some(j) => { j.st = Js::Run; j.line = match j.what { "install" => "Starting… the first app also fetches a shared base, which can take a while.".into(), "update" => "Looking for updates…".into(), "usb-out" => "Copying your apps and what they need to the stick… this can take a while".into(), "usb-in" => "Installing from the stick… only small lists come over the network".into(), _ => "Removing…".into() }; let j2 = j.clone(); s.cancel = false; j2 } None => { s.running = false; drop(s); wake(); return } } };
    wake(); let (ok, why) = run(&job); if ok && job.what == "uninstall" { let _ = fp(&["uninstall", "-y", "--noninteractive", "--unused"]).output(); }
    { let mut s = ST.lock().unwrap(); let cancelled = s.cancel; if let Some(j) = s.jobs.iter_mut().find(|j| j.id == job.id && j.what == job.what && j.st == Js::Run) {
        if cancelled { j.st = Js::Fail; j.line = "Cancelled".into() } else if ok { j.st = Js::Done; j.line = match job.what { "install" => "Installed. Press Open to start it.".into(), "update" => "Everything is up to date.".into(), "usb-out" => "Copied. Plug the stick into the other PC and press Install from a USB stick.".into(), "usb-in" => "Installed from the stick.".into(), _ => "Removed.".into() } } else { j.st = Js::Fail; j.line = why } } s.pid = 0; }
    refresh(); wake();
} }
fn run(job: &Job) -> (bool, String) {
    use std::io::Read; use std::os::unix::process::CommandExt; let id = job.id.as_str();
    let usb = job.what.starts_with("usb"); let (mut own, repo) = (vec![], format!("{id}/.ostree/repo"));
    if usb { if crate::full::running() { return (false, "Close the full browser first (Super+Q in it), then try again.".into()) }
        // Copying by USB needs Flathub's collection name, which Flatpak doesn't set by itself (it changes nothing else).
        let _ = fp(&["remote-modify", "--collection-id=org.flathub.Stable", "flathub"]).output();
        let list = format!("{id}/.ostree/wisp-apps.txt");
        if job.what == "usb-out" { let apps: Vec<String> = ST.lock().unwrap().mine.iter().map(|h| h.id.clone()).collect(); if apps.is_empty() { return (false, "There are no apps to copy yet.".into()) } let _ = std::fs::create_dir_all(format!("{id}/.ostree")); if std::fs::write(&list, apps.join("\n") + "\n").is_err() { return (false, "Couldn't write to the stick. Is it full or read-only?".into()) } own = ["create-usb", "--allow-partial", id].iter().map(|s| s.to_string()).chain(apps).collect() }
        else { let apps: Vec<String> = std::fs::read_to_string(&list).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| good_id(l)).collect(); if apps.is_empty() || !std::path::Path::new(&repo).exists() { return (false, "That stick has no apps copied by Wisp on it.".into()) } own = ["install", "-y", "--noninteractive", &format!("--sideload-repo={repo}"), "flathub"].iter().map(|s| s.to_string()).chain(apps).collect() } }
    let args: Vec<&str> = if usb { own.iter().map(|s| s.as_str()).collect() } else { match job.what { "install" => vec!["install", "-y", "--noninteractive", "flathub", id], "update" => vec!["update", "-y", "--noninteractive"], _ => vec!["uninstall", "-y", "--noninteractive", id] } };
    log(&format!("== {} {} {}", job.what, id, crate::clock::stamp(crate::clock::now())));
    let mut ch = match fp(&args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).process_group(0).spawn() { Ok(c) => c, Err(e) => { log(&e.to_string()); return (false, format!("Couldn't start: {e}")) } };
    let pid = ch.id() as i32; ST.lock().unwrap().pid = pid;
    let last = std::sync::Arc::new(std::sync::Mutex::new(std::time::Instant::now())); let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // Flatpak prints nothing while it downloads, so "moving" means data still arriving over the network (all cards
    // together), and the line under the app shows how much and how fast.
    if !usb { let (last, done) = (last.clone(), done.clone()); std::thread::spawn(move || { let start = rx(); let mut prev = start; let mut quiet = 0u64;
        while !done.load(std::sync::atomic::Ordering::Relaxed) { std::thread::sleep(std::time::Duration::from_secs(5)); let now = rx(); let got = now.saturating_sub(prev); prev = now;
            if got > 32 * 1024 { *last.lock().unwrap() = std::time::Instant::now(); quiet = 0; let total = now.saturating_sub(start) as f64 / 1e6; let mut s = ST.lock().unwrap(); if let Some(j) = s.jobs.iter_mut().find(|j| j.st == Js::Run) { let head = j.line.split("  ·  ").next().unwrap_or("").to_string(); j.line = format!("{head}  ·  {total:.0} MB downloaded, {:.0} KB/s", got as f64 / 5.0 / 1024.0) } drop(s); wake() } else { quiet += 5 }
            if last.lock().unwrap().elapsed() > std::time::Duration::from_secs(120) { log(&format!("-- nothing arrived for 2 minutes ({} MB in all), stopping it", now.saturating_sub(start) / 1_000_000)); unsafe { libc::kill(-pid, libc::SIGTERM); } ST.lock().unwrap().err = "stalled".into(); break } } }); }
    let mut err = ch.stderr.take().unwrap(); let l2 = last.clone(); let eh = std::thread::spawn(move || { let mut t = String::new(); let mut b = [0u8; 4096]; loop { let n = err.read(&mut b).unwrap_or(0); if n == 0 { break } *l2.lock().unwrap() = std::time::Instant::now(); t.push_str(&String::from_utf8_lossy(&b[..n])); } t });
    let mut out = ch.stdout.take().unwrap(); let mut b = [0u8; 4096]; let mut pend = String::new(); let mut prev = String::new();
    loop { let n = out.read(&mut b).unwrap_or(0); if n == 0 { break } pend.push_str(&String::from_utf8_lossy(&b[..n]));
        while let Some(p) = pend.find(['\r', '\n']) { let l: String = pend[..p].trim().into(); pend = pend[p + 1..].into(); if l.is_empty() || l == prev { continue } prev = l.clone(); *last.lock().unwrap() = std::time::Instant::now();
            if !l.contains('%') { log(&l) } { let mut s = ST.lock().unwrap(); if let Some(j) = s.jobs.iter_mut().find(|j| j.st == Js::Run) { j.line = l } } wake() } }
    let st = ch.wait(); done.store(true, std::sync::atomic::Ordering::Relaxed); let e = eh.join().unwrap_or_default(); for l in e.lines().filter(|l| !l.trim().is_empty()) { log(l) }
    let good = st.map_or(false, |s| s.success()); if good { log("-- done"); return (true, String::new()) }
    let stalled = { let mut s = ST.lock().unwrap(); let x = s.err == "stalled"; if x { s.err.clear() } x };
    let why = if stalled { "Nothing arrived over the network for 2 minutes. Press Retry: it carries on from what it already has. Settings > Wi-Fi and network > Test the connection shows whether the connection keeps dropping.".to_string() } else { let l = e.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("it stopped early").trim().trim_start_matches("error:").trim().to_string(); format!("Couldn't {} it: {l}", job.what) };
    log(&format!("-- failed: {why}")); (false, why)
}
/// Bytes received by every network card so far.
fn rx() -> u64 { std::fs::read_dir("/sys/class/net").map(|r| r.flatten().filter(|e| e.file_name() != "lo").filter_map(|e| std::fs::read_to_string(e.path().join("statistics/rx_bytes")).ok()?.trim().parse::<u64>().ok()).sum()).unwrap_or(0) }
fn cancel(id: &str) { let mut s = ST.lock().unwrap(); let mut kill = false; s.jobs.retain(|j| !(j.id == id && j.st == Js::Wait)); if s.jobs.iter().any(|j| j.id == id && j.st == Js::Run) { kill = true; s.cancel = true } let pid = s.pid; drop(s); if kill && pid > 0 { unsafe { libc::kill(-pid, libc::SIGTERM); } } wake() }
fn retry(i: usize) { let j = ST.lock().unwrap().jobs.get(i).cloned(); if let Some(j) = j { work(j.what, j.id) } }
fn clear_done() { ST.lock().unwrap().jobs.retain(|j| matches!(j.st, Js::Wait | Js::Run)); wake() }

// ------------------------------------------------------------ the window
/// Buttons name an app by its place in `ids`, which is filled again each time the window is drawn.
#[derive(Clone, Copy, PartialEq)] enum Act { Box, Find, Update, Get(usize), Open(usize), Drop(usize), Yes(usize), Stop(usize), Again(usize), Clear, UsbOut, UsbIn }
pub struct Flathub { hits: Hits<Act>, ids: Vec<String>, /** a plugged-in stick, for copying apps */ stick: Option<String>, q: Field, focus: bool, sure: Option<String>, scroll: i32, tall: i32 }
impl Flathub { pub fn new() -> Flathub { refresh(); Flathub { hits: Hits::default(), ids: vec![], stick: None, q: Field::new(""), focus: true, sure: None, scroll: 0, tall: 0 } } }
impl App for Flathub {
    fn title(&self) -> String { "Flathub apps".into() }
    fn icon(&self) -> Icon { Icon::Apps }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        self.hits.clear(); self.ids.clear(); cx.cursor = Cursor::Arrow; c.fill(a, col::paper()); let w = (a.w - s(48)).min(s(860)); let x = a.x + (a.w - w) / 2; self.scroll = self.scroll.clamp(0, (self.tall - a.h).max(0)); let top = a.y - self.scroll; let mut y = top + s(44); let old = c.push_clip(a);
        let st = ST.lock().unwrap(); c.text(x as f32, y as f32, "Flathub apps", ui(22.0).b(), col::ink()); y += s(12);
        c.text_fit(x as f32, (y + s(16)) as f32, "Desktop apps from Flathub. They open in the full browser's screen and are kept in Wisp's extra space.", ui(13.0), col::soft(), w as f32); y += s(32);
        let fr = Rect::new(x, y, w - s(120), s(38)); c.boxed(fr, s(8), s(1), if self.focus { col::acc() } else { col::line() }, col::paper()); self.q.draw(c, Rect::new(fr.x + s(12), fr.y, fr.w - s(24), fr.h), ui(15.0), self.focus, "Search Flathub, such as GIMP or VS Code", cx.blink); self.hits.add(fr, Act::Box);
        let b = Rect::new(x + w - s(108), y, s(108), s(38)); button(c, cx, b, if st.searching { "Searching…" } else { "Search" }, true); self.hits.add(b, Act::Find); y += s(54);
        // Copy apps by USB stick: no big downloads on the other PC (or on mobile data).
        self.stick = usb_stick(); if let Some(p) = &self.stick { let has = std::path::Path::new(&format!("{p}/.ostree/wisp-apps.txt")).exists(); let n = p.rsplit('/').next().unwrap_or(""); let r = Rect::new(x, y, w, s(52)); c.round(r, s(10), col::panel()); let mut bx = r.x + r.w - s(12);
            let mut btns: Vec<(&str, Act)> = vec![]; if has { btns.push(("Install from it", Act::UsbIn)) } if !st.mine.is_empty() { btns.push(("Copy my apps to it", Act::UsbOut)) } for (t, act) in btns { let bw = width(t, ui(13.5)) as i32 + s(26); bx -= bw; let b = Rect::new(bx, r.y + s(10), bw, s(32)); button(c, cx, b, t, act == Act::UsbIn); self.hits.add(b.inter(a), act); bx -= s(8) }
            c.text_fit(r.x as f32 + sf(16.0), r.y as f32 + sf(31.0), &format!("USB stick \u{201c}{n}\u{201d}{}", if has { ": has apps copied from another PC" } else { ": copy your apps to it, to install on another PC without downloading" }), ui(13.0), col::soft(), (bx - r.x - s(20)) as f32); y += s(62) }
        // the downloads: what's waiting, what's going, what finished or failed
        if !st.jobs.is_empty() { c.text(x as f32, (y + s(14)) as f32, "Downloads", ui(16.0).b(), col::ink());
            if st.jobs.iter().any(|j| matches!(j.st, Js::Done | Js::Fail)) { let t = "Clear finished"; let bw = width(t, ui(13.5)) as i32 + s(26); let b = Rect::new(x + w - bw, y - s(4), bw, s(30)); button(c, cx, b, t, false); self.hits.add(b.inter(a), Act::Clear) } y += s(28);
            for (i, j) in st.jobs.iter().enumerate() { let r = Rect::new(x, y, w, s(56)); c.round(r, s(10), match j.st { Js::Run => col::acc_soft(), _ => col::panel() });
                let name = st.mine.iter().chain(st.hits.iter()).find(|h| h.id == j.id).map(|h| h.name.clone()).or_else(|| POPULAR.iter().find(|p| p.0 == j.id).map(|p| p.1.to_string())).unwrap_or_else(|| match j.what { "update" => "Update all".into(), "usb-out" => format!("your apps to {}", j.id.rsplit('/').next().unwrap_or("")), "usb-in" => format!("apps from {}", j.id.rsplit('/').next().unwrap_or("")), _ => j.id.clone() });
                let verb = match (j.st, j.what) { (Js::Wait, _) => "Waiting", (Js::Run, "install") => "Installing", (Js::Run, "update") => "Updating", (Js::Run, "usb-out") => "Copying", (Js::Run, "usb-in") => "Installing", (Js::Run, _) => "Removing", (Js::Done, _) => "Done", (Js::Fail, _) => "Stopped" };
                let (bt, act) = match j.st { Js::Wait | Js::Run => ("Cancel", Act::Stop(i)), Js::Fail => ("Retry", Act::Again(i)), Js::Done => ("", Act::Clear) };
                let mut room = w as f32 - sf(32.0); if !bt.is_empty() { let bw = width(bt, ui(13.5)) as i32 + s(26); let b = Rect::new(r.x + r.w - s(12) - bw, r.y + s(12), bw, s(32)); button(c, cx, b, bt, j.st == Js::Fail); self.hits.add(b.inter(a), act); room -= (bw + s(12)) as f32 }
                c.text_fit(r.x as f32 + sf(16.0), r.y as f32 + sf(23.0), &format!("{verb}: {name}"), ui(14.0).b(), col::ink(), room); c.text_fit(r.x as f32 + sf(16.0), r.y as f32 + sf(44.0), &j.line, ui(12.5), if j.st == Js::Fail { col::bad() } else { col::soft() }, room); y += s(64) }
            y += s(8) }
        if !st.err.is_empty() && st.err != "stalled" { c.text_fit(x as f32, (y + s(4)) as f32, &st.err, ui(13.0), col::bad(), w as f32); y += s(26) }
        let mine = |id: &str| st.mine.iter().any(|m| m.id == id); let queued = |id: &str| st.jobs.iter().position(|j| j.id == id && matches!(j.st, Js::Wait | Js::Run)); let busy = st.jobs.iter().any(|j| j.what == "update" && matches!(j.st, Js::Wait | Js::Run)); let hits = &mut self.hits; let ids = &mut self.ids; let sure = self.sure.clone();
        let mut upd = None; let mut card = |c: &mut Canvas, y: &mut i32, h: &Hit, have: bool| { let r = Rect::new(x, *y, w, s(66)); c.round(r, s(10), col::panel()); icon(c, Icon::Apps, Rect::new(r.x + s(14), r.y + s(17), s(32), s(32)), col::acc()); let mut bx = r.x + r.w - s(14);
            let k = ids.len(); ids.push(h.id.clone()); let btns: Vec<(&str, Act, bool)> = if let Some(q) = queued(&h.id) { vec![("Cancel", Act::Stop(q), false)] } else if sure.as_deref() == Some(h.id.as_str()) { vec![("Yes, remove", Act::Yes(k), true)] } else if have { vec![("Remove", Act::Drop(k), false), ("Open", Act::Open(k), true)] } else { vec![("Install", Act::Get(k), true)] };
            for (t, act, main) in btns.iter().rev() { let bw = width(t, ui(14.0)) as i32 + s(30); bx -= bw; let b = Rect::new(bx, r.y + s(16), bw, s(34)); button(c, cx, b, t, *main); hits.add(b.inter(a), *act); bx -= s(8) } let room = (bx - r.x - s(66)) as f32;
            c.text_fit(r.x as f32 + sf(60.0), r.y as f32 + sf(28.0), if h.name.is_empty() { &h.id } else { &h.name }, ui(15.5).b(), col::ink(), room); let sub = if h.summary.is_empty() { h.id.clone() } else if h.dev.is_empty() { h.summary.clone() } else { format!("{}  ·  {}", h.summary, h.dev) }; c.text_fit(r.x as f32 + sf(60.0), r.y as f32 + sf(50.0), &sub, ui(13.0), col::soft(), room); *y += s(76) };
        if !st.mine.is_empty() { c.text(x as f32, (y + s(14)) as f32, "Installed", ui(16.0).b(), col::ink()); if !busy { let t = "Update all"; let bw = width(t, ui(13.5)) as i32 + s(26); let b = Rect::new(x + w - bw, y - s(4), bw, s(30)); button(c, cx, b, t, false); upd = Some(b.inter(a)); } y += s(28); for h in &st.mine { card(c, &mut y, h, true) } y += s(10) } else if !st.looked { c.text(x as f32, (y + s(14)) as f32, "Looking for installed apps…", ui(13.0), col::soft()); y += s(30) }
        if !st.hits.is_empty() { c.text(x as f32, (y + s(14)) as f32, "Found on Flathub", ui(16.0).b(), col::ink()); y += s(28); for h in &st.hits { card(c, &mut y, h, mine(&h.id)) } }
        else if st.looked { c.text(x as f32, (y + s(14)) as f32, "Popular", ui(16.0).b(), col::ink()); y += s(28); for (id, n, about) in POPULAR { if mine(id) { continue } card(c, &mut y, &Hit { id: id.into(), name: n.into(), summary: about.into(), dev: String::new() }, false) } }
        if let Some(b) = upd { self.hits.add(b, Act::Update) }
        self.tall = y + s(30) - top; c.clip = old;
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        match e {
            Event::Down { x, y, right: false, .. } => { let h = self.hits.at(x, y); if !matches!(h, Some(Act::Yes(_))) { self.sure = None } self.focus = matches!(h, Some(Act::Box | Act::Find));
                match h { Some(Act::Box) => {} Some(Act::UsbOut) => if let Some(p) = self.stick.clone() { work("usb-out", p) }, Some(Act::UsbIn) => if let Some(p) = self.stick.clone() { work("usb-in", p) }, Some(Act::Update) => work("update", String::new()), Some(Act::Find) => { let q = self.q.text(); if q.trim().len() > 1 && !ST.lock().unwrap().searching { search(q.trim().into()) } } Some(Act::Get(k)) => work("install", self.ids[k].clone()), Some(Act::Drop(k)) => self.sure = Some(self.ids[k].clone()), Some(Act::Yes(k)) => work("uninstall", self.ids[k].clone()), Some(Act::Stop(i)) => { let id = ST.lock().unwrap().jobs.get(i).map(|j| j.id.clone()); if let Some(id) = id { cancel(&id) } } Some(Act::Again(i)) => retry(i), Some(Act::Clear) => clear_done(), Some(Act::Open(k)) => { let id = &self.ids[k]; if good_id(id) { cx.cmds.push(Cmd::Full(format!("app:flatpak:{id}"))) } } None => return false } true }
            Event::Key(k) if self.focus => { if k.code == key::ENTER { let q = self.q.text(); if q.trim().len() > 1 { search(q.trim().into()) } return true } self.q.key(k, cx) }
            Event::Move { x, y, .. } => self.hits.hover(x, y), Event::Wheel { dy, .. } => { self.scroll += dy; true }
            Event::Tick => { let s = ST.lock().unwrap(); s.running || s.searching || !s.looked } _ => false }
    }
}

#[cfg(test)]
mod tests { use super::*;
    #[test] fn reads_json() { let j = json(r#"{"hits":[{"app_id":"org.gimp.GIMP","name":"GIMP \u00e9","n":1.5,"t":true,"x":null,"a":[1,"b"]}]}"#).unwrap(); let h = &j.get("hits").unwrap(); if let J::A(v) = h { assert_eq!(v[0].get("app_id").unwrap().s(), "org.gimp.GIMP"); assert_eq!(v[0].get("name").unwrap().s(), "GIMP é") } else { panic!() } }
    #[test] fn ids() { assert!(good_id("org.gimp.GIMP")); assert!(!good_id("org.gimp;rm -rf")); assert!(!good_id("nodots")) }
}
