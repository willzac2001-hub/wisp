"""Leaves out what a browser doesn't need, and adds graphics and sound drivers. Usage: trim.py <pack root> <kernel modules dir> <kernel version>"""
import sys,os,re,glob,shutil,subprocess
r,ms,kv=sys.argv[1:]; gone=0
def drop(*pats):
    global gone
    for p in pats:
        for f in glob.glob(f'{r}/{p}',recursive=True):
            if os.path.isdir(f) and not os.path.islink(f): gone+=sum(os.lstat(os.path.join(a,x)).st_size for a,_,b in os.walk(f) for x in b); shutil.rmtree(f)
            elif os.path.lexists(f): gone+=os.lstat(f).st_size; os.remove(f)
drop(*['usr/share/'+d for d in 'locale man info lintian menu zsh bash-completion sounds pkgconfig gnome-control-center wayland-sessions initramfs-tools bug doc-base applications/*foot* metainfo help gtk-doc polkit-1 xdg-desktop-portal util-linux pixmaps'.split()],
  'usr/include','usr/lib/systemd/system','usr/lib/systemd/user','usr/lib/udev/hwdb.d/20-*','usr/lib/udev/rules.d/*net*','usr/lib/udev/rules.d/*-bluetooth*','usr/lib/udev/rules.d/60-persistent-storage*','usr/lib/udev/rules.d/*alsa-restore*','usr/lib/udev/rules.d/*kernel-oops*','usr/lib/udev/rules.d/*systemd*','usr/lib/udev/rules.d/60-block*','usr/lib/udev/rules.d/6*btrfs*','usr/share/icons/hicolor/**/*foot*','etc/init.d','etc/cron*','usr/lib/x86_64-linux-gnu/perl*','usr/share/X11/locale/[b-z]*','usr/bin/su','etc/alternatives')
for d in glob.glob(f'{r}/usr/share/doc/*'):   # keep the licences
    for f in glob.glob(d+'/**',recursive=True):
        if os.path.isfile(f) and os.path.basename(f)!='copyright': os.remove(f)
for f in glob.glob(f'{r}/usr/lib/chromium/locales/*.pak'):
    if not re.search(r'/(en-GB|en-US|cy)\.pak',f): gone+=os.path.getsize(f); os.remove(f)
# drivers
alld={os.path.relpath(f,ms):f for f in glob.glob(ms+'/kernel/**/*.ko*',recursive=True)}; name={os.path.basename(p).split('.ko')[0].replace('-','_'):p for p in alld}
def info(f,k): return [x for x in subprocess.run(['modinfo','-F',k,f],capture_output=True,text=True).stdout.split('\n') if x]
want={p for p in alld if re.match(r'kernel/(drivers/gpu/drm/(amd|i915|xe|radeon|nouveau|virtio|qxl|vmwgfx|tiny/(bochs|cirrus|simpledrm)|ast|mgag200|gma500)/?|drivers/gpu/drm/(bochs|simpledrm)|sound/(pci/(hda|ac97)|pci/snd-(intel8x0|hda)|hda|soc/(amd|sof|intel|codecs/snd-soc-(hdac|dmic|rt(5|7)|max98|es83|nau8|cs(35|42)|da7219|sof))|usb/snd-usb-audio|drivers/snd-(pcsp)|x86)|drivers/soundwire|drivers/platform/x86/(amd|intel/(int0002|vbtn|hid)|wmi)|drivers/video/backlight|drivers/input/joystick/xpad|drivers/hid/hid-(playstation|sony|nintendo|steam|microsoft|logitech|logitech-hidpp|logitech-dj)\.)',p)}
st=list(want)
while st:
    for l in info(alld[st.pop()],'depends')+[]:
        for d in l.split(','):
            q=name.get(d.strip().replace('-','_'))
            if q and q not in want: want.add(q); st.append(q)
d0=f'{r}/usr/lib/modules/{kv}'
for p in want:
    d=f'{d0}/'+p.replace('.ko.xz','.ko'); os.makedirs(os.path.dirname(d),exist_ok=True); open(d,'wb').write(subprocess.check_output(['xz','-dc',alld[p]]) if p.endswith('.xz') else open(alld[p],'rb').read())
for f in ('modules.order','modules.builtin','modules.builtin.modinfo'): shutil.copy(f'{ms}/{f}',d0)
# firmware: only what those drivers ask for, plus the sound ones that are chosen by pattern
need=set()
for p in want: need|={x.strip() for x in info(alld[p],'firmware')}
fw=f'{r}/usr/lib/firmware'; keep=re.compile(r'(intel/(sof|avs|dsp)|amdgpu/|i915/|xe/|nvidia/(g[kmp]|tu10)|radeon/|cs35l|cirrus|ti/tas|amd/sof|rtl_bt/none)'); used=set()
for p in need:
    for x in glob.glob(f'{fw}/{p}'): used.add(os.path.realpath(x)); used.add(x)
kept=0
for a,_,b in os.walk(fw,topdown=False):
    for x in b:
        f=os.path.join(a,x); q=os.path.relpath(f,fw)
        if f in used or os.path.realpath(f) in used or q.startswith(('amdgpu/','i915/','intel/sof','amd/sof','intel/avs')): kept+=os.lstat(f).st_size
        else: gone+=os.lstat(f).st_size; os.remove(f)
    if not os.listdir(a): os.rmdir(a)
print('left out',gone>>20,'MB; drivers',len(want),'; firmware',kept>>20,'MB')
