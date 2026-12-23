//! Bug-out tools for text mode, worked out offline: Ordnance Survey grid references to and from GPS latitude and
//! longitude (`wisp grid`), and sunrise and sunset (`wisp sun`). Grid maths: the OS "guide to coordinate systems",
//! Helmert transform between WGS84 and OSGB36 then Transverse Mercator (good to about 5 metres).
use std::f64::consts::PI;

const LETTERS: &[u8] = b"ABCDEFGHJKLMNOPQRSTUVWXYZ";
fn rad(d: f64) -> f64 { d * PI / 180.0 }
fn deg(r: f64) -> f64 { r * 180.0 / PI }

/// (lat, lon, height) on one ellipsoid -> cartesian -> Helmert -> the other ellipsoid.
fn helmert(lat: f64, lon: f64, from: (f64, f64), to: (f64, f64), t: [f64; 7]) -> (f64, f64) {
    let (a, b) = from; let e2 = 1.0 - b * b / (a * a); let (sp, cp) = rad(lat).sin_cos(); let (sl, cl) = rad(lon).sin_cos(); let nu = a / (1.0 - e2 * sp * sp).sqrt();
    let (x, y, z) = (nu * cp * cl, nu * cp * sl, (1.0 - e2) * nu * sp);
    let (tx, ty, tz, s, rx, ry, rz) = (t[0], t[1], t[2], t[3] * 1e-6, rad(t[4] / 3600.0), rad(t[5] / 3600.0), rad(t[6] / 3600.0));
    let (x2, y2, z2) = (tx + (1.0 + s) * x - rz * y + ry * z, ty + rz * x + (1.0 + s) * y - rx * z, tz - ry * x + rx * y + (1.0 + s) * z);
    let (a, b) = to; let e2 = 1.0 - b * b / (a * a); let p = (x2 * x2 + y2 * y2).sqrt(); let mut phi = z2.atan2(p * (1.0 - e2));
    for _ in 0..10 { let nu = a / (1.0 - e2 * phi.sin().powi(2)).sqrt(); phi = (z2 + e2 * nu * phi.sin()).atan2(p); } (deg(phi), deg(y2.atan2(x2))) }
const WGS: (f64, f64) = (6378137.0, 6356752.314245); const AIRY: (f64, f64) = (6377563.396, 6356256.909);
const TO_OSGB: [f64; 7] = [-446.448, 125.157, -542.060, 20.4894, -0.1502, -0.2470, -0.8421];
const TO_WGS: [f64; 7] = [446.448, -125.157, 542.060, -20.4894, 0.1502, 0.2470, 0.8421];
const F0: f64 = 0.9996012717; const N0: f64 = -100000.0; const E0: f64 = 400000.0;
fn phi0() -> f64 { rad(49.0) } fn lam0() -> f64 { rad(-2.0) }
fn m_arc(phi: f64, b: f64, n: f64) -> f64 { let (d, s) = (phi - phi0(), phi + phi0()); b * F0 * ((1.0 + n + 1.25 * n * n + 1.25 * n * n * n) * d - (3.0 * n + 3.0 * n * n + 2.625 * n * n * n) * d.sin() * s.cos() + (1.875 * n * n + 1.875 * n * n * n) * (2.0 * d).sin() * (2.0 * s).cos() - 35.0 / 24.0 * n * n * n * (3.0 * d).sin() * (3.0 * s).cos()) }

/// WGS84 (GPS) latitude/longitude to OS grid easting/northing.
pub fn to_grid(lat: f64, lon: f64) -> (f64, f64) { let (lat, lon) = helmert(lat, lon, WGS, AIRY, TO_OSGB); let (a, b) = AIRY; let e2 = 1.0 - b * b / (a * a); let n = (a - b) / (a + b);
    let (phi, lam) = (rad(lat), rad(lon)); let (sp, cp) = phi.sin_cos(); let nu = a * F0 / (1.0 - e2 * sp * sp).sqrt(); let rho = a * F0 * (1.0 - e2) / (1.0 - e2 * sp * sp).powf(1.5); let eta2 = nu / rho - 1.0;
    let m = m_arc(phi, b, n); let tp = phi.tan(); let i = m + N0; let ii = nu / 2.0 * sp * cp; let iii = nu / 24.0 * sp * cp.powi(3) * (5.0 - tp * tp + 9.0 * eta2); let iiia = nu / 720.0 * sp * cp.powi(5) * (61.0 - 58.0 * tp * tp + tp.powi(4));
    let iv = nu * cp; let v = nu / 6.0 * cp.powi(3) * (nu / rho - tp * tp); let vi = nu / 120.0 * cp.powi(5) * (5.0 - 18.0 * tp * tp + tp.powi(4) + 14.0 * eta2 - 58.0 * tp * tp * eta2); let dl = lam - lam0();
    (E0 + iv * dl + v * dl.powi(3) + vi * dl.powi(5), i + ii * dl * dl + iii * dl.powi(4) + iiia * dl.powi(6)) }

/// OS grid easting/northing to WGS84 latitude/longitude.
pub fn from_grid(e: f64, nn: f64) -> (f64, f64) { let (a, b) = AIRY; let e2 = 1.0 - b * b / (a * a); let n = (a - b) / (a + b); let mut phi = phi0(); let mut m = 0.0;
    loop { phi += (nn - N0 - m) / (a * F0); m = m_arc(phi, b, n); if (nn - N0 - m).abs() < 0.00001 { break } }
    let sp = phi.sin(); let nu = a * F0 / (1.0 - e2 * sp * sp).sqrt(); let rho = a * F0 * (1.0 - e2) / (1.0 - e2 * sp * sp).powf(1.5); let eta2 = nu / rho - 1.0; let tp = phi.tan(); let sec = 1.0 / phi.cos();
    let vii = tp / (2.0 * rho * nu); let viii = tp / (24.0 * rho * nu.powi(3)) * (5.0 + 3.0 * tp * tp + eta2 - 9.0 * tp * tp * eta2); let ix = tp / (720.0 * rho * nu.powi(5)) * (61.0 + 90.0 * tp * tp + 45.0 * tp.powi(4));
    let x = sec / nu; let xi = sec / (6.0 * nu.powi(3)) * (nu / rho + 2.0 * tp * tp); let xii = sec / (120.0 * nu.powi(5)) * (5.0 + 28.0 * tp * tp + 24.0 * tp.powi(4)); let xiia = sec / (5040.0 * nu.powi(7)) * (61.0 + 662.0 * tp * tp + 1320.0 * tp.powi(4) + 720.0 * tp.powi(6));
    let de = e - E0; let lat = phi - vii * de * de + viii * de.powi(4) - ix * de.powi(6); let lon = lam0() + x * de - xi * de.powi(3) + xii * de.powi(5) - xiia * de.powi(7);
    helmert(deg(lat), deg(lon), AIRY, WGS, TO_WGS) }

/// "ST 18066 76550" (10-figure) for an easting/northing.
pub fn grid_ref(e: f64, n: f64) -> Option<String> { if !(0.0..700000.0).contains(&e) || !(0.0..1300000.0).contains(&n) { return None } let (e100, n100) = ((e / 100000.0) as i32, (n / 100000.0) as i32);
    let l1 = (19 - n100) - (19 - n100) % 5 + (e100 + 10) / 5; let l2 = (19 - n100) * 5 % 25 + e100 % 5; let (l1, l2) = (LETTERS.get(l1 as usize)?, LETTERS.get(l2 as usize)?);
    Some(format!("{}{} {:05} {:05}", *l1 as char, *l2 as char, (e as i64) % 100000, (n as i64) % 100000)) }

/// "ST1806676550", "ST 180 766" and the like to easting/northing (the middle of the square named).
pub fn parse_ref(s: &str) -> Option<(f64, f64)> { let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase(); let b = s.as_bytes(); if b.len() < 2 { return None }
    let i1 = LETTERS.iter().position(|&c| c == b[0])? as i32; let i2 = LETTERS.iter().position(|&c| c == b[1])? as i32; let d = &s[2..]; if d.len() % 2 != 0 || d.len() > 10 || !d.bytes().all(|c| c.is_ascii_digit()) { return None }
    let e100 = (i1 - 2).rem_euclid(5) * 5 + i2 % 5; let n100 = 19 - (i1 / 5) * 5 - i2 / 5;
    let k = d.len() / 2; let (de, dn) = if k == 0 { (0.0, 0.0) } else { (d[..k].parse::<f64>().ok()?, d[k..].parse::<f64>().ok()?) }; let unit = 10f64.powi(5 - k as i32); let half = if k == 0 { 50000.0 } else { unit / 2.0 };
    Some((e100 as f64 * 100000.0 + de * unit + half, n100 as f64 * 100000.0 + dn * unit + half)) }

/// Sunrise and sunset (UTC hours) for a day of the year at a place: the NOAA simple formula, good to a minute or two.
pub fn sun(day: f64, lat: f64, lon: f64) -> Option<(f64, f64)> { let g = 2.0 * PI / 365.0 * (day - 1.0); let eq = 229.18 * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin() - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos() + 0.000907 * (2.0 * g).sin() - 0.002697 * (3.0 * g).cos() + 0.00148 * (3.0 * g).sin();
    let c = (rad(90.833).cos() / (rad(lat).cos() * decl.cos())) - rad(lat).tan() * decl.tan(); if c.abs() > 1.0 { return None } let ha = deg(c.acos());
    Some(((720.0 - 4.0 * (lon + ha) - eq) / 60.0, (720.0 - 4.0 * (lon - ha) - eq) / 60.0)) }

fn hm(h: f64) -> String { let m = (h * 60.0).round() as i64; format!("{:02}:{:02}", m.div_euclid(60).rem_euclid(24), m.rem_euclid(60)) }

pub fn cli(what: &str, a: &[String]) -> i32 { let j = a.join(" ");
    if what == "grid" { let nums: Vec<f64> = j.replace(',', " ").split_whitespace().filter_map(|w| w.parse().ok()).collect();
        if nums.len() == 2 && nums[0].abs() <= 90.0 && nums[1].abs() <= 180.0 && !j.chars().any(|c| c.is_ascii_alphabetic()) { let (e, n) = to_grid(nums[0], nums[1]); match grid_ref(e, n) { Some(r) => println!("  {r}   (easting {:.0}, northing {:.0}){}", e, n, crate::maps::height_at(e, n).map(|h| format!("   height {h} m")).unwrap_or_default()), None => println!("  That's outside Great Britain's grid.") } return 0 }
        if let Some((e, n)) = parse_ref(&j) { let (lat, lon) = from_grid(e, n); println!("  {:.5}, {:.5}   ({}{:.4}°, {}{:.4}°){}", lat, lon, if lat >= 0.0 { "N " } else { "S " }, lat.abs(), if lon >= 0.0 { "E " } else { "W " }, lon.abs(), crate::maps::height_at(e, n).map(|h| format!("   height {h} m")).unwrap_or_default()); return 0 }
        println!("  Give a grid reference (bugout grid ST 180 766) or latitude and longitude (bugout grid 51.482 -3.181)."); return 1 }
    // sun [lat lon]: Cardiff unless given; times in UK time (BST from the last Sunday in March to the last in October).
    let nums: Vec<f64> = j.replace(',', " ").split_whitespace().filter_map(|w| w.parse().ok()).collect(); let (lat, lon) = if nums.len() == 2 { (nums[0], nums[1]) } else { (51.48, -3.18) };
    let now = crate::clock::now(); let tm = crate::clock::local(now); let day = tm.tm_yday as f64 + 1.0; let off = (crate::clock::local(now).tm_gmtoff as f64) / 3600.0;
    match sun(day, lat, lon) { Some((r, s)) => println!("  Today at {:.2}, {:.2}: sunrise {}, sunset {}, {:.1} hours of daylight. Light lasts about 40 minutes after sunset.", lat, lon, hm(r + off), hm(s + off), s - r), None => println!("  The sun doesn't rise or doesn't set there today.") } 0 }

#[cfg(test)] mod tests { use super::*;
    #[test] fn grid_round_trip() { let (e, n) = to_grid(51.4816, -3.1806); let r = grid_ref(e, n).unwrap(); assert!(r.starts_with("ST 18"), "{r}"); let (lat, lon) = from_grid(e, n); assert!((lat - 51.4816).abs() < 1e-5 && (lon + 3.1806).abs() < 1e-5, "{lat} {lon}");
        let (pe, pn) = parse_ref("ST 180 766").unwrap(); assert!((pe - 318050.0).abs() < 1.0 && (pn - 176650.0).abs() < 1.0, "{pe} {pn}"); assert_eq!(grid_ref(pe, pn).unwrap(), "ST 18050 76650"); let (pe, _) = parse_ref("SN").unwrap(); assert!((pe - 250000.0).abs() < 1.0); }
    #[test] fn sun_in_cardiff() { let (r, s) = sun(172.0, 51.48, -3.18).unwrap(); assert!((r - 4.0).abs() < 0.3 && (s - 20.6).abs() < 0.3, "{r} {s}"); } }
