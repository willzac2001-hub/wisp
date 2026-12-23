//! The offline AI for text mode: llama.cpp (from this project's "ai" release) running a model from Ollama's library
//! (ollama.com/library), so any model there can be used. Simple mode picks a size for this PC's memory; advanced mode
//! takes any name, such as gemma3:4b. Models up to 4 GB go on the stick (/usb/wisp/ai); bigger ones need Wisp's extra
//! space (/data/ai), because the stick's FAT part can't hold a file that big. Everything is checked against SHA-256,
//! and downloads carry on after the connection drops.
use std::path::PathBuf;
use std::sync::Mutex;

/// Simple mode's choices: (what to call it, Ollama name, about how big, memory it suits in GB).
pub const TIERS: [(&str, &str, &str, u64); 3] = [("Tiny", "qwen2.5:0.5b", "400 MB, quick on anything", 0), ("Light", "llama3.2:3b", "2 GB, for laptops", 8), ("Heavier", "qwen2.5:7b", "4.7 GB, for desktops", 24)];
fn mem_gb() -> u64 { std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemTotal:")).and_then(|l| l.split_whitespace().next()).and_then(|x| x.parse::<u64>().ok())).unwrap_or(0) >> 20 }
/// The tier that suits this PC: Heavier with 24 GB or more (shown as 23 by the kernel), Light from 8, else Tiny.
pub fn suggested() -> usize { let gb = mem_gb() + 1; TIERS.iter().rposition(|t| gb >= t.3).unwrap_or(0) }

const STICK: &str = "wisp/ai";
fn stick() -> PathBuf { crate::files::home().join(STICK) }
/// Where the model is: the stick, or the extra space for big ones.
fn dirs() -> [PathBuf; 3] { [stick(), "/data/ai".into(), "/disk/data/ai".into()] }
fn file_for(name: &str) -> String { format!("{}.gguf", name.replace(['/', ':'], "-")) }
/// The model that's ready, by its Ollama name.
pub fn have() -> Option<String> { if !stick().join("llama-basic").exists() { return None } let n = crate::settings::get("ai_model").filter(|n| !n.is_empty())?; let f = file_for(&n); dirs().iter().any(|d| d.join(&f).exists()).then_some(n) }
/// What's happening now, for Settings: (busy, line).
pub static STATE: Mutex<(bool, String)> = Mutex::new((false, String::new()));

/// Ollama's name ("llama3.2:3b", "gemma3", "someone/model:tag") to its library path and tag.
fn parse(name: &str) -> Option<(String, String)> { let n = name.trim().to_lowercase(); if n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || "._-:/".contains(c)) { return None } let (m, t) = n.split_once(':').unwrap_or((&n, "latest")); if m.is_empty() || t.is_empty() || m.starts_with('/') { return None } Some((if m.contains('/') { m.to_string() } else { format!("library/{m}") }, t.to_string())) }
/// The model layer of an Ollama manifest: (sha256, size).
fn model_layer(j: &str) -> Option<(String, u64)> { let i = j.find("application/vnd.ollama.image.model")?; let a = j[..i].rfind('{')?; let b = i + j[i..].find('}')?; let o = &j[a..b];
    let d = o.split("\"digest\"").nth(1)?.split('"').nth(1)?.strip_prefix("sha256:")?.to_string(); let s = o.split("\"size\"").nth(1)?.trim_start_matches([':', ' ']).split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?; Some((d, s)) }

pub fn get(name: String) { { let mut s = STATE.lock().unwrap(); if s.0 { return } *s = (true, "Starting…".into()) } std::thread::spawn(move || { let r = (|| -> Result<(), String> {
    let say = |t: String| { STATE.lock().unwrap().1 = t; crate::ui::wake() }; let name = name.trim().to_lowercase();
    let (path, tag) = parse(&name).ok_or("That isn't a model name. Names look like llama3.2:3b or gemma3:4b, as on ollama.com/library.")?;
    say(format!("Looking up {name} on Ollama…"));
    let man = crate::web::net::big().get(&format!("https://registry.ollama.ai/v2/{path}/manifests/{tag}")).header("Accept", "application/vnd.docker.distribution.manifest.v2+json").call()
        .map_err(|e| if e.to_string().contains("404") { format!("Ollama has no model called {name}. Check the name on ollama.com/library.") } else { format!("Couldn't reach Ollama: {e}") })?;
    let mut j = String::new(); { use std::io::Read; let mut man = man; let _ = man.body_mut().as_reader().take(1 << 20).read_to_string(&mut j); }
    let (hash, size) = model_layer(&j).ok_or(format!("{name} has no model file Wisp can run."))?;
    if size > mem_gb().max(1) << 30 { return Err(format!("{name} is {:.1} GB, more than this PC's memory, so it couldn't run here. Pick a smaller one.", size as f64 / 1e9)) }
    // the program goes on the stick (text mode needs it there); the model too unless it's 4 GB or more
    let s = stick(); std::fs::create_dir_all(&s).map_err(|e| e.to_string())?;
    let md = if size >= 4 << 30 { if !(crate::full::script(&["space"]) == 0 && crate::full::mounted()) { return Err(format!("{name} is {:.1} GB, too big for the stick's FAT part. Install the full browser first (it makes Wisp's extra space), or pick a smaller model.", size as f64 / 1e9)) } PathBuf::from("/data/ai") } else { s.clone() };
    std::fs::create_dir_all(&md).map_err(|e| e.to_string())?;
    let base = crate::update::base_for("ai")?; let list = crate::web::net::get(&format!("{base}/ai.txt"), None, None, "text/plain", 1 << 14)?; if list.status != 200 { return Err("The offline AI hasn't been published at your update address yet.".into()) }
    let t = String::from_utf8_lossy(&list.body).into_owned(); let h = |n: &str| t.lines().find(|l| l.ends_with(n) && l.len() > 64).map(|l| l[..64].to_string()); let sz = |n: &str| t.lines().find_map(|l| l.strip_suffix(n).and_then(|s| s.trim().parse::<u64>().ok()));
    for n in ["llama-avx2", "llama-basic"] { let (Some(hh), Some(z)) = (h(n), sz(n)) else { return Err("The offline AI's list is incomplete.".into()) }; if crate::update::hash(&s.join(n)).as_deref() == Some(&hh) { continue }
        let part = s.join(format!("{n}.part")); crate::update::fetch_resume(&format!("{base}/{n}"), &part, z, &hh, &|got| say(format!("Getting the AI program: {} of {} MB", got >> 20, z >> 20)))?; std::fs::rename(&part, s.join(n)).map_err(|e| e.to_string())?; }
    let f = file_for(&name); if crate::update::hash(&md.join(&f)).as_deref() != Some(&hash) { let part = md.join(format!("{f}.part"));
        crate::update::fetch_resume(&format!("https://registry.ollama.ai/v2/{path}/blobs/sha256:{hash}"), &part, size, &hash, &|got| say(format!("Getting {name}: {} of {} MB", got >> 20, size >> 20)))?; std::fs::rename(&part, md.join(&f)).map_err(|e| e.to_string())?; }
    // one model at a time, so they don't fill the stick
    for d in dirs() { if let Ok(r) = std::fs::read_dir(&d) { for e in r.flatten() { let n = e.file_name().to_string_lossy().into_owned(); if n.ends_with(".gguf") && !(n == f && d == md) { let _ = std::fs::remove_file(e.path()); } } } }
    crate::settings::put("ai_model", &name); Ok(()) })();
    *STATE.lock().unwrap() = (false, match r { Ok(()) => "Ready. In text mode, type ask and your question.".into(), Err(e) => e }); crate::ui::wake() }); }

pub fn remove() { for d in dirs() { if let Ok(r) = std::fs::read_dir(&d) { for e in r.flatten() { let _ = std::fs::remove_file(e.path()); } } } crate::settings::put("ai_model", ""); *STATE.lock().unwrap() = (false, "Removed.".into()) }

#[cfg(test)] mod tests { use super::*;
    #[test] fn names() { assert_eq!(parse("llama3.2:3b"), Some(("library/llama3.2".into(), "3b".into()))); assert_eq!(parse("Gemma3"), Some(("library/gemma3".into(), "latest".into()))); assert_eq!(parse("me/x:q4"), Some(("me/x".into(), "q4".into()))); assert_eq!(parse("bad name"), None); assert_eq!(file_for("me/x:q4"), "me-x-q4.gguf"); }
    #[test] fn manifest() { let j = r#"{"schemaVersion":2,"layers":[{"mediaType":"application/vnd.ollama.image.model","digest":"sha256:c5396e06af29","size":397807936},{"mediaType":"application/vnd.ollama.image.license","digest":"sha256:83","size":11343}]}"#; assert_eq!(model_layer(j), Some(("c5396e06af29".into(), 397807936))); } }
