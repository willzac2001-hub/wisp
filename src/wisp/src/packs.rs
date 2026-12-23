//! Optional apps, such as Moonlight. Each is one file kept beside the full browser, whose screen, sound and graphics
//! drivers it borrows. This part downloads, updates and removes them, and the Apps window shows them.
use crate::{files, full, gfx::*, ram, settings, ui::*}; use std::path::{Path, PathBuf}; use std::sync::Mutex;

/// What Wisp knows how to offer: its short name, its proper name, and what it's for.
pub struct App1 { pub id: &'static str, pub name: &'static str, about: &'static str, how: &'static str, /** the website that the older, website-only version of it opened */ web: Option<&'static str> }
pub const KNOWN: [App1; 4] = [App1 { id: "python", name: "Python", about: "Write and run Python apps. They can use packages, and work offline.", how: "Needs nothing else. On a stick, it and its packages go in the empty space at the end.", web: None },
    App1 { id: "moonlight", name: "Moonlight", about: "Play your gaming PC's games on this one, over your home network.", how: "Put Sunshine on the gaming PC first. Ctrl+Alt+Shift+Q leaves a game.", web: None },
    App1 { id: "stremio", name: "Stremio", about: "Films, series and channels in one place, in a window of its own.", how: "Includes Stremio's streaming server. The first time, press Allow when it asks about other apps on this device.", web: Some("https://web.stremio.com/") },
    App1 { id: "flatpak", name: "Flathub apps", about: "Thousands of desktop apps, such as GIMP, LibreOffice, OBS and VS Code.", how: "Needs Wisp's extra space. The first app also fetches a shared base of 0.5 to 1 GB.", web: None }];
#[derive(Default, Clone)] pub struct State { pub busy: Option<&'static str>, /** which app `line` is about */ about: Option<&'static str>, pub line: String, pub done: f32, /** how far each one's download is known: name, version, size, checksum */ list: Vec<(String, String, u64, String)> }
pub static STATE: Mutex<State> = Mutex::new(State { busy: None, about: None, line: String::new(), done: 0.0, list: vec![] });

pub fn known(id: &str) -> Option<&'static App1> { KNOWN.iter().find(|a| a.id == id) }
pub fn version(id: &str) -> Option<String> { settings::get(&format!("app_{id}")).filter(|v| !v.is_empty()) }
/// The address to open, for anyone who added Stremio when it was only its website and hasn't updated it.
pub fn site(id: &str) -> Option<&'static str> { if version(id)? == "web" { known(id)?.web } else { None } }
pub fn installed() -> Vec<&'static App1> { KNOWN.iter().filter(|a| version(a.id).is_some()).collect() }
fn newer(id: &str) -> bool { let s = STATE.lock().unwrap(); s.list.iter().any(|l| l.0 == id && version(id).map_or(false, |v| v != l.1)) }
/// Read the list of apps: "app NAME VERSION SIZE CHECKSUM TITLE" on each line.
fn parse(t: &str) -> Result<Vec<(String, String, u64, String)>, String> {
    if t.lines().next() != Some("wisp-apps 1") { return Err("that address doesn't hold any apps".into()) } let mut v = vec![];
    for l in t.lines().filter_map(|l| l.strip_prefix("app ")) { let f: Vec<&str> = l.split_whitespace().collect(); if f.len() < 4 || f[3].len() != 64 || !f[3].bytes().all(|b| b.is_ascii_hexdigit()) { return Err("the list of apps is damaged".into()) } v.push((f[0].into(), f[1].into(), f[2].parse().map_err(|_| "the list of apps is damaged")?, f[3].to_lowercase())) } Ok(v)
}
fn check() -> Result<(), String> {
    let r = crate::web::net::get(&format!("{}/apps.txt", crate::update::base_for("apps")?), None, None, "text/plain", 1 << 16)?; if r.status == 404 { return Err("no apps have been published at your update address yet".into()) } if r.status != 200 { return Err(format!("the download address answered with error {}", r.status)) } if !r.url.starts_with("https://") { return Err("the download address sent us somewhere insecure".into()) }
    let v = parse(&String::from_utf8_lossy(&r.body))?; STATE.lock().unwrap().list = v; Ok(())
}
/// Quietly see what's new, when the Apps window opens.
pub fn look() { std::thread::spawn(|| { let _ = check(); wake() }); }
fn install(id: &'static str, say: &dyn Fn(String, f32)) -> Result<(), String> {
    let a = known(id).ok_or("there's no such app")?; if id != "python" && full::version().is_none() { return Err("it needs the full browser's graphics and sound. Install that first".into()) } if id == "python" && crate::pyapp::busy() { return Err("close your Python apps first".into()) } if full::running() && !ram::ready() { return Err("close the full browser first (Super+Q in it)".into()) } if files::away() { return Err("the Wisp stick is unplugged".into()) }
    say(format!("Looking for {}…", a.name), 0.0); check()?; let (_, ver, size, hash) = STATE.lock().unwrap().list.iter().find(|l| l.0 == id).cloned().ok_or("it hasn't been published yet")?;
    let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); if id == "python" { match full::make_space() { Ok(()) => {} Err(e) if e == "small" => {} Err(e) => return Err(e) } } let sp = full::script(&["space"]) == 0 && full::mounted(); let d = if sp { PathBuf::from("/data/apps") } else { files::home().join("wisp/apps") }; let r = (|| {
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?; if full::free(&d) < size + (8 << 20) { return Err(format!("there isn't enough room in storage. It needs about {} MB", (size >> 20) + 8)) }
        if id == "python" { let _ = std::process::Command::new("/bin/pyrun").arg("off").status(); } let t = d.join(format!("{id}.new")); if let Err(e) = crate::update::fetch(&format!("{}/{id}.sfs", crate::update::base_for("apps")?), &t, size, &hash, &|n| say(format!("Downloading {:.0} of {:.0} MB", n as f64 / 1e6, size as f64 / 1e6), n as f32 / size as f32)) { let _ = std::fs::remove_file(&t); return Err(e) }
        std::fs::rename(&t, d.join(format!("{id}.sfs"))).map_err(|e| e.to_string())?; unsafe { libc::sync() } Ok(()) })(); if sp { full::script(&["leave"]); } r?; settings::put(&format!("app_{id}"), &ver); Ok(())
}
pub fn start(id: &'static str) {
    { let mut s = STATE.lock().unwrap(); if s.busy.is_some() { return } s.busy = Some(id); s.about = Some(id); s.line = "Starting…".into(); s.done = 0.0 }
    std::thread::spawn(move || { let r = install(id, &|l, d| { { let mut s = STATE.lock().unwrap(); if s.line == l { return } s.line = l; s.done = d } wake() }); { let mut s = STATE.lock().unwrap(); s.busy = None; s.line = match r { Ok(()) => format!("{} is ready.", known(id).unwrap().name), Err(e) => format!("Couldn't get it: {}.", e.trim_end_matches('.')) }; } wake() });
}
pub fn remove(id: &'static str) -> Result<(), String> {
    if site(id).is_some() { settings::put(&format!("app_{id}"), ""); return Ok(()) }
    if id == "python" { if crate::pyapp::busy() { return Err("Close your Python apps first".into()) } let _ = std::process::Command::new("/bin/pyrun").arg("off").status(); }
    if full::running() && id != "python" { return Err("Close the full browser's screen first".into()) } if files::away() { return Err("The Wisp stick is unplugged".into()) } if STATE.lock().unwrap().busy.is_some() { return Err("It's busy downloading".into()) }
    let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); let sp = full::script(&["space"]) == 0 && full::mounted(); if id == "flatpak" { let _ = std::fs::remove_dir_all("/data/flatpak"); }   // the Flathub apps themselves, which can be gigabytes
    for d in [PathBuf::from("/data/apps"), PathBuf::from("/ram/apps"), files::home().join("wisp/apps")] { for e in ["sfs", "new", "version"] { let _ = std::fs::remove_file(d.join(format!("{id}.{e}"))); } } if id == "python" { for d in [PathBuf::from("/data/python"), files::home().join("wisp/python")] { let _ = std::fs::remove_dir_all(d); } } if sp { full::script(&["leave"]); } settings::put(&format!("app_{id}"), ""); Ok(())
}
/// Before opening: when the browser lives in memory the app does too, so the stick can still be unplugged.
pub fn ready(id: &str) -> Result<(), String> {
    let v = version(id).ok_or("That app isn't installed")?; if !ram::ready() || v == "web" { return Ok(()) } let d = Path::new("/ram/apps"); let (to, mark) = (d.join(format!("{id}.sfs")), d.join(format!("{id}.version"))); if to.exists() && std::fs::read_to_string(&mark).map_or(false, |m| m == v) { return Ok(()) }
    if files::away() { return Err("Plug the Wisp stick back in to open this".into()) } let _g = ram::STICK.lock().unwrap_or_else(|e| e.into_inner()); let sp = full::script(&["space"]) == 0 && full::mounted();
    let r = (|| { let from = [PathBuf::from("/data/apps"), files::home().join("wisp/apps")].into_iter().map(|p| p.join(format!("{id}.sfs"))).find(|p| p.exists()).ok_or("The app's file is missing. Install it again in Apps")?; std::fs::create_dir_all(d).map_err(|e| e.to_string())?; let part = d.join(format!("{id}.part")); std::fs::copy(&from, &part).and_then(|_| std::fs::rename(&part, &to)).map_err(|e| format!("The app couldn't be read: {e}"))?; std::fs::write(&mark, &v).map_err(|e| e.to_string()) })(); if sp { full::script(&["leave"]); } r
}

#[derive(Clone, Copy, PartialEq)] enum Act { Get(usize), Open(usize), Drop(usize), Yes(usize), Browser, OpenFull, Game(usize), Mine, Rescue, Fp(usize), Flathub, Map }
pub struct Store { hits: Hits<Act>, sure: Option<usize>, scroll: i32, tall: i32, /** the Flathub apps shown, by id */ fp: Vec<String> }
impl Store { pub fn new() -> Store { look(); Store { hits: Hits::default(), sure: None, scroll: 0, tall: 0, fp: vec![] } } }
impl App for Store {
    fn title(&self) -> String { "Apps".into() }
    fn icon(&self) -> Icon { Icon::Apps }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        self.hits.clear(); cx.cursor = Cursor::Arrow; c.fill(a, col::paper()); let w = (a.w - s(48)).min(s(860)); let x = a.x + (a.w - w) / 2; self.scroll = self.scroll.clamp(0, (self.tall - a.h).max(0)); let mut y = a.y + s(44) - self.scroll; let st = STATE.lock().unwrap().clone(); let old = c.push_clip(a);
        c.text(x as f32, y as f32, "Apps", ui(22.0).b(), col::ink()); y += s(20);
        let hits = &mut self.hits; let mut card = |c: &mut Canvas, y: &mut i32, ic: Icon, name: &str, about: &str, note: &str, btns: &[(&str, Act, bool)], bar: Option<f32>| { let h = if note.is_empty() && bar.is_none() { s(66) } else { s(88) }; let r = Rect::new(x, *y, w, h); c.round(r, s(10), col::panel()); icon(c, ic, Rect::new(r.x + s(18), r.y + s(20), s(26), s(26)), col::acc()); let mut bx = r.x + r.w - s(14);
            for (t, act, main) in btns.iter().rev() { let bw = width(t, ui(14.0)) as i32 + s(30); bx -= bw; let b = Rect::new(bx, r.y + s(17), bw, s(34)); button(c, cx, b, t, *main); hits.add(b.inter(a), *act); bx -= s(8) } let room = (bx - r.x - s(66)) as f32;
            c.text_fit(r.x as f32 + sf(60.0), r.y as f32 + sf(28.0), name, ui(16.0).b(), col::ink(), room); c.text_fit(r.x as f32 + sf(60.0), r.y as f32 + sf(50.0), about, ui(13.5), col::soft(), room); if !note.is_empty() { c.text_fit(r.x as f32 + sf(60.0), r.y as f32 + sf(71.0), note, ui(13.0), col::faint(), w as f32 - sf(80.0)); } if let Some(p) = bar { let q = Rect::new(r.x + s(60), r.y + h - s(8), w - s(80), s(3)); c.fill(q, col::line()); c.fill(Rect::new(q.x, q.y, (q.w as f32 * p.clamp(0.0, 1.0)) as i32, q.h), col::acc()) } *y += h + s(10) };
        let full = full::version().is_some(); card(c, &mut y, Icon::Web, "Full browser", "Chromium, for sites Wisp's own browser can't manage.", "", if full { &[("Open", Act::OpenFull, true)] } else { &[("Get it", Act::Browser, true)] }, None);
        for (i, p) in KNOWN.iter().enumerate() { let have = version(p.id).is_some(); let busy = st.busy == Some(p.id); let size = st.list.iter().find(|l| l.0 == p.id).map(|l| l.2); let mut b: Vec<(&str, Act, bool)> = vec![]; if busy {} else if self.sure == Some(i) { b.push(("Yes, remove", Act::Yes(i), true)) } else if have { if newer(p.id) { b.push(("Update", Act::Get(i), false)) } b.push(("Remove", Act::Drop(i), false)); b.push(("Open", Act::Open(i), true)) } else { b.push(("Install", Act::Get(i), true)) }
            let note = if busy || !st.line.is_empty() && st.about == Some(p.id) { st.line.clone() } else if !have && !full && p.id != "python" { "Needs the full browser as well, for its graphics and sound.".into() } else if site(p.id).is_some() { "Press Update to get the full version, with the streaming server.".into() } else if let (false, Some(z)) = (have, size) { format!("{:.0} MB. {}", z as f64 / 1e6, p.how) } else { p.how.into() }; card(c, &mut y, if p.id == "python" { Icon::Term } else { Icon::Play }, p.name, p.about, &note, &b, if busy { Some(st.done) } else { None }) }
        let fps = crate::flathub::mine(); self.fp = fps.iter().map(|f| f.0.clone()).collect(); if !fps.is_empty() { y += s(18); c.text(x as f32, y as f32, "Your Flathub apps", ui(17.0).b(), col::ink()); y += s(10);
            for (i, (id, name)) in fps.iter().enumerate() { let y0 = y; card(c, &mut y, Icon::Apps, name, id, "", &[("Open", Act::Fp(i), true)], None); if let Some(im) = crate::flathub::app_icon(id, s(34) as u32) { let (cxx, cyy) = (x + s(31), y0 + s(33)); c.fill(Rect::new(cxx - s(17), cyy - s(17), s(34), s(34)), col::panel()); c.blit(&im, cxx - s(17), cyy - s(17)); } }
            card(c, &mut y, Icon::Search, "Find more", "Search Flathub, update or remove apps.", "", &[("Flathub", Act::Flathub, false)], None); y += s(8); }
        card(c, &mut y, Icon::Web, "Map of South Wales", "Ordnance Survey maps with hills, rivers, paths, place names and heights. Works with no internet.", "", &[("Open", Act::Map, true)], None);
        card(c, &mut y, Icon::Drive, "Rescue a PC", "Copy files off, clear junk, repair, or erase a drive and install Wisp.", "", &[("Open", Act::Rescue, true)], None);
        y += s(26); c.text(x as f32, y as f32, "Games", ui(17.0).b(), col::ink()); y += s(14); let n = crate::games::LIST.len() as i32; let gw = (w - s(10) * (n - 1)) / n; for (i, g) in crate::games::LIST.iter().enumerate() { let r = Rect::new(x + (gw + s(10)) * i as i32, y, gw, s(92)); c.round(r, s(10), if cx.over(r) { col::hover() } else { col::panel() }); icon(c, g.1, Rect::new(r.x, r.y + s(16), r.w, s(30)), col::acc()); let f = ui(14.0); c.text(r.x as f32 + (r.w as f32 - width(g.0, f)) / 2.0, r.y as f32 + sf(72.0), g.0, f, col::ink()); self.hits.add(r.inter(a), Act::Game(i)) } y += s(130);
        c.text(x as f32, y as f32, "Your own", ui(17.0).b(), col::ink()); y += s(26); c.text_fit(x as f32, y as f32, "Python apps and web apps or games, as a file, folder or zip, can be added from Files: select it and press Add to Apps.", ui(14.0), col::soft(), w as f32); y += s(14); let r = Rect::new(x, y, width("Open Files", ui(14.0)) as i32 + s(30), s(34)); button(c, cx, r, "Open Files", false); self.hits.add(r.inter(a), Act::Mine); y += s(60); self.tall = y + self.scroll - a.y; c.clip = old;
    }
    fn event(&mut self, e: Event, _a: Rect, cx: &mut Cx) -> bool {
        match e { Event::Down { x, y, right: false, .. } => { let h = self.hits.at(x, y); if !matches!(h, Some(Act::Yes(_))) { self.sure = None } match h {
                Some(Act::Get(i)) => if KNOWN[i].id != "python" && full::version().is_none() { cx.cmds.push(Cmd::SetPage(5)); cx.toast(format!("{} needs the full browser. Install it here first.", KNOWN[i].name)) } else { start(KNOWN[i].id) }, Some(Act::Open(i)) if KNOWN[i].id == "python" => cx.cmds.push(Cmd::Code(None, 0)), Some(Act::Open(i)) if KNOWN[i].id == "flatpak" => cx.cmds.push(Cmd::Flathub), Some(Act::Open(i)) => cx.cmds.push(Cmd::Full(format!("app:{}", KNOWN[i].id))), Some(Act::Drop(i)) => self.sure = Some(i), Some(Act::Yes(i)) => { self.sure = None; if let Err(e) = remove(KNOWN[i].id) { cx.toast(e + ".") } else { STATE.lock().unwrap().line.clear() } }
                Some(Act::Browser) => cx.cmds.push(Cmd::SetPage(5)), Some(Act::OpenFull) => cx.cmds.push(Cmd::Full("browser".into())), Some(Act::Game(i)) => cx.cmds.push(Cmd::Game(i)), Some(Act::Rescue) => cx.cmds.push(Cmd::Rescue), Some(Act::Map) => cx.cmds.push(Cmd::Maps), Some(Act::Fp(i)) => if let Some(id) = self.fp.get(i).filter(|i| crate::flathub::good_id(i)) { cx.cmds.push(Cmd::Full(format!("app:flatpak:{id}"))) }, Some(Act::Flathub) => cx.cmds.push(Cmd::Flathub), Some(Act::Mine) => cx.cmds.push(Cmd::Files), None => return false } true }
            Event::Move { x, y, .. } => self.hits.hover(x, y), Event::Wheel { dy, .. } => { self.scroll += dy; true } Event::Tick => STATE.lock().unwrap().busy.is_some() || self.tall == 0, _ => false }
    }
}
#[cfg(test)]
mod tests { use super::*;
    #[test] fn app_list() { let h = "a".repeat(64); let v = parse(&format!("wisp-apps 1\napp moonlight 6.2.0-1 32256000 {h} Moonlight\n")).unwrap(); assert_eq!(v[0], ("moonlight".into(), "6.2.0-1".into(), 32256000, h)); assert!(parse("<html>").is_err()); assert!(parse("wisp-apps 1\napp x 1 2 zz X").is_err()) }
}
