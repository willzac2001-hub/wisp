#!/bin/bash
# Builds Wisp's optional apps: build/apps/NAME.sfs and the list, apps.txt. Each is one file that borrows the full browser's
# screen, sound and graphics drivers. Run as root, after build-full.sh (its folder is used to leave out what's already there).
# Needs: apt install debootstrap debian-archive-keyring git squashfs-tools
set -e; cd "$(dirname "$0")"; R=$PWD/build/apps/shop; O=$PWD/build/apps; F=$PWD/$(cat build/full/root); mkdir -p $O dl/apps
in_shop() { chroot $R /usr/bin/env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin HOME=/root LANG=C.UTF-8 DEBIAN_FRONTEND=noninteractive http_proxy="$http_proxy" https_proxy="$https_proxy" "$@"; }
close() { umount -l $R/proc $R/dev 2>/dev/null || true; }; trap close EXIT
# A clean Debian 13 to build in, so the result matches the libraries in the pack.
if [ ! -f $R/ready ]; then
  close; rm -rf --one-file-system $R; debootstrap --force-check-gpg --keyring=$(ls /usr/share/keyrings/debian-archive-keyring.* | head -n1) --variant=minbase --include=ca-certificates trixie $R https://deb.debian.org/debian
  for s in trixie trixie-updates; do echo "deb https://deb.debian.org/debian $s main"; echo "deb-src https://deb.debian.org/debian $s main"; done > $R/etc/apt/sources.list
  echo "deb https://security.debian.org/debian-security trixie-security main" >> $R/etc/apt/sources.list; echo "deb-src https://security.debian.org/debian-security trixie-security main" >> $R/etc/apt/sources.list
  echo 'APT::Install-Recommends "false";' > $R/etc/apt/apt.conf.d/small; [ -n "$SSL_CERT_FILE" ] && cp "$SSL_CERT_FILE" $R/etc/ca.pem && echo 'Acquire::https::CAInfo "/etc/ca.pem";' >> $R/etc/apt/apt.conf.d/small
  cp /etc/resolv.conf $R/etc/; mount -t proc proc $R/proc; mount --bind /dev $R/dev; in_shop apt-get update -q; in_shop apt-get -y -q full-upgrade
  in_shop apt-get install -y -q build-essential pkgconf dpkg-dev nasm git $(cat src/apps/*/needs); touch $R/ready; close
fi
cp /etc/resolv.conf $R/etc/; mount -t proc proc $R/proc; mount --bind /dev $R/dev
# gather FILE...: copy the libraries these need into $T/lib, except those the full browser's pack has
gather() { in_shop env LD_LIBRARY_PATH="$LIBS" ldd "$@" | sed -n 's/.*=> \(\/[^ ]*\) .*/\1/p' | sort -u | while read -r l; do n=$(basename $l); [ -e $F/usr/lib/x86_64-linux-gnu/$n ] || [ -e $T/lib/$n ] || cp -L $R$l $T/lib/; done; }
{ echo "wisp-apps 1"; for d in src/apps/*/; do n=$(basename $d); . $d/about
  T=$O/$n.dir; rm -rf $T; mkdir -p $T/lib; S=$PWD/$d; . $d/build; cp $d/run $T/run; chmod 755 $T/run; echo "$VERSION" > $T/version
  rm -f $O/$n.sfs; mksquashfs $T $O/$n.sfs -noappend -all-root -comp zstd -Xcompression-level ${LEVEL:-19} -b 256K -quiet -no-progress >&2
  echo "app $n $VERSION $(stat -c%s $O/$n.sfs) $(sha256sum $O/$n.sfs | cut -d' ' -f1) $NAME"; done; } > $O/apps.txt
cat $O/apps.txt
