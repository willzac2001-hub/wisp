#!/bin/bash
# Puts the whole system together: start-up image, driver pack and the bootable USB image.
set -e; cd "$(dirname "$0")"; KP=$(ls -d dl/x/linux-image-*); KV=${KP#dl/x/linux-image-}; MS=$KP/usr/lib/modules/$KV; A=dl/apk
mkdir -p build; O=$(mktemp -d build/work.XXXXXX); mkdir -p $O/{root,drv,esp}   # a fresh folder every time
python3 src/system/pick_drivers.py "$MS" $O $KV
depmod -b $O/root $KV; mkdir -p $O/t/lib; mv $O/drv/modules $O/t/lib/modules; depmod -b $O/t $KV; mv $O/t/lib/modules $O/drv/modules
cp $(find $A/wireless-regdb -name 'regulatory.db*') $O/drv/firmware/
(cd src/wisp && cargo build --release --target x86_64-unknown-linux-musl)
# Tools for setting up and checking the extra space on the stick that the full browser uses.
mkdir -p $O/drv/tools; for p in e2fsprogs e2fsprogs-libs libcom_err libblkid libuuid libeconf; do find $A/$p \( -name mke2fs -o -name e2fsck -o -name "lib*.so*" \) -exec cp -P {} $O/drv/tools/ \;; done; [ -x $O/drv/tools/mke2fs ]
cp -P $A/alsa-utils/usr/bin/amixer $A/alsa-utils/usr/bin/aplay $A/alsa-lib/usr/lib/libasound.so* $O/drv/tools/; cp -r $A/alsa-lib/usr/share/alsa $O/drv/tools/alsa   # sound controls without the full browser open
python3 -c "import math,struct,wave;w=wave.open('$O/drv/tools/chime.wav','wb');w.setparams((1,2,44100,0,'NONE',''));w.writeframes(b''.join(struct.pack('<h',int(9000*math.exp(-t/44100*3)*(math.sin(2*math.pi*660*t/44100)+.6*math.sin(2*math.pi*990*t/44100)*(t>6000)))) for t in range(44100)))"
python3 src/system/sfx.py $O/drv/tools/sfx   # start-up, shutting down, a message, charger in and out
cp dl/x/wl-clipboard/usr/bin/wl-copy dl/x/wl-clipboard/usr/bin/wl-paste $O/drv/tools/   # Debian's, run inside the full browser to share the clipboard
cc -O2 -s -o $O/drv/tools/gputest src/gpu/gputest.c -ldl -lm
cc -O2 -s -o $O/drv/tools/wispbench src/gpu/bench.c -ldl -lm -lpthread   # the stress test, which also runs inside the pack   # the graphics test, which runs inside the full browser's pack
for p in cryptsetup cryptsetup-libs device-mapper-libs json-c popt; do find $A/$p \( -name cryptsetup -o -name "lib*.so*" \) ! -type d -exec cp -P {} $O/drv/tools/ \;; done; [ -x $O/drv/tools/cryptsetup ]   # for the encrypted safe
for p in ntfs-3g-progs ntfs-3g-libs dosfstools; do find $A/$p \( -name ntfsfix -o -name fsck.fat -o -name "libntfs-3g.so*" \) -exec cp -P {} $O/drv/tools/ \;; done; [ -x $O/drv/tools/ntfsfix ] && [ -x $O/drv/tools/fsck.fat ]   # for Rescue a PC
# Bluetooth and Wisp's own Wi-Fi network: BlueZ, D-Bus, BlueALSA and hostapd from Alpine, with what they need (dl/bt.txt)
B=$O/drv/bt; mkdir -p $B/bin $B/lib $B/alsa-lib $O/drv/tools/alsa/alsa.conf.d
for f in bluez/usr/lib/bluetooth/bluetoothd bluez/usr/bin/bluetoothctl dbus/usr/bin/dbus-daemon dbus/usr/bin/dbus-send bluez-alsa/usr/bin/bluealsad bluez-alsa-utils/usr/bin/bluealsactl wireguard-tools-wg/usr/bin/wg alsa-utils/usr/bin/alsaloop hostapd/usr/sbin/hostapd hostapd/usr/bin/hostapd_cli dnsmasq/usr/sbin/dnsmasq; do cp $A/$f $B/bin/; done
while read r p v s; do case $p in musl|libssl3|libcrypto3|libnl3|dbus-libs|pcsc-lite-libs|alsa-lib|json-c|libblkid|libeconf|libuuid) continue;; esac; find $A/$p/usr/lib $A/$p/lib -maxdepth 1 -name "lib*.so*" -exec cp -P {} $B/lib/ \; 2>/dev/null || true; done < dl/bt.txt
cp $A/bluez-alsa/usr/lib/alsa-lib/*.so $B/alsa-lib/; cp $A/bluez-alsa/usr/share/alsa/alsa.conf.d/20-bluealsa.conf $O/drv/tools/alsa/alsa.conf.d/
cat $A/bluez-alsa/usr/share/alsa/alsa.conf.d/20-bluealsa.conf >> $O/drv/tools/alsa/alsa.conf   # Alpine's alsa.conf never reads alsa.conf.d, so without this "bluealsa" (headphones) was an unknown device to aplay and amixer
printf '<busconfig><type>system</type><listen>unix:path=/run/dbus/system_bus_socket</listen><auth>EXTERNAL</auth><policy context="default"><allow user="root"/><allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/><allow send_type="method_call"/><allow send_type="signal"/></policy></busconfig>\n' > $B/system.conf
# Start-up code for a PC whose whole drive is Wisp's. The same as the stick's, but it looks for that drive.
G="chain loadenv png gfxmenu halt reboot part_gpt ext2 font part_msdos fat normal configfile search search_label search_fs_uuid linux echo test all_video gfxterm"
printf 'set wispcore=2\nexport wispcore\nsearch --no-floppy --label --set=root WISPDISK\nset prefix=($root)/boot/grub\nconfigfile ($root)/boot/grub/grub.cfg\n' > $O/disk.cfg
grub-mkimage -d dl/x/grub-pc-bin/usr/lib/grub/i386-pc -O i386-pc -c $O/disk.cfg -p /boot/grub -o $O/drv/tools/core.img biosdisk vbe vga video $G; [ $(stat -c%s $O/drv/tools/core.img) -lt $((2047*512)) ]
R=$O/root; mkdir -p $R/{bin,sbin,proc,sys,dev,etc,lib/firmware,run}
cp $A/busybox-static/bin/busybox.static $R/bin/busybox; for c in $($R/bin/busybox --list); do ln -sf /bin/busybox $R/bin/$c; done; ln -sf /bin/busybox $R/sbin/modprobe
cp src/wisp/target/x86_64-unknown-linux-musl/release/wisp $R/bin/wisp; cp $A/wpa_supplicant/sbin/wpa_supplicant $R/bin/
find $A/{musl,libnl3,libssl3,libcrypto3,dbus-libs,pcsc-lite-libs} \( -name 'libnl-3.so*' -o -name 'libnl-genl-3.so*' -o -name 'libssl.so*' -o -name 'libcrypto.so*' -o -name 'libdbus-1.so*' -o -name 'libpcsclite.so*' -o -name 'ld-musl*' -o -name 'libc.musl*' \) -exec cp -P {} $R/lib/ \;
for f in bt network dhcp vpn textmode bugout sticks safe full full-inner full-modprobe pyrun; do install -m755 src/system/$f $R/bin/$f; done; install -m644 src/system/pyapp.py $R/bin/pyapp.py; install -m755 src/system/init $R/init; install -m644 src/system/shrc $R/etc/shrc; install -m644 src/system/textrc $R/etc/textrc; mkdir -p $R/usr/share/bugout; cp src/bugout/*.txt $R/usr/share/bugout/; cp $A/wpa_supplicant/sbin/wpa_cli $R/bin/; mkdir -p $R/usr/share/consolefonts; for z in Uni2-Terminus16 Uni2-Terminus24x12 Uni2-Terminus32x16; do gunzip -c dl/x/console-setup-linux/usr/share/consolefonts/$z.psf.gz > $R/usr/share/consolefonts/$z.psf; done; install -m755 src/system/getupdate $R/getupdateWisp; ln -sf /getupdateWisp $R/getupdate
mkdir -p $R/etc/boot; cp src/system/boot/* $R/etc/boot/; cp /usr/share/grub/ascii.pf2 $R/etc/boot/unicode.pf2; $R/bin/wisp art $R/etc/boot
printf 'blacklist nvme\nblacklist vmd\n' > $R/etc/modprobe.conf   # a PC's own drive is only ever opened on request
echo 'root:x:0:0::/:/bin/sh' > $R/etc/passwd; echo 'root:x:0:' > $R/etc/group; : > $R/etc/resolv.conf; printf '%s\n' '$MODALIAS=.* 0:0 660 @modprobe -b "$MODALIAS"' '(null|zero|full|random|urandom|tty|ptmx) 0:0 666' 'dri/card.* 0:44 660' 'dri/render.* 0:106 666' 'snd/.* 0:29 660' > $R/etc/mdev.conf
(cd $R && find . -print0 | sort -z | cpio --null -o -H newc -R 0:0 --quiet | zstd -q -19 -T0) > $O/start.img   # zstd: the kernel unpacks it in about a tenth of the time xz took (0.07 s against 0.7 s), for 1.2 MB more
mksquashfs $O/drv $O/drivers.sfs -noappend -all-root -comp xz -Xbcj x86 -b 1M -quiet -no-progress -all-time 0 -mkfs-time 0   # fixed times: the same drivers give the same file, so updates skip it
E=$O/esp; mkdir -p $E/EFI/{BOOT,debian} $E/wisp $E/boot/grub $E/Documents $E/system
cp $KP/boot/vmlinuz-$KV $E/wisp/linux; cp $O/start.img $O/drivers.sfs $E/wisp/
cp dl/x/shim-signed/usr/lib/shim/shimx64.efi.signed $E/EFI/BOOT/BOOTX64.EFI; cp dl/x/shim-helpers-amd64-signed/usr/lib/shim/mmx64.efi.signed $E/EFI/BOOT/mmx64.efi; cp dl/x/grub-efi-amd64-signed/usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed $E/EFI/BOOT/grubx64.efi
cp $R/etc/boot/grub.cfg $E/EFI/debian/grub.cfg; cp $R/etc/boot/* $E/boot/grub/; mkdir -p $E/boot/grub/fonts; mv $E/boot/grub/unicode.pf2 $E/boot/grub/fonts/
{ printf '# GRUB Environment Block\nwait=5\npick=wisp\ntrial=0\n'; } > $E/boot/grub/grubenv; while [ $(stat -c%s $E/boot/grub/grubenv) -lt 1024 ]; do printf '#' >> $E/boot/grub/grubenv; done
printf 'set wispcore=2\nexport wispcore\nsearch --no-floppy --label --set=root WISP\nset prefix=($root)/boot/grub\nconfigfile ($root)/boot/grub/grub.cfg\n' > $O/early.cfg
grub-mkimage -d dl/x/grub-efi-ia32-bin/usr/lib/grub/i386-efi -O i386-efi -c $O/early.cfg -p /boot/grub -o $E/EFI/BOOT/BOOTIA32.EFI $G
grub-mkimage -d dl/x/grub-pc-bin/usr/lib/grub/i386-pc -O i386-pc -c $O/early.cfg -p /boot/grub -o $O/core.img biosdisk vbe vga video $G
cp src/system/READ-ME-FIRST.txt $E/
I=$O/wisp.img; MB=${MB:-512}; truncate -s ${MB}M $I
printf 'label: dos\nlabel-id: 0x57495350\nstart=2048, type=c, bootable\n' | sfdisk -q $I
dd if=dl/x/grub-pc-bin/usr/lib/grub/i386-pc/boot.img of=$I bs=440 count=1 conv=notrunc status=none
dd if=$O/core.img of=$I bs=512 seek=1 conv=notrunc status=none; [ $(stat -c%s $O/core.img) -lt $((2047*512)) ]
mkfs.vfat -F 32 -s 8 -n WISP --offset 2048 -h 2048 $I $(( (MB-1)*1024 )) >/dev/null
MTOOLS_SKIP_CHECK=1 mcopy -s -i $I@@1M $E/* ::/
# What the updater downloads: the list, and the three parts.
V=$(sed -n 's/^version = "\(.*\)"/\1/p' src/wisp/Cargo.toml | head -n1); U=$O/release; mkdir -p $U; cp $E/wisp/* $U/
{ echo "wisp-update 1"; echo "version $V"; echo "notes $(cat NOTES.txt 2>/dev/null | tr '\n' ' ')"; for f in start.img linux drivers.sfs; do echo "file $f $(stat -c%s $U/$f) $(sha256sum $U/$f | cut -d' ' -f1)"; done; } > $U/update.txt
ln -sfn "$(basename $O)" build/latest; ls -la $O/*.img $O/*.sfs $E/wisp | awk '{print $5,$9}'
