//! Draws straight through the graphics driver once there is one (after the full browser has loaded it). The old way of
//! drawing, /dev/fb0, still works then, but some drivers only pass its picture on 20 times a second, which feels slow.
use std::os::raw::c_void; use std::sync::{Arc, Condvar, Mutex};

#[repr(C)] #[derive(Clone, Copy)] struct Mode { clock: u32, w: u16, hs: u16, he: u16, ht: u16, sk: u16, h: u16, vs: u16, ve: u16, vt: u16, vscan: u16, hz: u32, flags: u32, kind: u32, name: [u8; 32] }
impl Default for Mode { fn default() -> Mode { unsafe { std::mem::zeroed() } } }
#[repr(C)] #[derive(Default)] struct Res { fbs: u64, crtcs: u64, conns: u64, encs: u64, nf: u32, nc: u32, nn: u32, ne: u32, lim: [u32; 4] }
#[repr(C)] #[derive(Default)] struct Conn { encs: u64, modes: u64, props: u64, vals: u64, nm: u32, np: u32, ne: u32, enc: u32, id: u32, kind: u32, no: u32, state: u32, mw: u32, mh: u32, sub: u32, pad: u32 }
#[repr(C)] #[derive(Default)] struct Enc { id: u32, kind: u32, crtc: u32, can: u32, clones: u32 }
#[repr(C)] #[derive(Default)] struct Crtc { conns: u64, n: u32, id: u32, fb: u32, x: u32, y: u32, gamma: u32, valid: u32, mode: Mode }
#[repr(C)] #[derive(Default)] struct Dumb { h: u32, w: u32, bpp: u32, flags: u32, handle: u32, pitch: u32, size: u64 }
#[repr(C)] #[derive(Default)] struct Map { handle: u32, pad: u32, at: u64 }
#[repr(C)] #[derive(Default)] struct Fb { id: u32, w: u32, h: u32, pitch: u32, bpp: u32, depth: u32, handle: u32 }
#[repr(C)] #[derive(Default)] struct Fb2 { id: u32, w: u32, h: u32, fmt: u32, flags: u32, handles: [u32; 4], pitches: [u32; 4], offsets: [u32; 4], mods: [u64; 4] }
#[repr(C)] #[derive(Default)] struct PlaneRes { ids: u64, n: u32, pad: u32 }
#[repr(C)] #[derive(Default)] struct SetPlane { plane: u32, crtc: u32, fb: u32, flags: u32, x: i32, y: i32, w: u32, h: u32, sx: u32, sy: u32, sh: u32, sw: u32 }
#[repr(C)] #[derive(Default)] struct Dirty { fb: u32, flags: u32, color: u32, n: u32, clips: u64 }
/// Ask the driver something. The number holds the size of what's passed, as Linux expects.
fn ask<T>(fd: i32, no: u32, t: &mut T) -> bool { let r = 3u64 << 30 | (std::mem::size_of::<T>() as u64) << 16 | 0x64 << 8 | no as u64; for _ in 0..20 { if unsafe { libc::ioctl(fd, r as _, t as *mut T) } == 0 { return true } let e = std::io::Error::last_os_error().raw_os_error(); if e != Some(libc::EINTR) && e != Some(libc::EAGAIN) { return false } } false }

/// Tells the driver that the picture changed. That can wait for the screen's next refresh, so it has a thread of its own.
struct Shout { m: Mutex<(bool, bool)>, c: Condvar }
pub struct Drm { crtcs: Vec<u32>, fd: i32, fb: u32, shout: Arc<Shout>, t: Option<std::thread::JoinHandle<()>>, pub w: i32, pub h: i32, pub stride: usize, pub mem: *mut u8, pub len: usize }
impl Drm {
    pub fn open() -> Option<Drm> {
        let mut v: Vec<_> = std::fs::read_dir("/dev/dri").ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("card")).collect(); v.sort();
        for n in v { let p = std::ffi::CString::new(format!("/dev/dri/{n}")).ok()?; let fd = unsafe { libc::open(p.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) }; if fd < 0 { continue } if let Some(d) = Drm::on(fd) { let drv = std::fs::read_link(format!("/sys/class/drm/{n}/device/driver")).ok().and_then(|l| l.file_name().map(|f| f.to_string_lossy().to_string())).unwrap_or_default(); let _ = std::fs::write("/run/screen", format!("drawing through {drv}, {} x {}\n", d.w, d.h)); return Some(d) } unsafe { libc::close(fd); } } None
    }
    fn on(fd: i32) -> Option<Drm> { unsafe {
        // Only one program may have the screen. The browser's side lets go of it a moment after we ask.
        let mut ok = false; for _ in 0..40 { if libc::ioctl(fd, 0x641e as _, 0) == 0 { ok = true; break } std::thread::sleep(std::time::Duration::from_millis(25)) } if !ok { return None }
        let mut r = Res::default(); if !ask(fd, 0xA0, &mut r) { return None } let (mut crtcs, mut conns, mut encs, mut fbs) = (vec![0u32; r.nc as usize + 8], vec![0u32; r.nn as usize + 8], vec![0u32; r.ne as usize + 8], vec![0u32; r.nf as usize + 8]); r.crtcs = crtcs.as_mut_ptr() as u64; r.conns = conns.as_mut_ptr() as u64; r.encs = encs.as_mut_ptr() as u64; r.fbs = fbs.as_mut_ptr() as u64; r.nc += 8; r.nn += 8; r.ne += 8; r.nf += 8; if !ask(fd, 0xA0, &mut r) { return None } crtcs.truncate(r.nc as usize); conns.truncate(r.nn as usize);
        // Every screen that's plugged in: (connector, its crtc, the size to use, built in?)
        let mut used: Vec<u32> = vec![]; let mut screens: Vec<(u32, u32, Mode, bool, Vec<Mode>)> = vec![];
        for id in conns { let mut c = Conn { id, ..Default::default() }; if !ask(fd, 0xA7, &mut c) || c.state != 1 || c.nm == 0 { continue } let mut modes = vec![Mode::default(); c.nm as usize + 8]; let mut es = vec![0u32; c.ne as usize + 4]; let now = c.enc; c = Conn { id, modes: modes.as_mut_ptr() as u64, encs: es.as_mut_ptr() as u64, nm: modes.len() as u32, ne: es.len() as u32, ..Default::default() }; if !ask(fd, 0xA7, &mut c) { continue } modes.truncate(c.nm as usize); es.truncate(c.ne as usize); if modes.is_empty() { continue }
            let mut crtc = 0; let mut mode = *modes.iter().find(|m| m.kind & 8 != 0).unwrap_or(&modes[0]); let mut e = Enc { id: now, ..Default::default() }; if now != 0 && ask(fd, 0xA6, &mut e) && e.crtc != 0 && !used.contains(&e.crtc) { crtc = e.crtc; let mut k = Crtc { id: crtc, ..Default::default() }; if ask(fd, 0xA1, &mut k) && k.valid != 0 && k.mode.w > 0 { mode = k.mode } }
            if crtc == 0 { for en in es { let mut e = Enc { id: en, ..Default::default() }; if !ask(fd, 0xA6, &mut e) { continue } if let Some((_, k)) = crtcs.iter().enumerate().find(|(i, k)| e.can >> i & 1 == 1 && !used.contains(k)) { crtc = *k; break } } } if crtc == 0 { continue } used.push(crtc); screens.push((id, crtc, mode, matches!(c.kind, 7 | 14 | 15 | 16), modes)) }
        screens.sort_by_key(|s| !s.3); let main = screens.first()?.2; let (w, h) = (main.w as u32, main.h as u32);
        let mut d = Dumb { w, h, bpp: 32, ..Default::default() }; if !ask(fd, 0xB2, &mut d) { return None } // Say plainly that the picture is a simple grid of pixels (linear). Without that, a driver can keep reading it in
        // the tiled layout the browser's window manager left behind, which shows up as stripes (NVIDIA cards did this).
        let mut f2 = Fb2 { w, h, fmt: 0x34325258, flags: 2, ..Default::default() }; f2.handles[0] = d.handle; f2.pitches[0] = d.pitch;
        let mut f = Fb { w, h, pitch: d.pitch, bpp: 32, depth: 24, handle: d.handle, ..Default::default() }; if ask(fd, 0xB8, &mut f2) { f.id = f2.id } else if !ask(fd, 0xAE, &mut f) { return None }
        let mut m = Map { handle: d.handle, ..Default::default() }; if !ask(fd, 0xB3, &mut m) { return None }
        // and switch off any extra layers the window manager put on top (a video or a window shown directly)
        let mut pr = PlaneRes::default(); if ask(fd, 0xB5, &mut pr) && pr.n > 0 && pr.n < 64 { let mut ids = vec![0u32; pr.n as usize]; pr.ids = ids.as_mut_ptr() as u64; if ask(fd, 0xB5, &mut pr) { for p in ids.iter().take(pr.n as usize) { let mut sp = SetPlane { plane: *p, ..Default::default() }; ask(fd, 0xB7, &mut sp); } } }
        let mem = libc::mmap(std::ptr::null_mut(), d.size as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, m.at as _); if mem == libc::MAP_FAILED { return None }
        let mut shown = false; for (i, (id, crtc, mode, _, modes)) in screens.iter().enumerate() { let ids = [*id]; let fit = if i == 0 { Some(*mode) } else { modes.iter().find(|m| m.w as u32 == w && m.h as u32 == h).copied() }; let mut k = Crtc { id: *crtc, ..Default::default() }; if let Some(mode) = fit { k.conns = ids.as_ptr() as u64; k.n = 1; k.fb = f.id; k.valid = 1; k.mode = mode } let r = ask(fd, 0xA2, &mut k); if i == 0 { shown = r } }
        // The browser's own mouse pointer is a separate layer, which would otherwise stay stuck on the picture.
        for k in &crtcs { let mut p = [1u32, *k, 0, 0, 0, 0, 0]; ask(fd, 0xA3, &mut p); }
        if !shown { libc::munmap(mem, d.size as usize); return None }
        let shout = Arc::new(Shout { m: Mutex::new((false, false)), c: Condvar::new() }); let s = shout.clone(); let fb = f.id;
        let t = std::thread::Builder::new().stack_size(64 << 10).spawn(move || { let mut g = s.m.lock().unwrap(); loop { while !g.0 && !g.1 { g = s.c.wait(g).unwrap() } if g.1 { return } g.0 = false; drop(g); let mut d = Dirty { fb, ..Default::default() }; ask(fd, 0xB1, &mut d); g = s.m.lock().unwrap() } }).ok();
        Some(Drm { crtcs: screens.iter().map(|s| s.1).collect(), fd, fb, shout, t, w: w as i32, h: h as i32, stride: d.pitch as usize, mem: mem as *mut u8, len: d.size as usize })
    } }
    /// Have the graphics chip warm every colour. False if this one can't.
    pub fn night(&self, m: (u32, u32)) -> bool {
        #[repr(C)] #[derive(Default)] struct Lut { crtc: u32, n: u32, r: u64, g: u64, b: u64 } let mut all = !self.crtcs.is_empty();
        for id in &self.crtcs { let mut k = Crtc { id: *id, ..Default::default() }; if !ask(self.fd, 0xA1, &mut k) || k.gamma < 2 { all = false; continue } let n = k.gamma; let ramp = |x: u32| (0..n).map(|i| (i as u64 * 65535 / (n as u64 - 1) * x as u64 / 256) as u16).collect::<Vec<u16>>(); let (r, g, b) = (ramp(256), ramp(m.0), ramp(m.1)); let mut l = Lut { crtc: *id, n, r: r.as_ptr() as u64, g: g.as_ptr() as u64, b: b.as_ptr() as u64 }; all &= ask(self.fd, 0xA5, &mut l) } all
    }
    pub fn changed(&self) { let mut g = self.shout.m.lock().unwrap(); if !g.0 { g.0 = true; self.shout.c.notify_one() } }
}
impl Drop for Drm { fn drop(&mut self) { self.shout.m.lock().unwrap().1 = true; self.shout.c.notify_one(); if let Some(t) = self.t.take() { let _ = t.join(); } unsafe { let mut f = [self.fb, 0]; ask(self.fd, 0xD0, &mut f); /* leave the picture up until the next program draws */ libc::munmap(self.mem as *mut c_void, self.len); libc::ioctl(self.fd, 0x641f as _, 0); libc::close(self.fd); } let _ = std::fs::remove_file("/run/screen"); } }
#[cfg(test)]
mod tests { use super::*; use std::mem::size_of; #[test] fn drm_sizes_match_linux() { assert_eq!([size_of::<Mode>(), size_of::<Res>(), size_of::<Conn>(), size_of::<Enc>(), size_of::<Crtc>(), size_of::<Dumb>(), size_of::<Map>(), size_of::<Fb>(), size_of::<Dirty>(), size_of::<Fb2>(), size_of::<PlaneRes>(), size_of::<SetPlane>()], [68, 64, 80, 20, 104, 32, 16, 28, 24, 104, 16, 48]) } }
