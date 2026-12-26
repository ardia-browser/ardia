import base64, ctypes, json, os, re, socket, struct, subprocess, sys, tempfile, threading, time, traceback, urllib.request
from ctypes import wintypes as W
RUN, APP, OUT = sys.argv[1:4]
SIDE, KIND, SCALE = RUN.split('-')
B = 'http://127.0.0.1:18693/'
U = B + RUN + '/'
u32 = ctypes.WinDLL('user32', use_last_error=True)
u32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
u32.SetWindowPos.argtypes = [W.HWND, W.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, W.UINT]
u32.GetForegroundWindow.restype = W.HWND
PROC = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
bad = 0

def windows(pid):
    out = []
    def each(h, _):
        o = W.DWORD(); u32.GetWindowThreadProcessId(W.HWND(h), ctypes.byref(o))
        r = W.RECT(); u32.GetWindowRect(W.HWND(h), ctypes.byref(r))
        if o.value == pid and u32.IsWindowVisible(W.HWND(h)):
            out.append((h, r.right - r.left, r.bottom - r.top, r.left, r.top))
        return True
    u32.EnumWindows(PROC(each), 0)
    return sorted(out, key=lambda w: -w[1] * w[2])

def size(h, w, t, x=20, y=20):
    u32.SetWindowPos(h, None, x, y, w, t, 0x0004 | 0x0010)

port = socket.socket(); port.bind(('127.0.0.1', 0)); PORT = port.getsockname()[1]; port.close()
D = os.path.join(tempfile.gettempdir(), 'ardia-film-' + os.urandom(16).hex()); os.mkdir(D)
settings = dict(defaultProfileId='default', onboardingCompleted=True, cliControl=True, restoreSession=True, warnBeforeQuitting=False, warnBeforeClosingWindow=False, warnBeforeClosingLastTab=False, sleepUnusedTabsAfter='never')
json.dump(dict(version=2, profileOrder=['default'], windowOrder=['film-w1'], focusedWindowId='film-w1',
    profiles=dict(default=dict(id='default', name='Personal', color='#E8833A', icon=None, createdAt=1)),
    windows=[dict(id='film-w1', profileId='default', incognito=False, sidebarOpen=True, frame=[20, 20, 1500, 900], createdAt=1, tabIds=[], activeTabIds={})],
    tabs=[], groups=[], splits=[], closedTabs=[], closedWindows=[], closedGroups=[], cleanedTabs=[], settings=settings), open(os.path.join(D, 'session.json'), 'w'))
env = dict(os.environ, ARDIA_DATA_DIR=D, ARDIA_REMOTE_DEBUGGING_PORT=str(PORT), RUST_LOG='info,ardia_app=debug,ardia_engine=debug', RUST_BACKTRACE='1')
app = subprocess.Popen([os.path.join(APP, 'Ardia.exe'), '--no-onboarding'], cwd=APP, env=env, stdin=subprocess.DEVNULL, stdout=open(os.path.join(OUT, RUN + '-stdout.log'), 'w'), stderr=open(os.path.join(OUT, RUN + '-stderr.log'), 'w'))
rec = None
trace = open(os.path.join(OUT, RUN + '-calls.log'), 'w', buffering=1)

def stop_all(why, code):
    print('cases off:', bad, '|', why, flush=True); trace.close()
    for q in (rec, app):
        if q and q.poll() is None: subprocess.run(['taskkill', '/F', '/T', '/PID', str(q.pid)], capture_output=True)
    os._exit(code)

def crashed(kind, value, tb):
    traceback.print_exception(kind, value, tb); stop_all('the driver crashed', 4)

sys.excepthook = crashed
dog = threading.Timer(1100, stop_all, ('stopped by the 1100 s limit', 3)); dog.daemon = True; dog.start()
pipe = None

def connect(tries=300):
    global pipe, rest
    rest = b''
    for _ in range(tries):
        if app.poll() is not None: sys.exit(f'Ardia ended {app.returncode:#x}')
        try:
            slots = [s.strip().lower() for s in open(os.path.join(D, 'ardia.pipes')) if len(s.strip()) == 32]
            for name in [n for n in os.listdir('\\\\.\\pipe\\') if n.lower().startswith('ardia-control-') and n.lower()[-32:] in slots]:
                try: pipe = open('\\\\.\\pipe\\' + name, 'r+b', buffering=0); break
                except OSError: pipe = None
            if pipe: ask('hello', dict(protocol=4)); return
        except OSError: pipe = None
        time.sleep(.2)
    sys.exit('no control pipe')

n = 0; rest = b''

def ask(method, p):
    global n, rest
    n += 1; trace.write(f'{time.time():.2f} {method} {str(p)[:150]}\n'); pipe.write(json.dumps(dict(id=n, method=method, params=p)).encode() + b'\n')
    while True:
        while b'\n' not in rest:
            got = pipe.read(65536)
            if not got: raise OSError('the control pipe closed')
            rest += got
        line, rest = rest.split(b'\n', 1); a = json.loads(line)
        if a.get('id') == n: return a.get('result') if not a.get('error') else {'err': a['error']}
        print('  other line', str(a)[:200], flush=True)

READS = ('status', 'tabs.list')

def c(method, /, **p):
    try: return ask(method, p)
    except OSError as x:
        print('  reconnecting before', method, repr(x)[:80], flush=True); connect(50)
        return ask(method, p) if method in READS or 'Invalid argument' in repr(x) else sys.exit('lost the answer to ' + method)

connect()

def tabs():
    d = c('tabs.list'); return d.get('tabs', d) if isinstance(d, dict) else d

def ev(url, expr):
    t = next(t for t in tabs() if t['url'] == url)
    s = c('devtools.attach', tab=t['id'])
    if 'session' in s:
        r = c('devtools.send', session=s['session'], method='Runtime.evaluate', params=dict(expression=expr, returnByValue=True)); c('devtools.detach', session=s['session'])
        if 'err' in r: raise RuntimeError(str(r)[:200])
        return r['result']['result'].get('value')
    if 'attach' not in told: told.add('attach'); print('  no attach:', str(s)[:200], flush=True)
    return by_port(url, expr)

told = set()

def by_port(url, expr):
    global PORT
    heard = re.findall(r'DevTools listening on ws://127\.0\.0\.1:(\d+)', open(os.path.join(OUT, RUN + '-stderr.log'), errors='replace').read())
    if heard: PORT = int(heard[-1])
    t = next(t for t in json.load(urllib.request.urlopen(f'http://127.0.0.1:{PORT}/json/list', timeout=5)) if t['url'] == url and t['type'] == 'page')
    s = socket.create_connection(('127.0.0.1', PORT), 5); s.settimeout(10)
    s.sendall(f"GET /devtools/page/{t['id']} HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {base64.b64encode(os.urandom(16)).decode()}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode())
    b = b''
    while b'\r\n\r\n' not in b: b += s.recv(4096)
    b = b.split(b'\r\n\r\n', 1)[1]
    m = json.dumps(dict(id=1, method='Runtime.evaluate', params=dict(expression=expr, returnByValue=True))).encode(); k = os.urandom(4)
    s.sendall(b'\x81' + (bytes([0x80 | len(m)]) if len(m) < 126 else b'\xfe' + struct.pack('>H', len(m))) + k + bytes(x ^ k[i % 4] for i, x in enumerate(m)))
    def take(q):
        nonlocal b
        while len(b) < q: b += s.recv(65536)
        r, b = b[:q], b[q:]; return r
    while True:
        h = take(2); l = h[1] & 127; l = struct.unpack('>H', take(2))[0] if l == 126 else struct.unpack('>Q', take(8))[0] if l == 127 else l
        a = json.loads(take(l))
        if a.get('id') == 1: s.close(); return a['result']['result'].get('value')

def of(url):
    for _ in range(3):
        try: return ev(url, 'innerWidth+"x"+innerHeight+"@"+devicePixelRatio+" "+document.visibilityState')
        except Exception as x: last = repr(x)[:90]; time.sleep(.4)
    q = json.load(urllib.request.urlopen(B + 'state', timeout=5)).get('/' + url.split('/', 3)[3])
    if 'read' not in told: told.add('read'); print('  pages read through their own report:', last, flush=True)
    return f"{q['s']} {q['v']}" if q else '? ' + last

def rows(w): return [(t['id'], t['active'], of(t['url']), t['url'].split('/')[-1]) for t in tabs() if t['url'].startswith(U) and t['window'] == w]

def say(ok, *a):
    global bad; bad += not ok; print('ok  ' if ok else 'DIFF', *a, flush=True)

def check(name, w, want=None, skip=()):
    time.sleep(1.2); end = time.time() + 3
    while True:
        r = [x for x in rows(w) if x[3] not in skip]; act = want or next((x[2].split()[0] for x in r if x[1]), None)
        off = [(x[3], x[2]) for x in r if not x[1] and x[2].split()[0] != act]
        if (act and not off) or time.time() > end: break
        time.sleep(.3)
    say(bool(re.fullmatch(r'\d+x\d+@[\d.]+', act or '')) and any(not x[1] for x in r) and not off, name, '| page', act, '| hidden', len([x for x in r if not x[1]]), '| off', off, '' if re.match(r'\d', act or '') else r[:2])

def new(w, p, bg=True, base=U):
    r = c('new_tab', url=base + p, window=w, background=bg); return r.get('tab') or r

for _ in range(160):
    s = c('status')
    if s.get('started') and s.get('windows', 0) >= 1: break
    time.sleep(.25)
time.sleep(2); w = tabs()[0]['window'] if tabs() else 'film-w1'
H = windows(app.pid)[0][0]; size(H, 1600, 1000, 0, 0); u32.SetForegroundWindow(H); time.sleep(1.5)
print('window', windows(app.pid)[0][1:], 'screen', u32.GetSystemMetrics(0), u32.GetSystemMetrics(1), 'dpi', u32.GetDpiForWindow(H), flush=True)
say(u32.GetDpiForWindow(H) == round(int(SCALE) * .96), 'the window is really at', SCALE, '%')
EXTRA = __file__.replace('drive.py', KIND + '.py')
if os.path.exists(EXTRA): exec(open(EXTRA).read()); stop_all('all steps ran', 0)


if KIND == 'film':
    new(w, 'start', False, B); time.sleep(1.5); side = SIDE
    rec = subprocess.Popen(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-f', 'gdigrab', '-framerate', '30', '-offset_x', '0', '-offset_y', '0', '-video_size', '1600x1000', '-i', 'desktop', '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '20', '-pix_fmt', 'yuv420p', os.path.join(OUT, f'windows-{side}.mp4')], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=open(os.path.join(OUT, RUN + '-ffmpeg.log'), 'w'))
    time.sleep(1); d = new(w, 'reopen', True, B); time.sleep(2); size(H, 1150, 760, 0, 0); time.sleep(2)
    marked = ev(B + 'reopen', 'mark()'); c('activate_tab', tab=d); time.sleep(2.5)
    print('film: marked', marked, '->', ev(B + 'reopen', 'document.body.innerText.replace(/\\s+/g," ")'), flush=True)
    subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', '-f', 'gdigrab', '-video_size', '1600x1000', '-i', 'desktop', '-frames:v', '1', os.path.join(OUT, f'windows-{side}.png')], stdin=subprocess.DEVNULL, capture_output=True)
    rec.communicate(b'q', timeout=20)

size(H, 1500, 900); time.sleep(1)
new(w, 'solo', False); time.sleep(1.5); new(w, 'quick')
for q in ((1000, 700), (1300, 850), (1100, 760)): time.sleep(.7); size(H, *q)
time.sleep(1.2); st = json.load(urllib.request.urlopen(B + 'state', timeout=5)); q, v = st.get(f'/{RUN}/quick'), st.get(f'/{RUN}/solo')
say(bool(q and v) and q['s'] == v['s'] and q['v'] == 'hidden', 'three resizes in a row, each page reports itself, no DevTools: hidden', q and (q['s'], q['v'], 'resizes ' + q['n']), '| shown', v and (v['s'], v['v']))
size(H, 1500, 900); time.sleep(1)
a = new(w, 'active', False); new(w, 'app'); new(w, 'app2'); check('opened in the background', w)
size(H, 1000, 700); check('window smaller', w)
size(H, 1300, 850); check('window larger again', w)
c('windows.setLayout', window=w, tabsShown=False); check('sidebar hidden', w)
c('windows.setLayout', window=w, tabsShown=True); c('settings.set', values={'sidebarWidth': 260}); check('sidebar wider', w)
c('settings.set', values={'pageFrame': 0}); check('no page frame', w)
c('windows.setLayout', window=w, layout='top'); check('tabs on top', w); c('windows.setLayout', window=w, layout='sidebar')
c('settings.set', values={'pageFrame': 9, 'sidebarWidth': 190}); check('back to the first layout', w)
u32.ShowWindow(W.HWND(H), 3); time.sleep(.5); print('zoomed', bool(u32.IsZoomed(W.HWND(H))), next(x[1:] for x in windows(app.pid) if x[0] == H), flush=True); check('maximized', w)
u32.ShowWindow(W.HWND(H), 9); time.sleep(.5); size(H, 1400, 880); check('restored', w)

note = subprocess.Popen(['notepad.exe']); time.sleep(2.5)
nh = windows(note.pid); nh and u32.SetForegroundWindow(nh[0][0]); time.sleep(.5)
front = u32.GetForegroundWindow(); shown = len(windows(app.pid))
size(H, 1250, 820); new(w, 'behind'); check('resized and opened behind another app', w)
say(u32.GetForegroundWindow() == front and front != H and len(windows(app.pid)) == shown, 'the other app keeps the focus and no page window shows up:', 'same front' if u32.GetForegroundWindow() == front else 'front moved', '| visible Ardia windows', shown, len(windows(app.pid)))
note.kill(); u32.SetForegroundWindow(H); time.sleep(.5)

try:
    j = new(w, 'jump'); time.sleep(2); ev(U + 'jump', 'arm()'); time.sleep(.3); want = next(x[2].split()[0] for x in rows(w) if x[1])
    c('activate_tab', tab=j); time.sleep(1.6)
    L = json.loads(ev(U + 'jump', 'dump()')); seen = list(dict.fromkeys(e[2].split(' ')[0] for e in L['L']))
    say(seen == [want], 'opened later, size on every frame:', seen, '| page area', want, '| frames', L['frames'])
    c('activate_tab', tab=a); time.sleep(.8)
except Exception as x: say(False, 'opened later: not read', repr(x)[:150])
c('activate_tab', tab=a); time.sleep(.8)

full = next(x[2].split()[0] for x in rows(w) if x[1])
o = new(w, 'pane'); s = c('splits.create', tabs=[a, o]); time.sleep(1.5); check('split: the other tabs keep the whole area', w, full, ('active', 'pane'))
sp = s.get('split') or {}; sp = sp.get('id') if isinstance(sp, dict) else sp
c('splits.separate', split=sp or s.get('id')); c('activate_tab', tab=a); check('split ended', w)
have = {x[0] for x in windows(app.pid)}
w2 = c('windows.create', url=U + 'second'); w2 = w2.get('window', w2); w2 = w2.get('id') if isinstance(w2, dict) else w2; time.sleep(2.5)
h2 = next(x[0] for x in windows(app.pid) if x[0] not in have); size(h2, 900, 640, 300, 200)
new(w2, 'in-second'); check('second window, another size', w2)
m = next(x[0] for x in rows(w) if x[3] == 'app'); r = c('apply', ops=[dict(op='tab.move', tabs=[m], window=w2)])
check('a background tab moved into it', w2); say(any(x[3] == 'app' for x in rows(w2)), 'it is in the second window'); check('the first window is untouched', w)
say(app.poll() is None, 'Ardia is still running'); stop_all('all steps ran', 0)
