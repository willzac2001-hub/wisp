//! Time of day, using the C library's time-zone rules (no time-zone database needed).
pub const ZONES: [(&str, &str, &str); 11] = [("UK and Ireland", "GMT0BST,M3.5.0/1,M10.5.0", "Europe/London"), ("Central Europe", "CET-1CEST,M3.5.0,M10.5.0/3", "Europe/Berlin"), ("Eastern Europe", "EET-2EEST,M3.5.0/3,M10.5.0/4", "Europe/Helsinki"), ("US Eastern", "EST5EDT,M3.2.0,M11.1.0", "America/New_York"), ("US Central", "CST6CDT,M3.2.0,M11.1.0", "America/Chicago"), ("US Mountain", "MST7MDT,M3.2.0,M11.1.0", "America/Denver"), ("US Pacific", "PST8PDT,M3.2.0,M11.1.0", "America/Los_Angeles"), ("India", "IST-5:30", "Asia/Kolkata"), ("Japan", "JST-9", "Asia/Tokyo"), ("Sydney", "AEST-10AEDT,M10.1.0,M4.1.0/3", "Australia/Sydney"), ("UTC", "UTC0", "Etc/UTC")];
pub fn set_zone(i: usize) { std::env::set_var("TZ", ZONES[i % ZONES.len()].1); extern "C" { fn tzset(); } unsafe { tzset() } }
pub fn now() -> i64 { unsafe { libc::time(std::ptr::null_mut()) as i64 } }
pub fn local(t: i64) -> libc::tm { unsafe { let mut tm: libc::tm = std::mem::zeroed(); let t = t as libc::time_t; libc::localtime_r(&t, &mut tm); tm } }
const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAY: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub fn hm() -> String { let t = local(now()); if crate::settings::num("clock12") == Some(1) { format!("{}:{:02} {}", (t.tm_hour + 11) % 12 + 1, t.tm_min, if t.tm_hour < 12 { "am" } else { "pm" }) } else { format!("{:02}:{:02}", t.tm_hour, t.tm_min) } }
pub fn date() -> String { let t = local(now()); format!("{} {} {}", DAY[t.tm_wday as usize % 7], t.tm_mday, MON[t.tm_mon as usize % 12]) }
pub fn stamp(t: i64) -> String { let t = local(t); format!("{} {} {}, {:02}:{:02}", t.tm_mday, MON[t.tm_mon as usize % 12], t.tm_year + 1900, t.tm_hour, t.tm_min) }
