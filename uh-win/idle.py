def loads(): return json.load(urllib.request.urlopen(B + 'loads', timeout=5))
def log(): return open(os.path.join(OUT, RUN + '-stderr.log'), errors='replace').read() + open(os.path.join(OUT, RUN + '-stdout.log'), errors='replace').read()
def procs():
    raw = subprocess.run(['powershell', '-NoProfile', '-Command', "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,CommandLine | ConvertTo-Json -Compress"], capture_output=True, text=True, timeout=60).stdout
    rows_ = json.loads(raw); mine = {app.pid}
    for _ in range(6): mine |= {r['ProcessId'] for r in rows_ if r['ParentProcessId'] in mine}
    return len([r for r in rows_ if r['ProcessId'] in mine]), len([r for r in rows_ if r['ProcessId'] in mine and '--type=renderer' in (r['CommandLine'] or '')])
def outcome(o, tab): return ((o.get('results') or [{}])[0].get('outcomes') or {}).get(tab, str(o)[:200])
print('settings', str(c('settings.set', values={'unloadProfilesAfter': '5m', 'memorySaver': True}))[:200], flush=True)
home = c('profiles.list'); home = (home.get('profiles') if isinstance(home, dict) else home)[0]['id']
new(w, 'home', False); time.sleep(1.5)
p = c('profiles.create', name='Work'); work = p.get('id') or p.get('profile'); work = work.get('id') if isinstance(work, dict) else work
r = c('windows.switchProfile', window=w, profile=work); print('switch', str(r)[:160], flush=True); time.sleep(2)
ids = {tag: new(w, tag, False) for tag in ('one', 'two', 'three') if not time.sleep(1.5)}; time.sleep(2)
for tag in ids: say(ev(U + tag, f"window.typed='a long letter {tag}';window.typed") == f'a long letter {tag}', tag, 'holds typed text')
before = loads(); open_ = procs(); print('Work open: processes, renderers', open_, flush=True)
c('windows.switchProfile', window=w, profile=home); left = time.time(); time.sleep(3)
while time.time() < left + 470:
    time.sleep(10)
    if app.poll() is not None: break
    c('status')
say(app.poll() is None, 'Ardia is still running after', round(time.time() - left), 's')
say('an idle profile was unloaded' not in log(), 'no idle unload was reported')
print('said about it:', sorted({l[-220:] for l in log().split('\n') if 'stayed loaded' in l or 'nload' in l})[:6], flush=True)
now = procs(); say(now[1] >= open_[1] - 1, 'its page processes are still there: processes, renderers', open_, '->', now)
mine = [t for t in tabs() if t['url'].startswith(U) and t['url'].split('/')[-1] in ids]; say(len(mine) == 3, 'its three tabs are still listed', len(mine))
shut = c('closed.list', window=w); say(not (shut.get('entries') if isinstance(shut, dict) else shut), 'no closed tab was recorded', str(shut)[:160])
c('windows.switchProfile', window=w, profile=work); time.sleep(2)
for tag in ids: c('activate_tab', tab=ids[tag]); time.sleep(1.2); say(ev(U + tag, 'window.typed') == f'a long letter {tag}', tag, 'still holds its typed text'); say(of(U + tag).endswith('visible'), tag, 'is visible once opened', of(U + tag))
after = loads(); say(all(after[f'/{RUN}/{tag}'] == before[f'/{RUN}/{tag}'] for tag in ids), 'no page was loaded again', {tag: (before[f'/{RUN}/{tag}'], after[f'/{RUN}/{tag}']) for tag in ids})
new(w, 'front', False); time.sleep(2)
for k in range(8):
    o = outcome(c('apply', ops=[dict(op='tab.sleep', tabs=[ids['one']])]), ids['one'])
    if o in ('asleep', 'already'): break
    time.sleep(2)
say(o in ('asleep', 'already'), 'a tab still sleeps', o); c('activate_tab', tab=ids['one']); time.sleep(3); say(of(U + 'one').endswith('visible'), 'and wakes when opened', of(U + 'one'))
c('windows.switchProfile', window=w, profile=home); time.sleep(1)
for k in range(3):
    x = c('windows.create', url=U + f'again{k}', profile=work); x = x.get('window', x); x = x.get('id') if isinstance(x, dict) else x; time.sleep(2.5)
    say(of(U + f'again{k}').endswith('visible'), 'a new window on the profile shows its page', of(U + f'again{k}')); print('  closed', str(c('windows.close', window=x))[:120], flush=True); time.sleep(1.5)
r = c('sites.clearData', profile=work, site='127.0.0.1'); say('err' not in r, 'clearing a site in it still answers', str(r)[:200])
say(len([t for t in tabs() if t['url'].split('/')[-1] in ids]) == 3, 'its tabs are all listed at the end')
print('quit', str(c('quit'))[:120], flush=True)
try: app.wait(40)
except subprocess.TimeoutExpired: pass
say(app.poll() == 0, 'it quits cleanly', app.poll())
kept = open(os.path.join(D, 'session.json'), encoding='utf-8').read(); say(all(U + tag in kept for tag in ids), 'its tabs are in the saved session')
say(not re.findall(r'FATAL|Check failed|panicked', log()), 'no crash in the log', re.findall(r'.*(?:FATAL|Check failed|panicked).*', log())[:3])
