#!/bin/bash
# Builds the optional full browser: build/full/full.sfs (Chromium and what it needs, from Debian) and full.txt.
# Run ./fetch.sh first. Run as root, so that files in the pack belong to root.
set -e; cd "$(dirname "$0")"; REV=16 # raise this when the pack changes but Chromium does not, so Wisp offers the update
 KP=$(ls -d dl/x/linux-image-*); KV=${KP#dl/x/linux-image-}; S=src/full
mkdir -p build dl/full; R=$(mktemp -d build/fullroot.XXXXXX); chmod 755 $R; mkdir -p $R/usr/{bin,sbin,lib,lib64}; for d in bin sbin lib lib64; do ln -s usr/$d $R/$d; done
python3 $S/parts.py dl/full $R; CV=$(cat dl/full/chromium.version)
python3 $S/trim.py $R "$KP/usr/lib/modules/$KV" $KV; depmod -b $R $KV
mkdir -p $R/{proc,sys,dev,run,tmp,home/wisp,root,etc/wisp,usr/local/bin,usr/lib/wisp,old}
for f in wisp-keys wisp-sound wisp-leave wisp-chromium wisp-flip wisp-listen wisp-bar wisp-first wisp-app wisp-done wisp-web wisp-watch wisp-shot; do install -m755 $S/$f $R/usr/local/bin/; done; install -m755 $S/start $R/usr/lib/wisp/start; install -m644 $S/70-wisp-gamepad.rules $R/usr/lib/udev/rules.d/; install -m644 $S/sway.conf $R/etc/wisp/; install -m644 $S/fonts.conf $R/etc/fonts/local.conf; mkdir -p $R/etc/gtk-3.0; install -m644 $S/gtk.ini $R/etc/gtk-3.0/settings.ini
printf 'root:x:0:0:root:/root:/bin/sh\nnobody:x:65534:65534::/:/bin/false\nmessagebus:x:100:100::/:/bin/false\nwisp:x:1000:1000:Wisp:/home/wisp:/bin/sh\n' > $R/etc/passwd
printf 'root:x:0:\ntty:x:5:\nkmem:x:15:\ndialout:x:20:\naudio:x:29:wisp\ndisk:x:6:\nlp:x:7:\ncdrom:x:24:\ntape:x:26:\nfloppy:x:25:\nvideo:x:44:wisp\nplugdev:x:46:\nutmp:x:43:\nsgx:x:104:\nclock:x:105:\nrender:x:106:wisp\ninput:x:107:\nseat:x:108:wisp\nkvm:x:109:\nnogroup:x:65534:\nmessagebus:x:100:\nwisp:x:1000:\n' > $R/etc/group
for f in resolv.conf asound.conf machine-id hosts localtime; do ln -sfn ../run/$f $R/etc/$f; done; mkdir -p $R/etc/chromium/policies; rm -rf $R/etc/chromium/policies/managed; ln -sfn /run/chromium-policy $R/etc/chromium/policies/managed; echo wisp > $R/etc/hostname; printf 'passwd: files\ngroup: files\nhosts: files dns\n' > $R/etc/nsswitch.conf; ln -sfn ../run $R/var/run; mkdir -p $R/var/{lib,cache,tmp,log}
# The small jobs a package manager would normally do after unpacking.
chroot $R /sbin/ldconfig; chroot $R /usr/lib/x86_64-linux-gnu/glib-2.0/glib-compile-schemas /usr/share/glib-2.0/schemas 2>/dev/null || true; chroot $R /bin/sh -c '/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders --update-cache' || true; chroot $R /usr/bin/update-mime-database /usr/share/mime >/dev/null 2>&1 || true
chroot $R /bin/sh -c 'mkdir -p /etc/ssl/certs; cat /usr/share/ca-certificates/mozilla/*.crt > /etc/ssl/certs/ca-certificates.crt'; chroot $R /usr/bin/fc-cache -s >/dev/null 2>&1 || true
M=$(chroot $R ldd /usr/lib/chromium/chromium /usr/bin/sway /usr/lib/systemd/systemd-udevd /usr/bin/setpriv /usr/sbin/seatd /usr/bin/amixer | grep "not found" || true); [ -z "$M" ] || { echo "Missing from the pack: $M"; exit 1; }
mkdir -p build/full; mksquashfs $R build/full/full.sfs -noappend -all-root -comp zstd -Xcompression-level ${LEVEL:-19} -b 256K -quiet -no-progress -p "/usr/lib/chromium/chrome-sandbox m 4755 0 0"
{ echo "wisp-full 1"; echo "version $CV+$REV"; echo "kernel $KV"; echo "file full.sfs $(stat -c%s build/full/full.sfs) $(sha256sum build/full/full.sfs | cut -d' ' -f1)"; } > build/full/full.txt
echo $R > build/full/root; cat build/full/full.txt
