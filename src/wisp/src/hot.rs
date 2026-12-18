//! Wisp's own Wi-Fi network, for when there's no router: phones and other PCs join it and use Send files.
//! hostapd runs the network and busybox's udhcpd hands out addresses. There is no internet through it.
use std::process::Command;
pub const ADDR: &str = "10.42.0.1";
fn card() -> Option<String> { std::fs::read_dir("/sys/class/net").ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| std::path::Path::new(&format!("/sys/class/net/{n}/phy80211")).exists()) }
pub fn on() -> Option<String> { std::fs::read_dir("/run").ok()?.flatten().find_map(|e| e.file_name().to_string_lossy().strip_prefix("hotspot.").map(|x| x.to_string())) }
/// Its name and password, made up once and kept.
pub fn names() -> (String, String) { let n = crate::settings::get("hot_name").filter(|x| !x.is_empty()).unwrap_or_else(|| { let r = rnd(); let n = format!("Wisp-{:04X}", r & 0xffff); crate::settings::put("hot_name", &n); n }); let p = crate::settings::get("hot_pass").filter(|x| x.len() >= 8).unwrap_or_else(|| { const L: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789"; let mut r = rnd(); let mut p = String::new(); for i in 0..10 { if i == 5 { p.push('-') } p.push(L[(r % L.len() as u64) as usize] as char); r /= L.len() as u64 } crate::settings::put("hot_pass", &p); p }); (n, p) }
fn rnd() -> u64 { let mut b = [0u8; 8]; unsafe { libc::getrandom(b.as_mut_ptr() as _, 8, 0) }; u64::from_le_bytes(b) }
fn sh(c: &str) -> bool { Command::new("/bin/sh").arg("-c").arg(c).status().map_or(false, |s| s.success()) }
pub fn start() -> Result<String, String> {
    let i = card().ok_or("this PC has no Wi-Fi card Wisp can use")?; let (n, p) = names(); std::fs::write(format!("/run/hotspot.{i}"), "").map_err(|e| e.to_string())?;
    if crate::settings::wifi_dev().is_some() { crate::settings::wpa("TERMINATE"); } for _ in 0..20 { if crate::settings::wifi_dev().is_none() { break } std::thread::sleep(std::time::Duration::from_millis(100)) } let _ = Command::new("pkill").args(["-f", &format!("udhcpc -i {i}")]).status();
    std::fs::write("/run/hostapd.conf", format!("interface={i}\ndriver=nl80211\nctrl_interface=/run/hostapd\nssid={n}\nutf8_ssid=1\ncountry_code={}\nhw_mode=g\nchannel=6\nieee80211n=1\nwmm_enabled=1\nauth_algs=1\nwpa=2\nwpa_key_mgmt=WPA-PSK\nrsn_pairwise=CCMP\nwpa_passphrase={p}\n", crate::settings::get("country").filter(|c| c.len() == 2).unwrap_or("GB".into()))).map_err(|e| e.to_string())?;
    sh(&format!("ip addr flush dev {i}; ip link set {i} up; ip addr add {ADDR}/24 dev {i}"));
    let o = crate::bt::env(&mut Command::new("/drv/bt/bin/hostapd")).args(["-B", "-P", "/run/hostapd.pid", "/run/hostapd.conf"]).output().map_err(|e| e.to_string())?;
    if !o.status.success() { let t = String::from_utf8_lossy(&o.stdout).to_string(); stop(); return Err(if t.contains("not support") || t.contains("Could not") && t.contains("mode") { "this PC's Wi-Fi card can't run a network of its own".into() } else { format!("it didn't start ({})", t.lines().filter(|l| !l.is_empty()).last().unwrap_or("no reason given")) }) }
    // Addresses for whatever joins. No router or name server is offered, so phones keep using their mobile data for the internet.
    let _ = crate::bt::env(&mut Command::new("/drv/bt/bin/dnsmasq")).args([&format!("--interface={i}"), "--bind-interfaces", "--except-interface=lo", "--port=0", "--no-resolv", "--no-hosts", "--dhcp-range=10.42.0.10,10.42.0.99,1h", "--dhcp-option=3", "--dhcp-option=6", "--dhcp-leasefile=/run/dnsmasq.leases", "--pid-file=/run/dnsmasq.pid", "--user=root", "--group=root"]).status(); Ok(format!("Wi-Fi “{n}” is on. Password: {p}"))
}
pub fn stop() { if let Some(i) = on() { sh("kill $(cat /run/hostapd.pid /run/dnsmasq.pid 2>/dev/null) 2>/dev/null; pkill -f /drv/bt/bin/hostapd; pkill -f /drv/bt/bin/dnsmasq; sleep 1"); sh(&format!("ip addr flush dev {i}")); let _ = std::fs::remove_file(format!("/run/hotspot.{i}")); let _ = std::fs::remove_file(format!("/run/card.{i}")); } }
/// How many phones or PCs have joined.
pub fn joined() -> usize { std::fs::read_dir("/run/hostapd").ok().and_then(|_| crate::bt::env(&mut Command::new("/drv/bt/bin/hostapd_cli")).args(["-p", "/run/hostapd", "all_sta"]).output().ok()).map_or(0, |o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| { let l = l.trim(); l.len() == 17 && l.matches(':').count() == 5 }).count()) }
