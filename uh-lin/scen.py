#!/usr/bin/env python3
import json, os, re, signal, subprocess, sys, time

NAME, ENGINE, DISP, PORT, MODE = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5]
WL = DISP == 'wayland'
W = '/w'
OUT = f'{W}/out/{NAME}'
DATA = f'/root/uh/{NAME}/data'
HOME = f'/root/uh/{NAME}/home'
CLI = '/tmp/ardia-cli'
BASE = f'http://127.0.0.1:{PORT}'
for d in (OUT, DATA, HOME): os.makedirs(d, exist_ok=True)
os.chmod(DATA, 0o700)
open(f'{DATA}/onboarding.json', 'w').write('{"version":1,"completedAt":1}\n')
ENV = {**os.environ, 'HOME': HOME, **({} if WL else {'DISPLAY': DISP}), 'ARDIA_DATA_DIR': DATA, 'RUST_LOG': 'info', 'XDG_CONFIG_HOME': f'{HOME}/.config',
       'XDG_DATA_HOME': f'{HOME}/.local/share', 'XDG_DOWNLOAD_DIR': f'{HOME}/dl'}
REPORT = f'{OUT}/reports.jsonl'
RES = []
MISSED = []


def say(*a):
    line = time.strftime('%H:%M:%S ') + ' '.join(str(x) for x in a)
    print(line, flush=True)


def check(what, ok, detail=''):
    RES.append({'what': what, 'ok': bool(ok), 'detail': str(detail)[:300]})
    say('PASS' if ok else 'FAIL', what, detail)


def call(method, **params):
    r = subprocess.run([CLI, 'call', '--data-dir', DATA, method, '--json', '--params', json.dumps(params)],
                       env=ENV, capture_output=True, text=True, timeout=60)
    if r.returncode and method in ('windows', 'list_tabs', 'closed.list') and "didn't answer in time" in r.stderr:
        return call(method, **params)
    if r.returncode and method == 'tabs.focus' and "couldn't confirm focus" in r.stderr:
        MISSED.append(params)
        say('NOTE the window focus was not confirmed', params)
        return None
    if r.returncode:
        raise RuntimeError(f'{method}: {r.stdout.strip()[:300]} {r.stderr.strip()[:300]}')
    return json.loads(r.stdout or 'null')


def launch():
    for d in ('.config/chromium/NativeMessagingHosts', '.config/ardia/NativeMessagingHosts', 'dl'):
        os.makedirs(f'{HOME}/{d}', exist_ok=True)
    manifest = json.dumps({'name': 'dev.ardia.unloadprobe', 'description': 'probe', 'path': f'{W}/host.py', 'type': 'stdio',
                           'allowed_origins': [f'chrome-extension://{EXT}/']})
    for d in (f'{HOME}/.config/chromium', f'{HOME}/.config/ardia', DATA):
        os.makedirs(f'{d}/NativeMessagingHosts', exist_ok=True)
        open(f'{d}/NativeMessagingHosts/dev.ardia.unloadprobe.json', 'w').write(manifest)
    log = open(f'{OUT}/chrome.log', 'a')
    p = subprocess.Popen([f'{ENGINE}/chrome', '--no-sandbox', *(['--ozone-platform=wayland', '--ardia-shared-wayland-display'] if WL else ['--ozone-platform=x11']), '--no-onboarding', '--password-store=basic',
                          '--autoplay-policy=no-user-gesture-required', '--disable-features=DisableLoadExtensionCommandLineSwitch',
                          f'--load-extension={W}/ext'], env=ENV, stdout=log, stderr=log, start_new_session=True)
    for _ in range(120):
        time.sleep(.5)
        try:
            call('status')
            if call('windows'):
                return p
        except Exception as e:
            last = e
    raise SystemExit(f'the app did not start: {last}')


def ext_id():
    import hashlib
    h = hashlib.sha256(f'{W}/ext'.encode()).hexdigest()[:32]
    return ''.join(chr(ord('a') + int(c, 16)) for c in h)


def tree(pid):
    kids, todo = [], [pid]
    ppid = {}
    for d in os.listdir('/proc'):
        if d.isdigit():
            try:
                ppid[int(d)] = int(open(f'/proc/{d}/stat').read().rsplit(')', 1)[1].split()[1])
            except OSError:
                pass
    while todo:
        p = todo.pop()
        kids.append(p)
        todo += [c for c, q in ppid.items() if q == p]
    return kids


def usage(pid):
    out = {'processes': 0, 'renderers': 0, 'pss_mb': 0.0}
    for p in tree(pid):
        try:
            cmd = open(f'/proc/{p}/cmdline').read()
            pss = int(re.search(r'^Pss:\s+(\d+)', open(f'/proc/{p}/smaps_rollup').read(), re.M).group(1))
        except (OSError, AttributeError):
            continue
        out['processes'] += 1
        out['renderers'] += '--type=renderer' in cmd
        out['pss_mb'] += pss / 1024
    out['pss_mb'] = round(out['pss_mb'], 1)
    return out


def reports():
    try:
        return [json.loads(l) for l in open(REPORT)]
    except OSError:
        return []


def wait_report(match, since, limit=60):
    end = time.time() + limit
    while time.time() < end:
        for r in reversed(reports()):
            if r['t'] >= since and match(r):
                return r
        time.sleep(.2)
    return None


def page(path):
    return lambda r: r.get('url') == path


def window():
    return call('windows')[0]['id']


def tabs(profile=None):
    return [t for t in call('list_tabs') if profile is None or t['profile'] == profile]


def switch(profile):
    call('windows.switchProfile', window=window(), profile=profile)


def open_tab(path):
    t = time.time()
    tab = call('new_tab', window=window(), url=BASE + path)['tab']
    return tab, wait_report(page(path), t)


def shot(name):
    subprocess.run(['grim', f'{OUT}/{name}.png'] if WL else ['import', '-window', 'root', f'{OUT}/{name}.png'], env=ENV, timeout=20)


def click(x, y, before=0.0):
    if not WL:
        subprocess.run(['xdotool', 'mousemove', str(x), str(y), 'sleep', str(before or 0.05), 'click', '1'], env=ENV, timeout=10)
        return
    for step in (f'set {x} {y}', 'press button1', 'release button1'):
        subprocess.run(['swaymsg', f'seat - cursor {step}'], env=ENV, timeout=10, stdout=subprocess.DEVNULL)
        time.sleep(before if step.startswith('set') else 0.05)


def type_text(text, end=False):
    if WL:
        subprocess.run(['wtype', '-s', '500', *(['-k', 'End', '-s', '200'] if end else []), '-d', '60', text], env=ENV, timeout=20)
    else:
        subprocess.run(['xdotool', *(['key', 'End'] if end else []), 'type', '--delay', '60', text], env=ENV, timeout=20)


def unloads():
    return open(f'{OUT}/chrome.log', errors='replace').read().count('an idle profile was unloaded')


def crashed():
    text = open(f'{OUT}/chrome.log', errors='replace').read()
    return re.findall(r'.*(?:FATAL|Check failed|Received signal|panicked|AddressSanitizer).*', text)[:4]


def make_history(name):
    tab, first = open_tab(f'/{name}?n=1')
    assert first, f'{name}: n=1 never loaded'
    for n in (2, 3):
        t = time.time()
        for _ in range(8):
            click(900, 200, 0.4)
            if wait_report(page(f'/{name}?n={n}'), t, 4):
                break
        else:
            raise AssertionError(f'{name}: n={n} never loaded')
    time.sleep(2)
    t = time.time()
    call('tabs.back', tab=tab)
    r = wait_report(page(f'/{name}?n=2'), t)
    return tab, r


def check_restored(label, tab, name, act):
    t = time.time()
    act()
    r = wait_report(page(f'/{name}?n=2'), t)
    check(f'{label}: the tab shows its page', r, r)
    if not r:
        return
    tab = tab or next(x['id'] for x in tabs() if x['active'] and f'/{name}?' in x['url'])
    check(f'{label}: 3 history entries, scroll and typed text are back',
          r['nav'] == 'back_forward' and r['seen'] == 'visible' and r['len'] >= 3 and abs(r['y'] - 1500) < 60 and r['field'] == f'typed in {name} n=2', r)
    t = time.time()
    call('tabs.forward', tab=tab)
    check(f'{label}: forward reaches n=3', wait_report(page(f'/{name}?n=3'), t))
    t = time.time()
    call('tabs.back', tab=tab)
    wait_report(page(f'/{name}?n=2'), t)
    t = time.time()
    call('tabs.back', tab=tab)
    check(f'{label}: back reaches n=1', wait_report(page(f'/{name}?n=1'), t))
    t = time.time()
    call('tabs.forward', tab=tab)
    wait_report(page(f'/{name}?n=2'), t)


def seen(path):
    return [r['now'] for r in reports() if r.get('vis') == path]


def profile(name):
    return call('profiles.create', name=name)['id']


def idle(until, limit):
    end = time.time() + limit
    while time.time() < end and app.poll() is None:
        if until():
            return True
        time.sleep(1)
    return until()


EXT = ext_id()
srv = subprocess.Popen([sys.executable, f'{W}/server.py', str(PORT), REPORT])
if WL:
    run = f'/tmp/run-{NAME}'
    os.makedirs(run, exist_ok=True)
    os.chmod(run, 0o700)
    ENV.pop('DISPLAY', None)
    ENV.update(XDG_RUNTIME_DIR=run, XDG_SESSION_TYPE='wayland', XDG_CURRENT_DESKTOP='sway', WLR_BACKENDS='headless', WLR_RENDERER='pixman', WLR_LIBINPUT_NO_DEVICES='1')
    open(f'{run}/sway.conf', 'w').write('output HEADLESS-1 resolution 1280x800 position 0 0 scale 1\ndefault_border none\nfocus_follows_mouse no\nxwayland disable\nseat seat0 fallback true\n')
    xv = subprocess.Popen(['sway', '-c', f'{run}/sway.conf'], env=ENV, stdout=open(f'{OUT}/sway.log', 'w'), stderr=subprocess.STDOUT)
    for _ in range(100):
        ipc = [f for f in os.listdir(run) if f.startswith('sway-ipc')]
        way = [f for f in os.listdir(run) if re.fullmatch(r'wayland-\d+', f)]
        if ipc and way:
            break
        time.sleep(.1)
    ENV.update(SWAYSOCK=f'{run}/{ipc[0]}', WAYLAND_DISPLAY=way[0])
    held = subprocess.Popen([sys.executable, f'{W}/pointer.py'], env=ENV, stdout=subprocess.PIPE, text=True)
    say(held.stdout.readline().strip())
    keys = subprocess.Popen(['wtype', '-s', '3600000', '-k', 'Shift_L'], env=ENV)
    time.sleep(.5)
else:
    xv = subprocess.Popen(['Xvfb', DISP, '-screen', '0', '1280x800x24', '-nolisten', 'tcp'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
time.sleep(1.5)
app = launch()
try:
    home = call('profiles.list')[0]['id']
    call('settings.set', values={'unloadProfilesAfter': '5m', 'memorySaver': True})
    open_tab('/home')
    if MODE == 'idle':
        made = {}
        work = profile('Work')
        switch(work)
        tab, r = make_history('work')
        check('before idling: the page is scrolled and typed in', r and abs(r['y'] - 1500) < 60, r)
        for i in range(4):
            open_tab(f'/work-extra-{i}')
        call('tabs.focus', tab=tab)
        time.sleep(8)
        shot('1-work')
        loaded = usage(app.pid)
        count = len(tabs(work))
        switch(home)
        left = time.time()
        time.sleep(12)
        idle_before = usage(app.pid)
        say('Work open', loaded, 'after switching away', idle_before)
        done = idle(lambda: unloads() >= 1, 440)
        say('unloaded', done, 'after', round(time.time() - left), 's')
        time.sleep(12)
        after = usage(app.pid)
        json.dump({'open': loaded, 'switched_away': idle_before, 'idle': after, 'seconds': round(time.time() - left)}, open(f'{OUT}/usage.json', 'w'))
        check('the idle profile unloaded', done, f'{idle_before} -> {after}')
        check('its renderers ended', after['renderers'] <= idle_before['renderers'] - 5, f"{idle_before['renderers']} -> {after['renderers']}")
        check('its tabs are still listed', len(tabs(work)) == count, f'{count} -> {len(tabs(work))}')
        check('no closed tab was recorded', not call('closed.list', window=window()), call('closed.list', window=window()))
        shot('2-idle')
        t = time.time()
        check_restored('after the unload', tab, 'work', lambda: switch(work))
        time.sleep(2)
        check('no closed tab in Work either', not call('closed.list', window=window()), call('closed.list', window=window()))
        shot('3-back')
        extra = next(x for x in tabs(work) if 'work-extra-1' in x['url'])
        t = time.time()
        call('tabs.focus', tab=extra['id'])
        check('another tab of it loads', wait_report(page('/work-extra-1'), t))
        call('tabs.focus', tab=tab)
        switch(home)
        done = idle(lambda: unloads() >= 2, 440)
        check('it unloads a second time', done)
        time.sleep(4)
        subprocess.run([CLI, 'call', '--data-dir', DATA, 'quit', '--json'], env=ENV, capture_output=True, timeout=30)
        try:
            app.wait(30)
        except subprocess.TimeoutExpired:
            os.killpg(app.pid, signal.SIGKILL)
        check('it quits cleanly while unloaded', app.returncode == 0, app.returncode)
        app = launch()
        time.sleep(4)
        check('the tabs survive a relaunch', len(tabs(work)) == count, len(tabs(work)))
        check_restored('after a relaunch', tab, 'work', lambda: (switch(work), call('tabs.focus', tab=tab)))
    elif MODE == 'refused':
        held, plain = profile('held'), profile('plain')
        switch(held)
        for path in ('/early-1', '/audio', '/early-2'):
            t = time.time()
            call('new_tab', window=window(), url=BASE + path, background=True)
            r = wait_report(page(path), t)
            check(f'{path}, never shown, starts out visible', r and r['seen'] == 'visible', r)
        switch(plain)
        open_tab('/plain')
        t = time.time()
        call('new_tab', window=window(), url=BASE + '/unviewed', background=True)
        r = wait_report(page('/unviewed'), t)
        check('the plain profile has a tab nobody viewed', r and r['seen'] == 'visible', r)
        switch(home)
        left = time.time()
        with open(f'{OUT}/chrome.log', errors='replace') as log:
            log.seek(0, 2)
            hit = False
            while time.time() < left + 420 and not hit:
                hit = 'an idle profile was unloaded' in log.read()
                time.sleep(.002)
        check('the plain profile unloaded', hit, round(time.time() - left))
        t = time.time()
        switch(plain)
        r = wait_report(page('/plain'), t)
        check('reopened at once, it loads visible', r and r['seen'] == 'visible', r)
        t = time.time()
        call('tabs.focus', tab=next(x for x in tabs(plain) if '/unviewed' in x['url'])['id'])
        r = wait_report(page('/unviewed'), t)
        check('its unviewed tab came back too', r and r['seen'] == 'visible' and r['nav'] == 'back_forward', r)
        time.sleep(70)
        check('the held profile stayed', unloads() == 1, unloads())
        early = {p: seen(p) for p in ('/early-1', '/early-2', '/audio')}
        hid = [p for p, now in early.items() if now == ['hidden']]
        check('the refused unload hid a never shown page', hid, early)
        switch(held)
        time.sleep(1.5)
        for p in hid:
            call('tabs.focus', tab=next(x for x in tabs(held) if x['url'].endswith(p))['id'])
            time.sleep(1.5)
            check(f'{p} is visible once opened', seen(p) == ['hidden', 'visible'], seen(p))
        again = wait_report(lambda r: r['t'] >= left and r.get('url') in early, left, 2)
        check('no page of it reloaded', again is None, again)
        shot('5-refused')
    elif MODE == 'closed':
        work = profile('Work')
        switch(work)
        made = {n: make_history(n)[0] for n in ('asleep', 'listed', 'loaded')}
        open_tab('/work-last')
        switch(home)
        check('unloaded', idle(lambda: unloads() >= 1, 440))
        time.sleep(3)

        def reopen(name, label):
            left = [x for x in tabs(work) if f'/{name}?' in x['url']]
            entry = next((e for e in call('closed.list', window=window()) if f'/{name}?' in json.dumps(e)), None)
            check(f'{label}: the tab is listed as closed', entry and not left, entry)
            if not entry:
                return
            check_restored(label, None, name, lambda: call('closed.restore', id=entry['id'], window=window()))

        call('close_tab', tab=made['asleep'])
        time.sleep(1)
        check('closing an unloaded tab loads nothing', usage(app.pid)['renderers'] <= 3, usage(app.pid))
        switch(work)
        time.sleep(3)
        reopen('asleep', 'closed while its profile was unloaded')
        call('close_tab', tab=made['listed'])
        time.sleep(1)
        reopen('listed', 'closed before it loaded again')
        t = time.time()
        call('tabs.focus', tab=made['loaded'])
        wait_report(page('/loaded?n=2'), t)
        time.sleep(3)
        call('close_tab', tab=made['loaded'])
        time.sleep(1)
        reopen('loaded', 'closed after it loaded again')
    elif MODE == 'race':
        work = profile('Work')
        switch(work)
        tab, r = make_history('work')
        delays = [0, 0.05, 0.3]
        for n, delay in enumerate(delays, 1):
            switch(home)
            with open(f'{OUT}/chrome.log', errors='replace') as log:
                log.seek(0, 2)
                end = time.time() + 440
                hit = False
                while time.time() < end and not hit:
                    hit = 'an idle profile was unloaded' in log.read()
                    time.sleep(.005)
            check(f'round {n}: unloaded', hit)
            time.sleep(delay)
            check_restored(f'round {n}: reopened {int(delay * 1000)} ms later', tab, 'work', lambda: switch(work))
        check('two profiles stay usable', len(tabs(work)) >= 1)
    elif MODE == 'keeps':
        kept = {}
        for kind, path in (('audio', '/audio'), ('call', '/call'), ('download', '/download'), ('post', '/post?posted=1'), ('lock', '/lock'), ('ws', '/ws'), ('idb', '/idb'), ('native', '/native')):
            kept[kind] = profile(kind)
            switch(kept[kind])
            t = time.time()
            call('new_tab', window=window(), url=BASE + path.replace('?posted=1', ''))
            say(kind, wait_report(page(path), t))
            t = time.time()
            call('new_tab', window=window(), url=f'{BASE}/unseen-{kind}', background=True)
            r = wait_report(page(f'/unseen-{kind}'), t)
            say(kind, 'never shown tab', r and r['seen'])
            time.sleep(3)
            if kind == 'native':
                time.sleep(4)
                open_tab('/native?again=1')
                time.sleep(3)
        plain = profile('plain')
        switch(plain)
        open_tab('/plain')
        switch(home)
        left = time.time()
        workers = [r for r in reports() if 'worker' in r]
        say('native port', [r['worker'] for r in workers if 'port' in r['worker']])
        done = idle(lambda: unloads() >= 1, 420)
        check('the plain profile unloaded', done, round(time.time() - left))
        time.sleep(75)
        check('only the plain profile unloaded', unloads() == 1, unloads())
        check('the native port was open', any(r['worker'].startswith('/worker?port') for r in workers))
        check('the socket stayed open', [r['socket'] for r in reports() if 'socket' in r] == ['open'], [r for r in reports() if 'socket' in r])
        check('the download still runs', not [r for r in reports() if r.get('download')])
        live = usage(app.pid)
        for kind, prof in kept.items():
            t = time.time()
            switch(prof)
            time.sleep(1.5)
            check(f'{kind}: its page is visible again', seen('/' + kind)[-1:] == ['visible'], seen('/' + kind))
            before = seen(f'/unseen-{kind}')
            unseen = next(x for x in tabs(prof) if f'/unseen-{kind}' in x['url'])
            call('tabs.focus', tab=unseen['id'])
            time.sleep(1.5)
            check(f'{kind}: its never shown tab is visible once focused', 'hidden' not in seen(f'/unseen-{kind}')[-1:],
                  f"{before} -> {seen(f'/unseen-{kind}')}")
            again = wait_report(lambda r: r['t'] >= left and r.get('url', '').endswith((kind, kind + '?posted=1')), left, 2)
            check(f'{kind}: neither page reloaded', again is None, again)
            blank = next(x for x in tabs(prof) if BASE not in x['url'])
            t = time.time()
            call('tabs.focus', tab=blank['id'])
            call('tabs.navigate', tab=blank['id'], url=f'{BASE}/from-new-tab-{kind}')
            r = wait_report(page(f'/from-new-tab-{kind}'), t)
            check(f'{kind}: its New Tab still opens a visible page', r and r['seen'] == 'visible', r)
        shot('4-keeps')
    elif MODE == 'asks':
        def at(kind, path):
            prof = profile(kind)
            switch(prof)
            tab, r = open_tab(path)
            check(f'{kind}: its page loaded', r, r)
            time.sleep(1.5)
            return prof, tab
        kept = {}
        kept['typed'] = at('typed', '/form')
        click(900, 500)
        time.sleep(0.5)
        type_text('a long letter')
        time.sleep(1)
        got = [r['typed'] for r in reports() if 'typed' in r][-1:]
        check('the text was typed by real keys', got == ['a long letter'], got)
        kept['leave'] = at('leave', '/leave')
        click(900, 500)
        time.sleep(1)
        work = profile('worker')
        switch(work)
        tab, r = make_history('ticker')
        time.sleep(4)
        shot('6-asks')
        switch(home)
        left = time.time()
        done = idle(lambda: unloads() >= 1, 420)
        check('the profile with only a background extension unloaded', done, round(time.time() - left))
        gone = time.time()
        ticks = lambda a, b: [r['t'] for r in reports() if r.get('worker', '').startswith('/worker?tick&p=%2Fticker') and a < r['t'] < b]
        check('its extension worked in the background until then', len(ticks(left, gone)) >= 5, len(ticks(left, gone)))
        time.sleep(75)
        check('its extension stopped with it', not ticks(gone + 2, time.time()), len(ticks(gone + 2, time.time())))
        check('only that profile unloaded', unloads() == 1, unloads())
        back = time.time()
        check_restored('opened again', tab, 'ticker', lambda: switch(work))
        time.sleep(35)
        check('its extension works again', ticks(back, time.time()), len(ticks(back, time.time())))
        for kind, path in (('typed', '/form'), ('leave', '/leave')):
            switch(kept[kind][0])
            time.sleep(1.5)
            again = wait_report(lambda r: r['t'] >= left and r.get('url') == path, left, 2)
            check(f'{kind}: the page was not reloaded', again is None, again)
            check(f'{kind}: it is visible again', seen(path)[-1:] == ['visible'], seen(path))
        switch(kept['typed'][0])
        time.sleep(1)
        click(900, 500)
        time.sleep(0.3)
        type_text('!', end=True)
        time.sleep(1)
        got = [r['typed'] for r in reports() if 'typed' in r][-1:]
        check('the typed text is still there', got == ['a long letter!'], got)
        shot('7-asks-back')
    elif MODE in ('retype', 'twice', 'resleep'):
        work = profile('Work')
        switch(work)
        other, _ = open_tab('/other')
        tab, r = open_tab('/static')
        time.sleep(1)
        click(900, 500)
        time.sleep(0.5)
        type_text('a long letter')
        time.sleep(4)
        if MODE == 'resleep':
            call('tabs.focus', tab=other)
        text = lambda r: r.get('static') == '/static'
        lost = []
        for k in range({'retype': 6, 'twice': 3, 'resleep': 4}[MODE]):
            t = time.time()
            if MODE == 'retype':
                call('close_tab', tab=next(x['id'] for x in tabs() if x['url'].endswith('/static')))
                time.sleep(1)
                entry = next(e for e in call('closed.list', window=window()) if '/static' in json.dumps(e))
                t = time.time()
                call('closed.restore', id=entry['id'], window=window())
            elif MODE == 'twice':
                switch(home)
                check(f'round {k + 1}: unloaded', idle(lambda: unloads() >= k + 1, 440))
                time.sleep(3)
                t = time.time()
                switch(work)
            else:
                call('tabs.focus', tab=other)
                time.sleep(8)
                for _ in range(10):
                    got = call('apply', ops=[{'op': 'tab.sleep', 'tabs': [tab]}])
                    if '"asleep"' in json.dumps(got) or '"already"' in json.dumps(got):
                        break
                    time.sleep(2)
                say('sleep', json.dumps(got)[:200])
                time.sleep(2)
                t = time.time()
                call('tabs.focus', tab=tab)
            r = wait_report(text, t, 30)
            say('round', k + 1, r)
            lost += [] if r and r['text'] == 'a long letter' else [k + 1]
            time.sleep(7)
        check(f'{MODE}: the typed text is there every time', not lost, f'lost in rounds {lost}')
    elif MODE == 'reclose':
        lost, rounds = 0, 24
        name = '/again?n=1'
        open_tab(name)
        time.sleep(3)
        for k in range(rounds):
            tab = next(x['id'] for x in tabs() if '/again?' in x['url'])
            call('close_tab', tab=tab)
            time.sleep(1)
            entry = next(e for e in call('closed.list', window=window()) if '/again?' in json.dumps(e))
            t = time.time()
            call('closed.restore', id=entry['id'], window=window())
            r = wait_report(page(name), t, 20)
            if not r or not r['field'].startswith('typed in again n=1') or r['nav'] != 'back_forward':
                lost += 1
                say('round', k + 1, 'came back as', r)
                call('close_tab', tab=next(x['id'] for x in tabs() if '/again?' in x['url']))
                name = f'/again?n=1&k={k}'
                open_tab(name)
            time.sleep(3)
        check(f'typed text survives {rounds} closes and restores of a loaded tab', not lost, f'{lost} lost')
    elif MODE == 'input':
        open_tab('/form')
        time.sleep(1.5)
        click(900, 500)
        time.sleep(0.5)
        type_text('a long letter')
        time.sleep(1)
        got = [r['typed'] for r in reports() if 'typed' in r][-1:]
        check('the text was typed by real keys', got == ['a long letter'], got)
        check('links are clicked', make_history('ticker')[1])
        shot('0-input')
    elif MODE == 'clear':
        work, plain = profile('Work'), profile('plain')
        switch(plain)
        open_tab('/plain')
        switch(work)
        tab, r = open_tab('/data?set=1')
        first = wait_report(lambda r: 'cookie' in r, 0)
        check('the page stored a cookie and local data', first and first['cookie'] and first['local'], first)
        switch(home)
        left = time.time()
        time.sleep(200)
        net = [p for p in tree(app.pid) if 'network.mojom.NetworkService' in open(f'/proc/{p}/cmdline').read()]
        check('one network service', len(net) == 1, net)
        os.kill(net[0], signal.SIGSTOP)
        clearing = subprocess.Popen([CLI, 'call', '--data-dir', DATA, 'sites.clearData', '--json', '--params', json.dumps({'profile': work, 'site': '127.0.0.1'})],
                                    env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        done = idle(lambda: unloads() >= 1, 300)
        check('another profile unloads while the clear runs', done, round(time.time() - left))
        time.sleep(130)
        check('the profile being cleared stays loaded', unloads() == 1, unloads())
        early = clearing.poll()
        os.kill(net[0], signal.SIGCONT)
        out, err = clearing.communicate(timeout=60)
        check('the clear had no answer until then', early is None or "didn't answer in time; the request may still run" in err, (early, err.strip()[:120]))
        say('the clear answered', clearing.returncode, out.strip()[:200], err.strip()[:200])
        done = idle(lambda: unloads() >= 2, 200)
        check('it unloads once the clear is done', done, round(time.time() - left))
        t = time.time()
        switch(work)
        r = wait_report(lambda r: 'cookie' in r, t)
        check('the cookie and local data are gone', r and not r['cookie'] and not r['local'], r)
    elif MODE == 'late':
        made = {}
        for n in range(8):
            made[n] = profile(f'late{n}')
            switch(made[n])
            for k in range(5):
                open_tab(f'/late{n}-{k}')
        switch(home)
        with open(f'{OUT}/chrome.log', errors='replace') as log:
            log.seek(0, 2)
            end = time.time() + 440
            while time.time() < end and 'an idle profile was unloaded' not in log.read():
                time.sleep(.002)
        first = time.time()
        jobs = []
        for n in (7, 1, 6, 2, 5, 3, 4, 0):
            jobs.append((n, time.time() - first, subprocess.Popen(
                [CLI, 'call', '--data-dir', DATA, 'windows.create', '--json', '--params', json.dumps({'profile': made[n], 'url': f'{BASE}/window-{n}'})],
                env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)))
            time.sleep(.03)
        opened = {}
        for n, after, job in jobs:
            out, err = job.communicate(timeout=60)
            check(f'late{n}: a window opened {round(after * 1000)} ms after the first unload', job.returncode == 0, err.strip()[:200])
            opened[n] = json.loads(out)['id'] if job.returncode == 0 else None
        say('profiles unloaded', unloads())
        for n in range(8):
            r = wait_report(page(f'/window-{n}'), first - 1, 30)
            check(f'late{n}: the new window shows its page', r and r['seen'] == 'visible', r)
        time.sleep(3)
        say('profiles unloaded', unloads())
        for n in range(8):
            mine = tabs(made[n])
            check(f'late{n}: all its tabs are listed', all(any(x['url'].endswith(f'/late{n}-{k}') for x in mine) for k in range(5)), len(mine))
        for n in range(8):
            switch(made[n])
            bad = []
            for k in range(5):
                tab = next(x for x in tabs(made[n]) if x['url'].endswith(f'/late{n}-{k}'))
                call('tabs.focus', tab=tab['id'])
                if not wait_report(lambda r: (r.get('url') or r.get('vis')) == f'/late{n}-{k}' and (r.get('seen') or r.get('now')) == 'visible', first, 15):
                    bad.append(k)
            check(f'late{n}: every tab shows its page again', not bad, bad)
        shot('8-late')
    elif MODE == 'film':
        work = profile('Work')
        switch(work)
        tab, r = make_history('notes')
        for i in range(7):
            open_tab(f'/work-{i}')
        call('tabs.focus', tab=tab)
        time.sleep(6)
        label, state, stop = f'{OUT}/label.txt', ['Work is open'], []

        def meter():
            left = None
            while not stop:
                u = usage(app.pid)
                if state[0].startswith('Work is hidden'):
                    left = left or time.time()
                    clock = f'   {int(time.time() - left) // 60}:{int(time.time() - left) % 60:02d}'
                else:
                    clock = ''
                open(label + '.new', 'w').write(f"{state[0]}{clock}\nmemory {u['pss_mb']:.0f} MB   processes {u['processes']}   page processes {u['renderers']}")
                os.replace(label + '.new', label)
                time.sleep(.5)
        import threading
        m = threading.Thread(target=meter)
        m.start()
        time.sleep(3)
        rec = subprocess.Popen(['ffmpeg', '-y', '-loglevel', 'error', '-f', 'x11grab', '-framerate', '30', '-video_size', '1280x800', '-i', DISP, '-vf',
                                f'pad=1280:900:0:0:black,drawtext=textfile={label}:reload=1:x=24:y=815:fontsize=28:fontcolor=white:line_spacing=6',
                                '-c:v', 'libx264', '-preset', 'veryfast', '-crf', '18', '-pix_fmt', 'yuv420p', f'{OUT}/film.mp4'], env=ENV, stdin=subprocess.PIPE)
        while not os.path.exists(f'{OUT}/film.mp4') or not os.path.getsize(f'{OUT}/film.mp4'):
            time.sleep(.1)
        began = time.time()
        time.sleep(5)
        first = usage(app.pid)
        state[0] = 'Work is hidden, nobody uses it'
        switch(home)
        left = time.time()
        idle(lambda: unloads() >= 1, 420)
        hit = unloads() >= 1
        unloaded_at = time.time()
        time.sleep(14)
        last = usage(app.pid)
        back = time.time()
        state[0] = 'Back to Work'
        switch(work)
        time.sleep(6)
        call('tabs.back', tab=tab)
        time.sleep(4)
        rec.communicate(b'q', timeout=60)
        stop.append(1)
        m.join()
        json.dump({'left': left - began, 'unloaded': unloaded_at - began if hit else None, 'back': back - began, 'open': first, 'idle': last}, open(f'{OUT}/film.json', 'w'))
        say('film', hit, first, last)
finally:
    check('no crash in the log', not crashed(), crashed())
    check('the app is still running', app.poll() is None, app.poll())
    json.dump(RES, open(f'{OUT}/result.json', 'w'), indent=1)
    say('focus not confirmed', len(MISSED), 'times')
    say(sum(r['ok'] for r in RES), 'of', len(RES), 'passed')
    try:
        os.killpg(app.pid, signal.SIGTERM)
    except OSError:
        pass
    time.sleep(2)
    srv.kill()
    xv.kill()
