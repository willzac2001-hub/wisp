//! "Flathub apps": search Flathub, install, open and remove desktop apps with Flatpak. Flatpak itself comes as an optional
//! add-on (build-flatpak.sh) and runs through `full fp`, so the apps show in the full browser's screen.
use crate::gfx::*; use crate::ui::*; use std::sync::{Arc, Mutex};

#[derive(Clone, Default)] pub struct Hit { pub id: String, pub name: String, pub summary: String, pub dev: String }
#[derive(Default)] struct St { hits: Vec<Hit>, mine: Vec<Hit>, busy: Option<String>, line: String, err: String, searching: bool, looked: bool }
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
fn refresh() { std::thread::spawn(|| { let o = fp(&["list", "--app", "--columns=application,name"]).output(); let mut s = ST.lock().unwrap(); s.looked = true; if let Ok(o) = o { s.mine = String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| { let (id, n) = l.split_once('\t').unwrap_or((l, l)); good_id(id.trim()).then(|| Hit { id: id.trim().into(), name: n.trim().into(), ..Default::default() }) }).collect(); } drop(s); wake() }); }
/// Install or remove, showing flatpak's progress line by line.
fn work(what: &'static str, id: String) { { let mut s = ST.lock().unwrap(); if s.busy.is_some() { return } s.busy = Some(id.clone()); s.err.clear(); s.line = match what { "install" => "Starting… the first app also fetches a shared base, which can take a while.".into(), "update" => "Looking for updates…".into(), _ => "Removing…".into() }; } wake();
    std::thread::spawn(move || { use std::io::Read; let args: Vec<&str> = match what { "install" => vec!["install", "-y", "--noninteractive", "flathub", &id], "update" => vec!["update", "-y", "--noninteractive"], _ => vec!["uninstall", "-y", "--noninteractive", &id] };
        let r = fp(&args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn(); let ok = match r { Err(e) => { ST.lock().unwrap().err = e.to_string(); false } Ok(mut ch) => {
            let mut err = ch.stderr.take().unwrap(); let eh = std::thread::spawn(move || { let mut t = String::new(); let _ = err.read_to_string(&mut t); t }); let mut out = ch.stdout.take().unwrap(); let mut b = [0u8; 4096]; let mut pend = String::new();
            loop { let n = out.read(&mut b).unwrap_or(0); if n == 0 { break } pend.push_str(&String::from_utf8_lossy(&b[..n])); while let Some(p) = pend.find(['\r', '\n']) { let l: String = pend[..p].trim().into(); pend = pend[p + 1..].into(); if !l.is_empty() { ST.lock().unwrap().line = l; wake() } } }
            let st = ch.wait(); let e = eh.join().unwrap_or_default(); let good = st.map_or(false, |s| s.success()); if !good { let l = e.lines().filter(|l| !l.trim().is_empty()).last().unwrap_or("it stopped early").trim().trim_start_matches("error:").trim().trim_start_matches("no ").to_string(); ST.lock().unwrap().err = format!("Couldn't {what} it: {l}") } good } };
        if ok && what == "uninstall" { let _ = fp(&["uninstall", "-y", "--noninteractive", "--unused"]).output(); }   // the shared parts no app uses any more
        { let mut s = ST.lock().unwrap(); s.busy = None; s.line = if ok { match what { "install" => "Installed. Press Open to start it.".into(), "update" => "Everything is up to date.".into(), _ => "Removed.".into() } } else { String::new() }; } refresh(); wake() }); }

// ------------------------------------------------------------ the window
/// Buttons name an app by its place in `ids`, which is filled again each time the window is drawn.
#[derive(Clone, Copy, PartialEq)] enum Act { Box, Find, Update, Get(usize), Open(usize), Drop(usize), Yes(usize) }
pub struct Flathub { hits: Hits<Act>, ids: Vec<String>, q: Field, focus: bool, sure: Option<String>, scroll: i32, tall: i32 }
impl Flathub { pub fn new() -> Flathub { refresh(); Flathub { hits: Hits::default(), ids: vec![], q: Field::new(""), focus: true, sure: None, scroll: 0, tall: 0 } } }
impl App for Flathub {
    fn title(&self) -> String { "Flathub apps".into() }
    fn icon(&self) -> Icon { Icon::Apps }
    fn draw(&mut self, c: &mut Canvas, a: Rect, cx: &mut Cx) {
        self.hits.clear(); self.ids.clear(); cx.cursor = Cursor::Arrow; c.fill(a, col::paper()); let w = (a.w - s(48)).min(s(860)); let x = a.x + (a.w - w) / 2; self.scroll = self.scroll.clamp(0, (self.tall - a.h).max(0)); let top = a.y - self.scroll; let mut y = top + s(44); let old = c.push_clip(a);
        let st = ST.lock().unwrap(); c.text(x as f32, y as f32, "Flathub apps", ui(22.0).b(), col::ink()); y += s(12);
        c.text_fit(x as f32, (y + s(16)) as f32, "Desktop apps from Flathub. They open in the full browser's screen and are kept in Wisp's extra space.", ui(13.0), col::soft(), w as f32); y += s(32);
        let fr = Rect::new(x, y, w - s(120), s(38)); c.boxed(fr, s(8), s(1), if self.focus { col::acc() } else { col::line() }, col::paper()); self.q.draw(c, Rect::new(fr.x + s(12), fr.y, fr.w - s(24), fr.h), ui(15.0), self.focus, "Search Flathub, such as GIMP or VS Code", cx.blink); self.hits.add(fr, Act::Box);
        let b = Rect::new(x + w - s(108), y, s(108), s(38)); button(c, cx, b, if st.searching { "Searching…" } else { "Search" }, true); self.hits.add(b, Act::Find); y += s(54);
        if let Some(id) = &st.busy { let r = Rect::new(x, y, w, s(56)); c.round(r, s(10), col::acc_soft()); c.text_fit(r.x as f32 + sf(16.0), r.y as f32 + sf(23.0), &format!("Working on {id}"), ui(14.0).b(), col::ink(), w as f32 - sf(32.0)); c.text_fit(r.x as f32 + sf(16.0), r.y as f32 + sf(44.0), &st.line, ui(12.5), col::soft(), w as f32 - sf(32.0)); y += s(68) }
        else if !st.line.is_empty() { c.text_fit(x as f32, (y + s(4)) as f32, &st.line, ui(13.0), col::soft(), w as f32); y += s(26) }
        if !st.err.is_empty() { c.text_fit(x as f32, (y + s(4)) as f32, &st.err, ui(13.0), col::bad(), w as f32); y += s(26) }
        let mine = |id: &str| st.mine.iter().any(|m| m.id == id); let busy = st.busy.is_some(); let hits = &mut self.hits; let ids = &mut self.ids; let sure = self.sure.clone();
        let mut upd = None; let mut card = |c: &mut Canvas, y: &mut i32, h: &Hit, have: bool| { let r = Rect::new(x, *y, w, s(66)); c.round(r, s(10), col::panel()); icon(c, Icon::Apps, Rect::new(r.x + s(14), r.y + s(17), s(32), s(32)), col::acc()); let mut bx = r.x + r.w - s(14);
            let k = ids.len(); ids.push(h.id.clone()); let btns: Vec<(&str, Act, bool)> = if busy { vec![] } else if sure.as_deref() == Some(h.id.as_str()) { vec![("Yes, remove", Act::Yes(k), true)] } else if have { vec![("Remove", Act::Drop(k), false), ("Open", Act::Open(k), true)] } else { vec![("Install", Act::Get(k), true)] };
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
                match h { Some(Act::Box) => {} Some(Act::Update) => work("update", String::new()), Some(Act::Find) => { let q = self.q.text(); if q.trim().len() > 1 && !ST.lock().unwrap().searching { search(q.trim().into()) } } Some(Act::Get(k)) => work("install", self.ids[k].clone()), Some(Act::Drop(k)) => self.sure = Some(self.ids[k].clone()), Some(Act::Yes(k)) => work("uninstall", self.ids[k].clone()), Some(Act::Open(k)) => { let id = &self.ids[k]; if good_id(id) { cx.cmds.push(Cmd::Full(format!("app:flatpak:{id}"))) } } None => return false } true }
            Event::Key(k) if self.focus => { if k.code == key::ENTER { let q = self.q.text(); if q.trim().len() > 1 { search(q.trim().into()) } return true } self.q.key(k, cx) }
            Event::Move { x, y, .. } => self.hits.hover(x, y), Event::Wheel { dy, .. } => { self.scroll += dy; true }
            Event::Tick => { let s = ST.lock().unwrap(); s.busy.is_some() || s.searching || !s.looked } _ => false }
    }
}

#[cfg(test)]
mod tests { use super::*;
    #[test] fn reads_json() { let j = json(r#"{"hits":[{"app_id":"org.gimp.GIMP","name":"GIMP \u00e9","n":1.5,"t":true,"x":null,"a":[1,"b"]}]}"#).unwrap(); let h = &j.get("hits").unwrap(); if let J::A(v) = h { assert_eq!(v[0].get("app_id").unwrap().s(), "org.gimp.GIMP"); assert_eq!(v[0].get("name").unwrap().s(), "GIMP é") } else { panic!() } }
    #[test] fn ids() { assert!(good_id("org.gimp.GIMP")); assert!(!good_id("org.gimp;rm -rf")); assert!(!good_id("nodots")) }
}
