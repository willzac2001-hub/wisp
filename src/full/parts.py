"""Downloads Debian's ready-made Chromium and everything it needs, and unpacks it. Usage: parts.py <download dir> <out dir> [<list of packages> <list to leave out> <package whose version to note>]"""
import re,sys,os,subprocess,hashlib
from concurrent.futures import ThreadPoolExecutor
dl,out=sys.argv[1:3]; other=sys.argv[3:]; os.makedirs(dl,exist_ok=True); os.makedirs(out,exist_ok=True)
M='https://deb.debian.org/debian'; S='https://security.debian.org/debian-security'
WANT='''chromium chromium-l10n chromium-sandbox sway seatd udev kmod alsa-utils libgl1-mesa-dri libegl1 libgles2 mesa-va-drivers libva2 libva-drm2 intel-media-va-driver i965-va-driver fonts-liberation fonts-noto-color-emoji fonts-noto-cjk
 libc-bin hostname dash coreutils util-linux tzdata ca-certificates bash sed grep procps grim wlsunset
 firmware-amd-graphics firmware-intel-graphics firmware-sof-signed firmware-intel-sound firmware-misc-nonfree firmware-nvidia-graphics'''.split()
WANT.remove('fonts-noto-cjk')   # 90 MB of Chinese, Japanese and Korean fonts: add it back if you need them
# Only used when installing a full Debian, or replaced by something of Wisp's own.
SKIP=set('systemd systemd-sysv libpam-systemd systemd-cryptsetup adduser passwd gawk mawk base-files base-passwd dconf-service dconf-gsettings-backend gsettings-desktop-schemas libpam-modules libpam-modules-bin libpam-runtime foot suckless-tools swaybg swayidle swaylock sway-backgrounds ncurses-term wmenu xwayland polkitd pkexec perl perl-base debconf login login.defs openssl init-system-helpers sensible-utils ucf'.split())
MAIN='chromium'
if other: WANT=open(other[0]).read().split(); SKIP=set(open(other[1]).read().split()); MAIN=other[2]   # for the Python add-on
def key(v):
    e,_,r=v.rpartition(':'); return [int(e or 0)]+[(int(x) if x.isdigit() else 0,'' if x.isdigit() else x) for x in re.findall(r'\d+|[^\d]+',r)]
pk={}
for b,s in ((M,'trixie'),(M,'trixie-updates'),(S,'trixie-security')):
    for c in ('main','non-free-firmware'):
        t=subprocess.check_output(f'curl -sfL --retry 3 -m 300 {b}/dists/{s}/{c}/binary-amd64/Packages.xz | xz -dc',shell=True,text=True)
        for p in t.split('\n\n'):
            d=dict(re.findall(r'^([\w-]+): (.*)$',p,re.M))
            if 'Package' in d and (d['Package'] not in pk or key(d['Version'])>key(pk[d['Package']]['Version'])): d['at']=b; pk[d['Package']]=d
prov={}
for n,f in pk.items():
    for p in re.split(r',\s*',f.get('Provides','')): prov.setdefault(p.split(' ')[0],n)
got=[]; st=list(WANT)
while st:
    n=st.pop(); n=n if n in pk else prov.get(n)
    if not n or n in got or n in SKIP: continue
    got.append(n)
    for k in ('Depends','Pre-Depends'):
        for d in re.split(r',\s*',pk[n].get(k,'')):
            a=[re.split(r'[ :(]',x.strip())[0] for x in d.split('|') if x.strip()]
            if a and not any(x in got for x in a): st.append(a[0])
def fetch(n):
    d=pk[n]; f=f"{dl}/{n}_{d['Version'].replace(':','%')}.deb"; ok=lambda: os.path.exists(f) and hashlib.sha256(open(f,'rb').read()).hexdigest()==d['SHA256']
    if not ok(): subprocess.check_call(['curl','-sfL','--retry','3','-o',f,d['at']+'/'+d['Filename']])
    assert ok(),'damaged download: '+n
    return f
with ThreadPoolExecutor(6) as ex: files=list(ex.map(fetch,got))
# Unpack. Links that start at / are rewritten to stay inside the pack, and anything pointing outside it is refused.
import tarfile
MERGED=('bin','sbin','lib','lib64')
def tidy(p):
    p=os.path.normpath('/'+p)[1:]; h=p.split('/',1)
    return 'usr/'+p if h[0] in MERGED else p
def unpack(f):
    p=subprocess.Popen(['dpkg-deb','--fsys-tarfile',f],stdout=subprocess.PIPE)
    with tarfile.open(fileobj=p.stdout,mode='r|') as t:
        for m in t:
            m.name=tidy(m.name)
            if m.name in ('','.','usr') or m.isdir() and os.path.isdir(f'{out}/{m.name}'): continue
            if m.issym():
                to=m.linkname if m.linkname.startswith('/') else os.path.join('/',os.path.dirname(m.name),m.linkname); to=tidy(to)
                m.linkname=os.path.relpath('/'+to,'/'+os.path.dirname(m.name))
            elif m.islnk(): m.linkname=tidy(m.linkname)
            elif not (m.isfile() or m.isdir()): continue
            where=os.path.realpath(f'{out}/{os.path.dirname(m.name)}'); assert (where+'/').startswith(os.path.realpath(out)+'/'),'unsafe path '+m.name
            m.uid=m.gid=0; m.uname=m.gname='root'
            t.extract(m,out,filter=lambda m,_: m)
    assert p.wait()==0,f
for f in files: unpack(f)
open(out+'/parts.txt','w').write(''.join(f"{n} {pk[n]['Version']}\n" for n in sorted(got)))
open(f'{dl}/{MAIN}.version','w').write(pk[MAIN]['Version']); print(len(got),'packages,',MAIN,pk[MAIN]['Version'])
