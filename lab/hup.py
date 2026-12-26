import json, os, pathlib, shutil, signal, subprocess, sys, time
source = pathlib.Path(__file__).with_name("dock-control.py").read_text()
exec(compile(source, "dock-control.py", "exec"))
app, side, tries = sys.argv[1], sys.argv[2], int(sys.argv[3])
MAC = sys.platform == "darwin"
H, T = signal.SIGHUP, signal.SIGTERM
SITE = "http://127.0.0.1:8791/"
HOME = pathlib.Path.home()


def rows():
    return [l.split(None, 2) for l in subprocess.run(["ps", "-axo", "pid=,ppid=,args="], capture_output=True, text=True).stdout.splitlines()]


def tree(pid):
    table, found, at = rows(), [pid], 0
    while at < len(found):
        found += [int(r[0]) for r in table if int(r[1]) == found[at]]
        at += 1
    return found


def signals(pid):
    if MAC:
        return subprocess.run(["ps", "-o", "ignored=,caught=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    status = pathlib.Path(f"/proc/{pid}/status").read_text()
    mask = {k: int(status.split(k + ":")[1].split()[0], 16) for k in ("SigIgn", "SigCgt")}
    return {k: {n: bool(v >> (s - 1) & 1) for n, s in (("hup", H), ("term", T))} for k, v in mask.items()}


def alive(pid):
    out = subprocess.run(["ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()
    return bool(out) and not out.startswith("Z")


def one(name, whom, hows, ignored, turn):
    data = HOME / f"h{turn}{abs(hash(name)) % 9999}"
    data.mkdir(mode=0o700)
    state = {"version": 2, "profiles": {"default": {"id": "default", "name": "Personal", "color": "blue", "icon": None, "createdAt": 1}}, "profileOrder": ["default"],
             "windows": [{"id": "w1", "profileId": "default", "incognito": False, "sidebarOpen": True, "frame": [20, 40, 960, 600], "createdAt": 1, "tabIds": [], "activeTabIds": {}}],
             "windowOrder": ["w1"], "focusedWindowId": "w1", "tabs": [], "groups": [], "splits": [], "closedTabs": [], "closedWindows": [], "closedGroups": [], "cleanedTabs": [],
             "settings": {"defaultProfileId": "default", "onboardingCompleted": True, "restoreSession": True, "warnBeforeQuitting": False, "cliControl": True}}
    (data / "session.json").write_text(json.dumps(state))
    (data / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
    log = HOME / f"{data.name}.log"
    env = dict(os.environ, ARDIA_DATA_DIR=str(data), ARDIA_TEST_TELEMETRY_ENDPOINT="http://127.0.0.1:9/x")
    args = [app, "--no-onboarding", *(["--use-mock-keychain"] if MAC else ["--password-store=basic"])]
    child = subprocess.Popen((["nohup"] if ignored else []) + args, env=env, stdin=subprocess.DEVNULL, stdout=open(log, "ab"), stderr=subprocess.STDOUT, start_new_session=True)
    control, until = None, time.monotonic() + 60
    while control is None and time.monotonic() < until:
        try:
            control = Control(data / "ArdiaControl.sock")
        except (OSError, RuntimeError, ValueError):
            time.sleep(0.25)
    for page in "abc":
        control("new_tab", url=f"{SITE}{page}.html")
        time.sleep(0.5)
    time.sleep(6)
    pid = int((data / "ardia.pid").read_text().split()[0]) if (data / "ardia.pid").exists() else child.pid
    state_now = signals(pid)
    control("new_tab", url=f"{SITE}e.html")
    everyone = tree(pid) if whom == "all" else [pid]
    began = time.monotonic()
    for how in hows:
        for p in everyone:
            try:
                os.kill(p, how)
            except ProcessLookupError:
                pass
    while alive(pid) and time.monotonic() - began < 8:
        time.sleep(0.02)
    ended = None if alive(pid) else round(time.monotonic() - began, 2)
    if ended is None:
        os.kill(pid, signal.SIGKILL)
    time.sleep(1.5)
    text = log.read_text(errors="replace")
    print("RESULT", json.dumps({"side": side, "case": name, "try": turn, "signals": state_now, "ended_s": ended, "exit": child.poll(), "same": child.pid == pid, "tab_saved": f"{SITE}e.html" in (data / "session.json").read_text(), "session_open": json.loads((data / "telemetry.json").read_text()).get("sessionOpen"), "dumps": len(list(data.rglob("*.dmp"))), "goodbye": "Goodbye" in text}), flush=True)
    for p in everyone[1:]:
        try:
            os.kill(p, signal.SIGKILL)
        except ProcessLookupError:
            pass
    shutil.rmtree(data, ignore_errors=True)


CASES = {"hup-main": ("main", (H,), False), "hup-all": ("all", (H,), False), "term-all": ("all", (T,), False), "term-hup-all": ("all", (T, H), False), "hup-term-all": ("all", (H, T), False), "hup-hup-all": ("all", (H, H), False), "term-term-all": ("all", (T, T), False), "nohup-hup-main": ("main", (H,), True), "nohup-hup-all": ("all", (H,), True), "nohup-term-main": ("main", (T,), True)}
for turn in range(1, tries + 1):
    for name, case in CASES.items():
        try:
            one(name, *case, turn)
        except Exception as problem:
            print("RESULT", json.dumps({"side": side, "case": name, "try": turn, "problem": repr(problem)[:300]}), flush=True)
