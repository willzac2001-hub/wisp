# What's next for Wisp

Agreed with Will on 16 December 2026. Tick things off here as they ship.

## 1. Speed (0.6.0)
- [x] Chromium runs from memory; logins and history are kept in memory and copied to the stick in the background
- [x] Video decoded by the graphics chip (Intel and AMD). Built, but waiting for a report from a real laptop
- [x] Full processor speed and no Wi-Fi power saving while you're typing or loading
- [x] Typing comes first in Wisp's own browser, even while a page loads
- [x] Page and typing timings in the hardware report, so slowness can be traced

## 2. System page and controls (0.7.0)
- [x] Battery: charge, time left, health, power draw, plugged in or not
- [x] Live readings: every temperature, processor speed, memory, Wi-Fi signal, stick speed, fans where reported
- [x] Controls: quiet / balanced / fast, brightness, volume, Wi-Fi on and off, battery charge limit where the laptop has one

- [x] Restart into BIOS settings (power menu, This PC page, `bios`)
- [x] Super+Tab flips between Wisp and Chromium with both open, until part 4
- [x] Copy Wisp to another stick (0.7.1: Settings, Updates, or `clone`)
- [x] Pointer stutter: input devices Wisp doesn't use were reopened every 3 seconds (0.7.1). Check “pointer to screen” and “busy, not looking” in the next report
- [ ] Check on real laptops: flipping, coretemp, laptop fan plans, graphics-chip video

## 3. Moving files (0.8.0)
- [x] Send and receive over the same Wi-Fi: Wisp shows a QR code, the phone or PC opens a page, no app or account
- [ ] Cloud drives (Google Drive, OneDrive). Until then, use their websites in Chromium
- [ ] Possible: `send FILE` to a private GitHub repo, so reports reach Claude. Needs Will's yes first

- [x] A slim bar under Chromium: back to Wisp, Wi-Fi, battery, clock (Will asked for a taskbar there)
- [x] The report includes Chromium's notes while it's still open
- [ ] Maybe: faster Super+Tab (sway takes about 0.5 s to let go of the screen, and draws for 1.5 s after). Will said “maybe”
- Not doing: the four short pauses just after start-up. Will said no

## Apps and games (0.9.0)
- [x] Moonlight as the first optional app (RTX 4060 gaming PC). Built from source, 32 MB. Tested against a real Sunshine with video decoded by the processor
- [x] Solitaire, Mines, Snake and Tiles, built in
- [ ] Check on real laptops: video decoded by the graphics chip in Moonlight, controllers, sound delay
- [ ] Older classics as optional apps: Freedoom, and adventure games that are now free (ScummVM)
- [ ] Try Will's own HTML5 games (Neon Orbit, Flora Defend)

## 0.10.0
- [x] Wisp on a PC's own drive, as a folder in an existing Linux, for the Acer (Mint + Windows). The work HP stays stick-only
- [x] Home screen search, quick panel on the clock, screenshots, volume keys, low battery warnings
- [x] Stremio Web in a window of its own. Its streaming server isn't included: server.js is closed source and downloaded from dl.strem.io
- [x] Chromium can write to Documents (downloads were failing), Super+Tab after reopening
- [x] Wi-Fi power saving only in Quiet on battery. DHCP renewals no longer drop the address
- [ ] Send files didn't load on Will's phone (Acer, home router 192.168.0.1, mt7921e). Maybe power saving, maybe the router keeping devices apart. If it's the router: let Wisp make its own hotspot
- The old USB 2 stick took 33 s to save 4.3 MB: that was the slowness on the Acer

## 0.10.1
- [x] drm.rs: once a graphics driver is loaded Wisp draws straight through it, falling back to /dev/fb0. /run/screen says when it's in use, and it's in the report. Tested with qxl only
- [ ] Check on the Acer (amdgpu) that Wisp is smooth with Chromium open
- [x] No more "stick" when running from a PC's own drive: the drive's own name, and free space in Files
- Idea: Jellyfin as a web app (it needs the address of Will's own server), for a home media server with a Blu-ray drive later

## 0.11.0
- [x] Stremio with its streaming server. The app holds Node.js and FFmpeg; server.js is closed source, so each PC fetches it from dl.strem.io, at a fixed version and checksum. To update: VERSION and SUM in src/apps/stremio/server.js, and src/apps/stremio/about
- It only listens on this PC, and Landlock keeps it out of Documents and Chromium's logins. Video is cached on the drive (2 GB) when Wisp is on a PC's own drive with over 20 GB free, otherwise about 50 MB of memory and never the stick
- [ ] Check on the Acer: converting video with the graphics chip (vaapi-renderD128 in the log), smooth 1080p

## 0.12.0
- [x] Lock screen: Super+L, by itself after 10 minutes (not while sound plays), from Chromium too. VT switching is blocked while locked
- [x] Encrypted safe: /data/safe.img, LUKS2, opened by src/system/safe, files moved by safe.rs. Bound over Documents, Apps, system and /data/home. /usb/wisp/safe says it's there: "new" until first opened, "part" while the originals are being deleted, then "ok", or "off" to move everything out at the next start
- Originals are deleted only after a restart has opened the safe. Tested by cutting the power at 22 moments, 6 of them while files were being wiped (wipe() renames first, so a blanked file can never be taken for an original). Files put in Documents on another PC are taken in at the next unlock
- Copying Wisp to another stick or PC leaves the encrypted files behind on purpose
- To open it in another Linux: cryptsetup open safe.img wisp, mount /dev/mapper/wisp
- Next: Sync between the stick and the SSD, sleep when the lid closes, Wi-Fi scanner, Bluetooth

## 0.13.0
- [x] Rescue a PC (rescue.rs): drives, health (own NVMe and SATA SMART code), open read-only in Files, BitLocker with a recovery key, junk, repair (ntfsfix, e2fsck, fsck.fat), Windows start-up entry, memory test, erase and install
- Safety: nothing is looked at until asked; every partition found is set read-only with BLKROSET; only the one being changed is made writable. "Never touch this PC" is kept in settings (hands_off), also stops the own-drive install, and survives Reset all settings
- A PC whose whole drive is Wisp's: labels WISPDISK and WISPDATA, /boot/grub/here.cfg names its own partition, kernel option wisp.own=UUID, /run/own. host::inside() is true for both kinds, host::folder() only for the folder in another Linux
- [x] Night light (night.rs): graphics chip's gamma table, or per pixel without one; wlsunset in the browser pack (REV 7)
- [x] Files copies folders in the background and skips what can't be read
- [ ] Check on the Acer: night light in Chromium
- No Sync for now (Will's choice). No built-in media player either: Chromium does it

## 0.14.0
- [x] Network window (src/net). watch.rs: a kernel filter passes only new connections, DNS answers and the first secure message, so it costs almost nothing. Kept in memory for an hour; net_notes=0 turns it off
- hello.rs reads site names from TLS and QUIC first messages. Tested with real Chromium packets (tests/)
- who.rs: known companies are built in. Others are looked up in Team Cymru's list over DNS, only for rows on screen
- trace.rs: own traceroute and ping. check.rs: router impostors (ARP), fixed-answer lookups, certificates against Mozilla's roots, login pages, open ports. The router seen on each network is remembered, scrambled, in net_met
- radio.rs: signal, roaming, band (freq_list in wifi.conf), channels, what's slow. When the signal is weak it scans, and wpa_supplicant moves by itself (net_closer)
- Tested on pretend networks with a real impostor and a copycat Wi-Fi. [ ] Check on the Acer and the HP: band change, moving between boxes, routes

## 0.15.0
- [x] Code (code.rs): editor with colours, files, tabs, find, undo, indenting, Run, jump to the line of an error
- [x] Python add-on (build-python.sh, src/python): Debian's Python 3.13, Tk, pip and Xvfb, self-contained, 44 MB, in the "apps" release. It doesn't need the full browser
- pyrun starts things inside it as uid 1000, in a mount namespace with only Documents, the app's folder, /media, cameras and serial ports. pyapp.py works out packages (requirements.txt, pyproject.toml, or the imports), asks first with the size, downloads with resume into /data/python/store, and installs into /data/python/env/<hash of the list>
- "Keep its packages with it" copies the wheels into the app's own "wheels" folder, for another Wisp with no internet
- xview.rs shows windowed apps: copies Xvfb's framebuffer and acts as window manager, mouse, keyboard and clipboard. No OpenGL and no sound yet
- Tested: Tkinter, Matplotlib, OpenCV, PyQt6, Pygame (60 fps), CustomTkinter; offline; encrypted files; clean power-off. [ ] Check on the laptops: a USB webcam, a serial adapter
- [x] Publishing only rebuilds Moonlight, Stremio and Python when they change (src/apps/stamp), and keeps Wisp's compiled parts between builds

## 0.16.0: sleep, speed, windows (Will, 17 December)
- [x] Sleep on lid close, from the power menu, the power button or when idle on battery (nap.rs). The graphics driver is loaded first, because without one the picture can't come back from deep sleep. If a PC never wakes, the next start notices (nap_try) and the lid only turns the screen off there
- [x] `full gpu` loads just the graphics driver from the browser pack; `full gputest` runs src/gpu/gputest.c with the pack's Mesa
- [x] Speed test holds full speed, has a 3D test (not part of the score), and acpi-cpufreq is included
- [x] Windows: title bars, dragging, resizing, side by side, quarters, minimise (frames.rs); wobble on 4 by 4 springs (wobble.rs). Only the front window is redrawn, the rest is kept as a picture
- [ ] Not yet tried on real laptops: waking up with the AMD and Intel drivers, the 3D test's numbers
- virtio-gpu in QEMU loses its picture after deep sleep. Test with VGA=std instead

## 0.16.1: sound and brightness without the full browser (Will, 18 December)
- [x] Graphics and sound drivers load a few seconds after start-up (`full gpu`, setting drivers_boot), so brightness, sound and deep sleep work straight away
- [x] Settings, Sound: volume, output (WISP_SOUND makes ~/.asoundrc for Chromium), test chime. amixer and aplay from Alpine in /drv/tools
- Ryzen: 3D test 335 pictures/s at 1080p; only s2idle sleep (no deep), which is normal for it

## 0.17.0: Bluetooth and offline connections (Will, 18 December)
- [x] Bluetooth: BlueZ, D-Bus, BlueALSA from Alpine in /drv/bt (dl/bt.txt from src/system/apkdeps.py); /bin/bt starts them when an adapter appears; bt.rs keeps one bluetoothctl open; Settings, Bluetooth
- [x] Headphones: Sound page lists them; the full browser plays to snd-aloop and alsaloop passes it to bluealsa
- [x] Phone internet over Bluetooth (Network1.Connect nap, bnep0, then /bin/network's DHCP); USB tethering was already there, now labelled
- [x] Wisp's own Wi-Fi: hostapd + dnsmasq, 10.42.0.1, no router offered (hot.rs). Tested with mac80211_hwsim: joined, got an address, turned off cleanly
- [ ] Not tested with real Bluetooth: the virtual controller (btvirt) wouldn't start in QEMU. Daemons start; pairing, headphones and phone internet untried
- Left out Intel Bluetooth firmware for 2023+ chips (ibt-0093/0180/0190/0291) to keep drivers.sfs smaller

## 0.20.41: Steam's self-restart (23 December)
- Acer report: Steam downloaded its 500 MB client update, closed the updater window and restarted; wisp-done saw no windows for 10 s and ran `swaymsg exit`, then `full run` pkill -9'd Steam. wisp-done now waits up to 120 s while any bwrap (Flathub app) runs. REV=18.
- setup.sh: "/dev/fd/63: No such file or directory": init now makes /dev/fd, stdin, stdout, stderr links (bash process substitution).

## 0.20.40: the real .var fix; reinstall (23 December)
- 0.20.38 didn't fix "mkdirat(app): Permission denied". The cause was in `full fp run`: inside sway's namespace it did `mount --bind /home/wisp $X/home/wisp`, which is not recursive, so the .var bind from full-inner (and Documents) was dropped and the app saw the empty root-owned /ram/home/.var underneath. Now --rbind in both fp paths, and full-inner chowns that underlying folder too.
- update::reinstall (Settings, Updates, Do 34): same-version install of parts whose hash differs; doesn't touch old/, so going back still works. install() is now put(n, say, keep=true).

## 0.20.39: offline AI from Ollama's library (23 December)
- Will asked for Ollama models with simple (by memory) and advanced (any model) modes. No Ollama program: its registry is OCI, so the manifest (registry.ollama.ai/v2/<ns>/<model>/manifests/<tag>) gives the model layer's sha256 and size, and the blob (redirects to R2, Range works) is a plain GGUF that the existing llama.cpp runs.
- ai.rs: TIERS Tiny qwen2.5:0.5b / Light llama3.2:3b (8 GB+) / Heavier qwen2.5:7b (24 GB+); any name typed (Settings text box, Act::AiName); refuses models bigger than memory; 4 GB+ go to /data/ai (FAT limit), so textrc's ask mounts the space with `full space` if needed. Settings key ai_model. Buttons Do 249, 252, 253, 254.
- Next: a CUDA/Vulkan llama build for the desktop's RTX 4060.

## 0.20.38: .var with the safe, resumable downloads (23 December)
- whatsie: "mkdirat(app): Permission denied". In memory mode /data is unmounted after loading and `full run` mounts it again, which loses the safe's bind of /safe/home over /data/home, so 0.20.31 bound the wrong (root-owned) .var. full-inner now uses /safe/home/.var when the safe is open, and chown -R 1000 when anything within 4 levels isn't the apps user's (ram::save writes files as root).
- update::fetch_resume: Range requests, up to 30 tries, keeps the .part across restarts, hash at the end. ai.rs and maps.rs use it (Will's AI download kept failing with "peer disconnected" on mobile data).

## 0.20.37: offline map of South Wales (23 December)
- src/maps/build-maps.py + .github/workflows/maps.yml (Publish maps, release "maps"): OS Data Hub downloads API (no key): VectorMapDistrict GeoTIFF Full Colour 10 km tiles (4000 px, 2.5 m/px) for E 220-360 km, N 160-240 km, Terrain 50 ASCII (nested zips) as heights + NW hill shading (x0.82-1.06), OS Open Names (populatedPlace/landform/hydrography/landcover). maps.bin = WISPMAP1 header, levels of 250 px JPEG tiles (2.5, 5, 10 ... m/px) with offset tables, then HGT1 int16 50 m grid, last u64 = HGT1 offset. Published: maps.bin 259 MB, names.tsv 7,922 names.
- maps.rs: Map window (Apps card, ctl "maps", Cmd::Maps): picks the level just finer than the view and scales tiles (LRU 160), drag/wheel/+/-/arrows, search by name, grid ref or GPS, info bar with grid ref, lat/lon, height, OS attribution; Settings, Privacy download/remove (Do 247/248); maps::height_at for `wisp grid`. Checked headless with a one-square build.

## 0.20.36: offline AI, Claude, bug-out guides (23 December)
- .github/workflows/ai.yml (Publish offline AI): llama.cpp master built static on alpine:3.21 (LLAMA_BUILD_TOOLS on; llama-cli needs the server code), llama-avx2 and llama-basic (~21 MB), ai.txt (sha256 + sizes), into release "ai". Tested here: -sys/-p/-st/--simple-io works, 0.5B answers in ~3 s on 2 cores; the banner is cut with awk (print between "> " and "[ Prompt:").
- ai.rs: Settings, Privacy, Offline AI downloads both programs (base_for("ai")) and a Qwen 2.5 GGUF (0.5B 491400032 74a4da8c…, 1.5B 1117320736 6a1a2eb6…) into /usb/wisp/ai, hash-checked; textrc ask copies the program to /tmp (FAT may not run it) and uses avx2 if the CPU has it.
- askai.rs: `wisp claude Q` (key in ~/system/claude.key, 0600; second line optional model, default claude-haiku-5-5; `wisp claude key` stores it); minimal JSON in and out, tested.
- bugout.rs: `wisp grid` (OSGB36 Helmert + TM, tested round trip, ST 180 766) and `wisp sun` (NOAA formula, tested Cardiff midsummer); src/bugout/*.txt ten guides into /usr/share/bugout; /bin/bugout menu.

## 0.20.35: text mode, docs brought up to date (23 December)
- grub "Wisp, text only" (--id text, fbcon=map:0 wisp.text=1). init runs /bin/textmode before the desktop loop; exit 20 = desktop, 10/11 off/restart. textmode: Terminus console font by screen width (console-setup-linux, gunzipped into /usr/share/consolefonts), safe password prompt, offgrid/clock_sync/vpn_on from settings.txt, then sh -i with ENV=/etc/textrc: help, wifi (wpa_cli, now copied into start.img), net, vpn, files, show, bigger/smaller, ask/claude/bugout placeholders, desktop/off/restart.
- README rewritten for the current build; READ-ME-FIRST.txt: Flathub, privacy and VPN, full browser tabs/side by side, stick-out, licences (WireGuard tools, BlueZ, BlueALSA, D-Bus, ALSA, hostapd, dnsmasq); developer guide doc and WISP-FOR-LLMS.md: apps are tabs/side by side now, handle resizing.

## 0.20.34: Privacy page (23 December)
- Settings page 15 "Privacy" (ORDER: after Wi-Fi). Opts offgrid (update::daily/often return), clock_sync (vpn::privacy() keeps /run/no-clock-sync; dhcp skips ntpd), full_quiet def 1 (full::search_policy now builds one policy JSON: quiet keys false + NetworkPredictionOptions 2, plus the search engine). Page lists Wisp's own automatic connections (all github.com or the NTP servers) and opens the Network window's live view. Online check is local (/proc/net/route).

## 0.20.33: built-in VPN (23 December)
- Will chose Proton VPN Free. /bin/vpn (busybox sh): up FILE strips Address/DNS/MTU, wg setconf wg0, fwmark 51820; table 200 = default dev wg0 metric 1 + blackhole metric 100 (kill switch); rules pref 100 fwmark->main, 105 main suppress_prefixlength 0, 110 table 200 (busybox ip: no "not", tables <256; tested in a netns). DNS from the file (/run/vpn.dns; dhcp writes router DNS to /run/vpn.resolv instead while on), IPv6 disabled while on. down undoes all; status gives handshake age, endpoint, MB.
- wireguard-tools-wg from Alpine (fetch.sh apkdeps, copied to /drv/bt/bin), kernel/drivers/net/wireguard in pick_drivers extra. vpn.rs: file in ~/system/vpn.conf (0600), import() newest WireGuard .conf from Downloads/Documents/sticks, set(on) remembers vpn_on, keep() every 10 s re-ups when wanted. Settings page 1 "VPN" section with Proton steps. Untested on hardware: no wireguard module in the build box.

## 0.20.32: release notes in About (23 December)
- CHANGES.txt at the repo root (built from every GitHub release body; each release now prepends "VERSION, D Month YYYY" + NOTES.txt). settings.rs include_str!s it: About page shows "What's new in X" (latest_change(): this version's entry, else newest) and "Every past change" (Act::Do(44): writes /tmp/Wisp changes.txt, opens it in Code). Remember: prepend to CHANGES.txt with every release.

## 0.20.31: protect your stuff (22 December)
- Unplug: message says when changes are memory-only (ram::unsaved or unsaved windows) + unplug sound; turning off with the stick out also counts ram::unsaved; stick back -> ram::save at once.
- ram.rs STAY [".var"]: top-level .var isn't copied into /ram/home or saved from it (tidy doesn't touch it); full-inner binds /data/home/.var over the browser's ~/.var in memory mode.
- grub: "Wisp, without my changes" (--id plain, wisp.plain=1) in "More choices" (now --id more); settings::no_changes() skips loading/writing settings and the start-up script, notice via ctl "say". grubenv "once" = one-off default (more>old / more>plain), cleared by GRUB; Settings, Advanced, "Going back" buttons set it and restart. grub-script-check passes.

## 0.20.30: open apps on the bar (22 December)
- wisp-bar: every ~1 s apps() parses swaymsg get_tree (awk: id/focused/name before each "pid") and, with 2+ windows, adds a cell per app (name win:ID, up to 200 px each, focused one highlighted) between Back to Wisp and the gap; clicks run swaymsg "[con_id=ID] focus". Checked with a pretend tree: valid JSON. Pack REV 17.

## 0.20.29: Flathub apps by USB stick (22 December)
- Flathub window shows a row for the first stick under /media: "Copy my apps to it" (job usb-out: remote-modify --collection-id=org.flathub.Stable, writes STICK/.ostree/wisp-apps.txt, flatpak create-usb --allow-partial STICK APPS) and "Install from it" when that list exists (usb-in: install --sideload-repo=STICK/.ostree/repo flathub APPS). Needs the browser closed (fp's chroot path now rbinds /media); no network watchdog for these jobs. sticks mounts FAT/exFAT/NTFS with uid/gid 1000 so the apps user can write. Tested create-usb locally on a test repo; the install side needs Flathub's signed summary, so untested here. Steam's own self-update in ~/.var/app isn't copied.

## 0.20.28: browser dark mode and search engine that stick (22 December)
- Will: Chromium randomly goes back to Google and light mode after updates/restarts (likely a Preferences write lost or protected-pref reset; not pinned down). Settings page 5: full_dark (WISP_DARK -> --force-dark-mode) and full_search (full::search_policy() JSON -> WISP_SEARCH; full-inner writes /run/chromium-policy/wisp.json; pack links /etc/chromium/policies/managed there). Pack REV 16.

## 0.20.27: real Flathub icons (22 December)
- flathub::app_icon(id, px): PNG from {/data,/disk/data}/flatpak/exports/share/icons/hicolor/SIZE/apps/ID.png (128 first), copied to /usb/system/icons, decoded and scaled once, cached in memory. Apps window draws it over the card's plain icon. SVG-only icons keep the plain one.

## 0.20.26: volume keys in the browser, side by side (22 December)
- wisp-keys sends "vol up|down|mute" down ~/.wisp-out (falls back to wisp-sound): main.rs session loop calls full::vol_key (full::set_volume, so Bluetooth works) and full::status writes a 4th line "Volume N%" for 3 s, which wisp-bar (now every 0.3 s) puts before the network. sway: Super+Left/Right = layout splith + move, Super+Up/Down = layout tabbed. Pack REV 15.

## 0.20.25: memory explained (22 December)
- Will saw 4-5 GB "in use" with Wisp itself at 50 MB. perf::mem_split(): programs = used minus what /ram holds (statvfs, only when /ram is mounted), the stick copy, and reclaimable cache (Cached+Buffers+SReclaimable-Shmem). Memory graph caption and the report's Memory line show it.

## 0.20.24: faster start-up (22 December)
- Will: the loading screen seems the same speed everywhere. It is real (stages), but the boot menu waited 5 s on every PC. Default boot_wait now 2 (new "2 seconds" choice; grub.cfg, init's first grubenv, save_menu default; wisp calls boot::save_menu 20 s after start so existing sticks without a chosen wait move to 2). start.img now zstd -19 (tested on the real image: 0.08 s vs 0.68 s to unpack, 13.1 vs 11.9 MB; Debian kernel has RD_ZSTD; zstd added to the release runner). init's boot-menu sync + sync runs in the background. Drive search on wisp.disk/wisp.own polls every 50 ms.

## 0.20.23: Bluetooth audio never worked (22 December)
- Will: headphones silent on Test sound, volume jumps back to default. Cause: Alpine's alsa.conf only loads /etc/alsa/conf.d etc., never datadir/alsa.conf.d, so /drv/tools/alsa/alsa.conf.d/20-bluealsa.conf was never read: "Unknown PCM bluealsa:DEV=..." for aplay, amixer (volume None) and the browser's alsaloop relay. Reproduced with Alpine's aplay here; build-os.sh now appends 20-bluealsa.conf to alsa.conf (then the error becomes the expected D-Bus one with no daemon). Test sound stderr goes to /tmp/sound.log; report's Sound section shows it and bluealsactl list-pcms.

## 0.20.22: Flathub apps in the Apps window (21 December)
- 0.20.21 worked on the HP: whatsie opens and Steam updated itself (its first window waits for a 505 MB bootstrap download, hence the black screen). Apps window now has "Your Flathub apps" (flathub::mine(): settings key flathub_mine remembers id/name, refreshed once a run and after installs) with Open -> Cmd::Full("app:flatpak:ID"), plus a "Find more" card for the Flathub window.

## 0.20.21: the real cause (21 December)
- 0.20.20's log: "from /proc/PID/root/run/flatpak: no app/com.valvesoftware.Steam", while /data/flatpak/app has Steam and whatsie. The HP has the encrypted safe open (dm-0 at /safe), and full-inner bound /safe/flatpak as the screen's /run/flatpak, while installing without the screen open uses $DATA/flatpak. full-inner now always uses /disk/data or /data (apps are gigabytes and don't belong in the safe; their own data lives in the home folder, which is in the safe).

## 0.20.20: open the branch that's installed (21 December)
- 0.20.18 report: "== open com.ktechpit.whatsie … error: app/…/master not installed, exit 1 after 2 s", though app/com.ktechpit.whatsie exists in /data/flatpak (Steam too). Tested locally that FLATPAK_SYSTEM_DIR=user dir is not the cause. `full fp run ID` now resolves the branch itself (current link, else any x86_64/BRANCH/active), logs what it sees, runs ID//BRANCH, and exits 8 with "isn't fully installed" if no branch finished (whatsie's installs were all killed by the 0.20.15 watchdog).

## 0.20.19: smaller updates (21 December)
- Every update was ~90 MB: update.rs already skips files whose checksum matches, but drivers.sfs (77 MB) got new timestamps each build so its checksum always changed. mksquashfs now uses -all-time 0 -mkfs-time 0 (tested: identical output). start.img (11 MB, holds the wisp binary) still changes every release.

## 0.20.18: why Steam goes black (21 December)
- On the HP, Steam (installed fine) shows a black screen with the bar for about 8 s, then the browser: wisp-run's "nothing running for 10 s" exit, so Steam's process ended. The only clue was "error: app/com.valvesoftware.Steam/x86_64/master not installed" (what flatpak says when it looks in the system place, as Steam's self-restart does). Report now has: "== open ID" and "-- ID ended (status) after N s" around each launch, the installed apps per folder, Steam's bootstrap/console/stderr/cef logs and size from each home, and the X11 check from inside sway's view. Note: in memory mode Steam's own 300+ MB update lands in /ram/home and is lost at restart.

## 0.20.17: tell me when a version is out (21 December)
- Will wants to know when a build has finished. update::often(): with update_often on, every 10 minutes (from the desktop tick) reads update.txt from the latest release (a few hundred bytes; latest only moves once the release is published) and, once per version (update_told), shows a note via NEWS polled by the desktop. Settings > Updates option, off by default.

## 0.20.16: the watchdog was wrong, and a connection test (21 December)
- Every install "stalled" after "Installing runtime/…GL.default": flatpak --noninteractive prints one line per ref and nothing while pulling, so 0.20.15's watchdog (no output for 120 s) killed downloads that were still running (GL.default is ~150 MB; on a hotspot that's minutes). Now the watchdog reads rx_bytes of every card every 5 s; moving = 32 KB+ arrived. The job line shows MB downloaded and KB/s.
- nettest.rs: Settings > Wi-Fi and network > Test the connection: 20 pings to the router, 30 to 1.1.1.1 (average, slowest, loss), DNS lookup time for dl.flathub.org, 20 s download from speed.cloudflare.com counted per second (a reader thread so stalls still tick), average/best Mbit/s, seconds with nothing and the longest run, a verdict; saved to Documents/Wisp connection test.txt.

## 0.20.15: Flathub queue, hotspots, size of full apps (21 December)
- HP on a phone hotspot couldn't download anything from Flathub, and a stuck install locked the window (busy hid every button, no queue). flathub.rs: jobs queue (Wait/Run/Done/Fail), one runner thread, Cancel (SIGTERM to the process group; spawned with process_group(0)), Retry, Clear finished; a watchdog stops a job with no output for 120 s; every install/update/remove and its errors go to /tmp/flatpak.log.
- init: net.ipv4.tcp_mtu_probing=1, tcp_base_mss=1024: hotspots that drop full-size packets (pages load, big downloads hang) get a size that works.
- start: Xwayland check now runs 10 s into the session (socket, binaries, missing libraries, process, sway's xwayland lines) into /run/wisp/xcheck, which goes into full.log. The last check ran after sway had exited, so it proved nothing.
- Settings > Screen and power > Size of full apps (full_scale): overrides Wisp's scale for sway + Chromium. Pack REV 14.

## 0.20.14: desktop report of 21 December
- Scale: Will's Wisp scale is 150%; floor gave sway 1x + Chromium 1.5, so pages looked "1440p" and GTK dialogs (the file picker) were 4K-tiny. Now ceil: sway 2x, Chromium 0.75.
- Steam: "Restarting app due to finalize sandbox tuning" then "opening repo /var/lib/flatpak/repo: No such file": the restart uses a system-wide `flatpak run`. The add-on's start sets FLATPAK_SYSTEM_DIR to the user folder. Flatpak add-on REV 3.
- LibreOffice "Failed to open display", VS Code black: X11 clients still fail. Not solved; start now logs /tmp/.X11-unix, Xwayland and xkbcomp presence, missing libraries and sway's xwayland lines at the end of each session.
- Sound "crunches": aplay gets --buffer-time 200 ms / --period-time 50 ms; the browser's asoundrc is a named dmix at 48 kHz, period 1024, buffer 8192. Pack REV 13.

## 0.20.13: switching between apps (20 December)
- VLC opened (so 0.20.10's Xwayland fix works), but there was no way back to it: every window was full screen with nothing to pick from. sway now uses `workspace_layout tabbed`: Chromium and Flathub apps share workspace 1 as tabs along the top, coloured from the bar's colours. Alt+Tab / Alt+Shift+Tab = focus next/prev, Super+W = kill the app in front. start's envsubst now replaces every occurrence (/g) and WISP_BAR_HI, which it never did. Pack REV 12.

## 0.20.12: flight recorder (20 December)
- The Ryzen laptop froze switching to the full browser and the report was lost with it. blackbox.rs: every 15 s, when changed, the tails of full.log, flatpak.log, app.log, startup.log and dmesg go to ~/system/logs/now.txt with fsync; at the next start that becomes last.txt (copied to /run/wisp-last-run.txt). efi_pstore (added to the drivers) catches kernel panics in EFI variables; at start they're moved to ~/system/logs/crash <time>.txt and freed from the firmware. The hardware report and Gather the logs include both.

## 0.20.11: zip files (20 December)
- zips.rs: extract() unpacks next to the zip into a free-named folder (a single top folder is lifted up), using apps::unzip (enclosed_name, so no path escapes; stops at free space; skips __MACOSX). make() packs a file or folder with deflate, skipping symlinks. Files: Zip/Unzip button, opening a zip unzips and goes into it; opening a zip from elsewhere unzips beside it. Test: round_trip.

## 0.20.10: X11 apps really, scaling crash, softer sounds, Advanced page (20 December)
- Ryzen laptop report: VS Code (Electron, X11) went black. sway logged "Failed to bind socket /tmp/.X11-unix/X0: Permission denied": start made the folder as root, 755, and sway runs as 1000. Now chmod 1777. Pack REV 11.
- sway aborted in wlr_render_pass_add_texture (texture box assertion) after a VT switch at a fractional scale. sway now gets a whole-number scale (WISP_SCALE = floor) and Chromium the remainder with --force-device-scale-factor (WISP_ZOOM).
- sfx.py: 48 kHz (no resampling by dmix), sine + a quiet octave that fades faster, raised-cosine attack, fade to silence, a small low-passed echo, peaks at 26-38% instead of 79%; small sounds an octave lower.
- Settings → Advanced (page 14, advanced.rs): start-up script ~/system/startup.sh, run as root after drivers when "Run my start-up script" is On, output /tmp/startup.log; edit settings.txt in Code + Reload; "Gather the logs" writes Documents/Wisp logs.txt; Terminal. Still to come from the plan: system overlay folder, kernel options, version rollback, "Wisp without my changes" boot entry.

## 0.20.9: X11 apps (20 December)
- sway ran with `xwayland disable` and xwayland was in SKIP, so any X11-only Flatpak (Steam's client, many games and launchers) had no screen at all: another reason for black screens. The pack now has xwayland (about 3 MB with xserver-common), sway starts it lazily, and `full fp` binds the sway namespace's /tmp/.X11-unix into the app's root and passes DISPLAY. Chromium stays on Wayland (--ozone-platform=wayland). Pack REV 10.

## 0.20.8: Flathub apps black screen (19 December)
- Report: "mounting /run/flatpak … failed: No such file or directory". The desktop runs the full browser from memory (WISP_RAM), and in that mode `full run` never attached the extra space, so full-inner found no /data/flatpak and the app had nothing to open. Now `run` always calls space; full-inner makes the flatpak folder if it's missing and binds it; `leave` does nothing while /run/full.busy exists (so the home saver can't unmount, then e2fsck, a filesystem the browser still has); run unmounts at the end if mounted. `fp run` says so plainly if the browser has no apps folder.

## 0.20.7: screen sound, stripes after the browser (19 December)
- RTX 4060 now drives the screen (DP-1). No sound on any output: HDMI/DP codecs have no volume control and their IEC958 Playback Switches start off; nothing turned them on. sound::restore() unmutes IEC958,0..7 on every card with a screen output. Outputs list reads the "HDMI/DP,pcm=N Jack" control and hides unplugged ones; plugged ones are "Your screen (…) – plugged in". outs() cached 3 s (amixer per output). Default still prefers speakers.
- Back from the browser, the picture was striped (photo): the dumb buffer was being read as tiled. drm.rs now adds the framebuffer with ADDFB2 + DRM_FORMAT_MOD_LINEAR (falls back to ADDFB) and switches off overlay planes (SETPLANE fb 0) before SETCRTC. Not tested on NVIDIA here.
- Steam doesn't launch: no log yet; the report now has /tmp/flatpak.log and the sound switches.

## 0.20.6: full browser at Wisp's size (19 December)
- The RTX 4060 works now (Will is in the full browser at 4K), but sway ran at scale 1, so everything was tiny. Wisp passes its own scale (WISP_SCALE, e.g. 2.00 on a 4K screen) and sway.conf sets `output * scale`; Chromium follows sway. Pack REV 9.

## 0.20.5: graphics card, again, and a live graph (19 December)
- The second desktop report showed why 0.20.4 didn't help yet: start-up loaded nouveau from the old pack (no firmware), then the browser update arrived (pack 320 to 360 MB, so the firmware is in it), and when the browser started, nouveau was already loaded and had given up on the card, so modprobe did nothing. `full gpu` now asks the kernel to probe any graphics card with no driver again (/sys/bus/pci/drivers_probe) once the pack's firmware path is set. A plain restart should also have fixed it.
- Performance → Live: a fifth graph for the main graphics card (boot_vga first). Busy from gpu_busy_percent (amdgpu) or rc6 residency (i915); nouveau doesn't report busy, so it shows clock/temp/power where the hwmon has them. "Off" with "no driver: the processor draws the screen" when no driver is bound. Three columns when the window is wide. Report gets a Graphics line.

## 0.20.4: NVIDIA RTX cards (19 December)
- Will's desktop (Ryzen 5 5600, RTX 4060 = AD107): nouveau stopped with "failed to load nvidia/ad107/gsp/gsp-535.113.01.bin". Debian 13 moved NVIDIA's firmware out of firmware-misc-nonfree into firmware-nvidia-graphics, so the pack now includes that (trim.py still keeps only what nouveau asks for: the GSP firmware for Turing, Ampere and Ada, about 60 MB). REV 8, so Wisp offers the browser update.
- Without the graphics driver the HDMI sound has no screen to send to, so this should also bring back sound through the monitor.

## 0.20.3: full browser on a Wisp beside Windows (19 December)
- make_space() expected Wisp on partition 1 of a stick, so installing the full browser said "this isn't a standard Wisp stick" on a Wisp beside Windows, whose data partition already exists. It now uses the data partition when there is one.

## 0.20.2: beside Windows from a partition on the same drive (19 December)
- Rescue a PC showed nothing for the drive Wisp was running from, so Will's 2 TB USB disk (with Wisp's temporary 4 GB partition and 150 GB empty) never appeared. That drive is now shown when it has room, with "Put Wisp in the empty space"; Wisp's own small partition is left alone and can be deleted afterwards.

## 0.20.1: desktop fixes from Will's first night with it (19 December)
- Rescue a PC waits until the list of drives stops changing (up to 10 s): a 2 TB USB hard drive hadn't appeared yet. "Put Wisp in the empty space" is offered on USB drives too.
- Settings, Updates: with no Linux found, it points to Rescue a PC for putting Wisp beside Windows.
- System sounds (src/system/sfx.py, played with aplay): start-up once the sound driver is ready, shut-down, messages and errors (at most one every 2 s), charger in and out. Settings, Sound: System sounds, Start-up and shut-down sound.
- Wired network on the Network page: cable, speed, address, router, name servers, hardware address, driver; Get a new address and Turn it off/on.
- Screen size at start-up (Settings, Screen and power): GRUB's gfxmode from grubenv `res`, for big screens before a graphics driver takes over. Size of everything goes up to 300%.
- `wisp ctl page N` opens a Settings page.

## 0.20.0: Wisp beside Windows (18 December)
- Rescue a PC: "Put Wisp in the empty space…" on a built-in drive with 20 GB or more unallocated (shrink a partition in Windows' Disk Management first). Also `clone beside DRIVE` in a terminal.
- Wisp edits the GPT itself (clone.rs: Gpt): two new partitions in the biggest empty stretch, a FAT32 "Wisp" (an EFI system partition, so Windows gives it no drive letter; a quarter of the space, 4 to 64 GB) and ext4 "Wisp data" for the rest. Both headers and their checksums are rewritten; nothing else in the table changes. The kernel is told with BLKPG, since re-reading the whole drive fails while it's in use.
- Copies Wisp across like the erase-and-install route (fill(), shared now), then adds "Wisp" first in the UEFI start-up list. Wisp's menu already offers Windows.
- Needs UEFI, GPT and 512-byte sectors. Tested in a virtual PC on a drive laid out like Windows': table valid, Windows' partitions untouched, Wisp starts from it with no stick.
- The data partition is now found by its drive (partitions numbered 10 and up didn't match before).

## 0.19.1: Flathub apps with sound, Steam (18 December)
- Sound: the add-on now has PulseAudio, started with the first app opened, on ALSA's "default" (shared with the full browser, and following ~/.asoundrc). Flatpak hands its socket to every app.
- Steam from Flathub (com.valvesoftware.Steam) installs and runs in its sandbox here, 32-bit parts and Proton's Vulkan extension included (about 3 GB with its runtimes). Controllers: /run/udev is passed through.
- The screen waits for as long as the app is still running before its first window, since Steam fetches its own runtime first.
- Flathub window: a Popular list (Steam, Minecraft, Prism Launcher, Discord, Spotify, VS Code, OBS, GIMP, LibreOffice, VLC) and Update all.
- Add-on: 164 packages, about 45 MB (video codecs that PulseAudio's GStreamer dependency pulled in are left out).

## 0.19.0: Flathub apps (18 December)
- New optional add-on, Flatpak (build-flatpak.sh, src/flatpak): Debian's Flatpak 1.16 with bubblewrap, gpg and D-Bus, about 35 MB. Installed from Apps like Python.
- "Flathub apps" window (flathub.rs): search Flathub, install, open, remove. Installed apps are listed there.
- `full fp ARGS` runs flatpak as the wisp user in a root built from the add-on's usr and etc. Apps are kept in /data/flatpak, outside the home folder (which may be copied into memory). Only English translations are fetched.
- Opening an app starts the full browser's screen on a page of its own (src/flatpak/run waits there until the app's last window closes); while the screen is open, the sandbox is made inside its view of the disks, since mounts can't be borrowed from another namespace.
- No system D-Bus: its questions (parental controls) go to the session bus, which answers "nobody here".
- Removing the add-on also deletes the apps.
- Not yet: sound for apps that need PulseAudio or PipeWire.

## 0.18.2: stress test fixes, from the first real run on the HP (18 December)
- Game test: the processor works out the next picture while the graphics chip draws this one, like a real game. Before, each waited for the other, so the Iris Xe idled at about 270 MHz and the result was too low.
- Long run: shorter windows; "at the start" is the best of the first few seconds, since the HP drops from 3.9 to 2.0 GHz within 4 s.
- Clock speed is the fastest core, not the average of all of them (a one-core test showed about 900 MHz).
- Chip power: intel_rapl_msr is now in Wisp's own drivers (it wasn't in the full browser pack), loaded before the test.

## 0.18.1: tap and drag (18 December)
- Touchpads: tap, then touch again within 0.3 s and slide, and the button stays held until the finger lifts, so windows and text can be dragged without pressing. Two quick taps still make a double click.
- Settings > Mouse and touchpad: "Tap and drag" (on by default).

## 0.18.0: stress test (18 December)
- Performance gets a fourth tab, Stress test (also `wisp stress quick|full [seconds]` in a terminal). Quick takes about 2 minutes, full about 7.
- src/gpu/bench.c, run inside the full browser's pack by `full bench`, so it has the real graphics driver:
  - processor: hashing, physics and sorting, on one core and then on all of them;
  - memory: copying on every core, and the wait for one random read;
  - graphics at 1080p: 500 lit shapes, 7 million triangles, 32 see-through layers; a landscape worked out pixel by pixel at 720p, 1080p, 1440p and 4K;
  - a game test: physics on every core and drawing, every picture;
  - a long run with everything flat out, to see how much it slows down as it heats up.
- Records clock speed, temperature, chip power (RAPL, Intel and AMD) and battery draw every second. Battery figures only count when it is discharging, since while charging they are the charger.
- Saves "Wisp stress test <date> <PC>.txt" (to read) and ".json" (everything) in Documents.
- Scores: processor 1000 = Wisp's build PC; graphics 1000 = 60 fps at 1080p.
- Written in plain C with the sensors and OpenGL kept apart, so it can be built for Windows later and the same PC compared.

 copy and paste with the full browser (18 December)
- Wisp's clipboard goes into the full browser (and apps open beside it) each time it is shown, and the browser's comes back when you return with Super+Tab or the bar.
- Uses Debian's wl-copy and wl-paste (wl-clipboard 2.2.1), kept in drivers.sfs and run inside the browser's space as the wisp user, so the full browser pack does not need rebuilding.
- Text only. Tested in a virtual PC both ways (Wisp search box to Chromium's address bar and back).

## 0.17.1: Wi-Fi with no internet (Will at work, 18 December)
- Cause: the HP joined a saved work Wi-Fi (gave out 1.1.1.1 as its name server) instead of his phone; a quick switch also kept the old address because /bin/network only notices the carrier dropping
- [x] settings::watch: new network name → /run/card.X reset so DHCP runs again; no internet for ~50 s with another saved network in range → BSSID_IGNORE for 10 min and REASSOCIATE; last picked network gets the highest priority. Tested with three hwsim radios
- Real HP on 0.17.0: Bluetooth adapter found, BlueZ and BlueALSA running; 3D test 208 pictures/s (Ryzen 335); s2idle and deep both offered; the hotspot started on the AX201

## Next, agreed order
1. Easy installer for Windows
2. Steam with Proton: only the AMD and Intel drivers, needs Wisp on a real drive

## Suggested order after that, order not agreed yet (Will, 16 December, evening)
- Steam with Proton: possible, but large. Needs 32-bit and 64-bit libraries, Vulkan drivers, D-Bus and PulseAudio or PipeWire, and fast storage for games. After installing to a PC's own drive. Until then, Moonlight plays the gaming PC's Steam library
- Permanent use and older PCs: install to the PC's own drive, sleep on lid close, automatic weekly Chromium builds, PDFs, printing, Bluetooth, second screen
- Security tools: Wi-Fi scanner, what's on my network, connection check, lock screen, encrypted folder, password generator. Nmap and similar as apps later. For networks Will owns or may test; nothing for breaking into Wi-Fi

## 4. Chromium in an ordinary Wisp window
- [ ] Wisp hosts other programs' windows (a Wayland compositor), with its own list of open windows
- [x] Draw through the graphics driver instead of the old framebuffer (0.10.1)
- [ ] Wisp remembers heavy sites and opens those in Chromium

## 5. More apps (needs 4)
- [ ] A small app list using packs like Chromium's
- [ ] Flatpak only as an option for big, fast sticks

## Test laptops
- Acer Swift SF314-43: Ryzen 5 5500U, AMD graphics, mt7921e Wi-Fi, 15 GB
- HP EliteBook 840 G8: i5-1145G7, Intel Xe graphics, AX201 Wi-Fi, Realtek ALC285 sound, 15 GB. Wi-Fi, graphics and sound drivers load
- HP sensors: battery at 77% health after 142 cycles, no fan speed, no charge limit in Linux
- The stick (General UDisk, 29 GB) reads about 28 MB/s and writes about 2 MB/s
