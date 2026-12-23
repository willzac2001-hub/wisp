#!/bin/bash
# Downloads the ready-made parts (kernel, firmware, boot files, fonts, small tools) into dl/. Run once before build-os.sh.
# Needs: apt install curl xz-utils kmod squashfs-tools mtools dosfstools fdisk cpio grub-common musl-tools python3; and Rust with the x86_64-unknown-linux-musl target.
set -e; cd "$(dirname "$0")"; mkdir -p dl/x dl/apk; cd dl; B=https://deb.debian.org/debian; A=https://dl-cdn.alpinelinux.org/alpine/latest-stable/main/x86_64
for c in main non-free-firmware; do curl -sS $B/dists/trixie/$c/binary-amd64/Packages.xz | xz -d; done > packages.txt
curl -sS $A/APKINDEX.tar.gz | tar xzO APKINDEX > apk.txt; AC=${A%/main/*}/community/x86_64; curl -sS $AC/APKINDEX.tar.gz | tar xzO APKINDEX > apk-community.txt
python3 "$OLDPWD/src/system/apkdeps.py" bluez bluez-alsa bluez-alsa-utils dbus hostapd dnsmasq wireguard-tools-wg > bt.txt   # Bluetooth and the hotspot, with everything they need
while read r p v s; do mkdir -p apk/$p; u=$A; [ $r = community ] && u=$AC; curl -sS $u/$p-$v.apk | tar xz -C apk/$p 2>/dev/null; echo "$p $v"; done < bt.txt
cat > get.py <<'P'
import re,subprocess,os
pk={}
for p in open('packages.txt').read().split('\n\n'):
    d=dict(re.findall(r'^([\w-]+): (.*)$',p,re.M))
    if 'Package' in d: pk[d['Package']]=d
k=pk['linux-image-amd64']['Depends'].split()[0]
for n in [k]+'shim-signed shim-helpers-amd64-signed grub-efi-amd64-signed grub-pc-bin grub-efi-ia32-bin firmware-iwlwifi firmware-realtek firmware-atheros firmware-mediatek firmware-brcm80211 wl-clipboard console-setup-linux'.split():
    f=n+'.deb'; subprocess.check_call(['curl','-sS','-o',f,'https://deb.debian.org/debian/'+pk[n]['Filename']])
    assert subprocess.check_output(['sha256sum',f]).split()[0].decode()==pk[n]['SHA256'],'damaged download: '+n
    subprocess.check_call(['dpkg-deb','-x',f,'x/'+n]); print(n,pk[n]['Version'])
P
python3 get.py
for p in busybox-static wpa_supplicant libnl3 libssl3 libcrypto3 musl dbus-libs pcsc-lite-libs wireless-regdb e2fsprogs e2fsprogs-libs libcom_err libblkid libuuid libeconf cryptsetup cryptsetup-libs device-mapper-libs json-c popt ntfs-3g-progs ntfs-3g-libs dosfstools alsa-utils alsa-lib; do
  v=$(awk -v p=$p 'BEGIN{RS="";FS="\n"}{n=0;for(i=1;i<=NF;i++){if($i=="P:"p)n=1;if($i~/^V:/)v=substr($i,3)}if(n){print v;exit}}' apk.txt); mkdir -p apk/$p; curl -sS $A/$p-$v.apk | tar xz -C apk/$p 2>/dev/null; echo "$p $v"; done
