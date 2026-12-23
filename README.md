# Wisp

A very small, fast, private operating system that lives on a USB stick (or in a folder on a PC's own drive, or on a
partition beside Windows). It starts in about 5 seconds, its desktop uses about 50 MB of memory, it never touches a
PC's own drives unless asked, and it can run entirely from memory so the stick can come out.

What's in it, in short:
- **Desktop**: documents (reads and writes Word files), files, a light web browser of its own, terminal, code editor,
  Python apps, games, Performance (live graphs for processor, memory, network, disk and graphics card), hardware report.
- **Full browser** (optional): Chromium on sway/Wayland in its own file. Apps open as tabs, listed on the bottom bar;
  Super+Left/Right puts two side by side. Dark mode and the search engine are set from Wisp so they never reset.
- **Flathub apps** (optional): Steam, VLC, WhatsApp clients and the rest, run inside the full browser's screen, listed
  with their icons in the Apps window. Download queue, and copying apps to another PC by USB stick.
- **Privacy**: no accounts, no tracking, no usage reports. Settings, Privacy lists everything Wisp connects to by itself
  (only update checks and the clock) with a switch for each, plus off-grid mode. A built-in always-on WireGuard VPN
  (Proton VPN Free, or any WireGuard file) blocks everything if it drops rather than leaking. The Network window shows
  every connection live. An encrypted safe can hold the home folder.
- **Hardware**: Wi-Fi, Ethernet, Bluetooth (keyboards, mice, headphones), sound over speakers, HDMI/DisplayPort and
  Bluetooth, trackpads, Intel/AMD graphics, NVIDIA through nouveau, 4K screens with a size setting.
- **Looking after itself**: updates of about 11 MB (only changed parts download), the previous version kept and
  reachable from the boot menu or Settings, Advanced; "Wisp, without my changes" start choice; a flight recorder
  for crashes; what's new and every past change in Settings, About.

Release notes for every version: [CHANGES.txt](CHANGES.txt). Using it: `src/system/READ-ME-FIRST.txt` (also on the stick).

## Where things are
- `src/wisp/src/`: the desktop and everything in it, one Rust program (static musl) that draws straight to the screen
  - `main.rs` start-up and the loop while the full browser is open; `desktop.rs` windows, home screen, keys, notices
  - `settings.rs` Settings (pages, options, release notes via `CHANGES.txt`); `advanced.rs` start-up script, logs
  - `writer.rs` + `docx.rs` documents; `files.rs` + `zips.rs` files and zips; `code.rs` editor; `term.rs` terminal
  - `browser.rs` + `web/` the light browser and its engine (`web/js.rs` QuickJS, `web/canvas.rs`, `web/prelude.js`)
  - `full.rs` the full browser from Wisp's side (open, volume keys, bar status, Chromium policy); `ram.rs` running from memory
  - `flathub.rs` Flathub search, download queue, installed apps and icons, copying by USB stick
  - `vpn.rs` the VPN switch and status (the work is in `src/system/vpn`); `net/` the Network window and connection notes
  - `sound.rs`, `bt.rs`, `hot.rs` (hotspot), `power.rs`, `nap.rs` (sleep), `night.rs`, `perf.rs`, `nettest.rs` (connection test)
  - `update.rs` updates and "new version" notices; `boot.rs` boot menu settings and the hardware report; `blackbox.rs` flight recorder
  - `safe.rs` the encrypted safe; `host.rs` + `clone.rs` putting Wisp on a PC's drive or another stick; `rescue.rs` rescuing a PC
  - `packs.rs` the Apps window and optional apps; `apps.rs` your own apps; `games.rs` the built-in games; `share.rs` Send files
  - `gfx.rs`, `ui.rs`, `drm.rs`, `input.rs`, `theme.rs`, `clock.rs`, `ctl.rs` drawing, screen, input and plumbing
- `src/system/`: start-up (`init`), boot menu (`boot/grub.cfg`), driver picking, and the shell scripts Wisp calls:
  `network`, `dhcp`, `vpn`, `bt`, `sticks`, `safe`, `full` (the full browser and Flatpak), `full-inner`, `getupdate`
- `src/full/`: what runs inside the full browser (sway config, bar, Chromium start, keys); `src/full/parts.py` what's in it
- `src/flatpak/`: the Flatpak add-on's start and run scripts; `src/apps/`: one folder per optional app

## Building
- `./fetch.sh` once (Debian kernel and firmware, Alpine tools), then `./build-os.sh` makes `build/latest/`
- `sudo ./build-full.sh` the full browser (`full.sfs`); raise `REV` at its top whenever anything in it changes
- `sudo ./build-flatpak.sh` the Flatpak add-on; `sudo ./build-apps.sh` the optional apps; `./build-python.sh` Python

Try changes without rebooting: `wisp --headless 1280x800 script.txt`, where the script has lines such as
`open file.docx`, `web https://…`, `type hello`, `key ctrl+s`, `click 100 200`, `wait 2000`, `shot out.png`.
Set `WISP_HOME` to a folder that stands in for the USB stick. Tests: `cargo test --release --target x86_64-unknown-linux-musl`.

## Publishing an update
1. Change the code, raise `version` in `src/wisp/Cargo.toml`, describe the change in `NOTES.txt` (in plain words, for
   the person using it) and add the same text at the top of `CHANGES.txt` as `VERSION, D Month YYYY`.
2. Commit and push, then start **Publish Wisp** (Actions, or
   `gh api -X POST repos/OWNER/wisp/actions/workflows/release.yml/dispatches -f ref=main`). It builds everything,
   rebuilds the full browser, and publishes a release whose notes come from `NOTES.txt`.
3. On the stick: Settings, Updates (or `update` in the Terminal). With "Tell me as soon as a new version is out" on,
   Wisp says when a build has been published.

The stick needs to know where to look, once: `update from yourname/wisp`. The project has to be public.
Only the parts that changed are downloaded, each is checked against its SHA-256, the old ones are kept,
and if a new version never reaches the desktop the boot menu goes back to the old one by itself.
Whoever controls the GitHub account controls the updates, so turn on two-factor sign-in.
