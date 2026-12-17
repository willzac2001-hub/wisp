#!/bin/bash
# Builds the optional Python add-on: build/apps/python.sfs, added to the list in build/apps/apps.txt. It holds Debian's Python with
# Tk and pip, and a screen that isn't there (Xvfb), which Wisp shows in a window of its own. It needs nothing from the full browser.
# Run as root, after build-apps.sh if that's run at all. The part that installs packages and starts apps is src/system/pyapp.py.
set -e; cd "$(dirname "$0")"; REV=1 # raise this when the add-on changes but Python does not
S=src/python; O=build/apps; mkdir -p $O dl/python; R=$(mktemp -d build/pyroot.XXXXXX); chmod 755 $R; mkdir -p $R/usr/{bin,sbin,lib,lib64}; for d in bin sbin lib lib64; do ln -s usr/$d $R/$d; done
python3 src/full/parts.py dl/python $R $S/want $S/skip python3.13; V=$(cut -d- -f1 dl/python/python3.13.version)
L=$R/usr/lib/python3.13; W=$R/usr/lib/wisp; mkdir -p $R/{proc,sys,dev,run,tmp,home/wisp,media,pkgs,root,etc/fonts} $W/{pip,site}
(cd $W/pip && python3 -m zipfile -e $(ls $OLDPWD/$R/usr/share/python-wheels/pip-*.whl) .); mkdir -p $W/wheels; cp $R/usr/share/python-wheels/setuptools-*.whl $W/wheels/
cp $S/sitecustomize.py $W/site/
rm -rf $R/usr/share/python-wheels $L/EXTERNALLY-MANAGED $L/{test,idlelib,ensurepip,turtledemo,pydoc_data} $R/usr/share/{man,info,lintian,locale,bash-completion,applications,menu,bug,python3,perl5,gcc,pixmaps} $R/usr/lib/x86_64-linux-gnu/{perl*,gconv} $R/var $R/usr/share/fonts/truetype/liberation/LiberationSansNarrow*
find $R/usr/share/doc -type f ! -name copyright -delete; find $R/usr/share/doc -type l -delete; find $R -xtype l -path '*/share/*' -delete
for c in $($R/usr/bin/busybox --list); do [ -e $R/usr/bin/$c ] || [ -e $R/usr/sbin/$c ] || ln -s busybox $R/usr/bin/$c; done; ln -sfn python3.13 $R/usr/bin/python3; ln -sfn python3.13 $R/usr/bin/python
# Tk follows old Unix habits on Linux. Make Ctrl+A select everything, and pasting replace what's selected, as on Windows.
K=$R/usr/share/tcltk/tk8.6; sed -i 's/event add <<SelectAll>>\t\t<Control-Key-slash>$/event add <<SelectAll>>\t\t<Control-Key-slash> <Control-Key-a>/; s/event \$op <<LineStart>> <Control-Key-a> <Control-Lock-Key-A>/event $op <<LineStart>> <Control-Lock-Key-A>/' $K/tk.tcl; sed -i 's/\[tk windowingsystem\] ne "x11"/1/' $K/entry.tcl $K/spinbox.tcl $K/text.tcl; grep -q 'slash> <Control-Key-a>$' $K/tk.tcl
printf '#!/bin/sh\necho "Wisp installs packages for you: list them in requirements.txt beside your app, then press Run."\n' > $R/usr/bin/pip; chmod 755 $R/usr/bin/pip
printf 'root:x:0:0:root:/root:/bin/sh\nwisp:x:1000:1000:Wisp:/home/wisp:/bin/sh\n' > $R/etc/passwd; printf 'root:x:0:\ndialout:x:20:wisp\naudio:x:29:wisp\nvideo:x:44:wisp\nwisp:x:1000:\n' > $R/etc/group
for f in resolv.conf hosts localtime; do ln -sfn ../run/$f $R/etc/$f; done; echo wisp > $R/etc/hostname; printf 'passwd: files\ngroup: files\nhosts: files dns\n' > $R/etc/nsswitch.conf
mkdir -p $R/etc/ssl/certs; cat $R/usr/share/ca-certificates/mozilla/*.crt > $R/etc/ssl/certs/ca-certificates.crt
printf '<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "fonts.dtd">\n<fontconfig><dir>/usr/share/fonts</dir><dir>~/Documents/Fonts</dir><cachedir>/tmp/fonts</cachedir>\n<alias><family>sans-serif</family><prefer><family>DejaVu Sans</family></prefer></alias><alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias><alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>\n' > $R/etc/fonts/fonts.conf
for p in "Segoe UI=DejaVu Sans" "Arial=Liberation Sans" "Helvetica=Liberation Sans" "Calibri=Liberation Sans" "Verdana=DejaVu Sans" "Tahoma=DejaVu Sans" "Times New Roman=Liberation Serif" "Courier New=Liberation Mono" "Consolas=DejaVu Sans Mono"; do printf '<alias binding="same"><family>%s</family><prefer><family>%s</family></prefer></alias>\n' "${p%=*}" "${p#*=}"; done >> $R/etc/fonts/fonts.conf; echo '</fontconfig>' >> $R/etc/fonts/fonts.conf
chroot $R /sbin/ldconfig; chroot $R /usr/bin/python3 -c 'import tkinter, ssl, sqlite3, ctypes, lzma, bz2, zlib, hashlib, readline, curses, venv, sys; sys.path.insert(0, "/usr/lib/wisp/pip"); import pip; print("Python", sys.version.split()[0], "pip", pip.__version__)'
M=$(chroot $R /bin/sh -c 'for f in /usr/bin/Xvfb /usr/bin/xkbcomp /usr/lib/python3.13/lib-dynload/*.so; do /lib64/ld-linux-x86-64.so.2 --list $f; done' | grep 'not found' || true); [ -z "$M" ] || { echo "Missing from the add-on: $M"; exit 1; }
chroot $R /usr/bin/python3 -m compileall -q /usr/lib/python3.13 /usr/lib/wisp/pip || true
rm -f $O/python.sfs; mksquashfs $R $O/python.sfs -noappend -all-root -comp zstd -Xcompression-level ${LEVEL:-19} -b 256K -quiet -no-progress
[ -f $O/apps.txt ] || echo "wisp-apps 1" > $O/apps.txt; sed -i '/^app python /d' $O/apps.txt; echo "app python $V-$REV $(stat -c%s $O/python.sfs) $(sha256sum $O/python.sfs | cut -d' ' -f1) Python" >> $O/apps.txt
echo $R > $O/python.root; du -sh $R; cat $O/apps.txt
