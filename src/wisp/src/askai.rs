//! `wisp claude QUESTION`: asks Claude over the internet with the person's own Anthropic API key, for text mode.
//! The key is in ~/system/claude.key (first line; an optional second line names the model). Nothing else is sent:
//! just the question and a short note to keep answers brief. `wisp claude key` stores a key.
use std::io::{BufRead, Read, Write};

fn key_file() -> std::path::PathBuf { crate::files::home().join("system/claude.key") }

/// A JSON string, quotes included.
fn js(s: &str) -> String { let mut o = String::from("\""); for c in s.chars() { match c { '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"), '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"), c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)), c => o.push(c) } } o.push('"'); o }

/// Every "text" value in the reply, decoded (the answer's text blocks, in order).
fn texts(j: &str) -> Vec<String> { let mut out = vec![]; let mut rest = j;
    while let Some(i) = rest.find("\"text\":") { let mut s = rest[i + 7..].trim_start(); if !s.starts_with('"') { rest = s; continue } s = &s[1..]; let mut v = String::new(); let mut it = s.char_indices(); let mut end = s.len();
        while let Some((k, c)) = it.next() { match c { '"' => { end = k + 1; break } '\\' => match it.next().map(|x| x.1) { Some('n') => v.push('\n'), Some('t') => v.push('\t'), Some('r') => {} Some('u') => { let h: String = (0..4).filter_map(|_| it.next().map(|x| x.1)).collect(); if let Some(ch) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) { v.push(ch) } } Some(o) => v.push(o), None => {} }, c => v.push(c) } }
        out.push(v); rest = &s[end.min(s.len())..]; } out }

pub fn cli(a: &[String]) -> i32 {
    if a.first().map(|s| s.as_str()) == Some("key") { print!("  Paste your Anthropic API key (from console.anthropic.com), then Enter: "); let _ = std::io::stdout().flush(); let mut k = String::new(); let _ = std::io::stdin().lock().read_line(&mut k); let k = k.trim();
        if !k.starts_with("sk-ant-") { println!("  That doesn't look like an Anthropic key (they start sk-ant-). Nothing was saved."); return 1 }
        let _ = std::fs::create_dir_all(key_file().parent().unwrap()); if std::fs::write(key_file(), format!("{k}\n")).is_err() { println!("  Couldn't save it."); return 1 }
        #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(key_file(), std::fs::Permissions::from_mode(0o600)); } println!("  Saved. Now: claude your question"); return 0 }
    let q = a.join(" "); if q.trim().is_empty() { println!("  Ask something: claude what's the boiling point of water at altitude?"); return 1 }
    let kf = std::fs::read_to_string(key_file()).unwrap_or_default(); let mut lines = kf.lines(); let Some(key) = lines.next().map(str::trim).filter(|k| !k.is_empty()) else { println!("  No API key yet. Type: claude key"); return 1 };
    let model = lines.next().map(str::trim).filter(|m| !m.is_empty()).unwrap_or("claude-haiku-5-5");
    let body = format!("{{\"model\":{},\"max_tokens\":1024,\"system\":{},\"messages\":[{{\"role\":\"user\",\"content\":{}}}]}}", js(model), js("You are answering in a plain text terminal on Wisp, a small computer. Be brief and plain: no markdown, no tables. Short paragraphs or simple numbered steps."), js(&q));
    let r = crate::web::net::big().post("https://api.anthropic.com/v1/messages").header("x-api-key", key).header("anthropic-version", "2023-06-01").header("content-type", "application/json").send(body.as_str());
    match r { Ok(mut r) => { let mut s = String::new(); let _ = r.body_mut().as_reader().read_to_string(&mut s); let t = texts(&s); if t.is_empty() { println!("  Claude sent nothing back."); return 1 } println!("{}", t.join("\n")); 0 }
        Err(e) => { let m = e.to_string(); println!("  {}", if m.contains("401") { "Claude didn't accept that API key. Type claude key to change it.".to_string() } else if m.contains("429") { "Too many questions too fast, or out of credit. Wait a moment, or check console.anthropic.com.".into() } else if m.contains("dns") || m.contains("connect") || m.contains("resolve") { "Can't reach Claude: are you online? (type net)".into() } else { format!("That didn't work: {m}") }); 1 } } }

#[cfg(test)] mod tests { #[test] fn reads_reply() { let j = r#"{"content":[{"type":"text","text":"Hi \"there\"\nline two \u00e9"}],"model":"x"}"#; assert_eq!(super::texts(j), vec!["Hi \"there\"\nline two é".to_string()]); assert_eq!(super::js("a\"b\n"), "\"a\\\"b\\n\""); } }
