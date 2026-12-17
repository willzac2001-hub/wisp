# Wisp source
- `src/wisp/src/` the desktop, editor and browser: one Rust program that draws straight to the screen
  - `docx.rs` reads/writes Word files, `writer.rs` the editor, `browser.rs` + `web/` the browser and its engine
  - `web/js.rs`, `web/prelude.js`, `web/canvas.rs` JavaScript (QuickJS), what pages expect to find, and `<canvas>`
  - `apps.rs` the Apps folder
  - `games.rs` the four built-in games, `packs.rs` the Apps window and optional apps
  - `host.rs` puts Wisp on a PC's own drive, in a folder inside the Linux there (`wisp.disk=UUID` on the kernel line makes `init` use it)
  - `share.rs` and `share.html` Send files: a tiny web server for a phone or another PC, only while its window is open
  - `desktop.rs`, `files.rs`, `settings.rs`, `input.rs`, `gfx.rs`, `ui.rs`, `main.rs` the rest
- `full.rs` in there, `src/system/full*` and `src/full/` the optional full browser (Chromium in its own file, `full.sfs`)
- `src/system/` start-up scripts, boot menu, driver list
- `./fetch.sh` once, then `./build-os.sh` makes `build/latest/wisp.img`
- `sudo ./build-full.sh` makes `build/full/full.sfs`, the full browser
- `sudo ./build-apps.sh` makes `build/apps/*.sfs`, the optional apps. Each has a folder in `src/apps/`: `about`, `needs` (Debian packages to build with), `build` and `run`

Try changes without rebooting: `wisp --headless 1280x800 script.txt`, where the script has lines such as
`open file.docx`, `web https://…`, `type hello`, `key ctrl+s`, `click 100 200`, `wait 2000`, `shot out.png`.
Set `WISP_HOME` to a folder that stands in for the USB stick.

## Publishing an update
1. Change the code, raise `version` in `src/wisp/Cargo.toml` and describe the change in `NOTES.txt`.
2. `git commit -am "Wisp 0.4.0" && git push`
3. On GitHub: Actions, Publish Wisp, Run workflow. It builds and publishes a release. On the stick: `update` (or Settings, Updates).

Publish Wisp also rebuilds the full browser and the optional apps. To refresh only Chromium, for its security fixes, run
**Publish full browser** instead. It needs no new Wisp version.

The stick needs to know where to look, once: `update from yourname/wisp`. The project has to be public.
Only the parts that changed are downloaded, each is checked against its SHA-256, the old ones are kept,
and if a new version never reaches the desktop the boot menu goes back to the old one by itself.
Whoever controls the GitHub account controls the updates, so turn on two-factor sign-in.
