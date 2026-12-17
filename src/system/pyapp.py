"""Runs inside the Python add-on, for Wisp. It works out which packages an app needs, fetches them once, and starts the app.
  plan APP   says what's needed, one thing a line     get APP   fetches and installs it     run APP [ARGS]   starts it
APP is the app's main file. Every package that's fetched is kept in /pkgs/store, so it's never downloaded twice and works offline."""
import sys, os, re, ast, json, hashlib, shutil, subprocess, time
PK = os.environ.get('WISP_PKGS', '/pkgs'); STORE = PK + '/store'; LIB = '/usr/lib/wisp'; PIP = [sys.executable, '-I', '-c', f'import sys; sys.path.insert(0, "{LIB}/pip"); sys.argv[0] = "pip"; from pip._internal.cli.main import main; sys.exit(main())']
# Names that differ between "import this" and "install that".
OTHER = {'cv2': 'opencv-python', 'PIL': 'pillow', 'serial': 'pyserial', 'usb': 'pyusb', 'sklearn': 'scikit-learn', 'skimage': 'scikit-image', 'yaml': 'pyyaml', 'bs4': 'beautifulsoup4', 'docx': 'python-docx', 'pptx': 'python-pptx', 'fitz': 'pymupdf', 'dateutil': 'python-dateutil', 'dotenv': 'python-dotenv', 'Crypto': 'pycryptodome', 'OpenGL': 'PyOpenGL', 'zmq': 'pyzmq', 'jwt': 'pyjwt', 'git': 'gitpython', 'magic': 'python-magic', 'mpl_toolkits': 'matplotlib', 'pylab': 'matplotlib', 'attr': 'attrs', 'pkg_resources': 'setuptools', 'googleapiclient': 'google-api-python-client', 'telegram': 'python-telegram-bot', 'discord': 'discord.py', 'socks': 'pysocks', 'websocket': 'websocket-client', 'can': 'python-can', 'smbus': 'smbus2', 'hid': 'hidapi', 'webview': 'pywebview', 'OpenSSL': 'pyopenssl', 'sounddevice': 'sounddevice', 'gi': None, 'wx': 'wxPython', 'ruamel': 'ruamel.yaml', 'screeninfo': 'screeninfo', 'ttkthemes': 'ttkthemes', 'vlc': 'python-vlc', 'slugify': 'python-slugify', 'markdown': 'markdown', 'pyvisa_py': 'pyvisa-py', 'nidaqmx': 'nidaqmx'}
WINDOWS = {'win32api', 'win32con', 'win32gui', 'win32com', 'win32file', 'win32event', 'pythoncom', 'pywintypes', 'winreg', 'msvcrt', 'winsound', '_winapi', 'pygrabber', 'comtypes', 'clr', 'wmi'}
WINDOWED = {'tkinter', 'customtkinter', 'ttkbootstrap', 'turtle', 'PyQt5', 'PyQt6', 'PySide2', 'PySide6', 'pygame', 'pyglet', 'arcade', 'matplotlib', 'wx', 'kivy', 'cv2', 'dearpygui', 'FreeSimpleGUI', 'PySimpleGUI', 'pyqtgraph', 'vispy', 'seaborn', 'guizero', 'ursina', 'webview', 'PIL'}
def out(*a): print(*a, flush=True)
def stop(t): out('error', t); sys.exit(1)

# ------------------------------------------------------------ what does it need?
def imports(main):
    """The modules an app's main file uses, following its own files. Ones it can do without (inside a try) are left out."""
    top = os.path.dirname(main); names, optional, seen, todo = set(), set(), set(), [main]
    def local(n):
        for p in (f'{top}/{n}.py', f'{top}/{n}/__init__.py'):
            if os.path.isfile(p): return p
        return f'{top}/{n}' if os.path.isdir(f'{top}/{n}') else None
    while todo and len(seen) < 400:
        f = todo.pop()
        if f in seen: continue
        seen.add(f)
        if os.path.isdir(f): todo += [os.path.join(f, x) for x in os.listdir(f) if x.endswith('.py')]; continue
        if f.endswith('__init__.py'): todo += [os.path.join(os.path.dirname(f), x) for x in os.listdir(os.path.dirname(f)) if x.endswith('.py')]
        try: tree = ast.parse(open(f, 'rb').read())
        except SyntaxError as e:
            if f == main: out('syntax', e.lineno or 1, e.msg)
            continue
        except (OSError, ValueError): continue
        def walk(n, soft):
            for c in ast.iter_child_nodes(n):
                s = soft or isinstance(n, ast.Try) and c in n.body and any(h.type is None or any(x in ast.dump(h.type) for x in ("'ImportError'", "'ModuleNotFoundError'", "'Exception'")) for h in n.handlers)
                m = [a.name for a in c.names] if isinstance(c, ast.Import) else [c.module] if isinstance(c, ast.ImportFrom) and c.module and not c.level else []
                for x in m:
                    x = x.split('.')[0]; p = local(x)
                    if p: todo.append(p)
                    else: (optional if s else names).add(x)
                walk(c, s)
        walk(tree, False)
    return names, optional - names
def wants(main):
    """The app's list of packages: from its own list if it has one, otherwise worked out from its code. Also whether it opens windows."""
    d = os.path.dirname(main); names, maybe = imports(main); std = sys.stdlib_module_names; own = None
    for f in ['requirements.txt'] + sorted(x for x in os.listdir(d) if re.fullmatch(r'(requirements?|install|packages|modules)[\w.-]*\.txt', x, re.I)):
        if os.path.isfile(f'{d}/{f}'): own = f; break
    need = []
    if own:
        raw = open(f'{d}/{own}', 'rb').read(); t = raw.decode('utf-16') if raw[:2] in (b'\xff\xfe', b'\xfe\xff') else raw.decode('utf-8-sig', 'replace')
        for l in t.splitlines():
            l = re.sub(r'(^|\s)#.*', '', l).strip(); l = re.sub(r'^(python3? -m |py -m )?pip3? install\s+', '', l)
            if not l or l[0] == '-': continue
            m = re.match(r'[A-Za-z0-9._-]+', l)
            if not m: continue
            for p in ([l] if re.search(r'[<>=~!@;\[]|://', l) else l.split()):
                n = re.match(r'[A-Za-z0-9._-]+', p)
                if n and n[0] not in std and n[0].lower() not in ('tk', 'tkinter', 'python', 'pip') and p[0] != '-': need.append(OTHER.get(p) or p)   # "cv2" means opencv-python
    elif os.path.isfile(f'{d}/pyproject.toml'):
        import tomllib
        try: need = tomllib.load(open(f'{d}/pyproject.toml', 'rb')).get('project', {}).get('dependencies', [])
        except tomllib.TOMLDecodeError: pass
    if not own and not need: need = [OTHER.get(n, n) for n in sorted(names) if n not in std and n not in WINDOWS and OTHER.get(n, n)]
    base = {re.match(r'[A-Za-z0-9._-]+', p)[0].lower() for p in need}; gui = bool((names | maybe) & WINDOWED) or any({'pyqt5', 'pyqt6', 'pyside6', 'pygame'} & {b} for b in base)
    # OpenCV's ordinary package can open windows, but it clashes with PyQt's own copy of the same parts.
    if base & {'pyqt5', 'pyqt6', 'pyside2', 'pyside6'}: need = [re.sub(r'^opencv-(contrib-)?python(?!-headless)', lambda m: m[0] + '-headless', p, flags=re.I) for p in need]
    return sorted(set(need), key=str.lower), own, gui, sorted((names & WINDOWS) | {b for b in base if b in ('pywin32', 'comtypes', 'pygrabber', 'wmi', 'pythonnet')})
def place(need): return f'{PK}/env/' + hashlib.sha256('\n'.join(n.lower().replace(' ', '') for n in need).encode()).hexdigest()[:16]

# ------------------------------------------------------------ fetching
def links(main):
    v = ['--find-links', STORE, '--find-links', LIB + '/wheels']; w = os.path.dirname(main) + '/wheels'
    return v + (['--find-links', w] if os.path.isdir(w) else [])
def pip(a, **k): return subprocess.run(PIP + a, capture_output=True, text=True, env={**os.environ, 'PIP_DISABLE_PIP_VERSION_CHECK': '1', 'PIP_NO_INPUT': '1', 'PIP_CACHE_DIR': '/tmp/pip', 'PIP_CONFIG_FILE': '/dev/null', 'TMPDIR': PK + '/tmp', **k}, stdin=subprocess.DEVNULL)
def why(t):
    """The useful part of what pip said, in plain words."""
    m = re.search(r'No matching distribution found for (\S+)', t); n = m[1].rstrip('.') if m else ''
    if re.search(r'Temporary failure|Name or service|Network is unreachable|Failed to establish|timed out|Connection (reset|refused|aborted)|No route', t): return 'offline'
    if 'No space left' in t or 'Disk quota' in t: return "there isn't enough room in storage"
    if n: return f"there's no package called “{n}” that works on Wisp"
    if re.search(r'conflicting dependencies|ResolutionImpossible', t): return "its packages don't agree on which versions to use. Loosen the version numbers in requirements.txt"
    if re.search(r'(gcc|cc|cl\.exe|cmake|Rust|cargo|compiler)\b.*(not found|failed|required|No such)|Microsoft Visual', t, re.I): m = re.search(r'Failed (?:to build|building wheel for) (\S+)', t); return f"{'“' + m[1] + '”' if m else 'one of its packages'} has to be compiled, and there's no ready-made version of it for Wisp"
    e = [l for l in t.splitlines() if l.startswith('ERROR')]; return (e[-1][7:] if e else (t.strip().splitlines() or ['pip stopped'])[-1])[:220]
def online():
    import socket
    if os.environ.get('HTTPS_PROXY'): return True
    try: socket.create_connection(('pypi.org', 443), 6).close(); return True
    except OSError: return False
def opener():
    import urllib.request; return urllib.request
def size_of(u):
    r = opener(); 
    try: return int(r.urlopen(r.Request(u, method='HEAD'), timeout=15).headers.get('Content-Length') or 0)
    except Exception: return 0
def resolve(main, need):
    """What pip would fetch from the internet: (name, version, address, checksum)."""
    r = pip(['install', '--dry-run', '--ignore-installed', '--quiet', '--prefer-binary', '--timeout', '15', '--retries', '3', '--report', '/tmp/report.json', *links(main), *need])
    if r.returncode: raise RuntimeError(why(r.stderr + r.stdout))
    v = []
    for i in json.load(open('/tmp/report.json'))['install']:
        u = i['download_info']['url']; h = i['download_info'].get('archive_info', {}).get('hashes', {}).get('sha256', '')
        if not u.startswith('file:'): v.append((i['metadata']['name'], i['metadata']['version'], u, h))
    return v
def here(main, need):
    """Is everything already in the store?"""
    return pip(['install', '--dry-run', '--ignore-installed', '--quiet', '--no-index', *links(main), *need]).returncode == 0
def plan(main):
    need, own, gui, win = wants(main); out('window', int(gui))
    if win: out('windows', ' '.join(win))
    need = [n for n in need if re.match(r'[A-Za-z0-9._-]+', n)[0].lower() not in win]
    if own: out('list', own)
    if not need or os.path.exists(place(need) + '/.ready'): return out('ready')
    [os.makedirs(d, exist_ok=True) for d in (STORE, PK + '/tmp', PK + '/env')]
    if here(main, need): return out('local', ', '.join(need))
    if not online(): return out('offline', ', '.join(need))
    try: v = resolve(main, need)
    except RuntimeError as e: return out('offline' if str(e) == 'offline' else 'error', ', '.join(need) if str(e) == 'offline' else e)
    from concurrent.futures import ThreadPoolExecutor
    with ThreadPoolExecutor(8) as ex: z = list(ex.map(lambda x: size_of(x[2]), v))
    json.dump([(*x, s) for x, s in zip(v, z)], open(place(need) + '.plan', 'w')); out('need', sum(z), ', '.join(f'{x[0]} {x[1]}' for x in v))
def fetch(u, sha, size, on):
    """Download one file, carrying on from where it stopped if the connection drops."""
    r = opener(); n = r.unquote(u.split('#')[0].rsplit('/', 1)[1]) if hasattr(r, 'unquote') else u.split('#')[0].rsplit('/', 1)[1]; to = f'{STORE}/{n}'; part = to + '.part'; tries = 0
    if os.path.exists(to): on(size); return to
    while True:
        have = os.path.getsize(part) if os.path.exists(part) else 0
        try:
            if not (size and have >= size):
                q = r.Request(u, headers={'Range': f'bytes={have}-'} if have else {})
                with r.urlopen(q, timeout=30) as a, open(part, 'ab' if have and a.status == 206 else 'wb') as f:
                    have = f.tell()
                    while b := a.read(1 << 17): f.write(b); have += len(b); on(have)
            if size and have < size: raise OSError('it stopped early')
        except OSError as e:
            if getattr(e, 'errno', 0) == 28: raise RuntimeError("there isn't enough room in storage")
            tries += 1
            if tries > 6: raise RuntimeError('the download kept stopping. What arrived is kept, so trying again carries on from there')
            time.sleep(min(2 ** tries, 15)); continue
        if sha and hashlib.sha256(open(part, 'rb').read()).hexdigest() != sha:
            os.remove(part); tries += 3
            if tries > 6: raise RuntimeError(f'{n} arrived damaged')
            continue
        os.replace(part, to); return to
def get(main):
    need, _, _, win = wants(main); need = [n for n in need if re.match(r'[A-Za-z0-9._-]+', n)[0].lower() not in win]; env = place(need); new = env + '.new'
    for d in (STORE, PK + '/tmp', PK + '/env'): os.makedirs(d, exist_ok=True)
    try:
        if not here(main, need):
            out('say 0 Working out what to download…'); p = env + '.plan'   # already worked out when it asked, a moment ago
            if os.path.exists(p) and time.time() - os.path.getmtime(p) < 3600: v = [tuple(x) for x in json.load(open(p))]; z = [x[4] for x in v]; v = [x[:4] for x in v]; os.remove(p)
            else: v = resolve(main, need); z = [size_of(x[2]) for x in v]
            total = max(sum(z), 1); done = 0; last = [0]
            if shutil.disk_usage(PK).free < total * 5: raise RuntimeError(f"there isn't enough room in storage. It needs about {total * 5 // 1000000} MB")
            for (n, ver, u, h), s in zip(v, z):
                def on(k):
                    if time.time() - last[0] > .2: last[0] = time.time(); out(f'say {(done + k) / total * .7:.3f} Downloading {(done + k) / 1e6:.1f} of {total / 1e6:.1f} MB ({n})')
                f = fetch(u, h, s, on); done += s
                if not f.endswith('.whl'): # source code: turn it into a ready-made package, which works for ones written purely in Python
                    out(f'say {done / total * .7:.3f} Preparing {n}…'); r = pip(['wheel', '--no-deps', '--wheel-dir', STORE, '--find-links', LIB + '/wheels', f])
                    if r.returncode: os.remove(f); raise RuntimeError(why(r.stderr + r.stdout))
                    os.remove(f)
        out('say 0.75 Installing…'); shutil.rmtree(new, ignore_errors=True)
        r = pip(['install', '--no-index', '--quiet', '--ignore-installed', '--no-compile', '--target', new, *links(main), *need])
        if r.returncode: raise RuntimeError(why(r.stderr + r.stdout))
        open(new + '/.ready', 'w').write('\n'.join(need) + '\n'); shutil.rmtree(env, ignore_errors=True); os.replace(new, env); os.sync(); out('ready')
    except RuntimeError as e: shutil.rmtree(new, ignore_errors=True); out('offline' if str(e) == 'offline' else 'error', ', '.join(need) if str(e) == 'offline' else e)
    except OSError as e: shutil.rmtree(new, ignore_errors=True); out('error', "there isn't enough room in storage" if e.errno == 28 else e)
    finally: shutil.rmtree(PK + '/tmp', ignore_errors=True)
def pack(main):
    """Put an app's packages beside it, in a folder called wheels, so a copy of the app works on another Wisp with no internet."""
    need, *_ = wants(main); w = os.path.dirname(main) + '/wheels'
    if not need: return out('done 0')
    r = pip(['install', '--dry-run', '--ignore-installed', '--quiet', '--no-index', '--report', '/tmp/report.json', *links(main), *need])
    if r.returncode: return out('error', 'run the app once first, so its packages are here to copy')
    os.makedirs(w, exist_ok=True); n = 0
    for i in json.load(open('/tmp/report.json'))['install']:
        import urllib.parse; f = urllib.parse.unquote(i['download_info']['url'][7:])
        if os.path.dirname(f) != w: shutil.copyfile(f, w + '/' + os.path.basename(f)); n += 1
    out('done', n)
def add(main, name):
    """Add a package to the app's list, starting one from its code if it has none."""
    need, own, *_ = wants(main); n = OTHER.get(name) or name; f = os.path.dirname(main) + '/' + (own or 'requirements.txt')
    with open(f, 'a') as o: o.write(('\n' if own and not open(f).read().endswith('\n') else '') + '\n'.join([] if own else need) + ('\n' if need and not own else '') + n + '\n')
    out('done', n)
def tidy():
    """Delete installed packages nobody has used for a while, keeping the downloads. "all" deletes both."""
    if 'all' in sys.argv: [shutil.rmtree(f'{PK}/{d}', ignore_errors=True) for d in ('env', 'store', 'tmp', 'pyc')]
    out('done')
def run(main, args):
    need, _, gui, win = wants(main); need = [n for n in need if re.match(r'[A-Za-z0-9._-]+', n)[0].lower() not in win]; env = place(need); e = dict(os.environ); p = [LIB + '/site']
    if need and os.path.exists(env + '/.ready'): p.append(env); e['WISP_ENV'] = env; e['PATH'] = env + '/bin:' + e.get('PATH', '/usr/bin')
    e['PYTHONPATH'] = ':'.join(p); e['PYTHONPYCACHEPREFIX'] = '/tmp/pyc' if os.path.exists('/run/private') else PK + '/pyc'   # with encrypted files, traces of your code aren't left outside them
    e['PYTHONUNBUFFERED'] = '1'; e['PYTHONUNBUFFERED'] = '1'; e['PYTHONUTF8'] = '1'; e['OPENCV_LOG_LEVEL'] = 'ERROR'; e['MPLCONFIGDIR'] = '/tmp/mpl'
    if os.environ.get('DISPLAY') and any(re.match(r'(pyqt|pyside)', n, re.I) for n in need): e['MPLBACKEND'] = 'QtAgg'
    elif os.environ.get('DISPLAY'): e['MPLBACKEND'] = 'TkAgg'
    e['QT_QPA_PLATFORM'] = 'xcb'; e['SDL_VIDEODRIVER'] = 'x11'
    if not os.path.isdir('/dev/snd'): e['SDL_AUDIODRIVER'] = 'dummy'
    os.chdir(os.path.dirname(main)); os.execve(sys.executable, [sys.executable, main, *args], e)
if __name__ == '__main__':
    what = sys.argv[1]
    if what == 'tidy': tidy()
    else:
        main = os.path.abspath(sys.argv[2])
        if not os.path.isfile(main): stop("that file isn't there any more")
        try:
            if what == 'run': run(main, sys.argv[3:])
            elif what == 'add': add(main, sys.argv[3])
            else: {'plan': plan, 'get': get, 'pack': pack}[what](main)
        except OSError as e: stop(f"{e.strerror or e}{': ' + os.path.basename(str(e.filename)) if e.filename else ''}")
