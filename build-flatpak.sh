#!/bin/bash
# Builds the optional Flatpak add-on: build/apps/flatpak.sfs, added to the list in build/apps/apps.txt. It holds Debian's
# Flatpak with what it needs (bubblewrap, gpg, D-Bus), so apps from Flathub can be installed and opened in the full
# browser's screen. The apps themselves go in Wisp's extra space, in ~/.local/share/flatpak. src/apps/flatpak-run starts it.
# Run as root, after build-apps.sh if that's run at all.
set -e; cd "$(dirname "$0")"; REV=3 # raise this when the add-on changes but Flatpak does not
S=src/flatpak; O=build/apps; mkdir -p $O dl/flatpak; R=$(mktemp -d build/fproot.XXXXXX); chmod 755 $R; mkdir -p $R/usr/{bin,sbin,lib,lib64}; for d in bin sbin lib lib64; do ln -s usr/$d $R/$d; done
python3 src/full/parts.py dl/flatpak $R $S/want $S/skip flatpak; V=$(cut -d- -f1 dl/flatpak/flatpak.version)
mkdir -p $R/usr/lib/wisp   # only usr and etc are used: src/system/full builds the rest of the root around them
rm -rf $R/usr/share/{man,info,lintian,locale,bash-completion,menu,bug,gtk-doc} $R/var/cache $R/var/log; find $R/usr/share/doc -type f ! -name copyright -delete; find $R/usr/share/doc -type l -delete
for c in $($R/usr/bin/busybox --list); do [ -e $R/usr/bin/$c ] || [ -e $R/usr/sbin/$c ] || ln -s busybox $R/usr/bin/$c; done
printf 'root:x:0:0:root:/root:/bin/sh\nwisp:x:1000:1000:Wisp:/home/wisp:/bin/sh\n' > $R/etc/passwd; printf 'root:x:0:\naudio:x:29:wisp\nvideo:x:44:wisp\nwisp:x:1000:\n' > $R/etc/group
for f in resolv.conf hosts localtime machine-id; do rm -f $R/etc/$f; ln -sfn ../run/host/$f $R/etc/$f; done; echo wisp > $R/etc/hostname; printf 'passwd: files\ngroup: files\nhosts: files dns\n' > $R/etc/nsswitch.conf
mkdir -p $R/etc/ssl/certs; cat $R/usr/share/ca-certificates/mozilla/*.crt > $R/etc/ssl/certs/ca-certificates.crt
cp $S/start $R/usr/lib/wisp/start; chmod 755 $R/usr/lib/wisp/start; cc -O2 -s -static -o $R/usr/lib/wisp/become $S/become.c; cp $S/run $R/run; chmod 755 $R/run; cp $S/pulse.pa $R/usr/lib/wisp/pulse.pa; curl -fsSL --retry 3 -o $R/usr/lib/wisp/flathub.flatpakrepo https://dl.flathub.org/repo/flathub.flatpakrepo; grep -q "^GPGKey=" $R/usr/lib/wisp/flathub.flatpakrepo
mkdir -p $R/proc $R/dev; chroot $R /sbin/ldconfig; chroot $R /usr/bin/flatpak --version
M=$(chroot $R /bin/sh -c 'for f in /usr/bin/flatpak /usr/bin/bwrap /usr/bin/xdg-dbus-proxy /usr/bin/dbus-daemon /usr/bin/gpg /usr/bin/gpgv /usr/bin/pulseaudio /usr/bin/pactl /usr/lib/pulse-*/modules/module-alsa-sink.so /usr/lib/pulse-*/modules/module-native-protocol-unix.so /usr/lib/pulse-*/modules/module-always-sink.so; do /lib64/ld-linux-x86-64.so.2 --list $f; done' | grep 'not found' || true); [ -z "$M" ] || { echo "Missing from the add-on: $M"; exit 1; }
rmdir $R/proc $R/dev 2>/dev/null || true; rm -f $O/flatpak.sfs; mksquashfs $R $O/flatpak.sfs -noappend -all-root -comp zstd -Xcompression-level ${LEVEL:-19} -b 256K -quiet -no-progress
[ -f $O/apps.txt ] || echo "wisp-apps 1" > $O/apps.txt; sed -i '/^app flatpak /d' $O/apps.txt; echo "app flatpak $V-$REV $(stat -c%s $O/flatpak.sfs) $(sha256sum $O/flatpak.sfs | cut -d' ' -f1) Flatpak" >> $O/apps.txt
echo $R > $O/flatpak.root; du -sh $R; ls -la $O/flatpak.sfs; cat $O/apps.txt
