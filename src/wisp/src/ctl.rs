//! Lets commands typed in the Terminal talk to the running desktop ("open file", "theme Dusk"…).
use std::os::unix::net::UnixDatagram; use std::sync::Mutex;
static INBOX: Mutex<Vec<String>> = Mutex::new(vec![]);
pub fn path() -> String { std::env::var("WISP_SOCK").unwrap_or("/run/wisp.sock".into()) }
pub fn listen() { let p = path(); let _ = std::fs::remove_file(&p); if let Ok(s) = UnixDatagram::bind(&p) { let _ = std::thread::Builder::new().stack_size(128 << 10).spawn(move || { let mut b = [0u8; 4096]; while let Ok(n) = s.recv(&mut b) { INBOX.lock().unwrap().push(String::from_utf8_lossy(&b[..n]).into()); crate::ui::wake() } }); } }
pub fn take() -> Vec<String> { std::mem::take(&mut *INBOX.lock().unwrap()) }
pub fn send(m: &str) -> i32 { match UnixDatagram::unbound().and_then(|s| s.send_to(m.as_bytes(), path())) { Ok(_) => 0, Err(_) => { eprintln!("The desktop isn't running."); 1 } } }
pub fn push(m: &str) { INBOX.lock().unwrap().push(m.into()) }
