import json, os, pathlib, re, shutil, signal, socket, struct, subprocess, sys, time

APP, MODE, SHOTS = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
HOME = pathlib.Path.home()
SITE = "http://127.0.0.1:8791/"
MARK = "unsenttext"
MOMENTS = (0.2, 1.0, 10.0)
TRIES = int(sys.argv[4])
if len(sys.argv) > 5:
    MOMENTS = tuple(float(m) for m in sys.argv[5].split(","))


def session():
    return {"version": 2, "profiles": {"default": {"id": "default", "name": "Personal", "color": "#007AFF", "icon": None, "createdAt": 1}}, "profileOrder": ["default"],
            "windows": [{"id": "w1", "profileId": "default", "incognito": False, "sidebarOpen": True, "frame": [40, 40, 1080, 720], "createdAt": 1, "tabIds": [], "activeTabIds": {}}],
            "windowOrder": ["w1"], "focusedWindowId": "w1", "tabs": [], "groups": [], "splits": [], "closedTabs": [], "closedWindows": [], "closedGroups": [], "cleanedTabs": [],
            "settings": {"defaultProfileId": "default", "onboardingCompleted": True, "cliControl": True, "restoreSession": True, "warnBeforeQuitting": False, "warnBeforeClosingWindow": False, "warnBeforeClosingLastTab": False}}


class Control:
    def __init__(self, path):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(20)
        self.s.connect(str(path))
        self.rest, self.n = b"", 0
        self.pid = struct.unpack("3i", self.s.getsockopt(socket.SOL_SOCKET, socket.SO_PEERCRED, 12))[0]
        self("hello", protocol=4)

    def __call__(self, method, **params):
        self.n += 1
        self.s.sendall((json.dumps({"id": self.n, "method": method, "params": params}) + "\n").encode())
        while True:
            while b"\n" in self.rest:
                line, self.rest = self.rest.split(b"\n", 1)
                reply = json.loads(line)
                if reply.get("id") == self.n:
                    if reply.get("error"):
                        raise RuntimeError(f"{method}: {reply['error']}")
                    return reply.get("result")
            chunk = self.s.recv(1 << 16)
            if not chunk:
                raise RuntimeError(f"{method}: closed")
            self.rest += chunk


def start(data, log, login=False):
    env = {"ARDIA_DATA_DIR": str(data), "ARDIA_TEST_TELEMETRY_ENDPOINT": "http://127.0.0.1:9/x", "DISPLAY": ":77", "HOME": str(HOME)}
    argv = [APP, "--no-onboarding", "--password-store=basic"]
    if login:
        unit = ["sudo", "systemd-run", "--quiet", "--collect", "-p", f"User={os.environ['USER'] if 'USER' in os.environ else 'runner'}", "-p", "PAMName=login", "-p", f"StandardOutput=append:{log}", "-p", f"StandardError=append:{log}"]
        subprocess.run(unit + ["env", *(f"{k}={v}" for k, v in env.items()), *argv], check=True)
    else:
        subprocess.Popen(argv, env=dict(os.environ, **env), stdout=open(log, "ab"), stderr=subprocess.STDOUT, start_new_session=True)
    last, until = None, time.monotonic() + 45
    while time.monotonic() < until:
        try:
            control = Control(data / "ArdiaControl.sock")
            control("tabs.list")
            return control, control.pid
        except (OSError, RuntimeError, ValueError) as problem:
            last = repr(problem)
        time.sleep(0.25)
    raise RuntimeError(f"no answer, last {last}, files {sorted(x.name for x in data.iterdir())[:30]}, log " + pathlib.Path(log).read_text(errors="replace")[-300:])


def alive(pid):
    try:
        return pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return False


def tabs(control):
    rows = control("tabs.list")
    rows = rows if isinstance(rows, list) else rows["tabs"]
    return {re.sub(r".*/(\w)\.html$", r"\1", t.get("url") or ""): (t["id"], t.get("pinned")) for t in rows if SITE in (t.get("url") or "")}


def keys(*args):
    subprocess.run(["xdotool", *args], check=True, env=dict(os.environ, DISPLAY=":77"))


def shot(name):
    subprocess.run(["import", "-window", "root", str(SHOTS / name)], env=dict(os.environ, DISPLAY=":77"))


def end(pid):
    if MODE == "main":
        os.kill(pid, signal.SIGTERM)
    elif MODE == "group":
        os.killpg(os.getpgid(pid), signal.SIGTERM)
    elif MODE in ("all-term-hup", "all-hup", "all-term"):
        rows = [line.split() for line in subprocess.run(["ps", "-eo", "pid=,ppid="], capture_output=True, text=True).stdout.splitlines()]
        found, at = [pid], 0
        while at < len(found):
            found += [int(r[0]) for r in rows if int(r[1]) == found[at]]
            at += 1
        for how in {"all-term-hup": (signal.SIGTERM, signal.SIGCONT, signal.SIGHUP), "all-hup": (signal.SIGHUP,), "all-term": (signal.SIGTERM,)}[MODE]:
            for one_pid in sorted(set(found)):
                try:
                    os.kill(one_pid, how)
                except ProcessLookupError:
                    pass
    elif MODE == "logout":
        subprocess.run(["sudo", "loginctl", "terminate-user", os.environ.get("USER", "runner")], check=True)
    else:
        keys("key", "ctrl+shift+q")


def one(moment, turn):
    data = HOME / f"s-{MODE}-{turn}-{str(moment).replace('.', '')}"
    data.mkdir(mode=0o700)
    (data / "session.json").write_text(json.dumps(session()))
    (data / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
    log = HOME / f"{data.name}.log"
    log.touch()
    control, pid = start(data, log, MODE == "logout")
    for page in "abcd":
        control("new_tab", url=f"{SITE}{page}.html")
        time.sleep(0.4)
    until = time.monotonic() + 25
    while time.monotonic() < until and len(tabs(control)) < 4:
        time.sleep(0.3)
    time.sleep(2)
    ids = {k: v[0] for k, v in tabs(control).items()}
    disk = (data / "session.json").read_text()
    settled = all(f"{SITE}{p}.html" in disk for p in "abcd")
    control("activate_tab", tab=ids["d"])
    time.sleep(0.5)
    keys("mousemove", "700", "400", "click", "1")
    time.sleep(0.3)
    keys("key", "ctrl+l")
    time.sleep(0.3)
    keys("key", "--delay", "40", *MARK)
    time.sleep(0.3)
    if turn == 1 and moment == MOMENTS[0]:
        shot(f"{MODE}-typed.png")
    time.sleep(6)
    where = pathlib.Path(f"/proc/{pid}/cgroup").read_text().strip().split("/")[-1]
    before = control("settings.get", keys=["warnBeforeClosingWindow", "restoreSession"])
    first = time.monotonic()
    control("settings.set", values={"warnBeforeClosingWindow": True, "sidebarWidth": 311})
    control("new_tab", url=f"{SITE}e.html")
    added = control("bookmarks.addFolder", title="LateFolder")
    page_mark = control("bookmarks.add", title="LatePage", url=f"{SITE}late.html")
    done = time.monotonic()
    time.sleep(max(0, moment - (time.monotonic() - done)))
    seen = [r.get("url", "")[-6:-5] for r in (lambda x: x if isinstance(x, list) else x.get("rows", x.get("items", x.get("entries", []))))(control("history.search", query="127.0.0.1", limit=20))]
    def marks_now():
        tree = json.dumps(control("bookmarks.tree", depth=10))
        found = {name: json.dumps(control("bookmarks.search", query=name)) for name in ("LateFolder", "LatePage")}
        return {"tree": ["LateFolder" in tree, "LatePage" in tree], "search": [name in text for name, text in found.items()]}

    def marks_file():
        files = list((data / "Chromium").rglob("Bookmarks"))
        text = "".join(f.read_text(errors="replace") for f in files)
        return [len(files), "LateFolder" in text, "LatePage" in text]
    live_marks, file_before = marks_now(), marks_file()
    asked = time.monotonic()
    end(pid)
    while alive(pid) and time.monotonic() - asked < 25:
        time.sleep(0.02)
    took = round(time.monotonic() - asked, 2) if not alive(pid) else None
    if took is None:
        shot(f"{MODE}-{turn}-{moment}-still-open.png")
        os.kill(pid, signal.SIGKILL)
    time.sleep(3 if MODE == "logout" else 1.5)
    said = json.loads((data / "telemetry.json").read_text()).get("sessionOpen")
    goodbye = "Goodbye" in log.read_text(errors="replace")
    file_after = marks_file()
    control, pid = start(data, log)
    time.sleep(3)
    now = control("settings.get", keys=["warnBeforeClosingWindow", "sidebarWidth"])
    found = control("history.search", query="127.0.0.1", limit=20)
    found = found if isinstance(found, list) else found.get("rows", found.get("items", found.get("entries", [])))
    print("RESULT", json.dumps({"mode": MODE, "after_s": moment, "try": turn, "settings_back": now, "history_live": sorted(seen), "history_back": sorted(r.get("url", "")[-6:-5] for r in found), "marks_live": live_marks, "file_before": file_before, "file_after": file_after, "marks_back": marks_now(), "tab_back": "e" in tabs(control), "ended_s": took, "goodbye": goodbye, "session_open": said}), flush=True)
    os.killpg(os.getpgid(pid), signal.SIGKILL)
    time.sleep(1)
    shutil.rmtree(data, ignore_errors=True)


for turn in range(1, TRIES + 1):
    for moment in MOMENTS:
        try:
            one(moment, turn)
        except Exception as problem:
            print("RESULT", json.dumps({"mode": MODE, "after_s": moment, "try": turn, "problem": repr(problem)[:700]}), flush=True)
            subprocess.run(["pkill", "-9", "-x", "ardia"])
            if turn == 1 and moment == MOMENTS[0]:
                sys.exit(3)
            time.sleep(1)
