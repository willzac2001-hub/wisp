//! Zip files: open one into a folder beside it, or pack a file or folder into one.
use std::path::{Path, PathBuf};
fn is_zip(p: &Path) -> bool { p.extension().map_or(false, |e| e.eq_ignore_ascii_case("zip")) }
pub fn can_open(p: &Path) -> bool { p.is_file() && is_zip(p) }
/// Unpacks into a new folder named after the zip, next to it. Returns that folder.
pub fn extract(z: &Path) -> Result<PathBuf, String> {
    let dir = z.parent().ok_or("no folder")?; let stem = z.file_stem().unwrap_or_default().to_string_lossy().to_string(); let to = crate::files::free_name(dir, &stem);
    let b = std::fs::read(z).map_err(|e| e.to_string())?; let mut left = crate::apps::room(); std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    if let Err(e) = crate::apps::unzip(&b, &to, &mut left) { let _ = std::fs::remove_dir_all(&to); return Err(e) }
    // a zip that holds one folder of the same name opens straight into it, not a folder in a folder
    let inside: Vec<_> = std::fs::read_dir(&to).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    if inside.len() == 1 && inside[0].is_dir() { let tmp = crate::files::free_name(dir, &format!("{stem}.tmp")); if std::fs::rename(&inside[0], &tmp).is_ok() && std::fs::remove_dir(&to).is_ok() { let _ = std::fs::rename(&tmp, &to); } }
    unsafe { libc::sync() } Ok(to)
}
/// Packs a file or folder into NAME.zip beside it. Returns the zip.
pub fn make(p: &Path) -> Result<PathBuf, String> {
    use std::io::Write; let dir = p.parent().ok_or("no folder")?; let n = p.file_name().unwrap_or_default().to_string_lossy().to_string();
    let out = crate::files::free_name(dir, &format!("{}.zip", if p.is_dir() { n.clone() } else { p.file_stem().unwrap_or_default().to_string_lossy().to_string() }));
    let f = std::fs::File::create(&out).map_err(|e| e.to_string())?; let mut w = zip::ZipWriter::new(f);
    let o: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let base = dir.to_path_buf(); let mut todo = vec![p.to_path_buf()]; let mut count = 0;
    let r: Result<(), String> = (|| { while let Some(x) = todo.pop() { count += 1; if count > 50000 { return Err("too many files to zip".into()) }
        let rel = x.strip_prefix(&base).unwrap_or(&x).to_string_lossy().replace('\\', "/");
        let md = std::fs::symlink_metadata(&x).map_err(|e| e.to_string())?; if md.file_type().is_symlink() { continue }
        if md.is_dir() { w.add_directory(format!("{rel}/"), o).map_err(|e| e.to_string())?; for e in std::fs::read_dir(&x).map_err(|e| e.to_string())?.flatten() { todo.push(e.path()) } }
        else { w.start_file(rel, o).map_err(|e| e.to_string())?; let mut src = std::fs::File::open(&x).map_err(|e| e.to_string())?; std::io::copy(&mut src, &mut w).map_err(|e| e.to_string())?; } } w.flush().map_err(|e| e.to_string())?; Ok(()) })();
    match r.and_then(|_| w.finish().map(|_| ()).map_err(|e| e.to_string())) { Ok(()) => { unsafe { libc::sync() } Ok(out) } Err(e) => { let _ = std::fs::remove_file(&out); Err(e) } }
}
#[cfg(test)] mod t { #[test] fn round_trip() {
    let d = std::env::temp_dir().join(format!("ziptest{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(d.join("Pics/sub")).unwrap();
    std::env::set_var("WISP_HOME", &d); std::fs::write(d.join("Pics/a.txt"), "hello").unwrap(); std::fs::write(d.join("Pics/sub/b.txt"), vec![7u8; 100000]).unwrap();
    let z = super::make(&d.join("Pics")).unwrap(); assert_eq!(z, d.join("Pics.zip")); std::fs::rename(d.join("Pics"), d.join("old")).unwrap();
    let to = super::extract(&z).unwrap(); assert_eq!(to, d.join("Pics")); assert_eq!(std::fs::read_to_string(to.join("a.txt")).unwrap(), "hello"); assert_eq!(std::fs::read(to.join("sub/b.txt")).unwrap().len(), 100000);
    let _ = std::fs::remove_dir_all(&d); } }
