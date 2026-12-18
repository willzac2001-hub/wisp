"""Lists an Alpine package and everything it needs, with which repository each is in. Usage: apkdeps.py NAME... (run in dl/)"""
import sys
def load(f,repo):
    pk={}
    for b in open(f).read().split('\n\n'):
        d={};prov=[]
        for l in b.split('\n'):
            if len(l)>2 and l[1]==':':
                k,v=l[0],l[2:]
                if k=='p': prov=v.split()
                else: d[k]=v
        if 'P' in d: d['prov']=prov; d['repo']=repo; pk[d['P']]=d
    return pk
pk=load('apk.txt','main'); pk.update({k:v for k,v in load('apk-community.txt','community').items() if k not in pk})
by={}
for n,d in pk.items():
    by[n]=n
    for p in d['prov']: by.setdefault(p.split('=')[0],n)
want=sys.argv[1:]; got=[]; skip={'musl','busybox','busybox-binsh','dbus-openrc','bluez-openrc'}
st=list(want)
while st:
    n=st.pop()
    if n in got or n in skip: continue
    got.append(n)
    for dep in pk[n].get('D','').split():
        if dep.startswith('!') or dep=='/bin/sh': continue
        q=by.get(dep.split('=')[0].split('>')[0].split('<')[0])
        if q and q not in got and q not in skip: st.append(q)
tot=0
for n in got: print(pk[n]["repo"],n,pk[n]["V"],pk[n]["I"])

