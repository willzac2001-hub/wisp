//! Time of day, using the C library's time-zone rules (no time-zone database needed).
pub const ZONES: [(&str, &str, &str); 11] = [("UK and Ireland", "GMT0BST,M3.5.0/1,M10.5.0", "Europe/London"), ("Central Europe", "CET-1CEST,M3.5.0,M10.5.0/3", "Europe/Berlin"), ("Eastern Europe", "EET-2EEST,M3.5.0/3,M10.5.0/4", "Europe/Helsinki"), ("US Eastern", "EST5EDT,M3.2.0,M11.1.0", "America/New_York"), ("US Central", "CST6CDT,M3.2.0,M11.1.0", "America/Chicago"), ("US Mountain", "MST7MDT,M3.2.0,M11.1.0", "America/Denver"), ("US Pacific", "PST8PDT,M3.2.0,M11.1.0", "America/Los_Angeles"), ("India", "IST-5:30", "Asia/Kolkata"), ("Japan", "JST-9", "Asia/Tokyo"), ("Sydney", "AEST-10AEDT,M10.1.0,M4.1.0/3", "Australia/Sydney"), ("UTC", "UTC0", "Etc/UTC")];
pub fn set_zone(i: usize) { std::env::set_var("TZ", ZONES[i % ZONES.len()].1); extern "C" { fn tzset(); } unsafe { tzset() } }
pub fn now() -> i64 { unsafe { libc::time(std::ptr::null_mut()) as i64 } }
pub fn local(t: i64) -> libc::tm { unsafe { let mut tm: libc::tm = std::mem::zeroed(); let t = t as libc::time_t; libc::localtime_r(&t, &mut tm); tm } }
const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAY: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub fn hm() -> String { let t = local(now()); if crate::settings::num("clock12") == Some(1) { format!("{}:{:02} {}", (t.tm_hour + 11) % 12 + 1, t.tm_min, if t.tm_hour < 12 { "am" } else { "pm" }) } else { format!("{:02}:{:02}", t.tm_hour, t.tm_min) } }
pub fn date() -> String { let t = local(now()); format!("{} {} {}", DAY[t.tm_wday as usize % 7], t.tm_mday, MON[t.tm_mon as usize % 12]) }
/// A calendar month, some months away from this one: (weekday of the 1st with Monday as 0, days in it, today if it's this month, its name).
pub fn month(off: i32) -> (i32, i32, Option<i32>, String) {
    let t = local(now()); let n = (t.tm_year + 1900) * 12 + t.tm_mon + off; let (y, m) = (n.div_euclid(12), n.rem_euclid(12)); let leap = y % 4 == 0 && y % 100 != 0 || y % 400 == 0; let days = [31, 28 + leap as i32, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m as usize];
    let (a, b) = if m < 2 { (y - 1, m + 13) } else { (y, m + 1) }; let w = (1 + 13 * (b + 1) / 5 + a + a / 4 - a / 100 + a / 400) % 7; // Zeller: 0 is Saturday
    let long = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]; ((w + 5) % 7, days, if off == 0 { Some(t.tm_mday) } else { None }, format!("{} {y}", long[m as usize]))
}
pub fn stamp(t: i64) -> String { let t = local(t); format!("{} {} {}, {:02}:{:02}", t.tm_mday, MON[t.tm_mon as usize % 12], t.tm_year + 1900, t.tm_hour, t.tm_min) }
#[cfg(test)]
mod tests { use super::*;
    #[test] fn months_line_up() { let t = local(now()); let here = (t.tm_year + 1900) * 12 + t.tm_mon; for (y, m, w, d) in [(2026, 12, 1, 31), (2024, 2, 3, 29), (2027, 1, 4, 31), (2000, 2, 1, 29), (2100, 2, 0, 28)] { let g = month(y * 12 + m - 1 - here); assert_eq!((g.0, g.1), (w, d), "{y}-{m}") } }
}
