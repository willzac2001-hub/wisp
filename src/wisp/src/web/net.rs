//! Fetching pages and pictures over HTTP and HTTPS, on background threads.
use std::collections::{HashMap, VecDeque}; use std::sync::{mpsc::*, Arc, Mutex, OnceLock, Condvar}; use std::time::Duration;

pub struct Resp { pub url: String, pub status: u16, pub mime: String, pub charset: Option<String>, pub name: Option<String>, pub body: Vec<u8> }
pub enum Done { Page(Result<Resp, String>), Css(usize, String, Option<String>), Img(String, Option<crate::gfx::Image>), Script(String, Option<String>), Net(u32, Result<Xr, String>) }
type Job = Box<dyn FnOnce() + Send>;
struct Pool { q: Mutex<VecDeque<Job>>, cv: Condvar }
static POOL: OnceLock<Arc<Pool>> = OnceLock::new();
fn submit(front: bool, j: Job) {
    let p = POOL.get_or_init(|| { let p = Arc::new(Pool { q: Mutex::new(VecDeque::new()), cv: Condvar::new() }); for _ in 0..12 { let p = p.clone(); let _ = std::thread::Builder::new().stack_size(4 << 20).spawn(move || loop { let j = { let mut q = p.q.lock().unwrap(); loop { if let Some(j) = q.pop_front() { break j } q = p.cv.wait(q).unwrap() } }; let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(j)); }); } p });
    { let mut q = p.q.lock().unwrap(); if front { q.push_front(j) } else { q.push_back(j) } } p.cv.notify_one();
}
/// Remembers where websites are for five minutes. Asking the router again for each connection is slow on some networks.
#[derive(Debug, Default)] struct Book(ureq::unversioned::resolver::DefaultResolver);
static SEEN: Mutex<Option<HashMap<String, (std::time::Instant, Vec<std::net::SocketAddr>)>>> = Mutex::new(None);
impl ureq::unversioned::resolver::Resolver for Book {
    fn resolve(&self, u: &ureq::http::Uri, c: &ureq::config::Config, t: ureq::unversioned::transport::NextTimeout) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let k = format!("{:?} {}", u.scheme_str(), u.authority().map_or("", |a| a.as_str())); if let Some((w, v)) = SEEN.lock().unwrap().get_or_insert_default().get(&k) { if w.elapsed().as_secs() < 300 { let mut o = self.empty(); for a in v { o.push(*a) } return Ok(o) } }
        let t0 = std::time::Instant::now(); let r = self.0.resolve(u, c, t)?; crate::perf::page("finding sites", t0.elapsed()); SEEN.lock().unwrap().get_or_insert_default().insert(k, (std::time::Instant::now(), r.iter().copied().collect())); Ok(r)
    }
}
/// Forget addresses, for example after moving to another network.
pub fn forget() { *SEEN.lock().unwrap() = None }
fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let mut tls = ureq::tls::TlsConfig::builder();
        // Optional, for work networks: system/settings.txt can name an extra certificate file and a proxy.
        if let Some(f) = crate::settings::get("extra_ca") { if let Ok(b) = std::fs::read(if f.starts_with('/') { f.clone().into() } else { crate::files::home().join(f) }) { let mut v: Vec<ureq::tls::Certificate<'static>> = vec![]; for i in ureq::tls::parse_pem(&b).flatten() { if let ureq::tls::PemItem::Certificate(c) = i { v.push(c) } } tls = tls.root_certs(ureq::tls::RootCerts::from(v)) } }
        let mut c = ureq::Agent::config_builder().tls_config(tls.build()).http_status_as_error(false).max_redirects(10).max_idle_connections(48).max_idle_connections_per_host(12).timeout_connect(Some(Duration::from_secs(12))).timeout_global(Some(Duration::from_secs(60))).user_agent(super::js::AGENT).accept_encoding("gzip, br");
        if let Some(p) = crate::settings::get("proxy") { c = c.proxy(ureq::Proxy::new(&p).ok()) }
        ureq::Agent::with_parts(c.build(), ureq::unversioned::transport::DefaultConnector::new(), Book::default())
    })
}
/// For large downloads: no short time limit.
pub fn big() -> ureq::Agent { agent(); ureq::Agent::config_builder().tls_config(agent().config().tls_config().clone()).proxy(agent().config().proxy().cloned()).http_status_as_error(false).https_only(true).timeout_connect(Some(Duration::from_secs(15))).timeout_recv_response(Some(Duration::from_secs(30))).timeout_global(Some(crate::update::timeout())).user_agent("Wisp-update").build().new_agent() }
static CACHE: Mutex<(usize, Vec<(String, Arc<(String, Option<String>, Vec<u8>)>)>)> = Mutex::new((0, vec![]));
fn cached(u: &str) -> Option<Arc<(String, Option<String>, Vec<u8>)>> { CACHE.lock().unwrap().1.iter().find(|c| c.0 == u).map(|c| c.1.clone()) }
fn keep(u: &str, r: &Resp) { if r.status != 200 || r.body.len() > 2 << 20 { return } let mut c = CACHE.lock().unwrap(); c.0 += r.body.len(); c.1.push((u.into(), Arc::new((r.mime.clone(), r.charset.clone(), r.body.clone())))); while c.0 > 24 << 20 { let o = c.1.remove(0); c.0 -= o.1 .2.len() } }

fn explain(e: ureq::Error) -> String {
    let s = e.to_string(); let l = s.to_lowercase();
    if l.contains("certificate") || l.contains("invalid peer") { let odd = crate::clock::local(crate::clock::now()).tm_year < 126; return if odd { "This PC's clock is wrong, so secure sites can't be checked. It will fix itself shortly after going online. Then try again.".into() } else { "This site's security certificate isn't valid, so Wisp didn't connect. Someone may be interfering with the connection, or the site is set up wrongly.".into() } }
    if matches!(e, ureq::Error::HostNotFound) || l.contains("dns") || l.contains("lookup") || l.contains("resolve") { return if crate::settings::online() { "That address couldn't be found. Check the spelling.".into() } else { "You're offline. Click “Offline” at the bottom right to connect.".into() } }
    if l.contains("timeout") || l.contains("timed out") { return "The site took too long to answer.".into() } if l.contains("refused") { return "The site refused the connection.".into() }
    format!("The page couldn't be loaded ({s}).")
}
pub fn get(url: &str, post: Option<&str>, referer: Option<&str>, accept: &str, limit: u64) -> Result<Resp, String> {
    if let Some(d) = url.strip_prefix("data:") { let (h, b) = d.split_once(',').ok_or("bad data link")?; let raw = percent(b); let body = if h.ends_with(";base64") { base64(&raw) } else { raw }; return Ok(Resp { url: url.into(), status: 200, mime: h.split(';').next().unwrap_or("").into(), charset: None, name: None, body }) }
    if url.starts_with("file:") { let p = url::Url::parse(url).ok().and_then(|u| u.to_file_path().ok()).ok_or("bad address")?; let body = std::fs::read(&p).map_err(|e| format!("Couldn't open that file: {e}"))?; let mime = match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() { "html" | "htm" => "text/html", "css" => "text/css", "js" | "mjs" => "text/javascript", "svg" => "image/svg+xml", "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" => "image/x", _ => "text/plain" }; return Ok(Resp { url: url.into(), status: 200, mime: mime.into(), charset: None, name: None, body }) }
    if !url.starts_with("http") { return Err("Wisp can't open that kind of link.".into()) }
    let a = agent(); macro_rules! hdr { ($r:expr) => {{ let mut r = $r.header("Accept", accept).header("Accept-Language", "en-GB,en;q=0.9"); if let Some(f) = referer.and_then(|f| url::Url::parse(f).ok()).filter(|f| f.scheme().starts_with("http")) { r = r.header("Referer", format!("{}/", f.origin().ascii_serialization())) } r }} }
    let t0 = std::time::Instant::now(); let r = match post { Some(b) => hdr!(a.post(url)).header("Content-Type", if b.starts_with('{') { "application/json" } else { "application/x-www-form-urlencoded" }).send(b), None => hdr!(a.get(url)).call() };
    let mut r = r.map_err(|e| { forget(); explain(e) })?; crate::perf::page("first answer", t0.elapsed()); use ureq::ResponseExt;
    let fin = r.get_uri().to_string(); let h = |n: &str| r.headers().get(n).and_then(|v| v.to_str().ok()).map(|s| s.to_string()); let ct = h("content-type").unwrap_or_default(); let name = h("content-disposition").filter(|c| c.contains("attachment") || c.contains("filename")).map(|c| c.split("filename=").nth(1).map(|f| f.trim_matches(|c| c == '"' || c == ';' || c == ' ').split('"').next().unwrap_or("").to_string()).unwrap_or_default());
    let status = r.status().as_u16(); let body = r.body_mut().with_config().limit(limit).read_to_vec().map_err(explain)?; crate::perf::page("whole file", t0.elapsed());
    Ok(Resp { url: fin, status, mime: ct.split(';').next().unwrap_or("").trim().to_lowercase(), charset: ct.split("charset=").nth(1).map(|c| c.trim_matches(|c| c == '"' || c == ' ' || c == ';').to_string()), name, body })
}
fn percent(s: &str) -> Vec<u8> { let b = s.as_bytes(); let mut o = vec![]; let mut i = 0; while i < b.len() { if b[i] == b'%' && i + 2 < b.len() { if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) { o.push(v); i += 3; continue } } o.push(b[i]); i += 1 } o }
fn base64(b: &[u8]) -> Vec<u8> { let mut o = vec![]; let (mut a, mut n) = (0u32, 0); for c in b { let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, _ => continue }; a = a << 6 | v as u32; n += 6; if n >= 8 { n -= 8; o.push((a >> n) as u8) } } o }
pub fn decode(r: &[u8], cs: Option<&str>, html: bool) -> String {
    let mut label = cs.map(|s| s.to_string()); if label.is_none() && html { let h = String::from_utf8_lossy(&r[..r.len().min(2048)]).to_lowercase(); label = h.find("charset=").map(|i| h[i + 8..].trim_start_matches(['"', '\'']).chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect()) }
    let e = label.and_then(|l| encoding_rs::Encoding::for_label(l.as_bytes())).unwrap_or(if std::str::from_utf8(r).is_ok() { encoding_rs::UTF_8 } else { encoding_rs::WINDOWS_1252 }); e.decode(r).0.into_owned()
}

pub fn svg(data: &[u8], w: Option<u32>) -> Option<crate::gfx::Image> {
    let t = { let mut res = resvg::usvg::Resolvers::default(); res.image_href.resolve_string = Box::new(|_, _, _| None); resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default(), &res).ok()? }; let sz = t.size(); let k = w.map_or(1.0, |w| w as f32 / sz.width()).min(2400.0 / sz.width()).min(2400.0 / sz.height());
    let (pw, ph) = ((sz.width() * k).ceil().max(1.0) as u32, (sz.height() * k).ceil().max(1.0) as u32); let mut p = resvg::tiny_skia::Pixmap::new(pw, ph)?; resvg::render(&t, resvg::tiny_skia::Transform::from_scale(k, k), &mut p.as_mut());
    let d: Vec<u8> = p.pixels().iter().flat_map(|c| { let c = c.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect(); Some(crate::gfx::Image::from_rgba(pw as usize, ph as usize, &d))
}
const HTML: &str = "text/html,application/xhtml+xml,image/*;q=0.8,*/*;q=0.7";
fn allowed(url: &str, page: &str) -> bool { !url.starts_with("file:") || page.starts_with("file:") }
pub fn page(tx: Sender<Done>, url: String, post: Option<String>, from: Option<String>) { submit(true, Box::new(move || { let t0 = std::time::Instant::now(); let r = get(&url, post.as_deref(), from.as_deref(), HTML, 32 << 20); if std::env::var("WISP_DEBUG").is_ok() { eprintln!("page {url} {:?} {:?}", r.as_ref().map(|r| r.status), t0.elapsed()) } let _ = tx.send(Done::Page(r)); crate::ui::wake() })) }
pub fn css(tx: Sender<Done>, slot: usize, url: String, page: String) { submit(true, Box::new(move || { let t = if !allowed(&url, &page) { None } else if let Some(c) = cached(&url) { Some(decode(&c.2, c.1.as_deref(), false)) } else { get(&url, None, Some(&page), "text/css,*/*;q=0.1", 6 << 20).ok().filter(|r| r.status < 400).map(|r| { keep(&url, &r); decode(&r.body, r.charset.as_deref(), false) }) }; let _ = tx.send(Done::Css(slot, url, t)); crate::ui::wake() })) }
pub fn img(tx: Sender<Done>, url: String, page: String) { submit(false, Box::new(move || {
    let dec = |m: &str, b: &[u8]| { let h = &b[..b.len().min(300)]; if m.contains("svg") || h.windows(4).any(|w| w == b"<svg") { svg(b, None).map(|i| { let nat = i.nat; if i.w < 600 { let w = (i.w as u32 * 2).max(64); svg(b, Some(w)).map(|mut j| { j.nat = nat; j }).unwrap_or(i) } else { i } }) } else { crate::gfx::Image::decode(b) } };
    let t0 = std::time::Instant::now(); let i = if !allowed(&url, &page) { None } else if let Some(c) = cached(&url) { dec(&c.0, &c.2) } else { get(&url, None, Some(&page), "image/avif;q=0,image/webp,image/svg+xml,image/*,*/*;q=0.5", 12 << 20).ok().filter(|r| r.status < 400).and_then(|r| { if !url.starts_with("data:") { keep(&url, &r) } dec(&r.mime, &r.body) }) };
    if std::env::var("WISP_DEBUG").is_ok() { eprintln!("img {} {:?} {:?}", &url[..url.len().min(90)], i.as_ref().map(|i| (i.w, i.h)), t0.elapsed()) } let _ = tx.send(Done::Img(url, i)); crate::ui::wake() })) }
/// A module's text. Unlike ordinary scripts, another site has to allow this, because a page can read what it gets.
pub fn module_now(url: &str, page: &str) -> Option<String> {
    if url.starts_with("file:") { return if within(url, page) { script_now(url, page) } else { None } } if url.starts_with("data:") || origin(url) == origin(page) { return script_now(url, page) } if tracker(url) { return None }
    if let Some(c) = cached(&format!("module {url}")) { return Some(decode(&c.2, c.1.as_deref(), false)) } let r = ask(Ask { method: "GET".into(), url: url.into(), headers: vec![], body: vec![], page: page.into() }).ok().filter(|r| r.status < 400)?; let r = Resp { url: r.url, status: r.status, mime: String::new(), charset: None, name: None, body: r.body }; keep(&format!("module {url}"), &r); Some(decode(&r.body, None, false))
}
/// Is this file inside the folder of the app (or page) that wants it?
fn within(url: &str, page: &str) -> bool { let f = |u: &str| url::Url::parse(u).ok().and_then(|u| u.to_file_path().ok()).and_then(|p| p.canonicalize().ok()); match (f(url), f(page)) { (Some(a), Some(b)) => b.parent().map_or(false, |d| a.starts_with(d)), _ => false } }
pub fn module(tx: Sender<Done>, url: String, page: String) { submit(true, Box::new(move || { let t = module_now(&url, &page); let _ = tx.send(Done::Script(url, t)); crate::ui::wake() })) }
pub fn script(tx: Sender<Done>, url: String, page: String) { submit(true, Box::new(move || { let t = script_now(&url, &page); let _ = tx.send(Done::Script(url, t)); crate::ui::wake() })) }
pub fn script_now(url: &str, page: &str) -> Option<String> { if !allowed(url, page) || tracker(url) { None } else if let Some(c) = cached(url) { Some(decode(&c.2, c.1.as_deref(), false)) } else { get(url, None, Some(page), "*/*", 12 << 20).ok().filter(|r| r.status < 400 && !r.mime.contains("html")).map(|r| { keep(url, &r); decode(&r.body, r.charset.as_deref(), false) }) } }
/// Scripts that only measure or advertise. Leaving them out makes pages much quicker.
fn tracker(u: &str) -> bool { let h = u.split("//").nth(1).unwrap_or("").split(['/', ':']).next().unwrap_or(""); ["doubleclick.net", "googlesyndication.com", "google-analytics.com", "googletagmanager.com", "googletagservices.com", "adservice.google.com", "facebook.net", "hotjar.com", "scorecardresearch.com", "chartbeat.com", "criteo.com", "criteo.net", "taboola.com", "outbrain.com", "amazon-adsystem.com", "adnxs.com", "quantserve.com", "segment.com", "segment.io", "mixpanel.com", "fullstory.com", "clarity.ms", "newrelic.com", "nr-data.net", "optimizely.com", "moatads.com", "permutive.com", "permutive.app"].iter().any(|t| h == *t || h.ends_with(&format!(".{t}"))) }

// ------------------------------------------------------------ requests made by JavaScript
pub struct Xr { pub status: u16, pub url: String, pub headers: Vec<(String, String)>, pub body: Vec<u8> }
pub struct Ask { pub method: String, pub url: String, pub headers: Vec<(String, String)>, pub body: Vec<u8>, pub page: String }
pub fn origin(u: &str) -> String { url::Url::parse(u).map(|u| u.origin().ascii_serialization()).unwrap_or("null".into()) }
pub fn xhr(tx: Sender<Done>, id: u32, a: Ask) { submit(true, Box::new(move || { if std::env::var("WISP_DEBUG").is_ok() { eprintln!("js {} {}", a.method, a.url) } let r = ask(a); let _ = tx.send(Done::Net(id, r)); crate::ui::wake() })) }
/// Pages may only read other sites' answers when that site says so (CORS), and never with the cookies you have there.
fn ask(a: Ask) -> Result<Xr, String> {
    if a.url.starts_with("data:") { let r = get(&a.url, None, None, "*/*", 32 << 20)?; return Ok(Xr { status: 200, url: r.url, headers: vec![("content-type".into(), r.mime)], body: r.body }) }
    // An app may load its own files (levels, pictures), but nothing else on the stick.
    if a.url.starts_with("file:") && a.page.starts_with("file:") { let app = url::Url::parse(&a.page).ok().and_then(|u| u.to_file_path().ok()).and_then(|p| p.canonicalize().ok()).map_or(false, |p| crate::apps::dir().canonicalize().map_or(false, |d| p.starts_with(d))); if app && within(&a.url, &a.page) { let r = get(a.url.split(['?', '#']).next().unwrap(), None, None, "*/*", 64 << 20)?; return Ok(Xr { status: 200, url: r.url, headers: vec![], body: r.body }) } return Err("pages can't read files on the stick".into()) }
    if !a.url.starts_with("http") { return Err("only web addresses can be fetched".into()) } if tracker(&a.url) { return Err("blocked".into()) }
    if a.page.starts_with("https:") && a.url.starts_with("http:") { return Err("a secure page can't fetch from an insecure address".into()) }
    let me = origin(&a.page); let same = origin(&a.url) == me; static OTHER: OnceLock<ureq::Agent> = OnceLock::new();
    let ag = if same { agent().clone() } else { let o = OTHER.get_or_init(|| ureq::Agent::with_parts(agent().config().clone(), ureq::unversioned::transport::DefaultConnector::new(), Book::default())); o.cookie_jar_lock().clear(); o.clone() };
    let hs: Vec<(String, String)> = a.headers.into_iter().map(|(k, v)| (k.to_lowercase(), v)).filter(|(k, _)| !matches!(k.as_str(), "cookie" | "cookie2" | "host" | "origin" | "referer" | "user-agent" | "content-length" | "connection" | "transfer-encoding" | "upgrade" | "te" | "trailer" | "keep-alive" | "expect" | "date" | "via" | "accept-encoding" | "access-control-request-method" | "access-control-request-headers") && !k.starts_with("sec-") && !k.starts_with("proxy-")).collect();
    let grants = |h: &ureq::http::HeaderMap| h.get("access-control-allow-origin").and_then(|v| v.to_str().ok()).map_or(false, |v| v == "*" || v == me);
    if !same {
        let odd: Vec<&str> = hs.iter().filter(|(k, v)| !matches!(k.as_str(), "accept" | "accept-language" | "content-language") && !(k == "content-type" && ["application/x-www-form-urlencoded", "multipart/form-data", "text/plain"].iter().any(|t| v.to_lowercase().starts_with(t)))).map(|h| h.0.as_str()).collect();
        if !odd.is_empty() || !matches!(a.method.as_str(), "GET" | "HEAD" | "POST") {
            let mut q = ureq::http::Request::builder().method("OPTIONS").uri(&a.url).header("Origin", &me).header("Access-Control-Request-Method", &a.method); if !odd.is_empty() { q = q.header("Access-Control-Request-Headers", odd.join(",")) }
            let r = ag.run(q.body(()).map_err(|e| e.to_string())?).map_err(explain)?; let list = |n: &str| r.headers().get_all(n).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).map(|v| v.trim().to_lowercase()).collect::<Vec<_>>();
            let (m, h) = (list("access-control-allow-methods"), list("access-control-allow-headers"));
            let ok = r.status().is_success() && grants(r.headers()) && (matches!(a.method.as_str(), "GET" | "HEAD" | "POST") || m.iter().any(|x| x == "*" || x.eq_ignore_ascii_case(&a.method))) && odd.iter().all(|o| h.iter().any(|x| x == o || x == "*" && *o != "authorization")); if !ok { return Err("that site doesn't allow this page to ask (CORS)".into()) }
        }
    }
    let mut q = ureq::http::Request::builder().method(a.method.as_str()).uri(&a.url).header("Accept-Language", "en-GB,en;q=0.9"); if !hs.iter().any(|h| h.0 == "accept") { q = q.header("Accept", "*/*") } for (k, v) in &hs { q = q.header(k, v) }
    if !same || !matches!(a.method.as_str(), "GET" | "HEAD") { q = q.header("Origin", &me) } if me != "null" { q = q.header("Referer", if same { a.page.split('#').next().unwrap().to_string() } else { format!("{me}/") }) }
    let r = if a.body.is_empty() && matches!(a.method.as_str(), "GET" | "HEAD" | "OPTIONS" | "DELETE") { ag.run(q.body(()).map_err(|e| e.to_string())?) } else { ag.run(q.body(a.body).map_err(|e| e.to_string())?) };
    let mut r = r.map_err(explain)?; use ureq::ResponseExt; let fin = r.get_uri().to_string(); let home = origin(&fin) == me; if !home && !grants(r.headers()) { return Err("that site doesn't allow this page to read its answer (CORS)".into()) }
    let shown: Vec<String> = r.headers().get_all("access-control-expose-headers").iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).map(|v| v.trim().to_lowercase()).collect();
    let headers = r.headers().iter().filter(|(k, _)| { let k = k.as_str(); !k.starts_with("set-cookie") && (home || matches!(k, "cache-control" | "content-language" | "content-length" | "content-type" | "expires" | "last-modified" | "pragma") || shown.iter().any(|s| s == "*" || s == k)) }).map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).to_string())).collect();
    Ok(Xr { status: r.status().as_u16(), url: fin, headers, body: r.body_mut().with_config().limit(48 << 20).read_to_vec().map_err(explain)? })
}
/// A cookie set by a page's own script, for that page's own site.
pub fn cookie(c: &str, page: &str) { if let Ok(u) = page.parse::<ureq::http::Uri>() { if let Ok(k) = ureq::Cookie::parse(c.to_string(), &u) { let _ = agent().cookie_jar_lock().insert(k, &u); } } }
pub type Images = HashMap<String, Option<std::rc::Rc<crate::gfx::Image>>>;
