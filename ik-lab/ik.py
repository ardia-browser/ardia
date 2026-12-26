import http.server, json, os, pathlib, shutil, signal, subprocess, sys, threading, time
engine, tag, wl = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2], sys.argv[3] == 'wayland'
PORT = int(os.environ['LAB_PORT'])
only = sys.argv[4].split(',') if len(sys.argv) > 4 else None
out = pathlib.Path(os.environ['LAB_OUT']) / tag; shutil.rmtree(out, ignore_errors=True); out.mkdir(parents=True)
data = pathlib.Path(os.environ['LAB_TMP'], 'data'); shutil.rmtree(data, ignore_errors=True); data.mkdir(mode=0o700)
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        n = self.path.strip('/').split('?')[0] or 'home'
        if n == 'slow':
            self.send_response(200); self.send_header('content-type', 'application/octet-stream'); self.send_header('content-disposition', 'attachment; filename=slow.bin'); self.send_header('content-length', '90000000'); self.end_headers()
            try:
                while True: self.wfile.write(b'x' * 2000); self.wfile.flush(); time.sleep(.2)
            except OSError: return
        b = f'<!doctype html><meta charset=utf8><title>{n} page</title><body style="margin:0;font:22px sans-serif"><textarea id=t autofocus style="position:absolute;left:0;top:0;width:100vw;height:60vh;font:24px sans-serif">page text</textarea>'.encode()
        self.send_response(200 if 'favicon' not in n else 404); self.send_header('content-type', 'text/html'); self.send_header('content-length', str(len(b))); self.end_headers(); self.wfile.write(b)
srv = http.server.ThreadingHTTPServer(('127.0.0.1', PORT), H); threading.Thread(target=srv.serve_forever, daemon=True).start()
def run(*a, **k): return subprocess.run(a, capture_output=True, text=True, timeout=k.pop('timeout', 20), **k)
def call(m, *p):
    r = run('ardia', 'call', '--data-dir', str(data), m, *p); return r.stdout + r.stderr
kw = None
if os.environ.get('KWIN') == '1':
    sys.path.insert(0, str(pathlib.Path(__file__).parent)); import kw as fake; kw = fake.Fake()
def shot(n):
    if kw: return
    run('grim', str(out / f'{n}.png')) if wl else run('import', '-window', 'root', str(out / f'{n}.png'))
def k(chord, rest=.25):
    if kw: kw.chord(chord); time.sleep(rest); return
    if wl:
        *mods, key = chord.split('+'); a = []
        for m in mods: a += ['-M', m]
        a += ['-s', '60', '-k', key, '-s', '120']
        for m in reversed(mods): a += ['-m', m]
        run('wtype', *a)
    else: run('xdotool', 'key', '--clearmodifiers', chord)
    time.sleep(rest)
def taps(mod, key, times, gap, down=.05):
    if kw:
        held = mod.split('+') if mod else []
        for m in held: kw.key(m, 1)
        time.sleep(.05)
        for _ in range(times):
            kw.key(key, 1); down and time.sleep(down); kw.key(key, 0); gap and time.sleep(gap)
        time.sleep(.05)
        for m in held: kw.key(m, 0)
    elif wl and os.environ.get('VK') == '1': print(run('python3', str(pathlib.Path(__file__).parent / 'vk.py'), mod, key, str(down), str(times), str(gap)).stdout, end='')
    elif wl:
        a = []
        for m in (mod.split('+') if mod else []): a += ['-M', m]
        for _ in range(times): a += ['-k', key]
        run('wtype', *a)
    else:
        held = mod.split('+') if mod else []
        for m in held: run('xdotool', 'keydown', m)
        run('xdotool', 'key', '--delay', str(int((gap + down) * 1000)), *([key] * times))
        for m in held: run('xdotool', 'keyup', m)
def hold(mod, key, seconds):
    if kw: return kw.chord(f'{mod}+{key}' if mod else key, seconds)
    if wl and os.environ.get('VK') == '1':
        said = run('python3', str(pathlib.Path(__file__).parent / 'vk.py'), mod, key, str(seconds)); print(said.stdout + said.stderr, end='')
    elif wl: run('wtype', *sum((['-M', m] for m in mod.split('+') if m), []), '-s', '60', '-P', key, '-s', str(int(seconds * 1000)), '-p', key)
    else: run('xdotool', 'keydown', mod, 'keydown', key); time.sleep(seconds); run('xdotool', 'keyup', key, 'keyup', mod)
def t(s, rest=.5):
    if kw: kw.type(s); time.sleep(rest); return
    run('wtype', '-d', '30', s) if wl else run('xdotool', 'type', '--delay', '30', s)
    time.sleep(rest)
def setclip(s):
    subprocess.run(['wl-copy', '--type', 'text/plain;charset=utf-8'] if wl else ['xclip', '-selection', 'clipboard', '-i'], input=s, text=True, timeout=5, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); time.sleep(.25)
def getclip():
    try: r = run('wl-paste', '-n', timeout=4) if wl else run('xclip', '-selection', 'clipboard', '-o', timeout=4)
    except subprocess.TimeoutExpired: return '<timeout>'
    return r.stdout.strip('\n')
def click(x, y):
    if kw: kw.click(x, y); time.sleep(.5); return
    if wl: run('swaymsg', 'seat', 'seat0', 'cursor', 'set', str(x), str(y)); run('swaymsg', 'seat', 'seat0', 'cursor', 'press', 'button1'); run('swaymsg', 'seat', 'seat0', 'cursor', 'release', 'button1')
    else: run('xdotool', 'mousemove', str(x), str(y), 'click', '1')
    time.sleep(.5)
rows = []
def ok(name, got, want):
    rows.append(got == want); print(f'{"PASS" if got == want else "FAIL"} {tag} {name}: got [{got}] want [{want}]', flush=True)
def field(): setclip('MARK'); k('ctrl+a'); k('ctrl+c'); return getclip()
def clear(): k('ctrl+a'); k('BackSpace')
def chords(w, native=False):
    clear(); setclip('pasted'); k('shift+Insert', .6); shot(f'{w}-paste'); ok(f'{w} Shift+Insert', field(), 'pasted')
    clear(); t('zoom'); setclip('old'); k('ctrl+a'); k('ctrl+Insert'); ok(f'{w} Ctrl+Insert', getclip(), 'zoom')
    clear(); t('trim'); setclip('old'); k('ctrl+a'); k('shift+Delete', .5); cut = getclip(); shot(f'{w}-cut'); t('x'); ok(f'{w} Shift+Delete', f'{cut}|{field()}', 'trim|x')
    clear(); setclip('keypad'); k('shift+KP_Insert', .6); ok(f'{w} Shift+keypad Insert', field(), 'keypad')
    clear(); setclip('letters'); k('ctrl+v', .6); ok(f'{w} Ctrl+V', field(), 'letters')
    clear(); setclip('plain'); k('ctrl+shift+v', .6); ok(f'{w} Ctrl+Shift+V', field(), 'plain')
    clear(); t('cutme'); setclip('old'); k('ctrl+a'); k('ctrl+x', .4); ok(f'{w} Ctrl+X', getclip(), 'cutme')
    clear(); t('ab'); setclip('old'); k('Home'); k('Delete'); ok(f'{w} Delete', field(), 'b')
    clear(); t('one two'); k('Home'); k('ctrl+Delete'); ok(f'{w} Ctrl+Delete', field().strip(), 'two')
    clear(); setclip('kept'); k('ctrl+Insert'); k('shift+Delete'); ok(f'{w} empty field leaves the clipboard', getclip(), 'kept')
    clear()
env = dict(os.environ, ARDIA_DATA_DIR=str(data), RUST_LOG='info', **({'WAYLAND_DEBUG': '1'} if os.environ.get('WDBG') else {}))
args = [str(engine / 'chrome'), '--no-onboarding', '--no-sandbox', '--password-store=basic', '--disable-features=DisableLoadExtensionCommandLineSwitch'] + (['--ozone-platform=wayland', '--ardia-shared-wayland-display'] if wl else ['--ozone-platform=x11'])
if only and ('ntp' in only or only[0].startswith('fk-')): args.append('--load-extension=' + os.environ['LAB_EXT'])
app = subprocess.Popen(args, env=env, stdout=open(out / 'app.log', 'w'), stderr=subprocess.STDOUT, start_new_session=True)
try:
    end = time.time() + 30
    while time.time() < end and '"started":true' not in call('status').replace(' ', ''): time.sleep(.4)
    time.sleep(2)
    for n in (() if os.environ.get('PRIOR') == 'none' else ('zebra-one', 'zebra-two', 'home')): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/{n}'); time.sleep(1.5)
    shot('start')
    want = lambda n: only is None or n in only
    if want('omni'):
        click(900, 900); k('ctrl+l', .8); chords('omnibar'); k('Escape'); k('Escape')
    if want('hist'):
        for n in ('zebra-one', 'zebra-two'): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/closed-{n}'); time.sleep(1.5); k('ctrl+w', .8)
        click(900, 900); k('ctrl+l', .8); t(f'closed-zebra', 1.2); k('Down', .3); k('Down', .6); shot('hist-chosen'); setclip('old'); k('shift+Delete', 1.2); shot('hist-removed'); ok('suggestion Shift+Delete leaves the clipboard', getclip(), 'old'); k('Escape'); k('Escape')
        click(900, 900); k('ctrl+l', .8); t('zebra', 1); shot('hist-again'); k('ctrl+a'); setclip('old'); k('shift+Delete', .6); shot('hist-cut'); ok('typed text selected Shift+Delete', getclip().startswith('zebra'), True); k('Escape'); k('Escape')
    if want('find'):
        click(900, 900); k('ctrl+f', 1); chords('find bar'); k('Escape')
    if want('page'):
        click(900, 300)
        k('ctrl+a'); setclip('old'); k('ctrl+Insert', .5); ok('page Ctrl+Insert', getclip(), 'page text')
        setclip('via insert'); k('ctrl+a'); k('shift+Insert', .5); setclip('old'); k('ctrl+a'); k('shift+Delete', .5); ok('page Shift+Insert then Shift+Delete', getclip(), 'via insert')
    if want('settings'):
        k('ctrl+comma', 2.5); shot('settings'); print(call('status')[:0], end='')
        x, y = [int(v) for v in os.environ.get('SETTINGS_AT', '416,214').split(',')]
        click(x, y); chords('settings search'); shot('settings-end')
    if want('hold'):
        for n in ('alpha/', 'alpha/one'): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/{n}'); time.sleep(1.5); k('ctrl+w', .8)
        click(900, 900); k('ctrl+l', .8); t(f'127.0.0.1:{PORT}/alpha', 1); shot('hold-0'); k('ctrl+a'); k('BackSpace'); t(f'127.0.0.1:{PORT}/alpha/one', 1); k('End')
        for _ in range(3): k('shift+Left', .1)
        shot('hold-1'); hold('shift', 'Delete', 1.4); time.sleep(.6); shot('hold-3'); print(tag, 'after the hold', end=' '); ok('held Shift+Delete cuts once', getclip(), 'one'); print('hold clip', getclip(), 'field', field())
        k('Escape'); k('Escape'); click(900, 900); k('ctrl+l', .8); t(f'127.0.0.1:{PORT}/alpha', 1); shot('hold-4'); k('Escape'); k('Escape')
    if want('refuse'):
        gate = pathlib.Path(os.environ['LAB_GATE']); full = f'127.0.0.1:{PORT}/alpha/one'
        for n in ('alpha/', 'alpha/one'): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/{n}'); time.sleep(1.5); k('ctrl+w', .8)
        click(900, 900); k('ctrl+l', .8)
        def select():
            k('ctrl+a'); k('BackSpace'); t(full, 1); k('End')
            for _ in range(3): k('shift+Left', .1)
            setclip('old')
        def still(name):
            gate.unlink(missing_ok=True); k('ctrl+c', .4); ok(f'{name}, clipboard refused: still selected', getclip(), 'one'); ok(f'{name}, clipboard refused: text kept', field(), full)
        select(); gate.touch(); k('ctrl+x', .5); still('Ctrl+X')
        select(); gate.touch(); k('shift+Delete', .5); shot('refuse-press'); still('Shift+Delete')
        select(); gate.touch(); hold('shift', 'Delete', 1.4); time.sleep(.4); shot('refuse-hold'); still('Shift+Delete held')
        select(); gate.touch(); threading.Timer(.9, lambda: gate.unlink(missing_ok=True)).start(); hold('shift', 'Delete', 2.2); time.sleep(.5); cut = getclip(); shot('refuse-lifted'); ok('Shift+Delete held while the clipboard frees up: cuts once', f'{cut}|{field()}', f'one|127.0.0.1:{PORT}/alpha/')
        k('Escape'); k('Escape'); click(900, 900); k('ctrl+l', .8); t(f'127.0.0.1:{PORT}/alpha', 1.2); shot('refuse-history'); k('Escape'); k('Escape')
    def known(part):
        for _ in range(10):
            raw = call('history.search', '-p', f'query={part}', '--json')
            try: d = json.loads(raw)
            except ValueError: time.sleep(.3); continue
            d = d.get('result', d); return sorted(i['url'].split(f':{PORT}/')[-1].strip('/') for i in d['items'] if f':{PORT}/{part}' in i['url'])
        return f'UNREADABLE {raw[:200]}'
    if want('close') or want('closedl') or want('closepage'):
        def windows():
            raw = call('windows', '--json')
            try: d = json.loads(raw)
            except ValueError: return 0 if app.poll() is not None or 'running' in raw or 'connect' in raw.lower() else f'UNREADABLE {raw[:120]}'
            d = d.get('result', d) if isinstance(d, dict) else d; d = d.get('windows', d) if isinstance(d, dict) else d; return len(d)
        dl = want('closedl') or want('closepage')
        if os.environ.get('POINT'): click(700, 700)
        for _ in range(2): k('ctrl+n', 2)
        if dl: call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/slow'); time.sleep(2.5); print('downloads', call('downloads', '--json')[:160].replace(chr(10), ' ')); k('ctrl+t', 1.5)
        if want('closepage'): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/front'); time.sleep(2.5)
        n = windows(); print('windows before', n); shot('close-0')
        hold('ctrl+shift', 'w', 2); time.sleep(1.5); m = windows(); shot('close-1'); ok(f"Ctrl+Shift+W held for 2 s{' with a download running' if dl else ''}: windows left", m, n if dl else n - 1)
        if m == n and dl: hold('ctrl+shift', 'w', .06); time.sleep(1.2); ok('a second press answers the question: windows left', windows(), n - 1)
    if want('late'):
        def windows():
            d = json.loads(call('windows', '--json')); d = d.get('result', d) if isinstance(d, dict) else d; d = d.get('windows', d) if isinstance(d, dict) else d; return len(d)
        call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/slow'); time.sleep(2.5); k('ctrl+t', 1.2)
        for r in range(3):
            k('ctrl+n', 1.5); n = windows()
            if kw:
                for c, d, w in (('Left', 1, .05), ('ctrl', 1, .02), ('shift', 1, .02), ('w', 1, .25), ('Left', 0, 1.6), ('w', 0, .02), ('shift', 0, .02), ('ctrl', 0, .1)): kw.key(c, d); time.sleep(w)
            else: print(run('python3', str(pathlib.Path(__file__).parent / 'vk.py'), 'late', 'w', '1.6').stdout, end='')
            time.sleep(1); m = windows(); shot(f'late-{r}'); ok(f'round {r}: Ctrl+Shift+W held while an older key is let go: windows left', m, n); k('Escape', .5)
    if want('typing'):
        click(900, 900); k('ctrl+t', 1.5); k('ctrl+l', .8)
        hold('', 'a', 2); time.sleep(.6); a = field(); k('End'); ok('letter held for 2 s repeats', set(a) == {'a'} and len(a) >= 12, True); print('held letters', len(a), repr(a[:12]))
        for _ in range(3): k('BackSpace', .1)
        n = len(field()); k('End'); ok('three Backspaces remove three', len(a) - n, 3)
        hold('', 'BackSpace', 2.5); time.sleep(.6); rest = field(); ok('Backspace held clears it', rest in ('MARK', '') or len(rest) <= 2, True); print('left after Backspace', repr(rest))
        clear(); t('mnbvcxzlkj', .8); k('End'); hold('', 'Left', 2); time.sleep(.5); t('q', .5); got = field(); k('End'); ok('Left held for 2 s reaches the start', got, 'qmnbvcxzlkj')
        clear(); taps('', 'l', 2, .03, .03); time.sleep(.6); ok('letter tapped twice quickly', field(), 'll')
        clear(); taps('', 'l', 6, 0, 0); time.sleep(.8); ok('letter tapped six times with no pause', field(), 'llllll')
        clear(); k('Escape'); k('Escape')
        def tabs():
            raw = call('list_tabs', '--json'); d = json.loads(raw); d = d.get('result', d) if isinstance(d, dict) else d; d = d.get('tabs', d) if isinstance(d, dict) else d; assert isinstance(d, list), raw[:200]; return len(d)
        for name, gap, down in (('quickly', .06, .05), ('with no pause', 0, 0)):
            n = tabs(); taps('ctrl', 't', 3, gap, down); time.sleep(2.5); ok(f'Ctrl+T tapped three times {name}: tabs added', tabs() - n, 3); n = tabs(); taps('ctrl', 'w', 3, .35, .05); time.sleep(1.5); ok('Ctrl+W tapped three times: tabs closed', n - tabs(), 3)
    if want('pinyin'):
        click(900, 900); k('ctrl+t', 1.5); k('ctrl+l', .8); t('nihao', .8); shot('pinyin-0'); k('Space' if False else ' ' if kw else 'space', .8); ok('nihao and Space', field(), '\u4f60\u597d')
        clear(); t('zhongguo', .8); k('BackSpace', .3); k('BackSpace', .3); t('uo', .6); k(' ' if kw else 'space', .8); ok('zhongguo with two letters corrected', field(), '\u4e2d\u56fd')
        clear(); t('nihao', .6); hold('', 'BackSpace', 2); time.sleep(.6); t('hao', .6); k(' ' if kw else 'space', .8); ok('Backspace held through a composition, then hao', field(), '\u597d'); clear(); k('Escape'); k('Escape')
    if want('taps2'):
        def windows():
            d = json.loads(call('windows', '--json')); d = d.get('result', d) if isinstance(d, dict) else d; d = d.get('windows', d) if isinstance(d, dict) else d; return len(d)
        k('ctrl+n', 2); call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/slow'); time.sleep(2.5); k('ctrl+t', 1.2); lost = {}
        for name, gap, down, rounds in (('no pause', 0, 0, 14), ('30 ms down, 30 ms apart', .03, .03, 8), ('90 ms down, 25 ms apart', .025, .09, 8)):
            miss = played = 0
            for _ in range(rounds):
                played += 1; k('ctrl+n', 1.3); n = windows(); taps('ctrl+shift', 'w', 2, gap, down); time.sleep(1); m = windows()
                if m != n - 1: miss += 1; print(f'{name}: {n} windows, then {m}')
                if m == n: k('Escape', .4); k('ctrl+shift+w', .6); k('ctrl+shift+w', .8)
                if windows() < 2: break
            ok(f'Ctrl+Shift+W tapped twice ({name}), {played} of {rounds} rounds played: rounds that lost a tap', miss, 0)
    if want('rule'):
        for r in range(int(os.environ.get('ROUNDS', '3'))):
            for how in ('press', 'hold'):
                w = f'w{r}{how[0]}'
                for n in (f'{w}/', f'{w}/one'): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/{n}'); time.sleep(1.2); k('ctrl+w', .7)
                both = sorted([w, f'{w}/one']); ok(f'round {r} {how}: both pages in history first', known(w), both)
                click(900, 900); k('ctrl+l', .8); t(f'127.0.0.1:{PORT}/{w}/one', 1); k('End')
                for _ in range(3): k('shift+Left', .1)
                setclip('old'); shot(f'rule-{r}-{how}-0')
                if how == 'press': hold('shift', 'Delete', .08); time.sleep(.7)
                else: hold('shift', 'Delete', 1.4); time.sleep(.6)
                shot(f'rule-{r}-{how}-1'); cut = getclip(); ok(f'round {r} {how}: cuts', f'{cut}|{field()}', f'one|127.0.0.1:{PORT}/{w}/'); ok(f'round {r} {how}: history kept', known(w), both)
                k('Escape'); k('Escape')
        for r, gap in enumerate((.12, .12, .3)):
            w = f'x{r}t'
            for n in (f'{w}/', f'{w}/one'): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/{n}'); time.sleep(1.2); k('ctrl+w', .7)
            click(900, 900); k('ctrl+l', .8); t(f'127.0.0.1:{PORT}/{w}/one', 1); k('End')
            for _ in range(3): k('shift+Left', .1)
            setclip('old'); taps('shift', 'Delete', 2, gap); time.sleep(.8); shot(f'rule-taps-{r}'); ok(f'two taps {gap}s apart: the first cuts, the second removes the highlighted page', f'{getclip()} {known(w)}', f"one ['{w}/one']"); k('Escape'); k('Escape')
        w = 'gone'
        for n in (f'{w}-a', f'{w}-b'): call('new_tab', '-p', f'url=http://127.0.0.1:{PORT}/{n}'); time.sleep(1.2); k('ctrl+w', .7)
        click(900, 900); k('ctrl+l', .8); t(w, 1.2); k('Down', .3); k('Down', .6); shot('rule-gone-0'); before = known(w); k('shift+Delete', 1); shot('rule-gone-1'); ok('highlighted suggestion: one press removes one', len(before) - len(known(w)), 1); k('Escape'); k('Escape')
    if want('fk-v') or want('fk-h') or want('fk-c') or want('fk-l'):
        kind = only[0][3]
        if os.environ.get('PRIOR') == 'none': pass
        spot = {'page': (900, 700), 'sidebar': (60, 700), 'corner': (1598, 998)}[os.environ.get('PARK', 'page')]; run('xdotool', 'mousemove', *map(str, spot)); time.sleep(.3)
        def focus(): w = run('xdotool', 'getwindowfocus', '-f').stdout.strip(); return f"{w} [{run('xdotool', 'getwindowname', w).stdout.strip()}]"
        count = lambda: call('tabs', '--json').count('"url"')
        print('X focus at start', focus(), 'tabs', count()); k('ctrl+t', 3); print('X focus on the new tab', focus(), 'tabs', count()); setclip('from-clipboard')
        if kind == 'c': click(1200, 700); k('ctrl+v', 1.4)
        elif kind == 'v': k('ctrl+v', 1.4)
        elif kind == 'l': k('ctrl+l', .8); k('ctrl+v', 1.4)
        else: t('h', 1.4)
        shot('fk'); print('X focus after the key', focus()); got = field(); ok(f'first key {kind} on a new extension tab', got, 'h' if kind == 'h' else 'from-clipboard')
        if kind == 'v':
            n = count(); k('ctrl+t', 2); ok('a second Ctrl+T opens a tab', count() - n, 1); k('ctrl+w', 1); k('Escape'); k('Escape'); shot('fk-2'); k('ctrl+v', 1.4); ok('second Ctrl+V, still no click', field(), 'from-clipboard'); k('Escape'); k('Escape'); click(70, 244 if os.environ.get('PRIOR') != 'none' else 134); k('ctrl+v', 1.4); shot('fk-3'); ok('Ctrl+V after a click on its tab', field(), 'from-clipboard')
    if want('ntp'):
        for how in ('straight', 'clicked', 'straight again'):
            for chord in ('shift+Insert', 'ctrl+v'):
                k('ctrl+t', 4)
                if how == 'clicked': click(70, int(os.environ.get('TAB_Y', '192')))
                setclip('from-clipboard'); k(chord, 1.4); shot(f'ntp-{how}-{chord.replace("+", "-")}'); ok(f'extension new tab, {how}, {chord}', field(), 'from-clipboard'); k('Escape'); k('Escape'); k('ctrl+w', .8)
        k('ctrl+t', 2.5); t('h', 1); shot('ntp-typed')
finally:
    print(f'{tag}: {sum(rows)} of {len(rows)} as wanted')
    os.killpg(app.pid, signal.SIGTERM)
    try: app.wait(8)
    except subprocess.TimeoutExpired: os.killpg(app.pid, signal.SIGKILL)
