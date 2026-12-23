//! The offline AI for text mode: llama.cpp (from this project's "ai" release) and a Qwen 2.5 model (Hugging Face,
//! Apache 2.0), kept in /usb/wisp/ai. Settings, Privacy gets it; text mode's `ask` uses it. Both are checked against
//! SHA-256 before they're kept.
use std::path::PathBuf;
use std::sync::Mutex;

/// (what to call it, file, address, size, SHA-256)
pub const MODELS: [(&str, &str, &str, u64, &str); 2] = [
    ("Small and quick, 490 MB", "qwen2.5-0.5b-instruct-q4_k_m.gguf", "https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/main/qwen2.5-0.5b-instruct-q4_k_m.gguf", 491400032, "74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db"),
    ("Cleverer but slower, 1.1 GB", "qwen2.5-1.5b-instruct-q4_k_m.gguf", "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf", 1117320736, "6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e"),
];
pub fn dir() -> PathBuf { crate::files::home().join("wisp/ai") }
/// The model that's there, if any (index into MODELS).
pub fn have() -> Option<usize> { if !dir().join("llama-basic").exists() { return None } MODELS.iter().position(|m| dir().join(m.1).exists()) }
/// What's happening now, for Settings: (busy, line).
pub static STATE: Mutex<(bool, String)> = Mutex::new((false, String::new()));

pub fn get(which: usize) { { let mut s = STATE.lock().unwrap(); if s.0 { return } *s = (true, "Starting…".into()) } std::thread::spawn(move || { let r = (|| -> Result<(), String> {
    let say = |t: String| { STATE.lock().unwrap().1 = t; crate::ui::wake() }; let d = dir(); std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    // The program: two forms (AVX2 and older processors), listed with their sizes and hashes in ai.txt.
    let base = crate::update::base_for("ai")?; let list = crate::web::net::get(&format!("{base}/ai.txt"), None, None, "text/plain", 1 << 14)?; if list.status != 200 { return Err("The offline AI hasn't been published at your update address yet.".into()) }
    let t = String::from_utf8_lossy(&list.body).into_owned(); let hash = |n: &str| t.lines().find(|l| l.ends_with(n) && l.len() > 64).map(|l| l[..64].to_string()); let size = |n: &str| t.lines().find_map(|l| l.strip_suffix(n).and_then(|s| s.trim().parse::<u64>().ok()));
    for n in ["llama-avx2", "llama-basic"] { let (Some(h), Some(sz)) = (hash(n), size(n)) else { return Err("The offline AI's list is incomplete.".into()) }; if crate::update::hash(&d.join(n)).as_deref() == Some(&h) { continue }
        let part = d.join(format!("{n}.part")); crate::update::fetch_resume(&format!("{base}/{n}"), &part, sz, &h, &|have| say(format!("Getting the AI program: {} of {} MB", have >> 20, sz >> 20)))?; std::fs::rename(&part, d.join(n)).map_err(|e| e.to_string())?; }
    let m = MODELS[which]; if crate::update::hash(&d.join(m.1)).as_deref() != Some(m.4) { let part = d.join(format!("{}.part", m.1)); crate::update::fetch_resume(m.2, &part, m.3, m.4, &|have| say(format!("Getting the model: {} of {} MB", have >> 20, m.3 >> 20)))?; std::fs::rename(&part, d.join(m.1)).map_err(|e| e.to_string())?; }
    for (i, o) in MODELS.iter().enumerate() { if i != which { let _ = std::fs::remove_file(d.join(o.1)); } } Ok(()) })();
    *STATE.lock().unwrap() = (false, match r { Ok(()) => "Ready. In text mode, type ask and your question.".into(), Err(e) => e }); crate::ui::wake() }); }

pub fn remove() { let d = dir(); for m in MODELS { let _ = std::fs::remove_file(d.join(m.1)); } for n in ["llama-avx2", "llama-basic"] { let _ = std::fs::remove_file(d.join(n)); } *STATE.lock().unwrap() = (false, "Removed.".into()) }
