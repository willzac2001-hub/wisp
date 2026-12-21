//! Settings > Wi-Fi > Test the connection: how fast it is and whether it keeps dropping out. Pings the router (is the
//! link to it steady?) and the internet (is the line beyond it?), times a name lookup, then downloads for 20 seconds
//! counting every second in which nothing arrived. Saved to Documents for sending on.
use std::sync::Mutex; use std::time::{Duration, Instant};
pub static OUT: Mutex<(bool, Vec<String>)> = Mutex::new((false, Vec::new()));
fn say(l: String) { OUT.lock().unwrap().1.push(l); crate::ui::wake() }
fn pings(v: &[Option<f32>]) -> String { let got: Vec<f32> = v.iter().flatten().copied().collect(); let lost = v.len() - got.len(); if got.is_empty() { return "no answer at all".into() }
    let avg = got.iter().sum::<f32>() / got.len() as f32; let max = got.iter().cloned().fold(0.0, f32::max); format!("{:.0} ms on average, slowest {:.0} ms, {} of {} lost ({:.0}%)", avg, max, lost, v.len(), lost as f32 * 100.0 / v.len() as f32) }
pub fn start() {
    { let mut o = OUT.lock().unwrap(); if o.0 { return } *o = (true, vec![]); } crate::ui::wake();
    std::thread::spawn(|| { use std::io::Read;
        say(format!("Connection test, {}", crate::clock::stamp(crate::clock::now())));
        match crate::net::watch::gateway() { Some((g, _)) => say(format!("Router ({g}): {}", pings(&crate::net::trace::ping(g.into(), 20, Duration::from_millis(100))))), None => say("Router: not connected to a network".into()) }
        say(format!("Internet (1.1.1.1): {}", pings(&crate::net::trace::ping("1.1.1.1".parse().unwrap(), 30, Duration::from_millis(200)))));
        let t = Instant::now(); let ok = crate::net::dns::lookup("dl.flathub.org", 1).is_some(); say(format!("Looking up Flathub's address: {}", if ok { format!("{} ms", t.elapsed().as_millis()) } else { "failed".into() }));
        // 20 seconds of download, second by second
        let mut secs: Vec<u64> = vec![]; let mut err = String::new();
        match crate::web::net::big().get("https://speed.cloudflare.com/__down?bytes=200000000").call() { Err(e) => err = e.to_string(), Ok(r) => { let mut s = r.into_body().into_with_config().limit(300_000_000).reader(); let mut b = vec![0u8; 1 << 16]; let t0 = Instant::now(); let mut cur = 0u64; let mut sec = 0;
            // a reader thread so a stalled read still lets the seconds tick by
            let (tx, rxc) = std::sync::mpsc::channel::<usize>(); std::thread::spawn(move || { loop { match s.read(&mut b) { Ok(0) | Err(_) => { let _ = tx.send(0); break } Ok(n) => { if tx.send(n).is_err() { break } } } } });
            while t0.elapsed() < Duration::from_secs(20) { match rxc.recv_timeout(Duration::from_millis(200)) { Ok(0) => break, Ok(n) => cur += n as u64, Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {} Err(_) => break }
                let now = t0.elapsed().as_secs() as usize; while sec < now { secs.push(cur); cur = 0; sec += 1; let tot: u64 = secs.iter().sum(); let l = format!("Downloading: {:.1} MB so far", tot as f64 / 1e6); { let mut o = OUT.lock().unwrap(); if o.1.last().map_or(false, |x| x.starts_with("Downloading")) { *o.1.last_mut().unwrap() = l } else { o.1.push(l) } } crate::ui::wake() } } } }
        { let mut o = OUT.lock().unwrap(); o.1.retain(|l| !l.is_empty() && !l.starts_with("Downloading")); }
        if secs.is_empty() { say(format!("Download: couldn't start ({})", if err.is_empty() { "no data arrived".into() } else { err })) } else {
            let tot: u64 = secs.iter().sum(); let mbps = tot as f64 * 8.0 / 1e6 / secs.len() as f64; let empty = secs.iter().filter(|&&b| b == 0).count();
            let mut run = 0; let mut longest = 0; for &b in &secs { if b == 0 { run += 1; longest = longest.max(run) } else { run = 0 } }
            say(format!("Download: {:.1} Mbit/s on average ({:.1} MB in {} s), best second {:.1} Mbit/s", mbps, tot as f64 / 1e6, secs.len(), *secs.iter().max().unwrap() as f64 * 8.0 / 1e6));
            say(format!("Drop-outs: {} second(s) with nothing arriving, longest {} s in a row", empty, longest));
            say(if longest >= 5 { "Verdict: the connection keeps stopping for several seconds at a time. Big downloads will stall; try nearer the router or phone, or another network.".into() } else if mbps < 2.0 { "Verdict: steady but slow. Big apps will take a long time (Steam's first download is about 1 GB).".into() } else { "Verdict: looks fine for downloading apps.".into() }) }
        let text = OUT.lock().unwrap().1.join("\n"); let d = crate::files::home().join("Documents"); let _ = std::fs::create_dir_all(&d); let _ = std::fs::write(d.join("Wisp connection test.txt"), text + "\n");
        say("Saved to Documents as \"Wisp connection test.txt\".".into()); OUT.lock().unwrap().0 = false; crate::ui::wake();
    });
}
