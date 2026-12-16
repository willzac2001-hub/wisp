//! The desktop: home screen, the bar at the bottom, and switching between open windows.
use crate::gfx::*;
use crate::ui::*;
use crate::{apps, boot, update, ctl, perf, perf::Perf, term::Term, browser::Browser, files, files::Files, settings, settings::Settings, writer::Writer};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Act { Store, Pack(usize), Share, Full, Pc, Bios, Into(usize), Term, Perf, Home, Win(usize), CloseWin(usize), Power, Off, Restart, Net, New, Web, Files, Settings, Recent(usize), App(usize), Search, Cover }
#[derive(Clone, Copy, PartialEq)]
pub enum Exit { Off, Reboot }

pub struct Desktop {
    wins: Vec<Box<dyn App>>, active: Option<usize>, hits: Hits<Act>, search: Field, recent: Vec<files::Entry>, power: bool, toast: Option<(String, Instant)>,
    pub cx: Cx, pub exit: Option<Exit>, pub full: Option<String>, asked: bool, /** when the Windows key went down, and which window was showing */ sup: Option<(Instant, Option<usize>)>, /** already mentioned that a newer full browser is out */ nagged: bool, minute: String, online: bool, batt: Option<(u32, bool)>, btick: u32, idle: u32, drag_app: bool, wall: Option<(usize, Image)>, meter: bool, up: update::Shared, told: bool, pub last: Instant, dark: bool, ok: bool, away: bool, warned: bool, others: Vec<(u16, String)>, apps: Vec<apps::AppFile>,
}
pub fn search_url(q: &str) -> String {
    let t = q.trim(); if t.contains("://") || t.starts_with("about:") { return t.into() }
    let host = t.split(['/', ':', '?']).next().unwrap_or("");
    if !t.contains(' ') && (host.contains('.') && !host.ends_with('.') && host.rsplit('.').next().map_or(false, |x| x.len() >= 2) || host == "localhost") { return format!("https://{t}") }
    let (b, k) = match settings::num("search") { Some(1) => ("https://www.mojeek.com/search?", "q"), Some(2) => ("https://en.wikipedia.org/w/index.php?", "search"), _ => ("https://lite.duckduckgo.com/lite/?", "q") };
    format!("{b}{}", url::form_urlencoded::Serializer::new(String::new()).append_pair(k, t).finish())
}
impl Desktop {
    pub fn new() -> Desktop {
        let mut d = Desktop { wins: vec![], active: None, hits: Hits::default(), search: Field::default(), recent: vec![], power: false, toast: None, cx: Cx { clip: String::new(), rich: None, cmds: vec![], mouse: (0, 0), cursor: Cursor::Arrow, blink: true }, exit: None, full: None, asked: false, sup: None, nagged: false, minute: String::new(), online: false, batt: None, btick: 0, idle: 0, drag_app: false, wall: None, meter: false, up: Default::default(), told: false, last: Instant::now(), dark: false, ok: false, away: false, warned: false, others: boot::others(), apps: vec![] };
        d.refresh_home(); d.tick(); d
    }
    fn refresh_home(&mut self) { let mut v: Vec<_> = files::list(&files::places()[0].path).into_iter().filter(|e| !e.dir).collect(); v.sort_by(|a, b| b.time.cmp(&a.time)); v.truncate(6); self.recent = v; self.apps = apps::list() }
    fn area(&self, c: (i32, i32)) -> Rect { Rect::new(0, 0, c.0, c.1 - s(44)) }
    fn add(&mut self, a: Box<dyn App>) { self.wins.push(a); self.active = Some(self.wins.len() - 1) }
    fn home(&mut self) { self.active = None; self.refresh_home(); self.search = Field::default() }
    pub fn say(&mut self, t: String) { self.toast = Some((t, Instant::now())) }
    fn open_file(&mut self, p: PathBuf) {
        if let Some(i) = self.wins.iter().position(|w| w.is_file(&p)) { self.active = Some(i); return }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        match ext.as_str() {
            "html" | "htm" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" => { let u = url::Url::from_file_path(&p).map(|u| u.to_string()).unwrap_or_default(); self.add(Box::new(Browser::new(&u))) }
            "docx" | "docm" | "doc" | "txt" | "md" | "csv" | "log" | "ini" | "conf" | "json" | "xml" | "rs" | "c" | "h" | "py" | "js" | "css" | "sh" | "cs" => match catch_unwind(AssertUnwindSafe(|| Writer::open(&p))) { Ok(Ok(w)) => self.add(Box::new(w)), Ok(Err(e)) => self.say(e), Err(_) => self.say("That document couldn't be read.".into()) },
            _ => self.say(format!("Wisp can't open .{ext} files yet")),
        }
    }
    fn close(&mut self, i: usize, force: bool) {
        if i >= self.wins.len() { return } if !force && !self.wins[i].closing(&mut self.cx) { self.active = Some(i); return }
        self.wins.remove(i); self.active = if self.wins.is_empty() { None } else { self.active.map(|a| if a > i || a >= self.wins.len() { a.saturating_sub(1) } else { a }) }; if self.active.is_none() { self.home() }
    }
    fn leave(&mut self, e: Exit) {
        // With the stick out there's nowhere to keep unsaved work, so check first.
        if files::away() && !self.warned && self.wins.iter().any(|w| w.unsaved()) { self.warned = true; self.say("Plug the Wisp stick back in first, or unsaved work will be lost. Choose again to carry on anyway.".into()); return }
        for w in &mut self.wins { let _ = catch_unwind(AssertUnwindSafe(|| w.emergency_save())); } self.exit = Some(e) }
    pub fn run_cmds(&mut self) {
        for c in std::mem::take(&mut self.cx.cmds) { match c {
            Cmd::File(p) => self.open_file(p), Cmd::NewDoc => self.add(Box::new(Writer::new(crate::docx::Doc::fresh(), None))), Cmd::Web(u) => self.add(Box::new(Browser::new(&u))),
            Cmd::AppPage(p) => { let n = apps::list().into_iter().find(|a| p.starts_with(&a.path)).map_or_else(|| p.file_stem().unwrap_or_default().to_string_lossy().to_string(), |a| a.name); self.add(Box::new(Browser::app(&p, &n))) } Cmd::Program(p) => self.add(Box::new(Term::program(&p))),
            Cmd::Full(u) => if crate::full::running() { self.full = Some(u) } else if crate::full::version().is_none() { self.cx.cmds.push(Cmd::SetPage(5)); self.say("The full browser isn't installed yet. You can add it here.".into()); return self.run_cmds() } else if files::away() { self.say("Plug the Wisp stick back in to open the full browser.".into()) } else if crate::full::STATE.lock().unwrap().busy { self.say("The full browser is being updated. Try again when that's finished.".into()) } else if !self.asked && self.wins.iter().any(|w| w.unsaved()) { self.asked = true; self.say("You have a document that isn't saved. Save it first, or choose again to carry on.".into()) } else { self.asked = false; self.full = Some(u) },
            Cmd::Files => match self.wins.iter().position(|w| w.title() == "Files") { Some(i) => self.active = Some(i), None => self.add(Box::new(Files::new())) },
            Cmd::Settings => match self.wins.iter().position(|w| w.title() == "Settings") { Some(i) => self.active = Some(i), None => self.add(Box::new(Settings::new(self.up.clone()))) },
            Cmd::Share(p) => match self.wins.iter().position(|w| w.title() == "Send files") { Some(i) => { if let Some(p) = p { self.wins[i].hand(p) } self.active = Some(i) } None => self.add(Box::new(crate::share::Share::new(p))) },
            Cmd::Store => match self.wins.iter().position(|w| w.title() == "Apps") { Some(i) => self.active = Some(i), None => self.add(Box::new(crate::packs::Store::new())) },
            Cmd::Game(g) => match self.wins.iter().position(|w| w.title() == crate::games::LIST[g.min(3)].0) { Some(i) => self.active = Some(i), None => self.add(Box::new(crate::games::Game::new(g))) },
            Cmd::Term => self.add(Box::new(Term::new())),
            Cmd::Firmware => match boot::to_firmware() { Ok(()) => self.leave(Exit::Reboot), Err(e) => self.say(e) }, Cmd::Perf(t) => { perf::GO.store(t, std::sync::atomic::Ordering::Relaxed); match self.wins.iter().position(|w| w.title() == "Performance") { Some(i) => self.active = Some(i), None => self.add(Box::new(Perf::new(t))) } }
            Cmd::Theme(i) => { col::choose(i); settings::put("theme", col::THEMES[col::index()].name) }
            Cmd::SetPage(n) => { if let Some(i) = self.wins.iter().position(|w| w.title() == "Settings") { self.wins.remove(i); } self.add(Box::new(Settings::new(self.up.clone()).at(n))) }
            Cmd::Toast(t) => self.say(t), Cmd::Close => if let Some(i) = self.active { self.close(i, false) }, Cmd::ForceClose => if let Some(i) = self.active { self.close(i, true) },
            Cmd::PowerOff => self.leave(Exit::Off), Cmd::Reboot => self.leave(Exit::Reboot), Cmd::Dirty => {}
        } }
    }
    fn act(&mut self, a: Act) {
        self.power = false;
        match a { Act::Store => self.cx.cmds.push(Cmd::Store), Act::Pack(i) => self.cx.cmds.push(Cmd::Full(format!("app:{}", crate::packs::KNOWN[i].id))), Act::Share => self.cx.cmds.push(Cmd::Share(None)), Act::Pc => self.cx.cmds.push(Cmd::Perf(2)), Act::Bios => self.cx.cmds.push(Cmd::Firmware), Act::Full => self.cx.cmds.push(Cmd::Full(if crate::full::shown() == "Full browser" { "browser" } else { "" }.into())), Act::Home => self.home(), Act::Win(i) => self.active = Some(i), Act::CloseWin(i) => self.close(i, false), Act::Power => self.power = true, Act::Off => self.leave(Exit::Off), Act::Restart => self.leave(Exit::Reboot), Act::Into(i) => if let Some(o) = self.others.get(i).cloned() { match boot::next(o.0) { Ok(()) => self.leave(Exit::Reboot), Err(e) => self.say(e) } }, Act::Net => self.cx.cmds.push(Cmd::SetPage(1)), Act::Settings => self.cx.cmds.push(Cmd::Settings), Act::New => self.cx.cmds.push(Cmd::NewDoc), Act::Web => self.cx.cmds.push(Cmd::Web("about:home".into())), Act::Files => self.cx.cmds.push(Cmd::Files), Act::Term => self.cx.cmds.push(Cmd::Term), Act::Perf => self.cx.cmds.push(Cmd::Perf(0)), Act::Recent(i) => if let Some(e) = self.recent.get(i) { let p = e.path.clone(); self.cx.cmds.push(Cmd::File(p)) }, Act::App(i) => if let Some(a) = self.apps.get(i) { if let Some(c) = apps::launch(&a.path) { self.cx.cmds.push(c) } }, Act::Search | Act::Cover => {} }
    }
    /// Run something in the active window; if it crashes, close just that window.
    fn guard<R>(&mut self, i: usize, f: impl FnOnce(&mut Box<dyn App>, &mut Cx) -> R) -> Option<R> {
        match catch_unwind(AssertUnwindSafe(|| f(&mut self.wins[i], &mut self.cx))) { Ok(r) => Some(r), Err(_) => { let mut w = self.wins.remove(i); let t = w.title(); let _ = catch_unwind(AssertUnwindSafe(|| w.emergency_save())); let _ = catch_unwind(AssertUnwindSafe(|| drop(w))); self.home(); self.say(format!("“{t}” stopped working and was closed. Unsaved work is kept as a copy in Documents.")); None } }
    }
    /// Called about once a second. True if something visible changed.
    pub fn tick(&mut self) -> bool {
        let mut ch = false; let m = crate::clock::hm(); if m != self.minute { self.minute = m; ch = true }
        self.btick += 1; if self.btick % 3 == 1 { let o = settings::online(); if o != self.online { self.online = o; ch = true } } if self.btick == 15 { crate::ram::warm(); if settings::get("seen").as_deref() != Some(crate::update::VERSION) { settings::put("seen", crate::update::VERSION); crate::full::look() } } if !self.nagged && self.btick > 18 && crate::full::waiting().is_some() && !crate::full::STATE.lock().unwrap().busy { self.nagged = true; self.say("A newer full browser is ready. Open Settings, Browser and press Update it.".into()) } { let b = crate::power::battery(); ch |= b != self.batt; self.batt = b }
        if self.toast.as_ref().map_or(false, |t| t.1.elapsed() > Duration::from_secs(5)) { self.toast = None; ch = true }
        let a = files::away(); if a != self.away { self.away = a; self.warned = false; ch = true; if a { self.say("The Wisp stick was unplugged. You can carry on, but plug it back in to save.".into()) } else { settings::flush(false); self.refresh_home(); self.say("The Wisp stick is back. Saving works again.".into()) } }
        for i in (0..self.wins.len()).rev() { self.guard(i, |w, cx| w.background(cx)); }
        // the desktop has been up a little while, so this version starts properly
        if !self.ok && self.btick > 8 { self.ok = true; if let Some(t) = boot::settle() { self.say(t); ch = true } } if self.btick % 60 == 40 && self.online { update::daily(&self.up) }
        if !self.told { let v = self.up.lock().unwrap().news.as_ref().map(|n| n.version.clone()); if let Some(v) = v { self.told = true; self.say(format!("Wisp {v} is available. See Settings, Updates.")); ch = true } }
        let b = settings::num("blank").unwrap_or(10) as u64; if !self.dark && b > 0 && self.last.elapsed().as_secs() > b * 60 { self.dark = true; ch = true }
        if let Some(i) = self.active { ch |= self.guard(i, |w, cx| w.event(Event::Tick, Rect::default(), cx)).unwrap_or(true) } self.run_cmds(); ch
    }
    /// Back from the full browser: the screen may have a new size, and time has passed.
    pub fn back(&mut self, m: Option<String>) { self.last = Instant::now(); self.dark = false; self.idle = 0; self.refresh_home(); if let Some(m) = m { self.say(m) } }
    pub fn asleep(&self) -> bool { self.dark }
    pub fn blink(&mut self) -> bool { self.idle += 1; if self.idle > 20 { let was = self.cx.blink; self.cx.blink = true; return !was } self.cx.blink = !self.cx.blink; true }
    pub fn event(&mut self, e: Event, size: (i32, i32)) -> bool {
        let area = self.area(size); let raw = self.active.map_or(false, |i| self.wins[i].raw_keys());
        if !matches!(e, Event::Tick) { self.last = Instant::now(); if std::mem::take(&mut self.dark) { return true } }
        let mut told = false; for m in ctl::take() { told = true; let (w, r) = m.split_once(' ').unwrap_or((&m, "")); match w { "apps" => self.cx.cmds.push(Cmd::Store), "game" => if let Some(i) = crate::games::LIST.iter().position(|g| g.0.eq_ignore_ascii_case(r)) { self.cx.cmds.push(Cmd::Game(i)) }, "share" => self.cx.cmds.push(Cmd::Share(if r.is_empty() { None } else { Some(PathBuf::from(r)) })), "full" => self.cx.cmds.push(Cmd::Full(r.into())), "reload" => { settings::load(); crate::ram::drop_pack(crate::full::version().is_none()); crate::ram::warm() } "open" => self.cx.cmds.push(Cmd::File(r.into())), "web" => self.cx.cmds.push(Cmd::Web(search_url(r))), "app" => if let Some(c) = apps::launch(std::path::Path::new(r)) { self.cx.cmds.push(c) }, "theme" => if let Some(i) = col::find(r) { self.cx.cmds.push(Cmd::Theme(i)) }, "settings" => self.cx.cmds.push(Cmd::SetPage(0)), "update" => self.cx.cmds.push(Cmd::SetPage(9)), "monitor" => self.cx.cmds.push(Cmd::Perf(0)), "pc" => self.cx.cmds.push(Cmd::Perf(2)), "bios" => self.cx.cmds.push(Cmd::Firmware), "reboot" => self.cx.cmds.push(Cmd::Reboot), "poweroff" => self.cx.cmds.push(Cmd::PowerOff), "new" => self.cx.cmds.push(Cmd::NewDoc), _ => {} } }
        if let Event::Down { .. } | Event::Key(_) = e { self.idle = 0; self.cx.blink = true }
        if let Event::Down { x, y, .. } | Event::Move { x, y, .. } | Event::Up { x, y } = e { self.cx.mouse = (x, y) }
        let r = match e {
            Event::Key(k) if k.code == key::TAB && crate::full::running() && self.sup.map_or(false, |x| x.0.elapsed().as_secs() < 3) => { self.active = self.sup.take().and_then(|x| x.1).filter(|i| *i < self.wins.len()); self.cx.cmds.push(Cmd::Full(String::new())); true }
            Event::Key(k) if k.code == 125 || k.code == 126 => { if self.sup.is_none() { self.sup = Some((Instant::now(), self.active)) } self.home(); true } Event::KeyUp(125 | 126) => { self.sup = None; false }
            Event::Key(k) if k.code == 116 => { match settings::num("power_key").unwrap_or(0) { 0 => self.leave(Exit::Off), 1 => self.power = true, _ => {} } true }
            Event::Key(k) if k.code == 224 || k.code == 225 => { if let Some(b) = settings::brightness() { let n = if k.code == 225 { b + 10 } else { b - 10 }.clamp(5, 100); settings::set_brightness(n); self.say(format!("Brightness {n}%")) } true }
            Event::Key(k) if k.alt && k.code == key::TAB && !self.wins.is_empty() => { let n = self.wins.len(); self.active = Some(match self.active { Some(a) => if k.shift { (a + n - 1) % n } else { (a + 1) % n }, None => n - 1 }); true }
            Event::Key(k) if k.code == 88 => { self.meter = !self.meter; true }
            Event::Key(k) if k.ctrl && k.alt && k.ch.map_or(false, |c| c.eq_ignore_ascii_case(&'t')) => { self.cx.cmds.push(Cmd::Term); true }
            Event::Key(k) if k.ctrl && k.shift && k.code == key::ESC => { self.cx.cmds.push(Cmd::Perf(0)); true }
            Event::Key(k) if raw && !(k.alt && k.code == key::F4) => { let i = self.active.unwrap(); self.guard(i, |w, cx| w.event(e, area, cx)).unwrap_or(true) }
            Event::Key(k) if (k.alt && k.code == key::F4 || k.is('w')) && self.active.is_some() => { self.close(self.active.unwrap(), false); true }
            Event::Key(k) if k.is('n') => { self.cx.cmds.push(Cmd::NewDoc); true }
            Event::Key(k) if k.is('t') => { self.cx.cmds.push(Cmd::Web("about:home".into())); true }
            Event::Key(k) if k.is('o') => { self.cx.cmds.push(Cmd::Files); true }
            Event::Key(k) if self.power && k.code == key::ESC => { self.power = false; true }
            Event::Key(k) if self.active.is_none() => { if k.code == key::ENTER { let t = self.search.text(); if !t.trim().is_empty() { self.cx.cmds.push(Cmd::Web(search_url(&t))); self.search = Field::default() } } else { self.search.key(k, &mut self.cx); } true }
            Event::Down { x, y, right: false, .. } if self.power || !area.has(x, y) || self.active.is_none() => { match self.hits.at(x, y) { Some(Act::Search) => { let r = self.hits.v.iter().find(|h| h.1 == Act::Search).unwrap().0; self.search.click(r, x, ui(16.0), false) } Some(a) => self.act(a), None => self.power = false } true }
            Event::Move { x, y, drag } if !(drag && self.drag_app) && (!area.has(x, y) || self.active.is_none() || self.power) => { self.cx.cursor = Cursor::Arrow; self.hits.hover(x, y) }
            e => { if let Event::Down { .. } = e { self.drag_app = true } if let Event::Up { .. } = e { self.drag_app = false }
                if let Some(i) = self.active { let b = self.hits.hover(self.cx.mouse.0, self.cx.mouse.1); self.guard(i, |w, cx| w.event(e, area, cx)).unwrap_or(true) | b } else { false } }
        };
        self.run_cmds(); r | told
    }
    pub fn draw(&mut self, c: &mut Canvas) {
        c.clip = c.full(); let area = self.area((c.w, c.h)); if self.dark { c.fill(c.full(), 0xff000000); self.cx.cursor = Cursor::Arrow; return } self.hits.clear();
        if let Some(i) = self.active { if self.guard(i, |w, cx| w.draw(c, area, cx)).is_none() { c.clip = c.full(); self.draw_home(c, area) } } else { self.draw_home(c, area) }
        c.clip = c.full(); self.draw_bar(c);
        if let Some((t, _)) = &self.toast { let f = ui(14.0); let w = (width(t, f) as i32 + s(36)).min(c.w - s(40)); let r = Rect::new((c.w - w) / 2, area.h - s(58), w, s(40)); c.round(r, s(20), col::bar()); c.text_fit(r.x as f32 + sf(18.0), mid(r, f), t, f, 0xffffffff, w as f32 - sf(36.0)); }
        if self.meter { let t = format!("drawing {:.1} ms   screen {:.1} ms", perf::DRAW_US.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0, perf::SHOW_US.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0); let f = ui(12.5); let w = width(&t, f) as i32 + s(20); let r = Rect::new(c.w - w - s(10), s(8), w, s(24)); c.round(r, s(6), col::bar()); c.text(r.x as f32 + sf(10.0), mid(r, f), &t, f, col::bar_acc()); }
        if self.power {
            c.fill(area, 0x55101c20); self.hits.add(c.full(), Act::Cover); let mut v = vec![("Shut down".to_string(), Act::Off), ("Restart".into(), Act::Restart)]; for (i, o) in self.others.iter().enumerate() { v.push((format!("Restart into {}", o.1), Act::Into(i))) } if boot::has_firmware() { v.push(("Restart into BIOS settings".into(), Act::Bios)) } let k = s(46) * v.len() as i32; let m = Rect::new(c.w - s(290), area.h - k - s(88), s(280), k + s(78)); c.round(m, s(12), col::paper());
            for (i, (t, a)) in v.into_iter().enumerate() { let r = Rect::new(m.x + s(14), m.y + s(14) + s(46) * i as i32, m.w - s(28), s(40)); button(c, &self.cx, r, &t, i == 0); self.hits.add(r, a) }
            c.text((m.x + s(16)) as f32, (m.y + k) as f32 + sf(32.0), "Anything unsaved is kept as a copy", ui(13.0), col::soft()); c.text((m.x + s(16)) as f32, (m.y + k) as f32 + sf(50.0), "in Documents.", ui(13.0), col::soft());
        }
    }
    fn draw_bar(&mut self, c: &mut Canvas) {
        let b = Rect::new(0, c.h - s(44), c.w, s(44)); c.fill(b, col::bar()); let h = b.h; let cx = &self.cx;
        let r = Rect::new(s(6), b.y + s(5), s(44), h - s(10)); if self.active.is_none() { c.round(r, s(7), col::bar_hi()) } else if cx.over(r) { c.round(r, s(7), col::bar_hov()) } icon(c, Icon::Home, r.inset(s(8)), 0xffffffff); self.hits.add(r, Act::Home);
        // right side: power, clock, battery, network
        let mut x = c.w - s(48); let r = Rect::new(x, b.y + s(5), s(42), h - s(10)); if cx.over(r) { c.round(r, s(7), col::bar_hov()) } icon(c, Icon::Power, r.inset(s(9)), col::bar_txt()); self.hits.add(r, Act::Power);
        let f = ui(15.0); let w = width(&self.minute, f) as i32; x -= w + s(14); c.text(x as f32, mid(b, f), &self.minute, f, 0xffffffff); if settings::num("bardate") == Some(1) && c.w > s(700) { let t = crate::clock::date(); let f = ui(13.0); x -= width(&t, f) as i32 + s(12); c.text(x as f32, mid(b, f), &t, f, col::bar_txt()); }
        if let Some((p, ac)) = self.batt { let t = format!("{p}%{}", if ac { " +" } else { "" }); let f = ui(13.0); x -= width(&t, f) as i32 + s(18); let r = Rect::new(x - s(8), b.y + s(5), width(&t, f) as i32 + s(16), h - s(10)); if cx.over(r) { c.round(r, s(7), col::bar_hov()) } c.text(x as f32, mid(b, f), &t, f, if p < 15 && !ac { 0xffff9a8a } else { col::bar_txt() }); self.hits.add(r, Act::Pc); }
        let t = if self.online { "Online" } else { "Offline" }; let f = ui(13.0); let w = width(t, f) as i32 + s(20); x -= w + s(8); let r = Rect::new(x, b.y + s(5), w, h - s(10)); if cx.over(r) { c.round(r, s(7), col::bar_hov()) } c.text(x as f32 + sf(10.0), mid(b, f), t, f, if self.online { col::bar_acc() } else { 0xffc3a27a }); self.hits.add(r, Act::Net);
        if crate::full::running() { let t = crate::full::shown(); let w = width(t, f) as i32 + s(20); x -= w + s(8); let r = Rect::new(x, b.y + s(9), w, h - s(18)); c.round(r, s(7), if cx.over(r) { col::bar_hov() } else { col::bar_hi() }); c.text(x as f32 + sf(10.0), mid(r, f), t, f, 0xffffffff); self.hits.add(r, Act::Full) }
        if self.away { let t = "Stick unplugged"; let w = width(t, f) as i32 + s(20); x -= w + s(8); let r = Rect::new(x, b.y + s(9), w, h - s(18)); c.round(r, s(7), 0xffb5482e); c.text(x as f32 + sf(10.0), mid(b, f), t, f, 0xffffffff); }
        let left = s(58); let n = self.wins.len() as i32; if n > 0 { let w = ((x - left - s(10)) / n).min(s(210)); for (i, win) in self.wins.iter().enumerate() { let r = Rect::new(left + w * i as i32, b.y + s(5), w - s(4), h - s(10)); let on = self.active == Some(i); if on { c.round(r, s(7), col::bar_hi()) } else if cx.over(r) { c.round(r, s(7), col::bar_hov()) } icon(c, win.icon(), Rect::new(r.x + s(9), r.y + s(9), s(16), s(16)), col::bar_acc()); if w > s(90) { c.text_fit(r.x as f32 + sf(33.0), mid(r, f), &win.title(), f, col::bar_txt(), r.w as f32 - sf(62.0)); } self.hits.add(r, Act::Win(i)); let k = Rect::new(r.x + r.w - s(26), r.y + s(6), s(22), s(22)); if cx.over(k) { c.round(k, s(5), col::bar_hi()) } icon(c, Icon::Close, k.inset(s(6)), col::bar_txt()); self.hits.add(k, Act::CloseWin(i)) } }
    }
    fn draw_home(&mut self, c: &mut Canvas, a: Rect) {
        let ti = col::index(); if settings::num("wall") == Some(0) { c.fill(a, col::bg()) } else { if self.wall.as_ref().map_or(true, |w| w.0 != ti || (w.1.w as i32, w.1.h as i32) != (a.w, a.h)) { self.wall = Some((ti, col::wallpaper(a.w, a.h, &col::THEMES[ti]))) } c.blit(&self.wall.as_ref().unwrap().1, a.x, a.y) } let w = s(760).min(a.w - s(40)); let x = a.x + (a.w - w) / 2; let tall = a.h > s(620); let mut y = a.y + if tall { (a.h - s(560)) / 3 + s(20) } else { s(14) };
        c.text(x as f32, y as f32 + sf(54.0), &self.minute, Font::new(SERIF, sf(62.0)), col::ink()); let tw = width(&self.minute, Font::new(SERIF, sf(62.0))); c.text(x as f32 + tw + sf(18.0), y as f32 + sf(54.0), &crate::clock::date(), ui(18.0), col::soft()); y += s(82);
        let r = Rect::new(x, y, w, s(48)); c.boxed(r, s(10), s(1).max(1), col::acc(), col::paper()); self.search.draw(c, r, ui(16.0), true, "Search the web or type an address", self.cx.blink); self.hits.add(r, Act::Search); y += s(66);
        let tw = (w - 5 * s(10)) / 6; for (i, (t, ic, act)) in [("New document", Icon::Doc, Act::New), ("Browser", Icon::Web, Act::Web), ("Files", Icon::Folder, Act::Files), ("Terminal", Icon::Term, Act::Term), ("Performance", Icon::Gauge, Act::Perf), ("Settings", Icon::Gear, Act::Settings)].into_iter().enumerate() { let r = Rect::new(x + (tw + s(10)) * i as i32, y, tw, s(96)); c.round(r, s(10), if self.cx.over(r) { col::paper() } else { col::panel() }); icon(c, ic, Rect::new(r.x, r.y + s(20), r.w, s(30)), col::acc()); let f = ui(14.0); c.text(r.x as f32 + (r.w as f32 - width(t, f)) / 2.0, r.y as f32 + sf(76.0), t, f, col::ink()); self.hits.add(r, act) }
        let full = crate::full::version().is_some(); { y += s(106); let f = ui(14.0); let mut ax = x; { let t = "Send files"; let bw = width(t, f) as i32 + s(46); let r = Rect::new(ax, y, bw, s(38)); c.round(r, s(10), if self.cx.over(r) { col::paper() } else { col::panel() }); icon(c, Icon::Up, Rect::new(r.x + s(12), r.y + s(11), s(16), s(16)), col::acc()); c.text(r.x as f32 + sf(34.0), mid(r, f), t, f, col::ink()); self.hits.add(r, Act::Share); ax += bw + s(8) } { let t = "Apps"; let bw = width(t, f) as i32 + s(46); let r = Rect::new(ax, y, bw, s(38)); c.round(r, s(10), if self.cx.over(r) { col::paper() } else { col::panel() }); icon(c, Icon::Apps, Rect::new(r.x + s(12), r.y + s(11), s(16), s(16)), col::acc()); c.text(r.x as f32 + sf(34.0), mid(r, f), t, f, col::ink()); self.hits.add(r, Act::Store); ax += bw + s(8) } if full { let t = if crate::full::running() { "Full browser (open)" } else if crate::full::waiting().is_some() { "Full browser (update ready)" } else { "Full browser" }; let bw = width(t, f) as i32 + s(46); let r = Rect::new(ax, y, bw, s(38)); c.round(r, s(10), if self.cx.over(r) { col::paper() } else { col::panel() }); icon(c, Icon::Web, Rect::new(r.x + s(12), r.y + s(11), s(16), s(16)), col::acc()); c.text(r.x as f32 + sf(34.0), mid(r, f), t, f, col::ink()); self.hits.add(r, Act::Full); ax += bw + s(8) } for (i, p) in crate::packs::KNOWN.iter().enumerate() { if crate::packs::version(p.id).is_none() { continue } let bw = width(p.name, f) as i32 + s(46); if ax + bw > x + w { break } let r = Rect::new(ax, y, bw, s(38)); c.round(r, s(10), if self.cx.over(r) { col::paper() } else { col::panel() }); icon(c, Icon::Play, Rect::new(r.x + s(12), r.y + s(11), s(16), s(16)), col::acc()); c.text(r.x as f32 + sf(34.0), mid(r, f), p.name, f, col::ink()); self.hits.add(r, Act::Pack(i)); ax += bw + s(8) } let n = self.apps.len(); for i in 0..n { let t = self.apps[i].name.clone(); let bw = (width(&t, f) as i32 + s(46)).min(s(220)); if ax + bw > x + w { break } let r = Rect::new(ax, y, bw, s(38)); c.round(r, s(10), if self.cx.over(r) { col::paper() } else { col::panel() }); icon(c, if let apps::Kind::Program(_) = self.apps[i].kind { Icon::Term } else { Icon::Apps }, Rect::new(r.x + s(12), r.y + s(11), s(16), s(16)), col::acc()); c.text_fit(r.x as f32 + sf(34.0), mid(r, f), &t, f, col::ink(), bw as f32 - sf(42.0)); self.hits.add(r, Act::App(i)); ax += bw + s(8) } y += s(72) }
        if !self.recent.is_empty() && settings::num("recent") != Some(0) { let n = self.recent.len().min(((a.y + a.h - y - s(20)) / s(36)).max(0) as usize) as i32; if n == 0 { return } c.round(Rect::new(x - s(8), y - s(22), w + s(16), s(42) + s(36) * n), s(10), 0xe6000000 | col::panel() & 0xffffff); c.text(x as f32 + sf(8.0), y as f32, "Recent", ui(15.0).b(), col::ink()); y += s(10); for (i, e) in self.recent.iter().enumerate() { let r = Rect::new(x - s(8), y + s(36) * i as i32, w + s(16), s(36)); if r.y + r.h > a.y + a.h { break } if self.cx.over(r) { c.round(r, s(6), col::hover()) } icon(c, files::kind(&e.name), Rect::new(r.x + s(8), r.y + s(10), s(16), s(16)), col::soft()); c.text_fit(r.x as f32 + sf(34.0), mid(r, ui(14.0)), &e.name, ui(14.0), col::ink(), w as f32 - sf(200.0)); let d = crate::clock::stamp(e.time); c.text((r.x + r.w) as f32 - width(&d, ui(13.0)) - sf(8.0), mid(r, ui(13.0)), &d, ui(13.0), col::soft()); self.hits.add(r, Act::Recent(i)) } }
    }
}
