import http.server, json, os, pathlib, shutil, signal, socket, socketserver, subprocess, sys, threading, time, urllib.parse
APP, OUT, TRIES = sys.argv[1], pathlib.Path(sys.argv[2]), int(sys.argv[3])
MAC, WIN = sys.platform == "darwin", os.name == "nt"
OUT.mkdir(parents=True, exist_ok=True)
phase, seen = "before", []
PAGE = """<!doctype html><title>late</title><script>
const set=%s;if(set){localStorage.late="1";document.cookie="late=1;max-age=999999";}
fetch("/log?"+new URLSearchParams({set,storage:localStorage.late||"",cookie:document.cookie}))</script>"""


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        if url.path == "/log":
            seen.append({k: v[0] for k, v in urllib.parse.parse_qs(url.query).items()} | {"phase": phase})
        body = PAGE % ("true" if url.path == "/set.html" and phase == "before" else "false")
        self.send_response(200)
        self.send_header("content-type", "text/html")
        self.send_header("cache-control", "no-store")
        self.end_headers()
        self.wfile.write(b"ok" if url.path == "/log" else body.encode())

    def log_message(self, *_):
        pass


class Local(http.server.ThreadingHTTPServer):
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


server = Local(("127.0.0.1", 0), Site)
threading.Thread(target=server.serve_forever, daemon=True).start()
SITE = f"http://127.0.0.1:{server.server_port}/"


class Control:
    def __init__(self, data):
        if not WIN:
            s = socket.socket(socket.AF_UNIX)
            s.settimeout(20)
            s.connect(str(data / "ArdiaControl.sock"))
            self.read, self.write = lambda: s.recv(1 << 16), s.sendall
        else:
            node = subprocess.Popen(["node", str(pathlib.Path(__file__).with_name("pipe.mjs")), str(data)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(OUT / "pipe.log", "ab"))
            time.sleep(0.7)

            def write(line):
                node.stdin.write(line)
                node.stdin.flush()
            self.read, self.write = lambda: os.read(node.stdout.fileno(), 1 << 16), write
        self.rest, self.n = b"", 0
        self("hello", protocol=4)

    def __call__(self, method, **params):
        self.n += 1
        self.write((json.dumps({"id": self.n, "method": method, "params": params}) + "\n").encode())
        while True:
            while b"\n" in self.rest:
                line, self.rest = self.rest.split(b"\n", 1)
                reply = json.loads(line)
                if reply.get("id") is None and reply.get("error"):
                    raise RuntimeError(f"{method} refused: {reply}")
                if reply.get("id") == self.n:
                    if reply.get("error"):
                        raise RuntimeError(f"{method}: {reply['error']}")
                    return reply.get("result")
            chunk = self.read()
            if not chunk:
                raise RuntimeError(f"{method}: closed")
            self.rest += chunk


def start(data):
    env = dict(os.environ, ARDIA_DATA_DIR=str(data), ARDIA_TEST_TELEMETRY_ENDPOINT="http://127.0.0.1:9/x")
    exe = str(pathlib.Path(APP) / "Ardia.exe") if WIN else APP
    args = [exe, "--no-onboarding", *([] if WIN else ["--use-mock-keychain"] if MAC else ["--password-store=basic"])]
    child = subprocess.Popen(args, cwd=APP if WIN else None, env=env, stdin=subprocess.DEVNULL, stdout=open(OUT / "app.log", "ab"), stderr=subprocess.STDOUT)
    time.sleep(10 if WIN else 2)
    last = None
    for _ in range(80):
        try:
            control = Control(data)
            control("status")
            return control, child
        except (OSError, RuntimeError, ValueError) as problem:
            last = problem
            time.sleep(0.5)
    raise RuntimeError(f"no answer: {last!r}")


def family(pid):
    if WIN:
        text = subprocess.run(["powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_Process | % { \"$($_.ProcessId) $($_.ParentProcessId)\" }"], capture_output=True, text=True).stdout
    else:
        text = subprocess.run(["ps", "-axo", "pid=,ppid="], capture_output=True, text=True).stdout
    rows, found, at = [l.split() for l in text.splitlines() if l.strip()], [pid], 0
    while at < len(found):
        found += [int(r[0]) for r in rows if int(r[1]) == found[at] and int(r[0]) not in found]
        at += 1
    return found


def sign_out(pid):
    import ctypes
    from ctypes import wintypes
    user = ctypes.windll.user32
    handles, answers = [], []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(h, ctypes.byref(owner))
        if owner.value == pid:
            handles.append(h)
        return True
    user.EnumWindows(each, 0)
    user.SendMessageTimeoutW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM, wintypes.UINT, wintypes.UINT, ctypes.c_void_p]
    began, marks = time.monotonic(), []
    for message, first in ((0x11, 0), (0x16, 1)):
        marks.append(round(time.monotonic() - began, 2))
        for h in handles:
            answers.append(user.SendMessageTimeoutW(h, message, first, 0x80000000 - (1 << 32) if ctypes.sizeof(ctypes.c_void_p) == 4 else 0x80000000, 2, 5000, None))
    marks.append(round(time.monotonic() - began, 2))
    return len(handles), sum(1 for a in answers if a), 'asked, told, done at', marks


def end(way, child, everyone):
    if way == "quit":
        if WIN:
            subprocess.run(["taskkill", "/PID", str(child.pid)], capture_output=True)
        elif MAC:
            subprocess.run(["osascript", "-e", f'tell application "{APP.split("/Contents/")[0]}" to quit'], capture_output=True, timeout=20)
    elif way == "logout-event":
        out = subprocess.run(["osascript", "-e", f'tell application "{APP.split("/Contents/")[0]}" to «event aevtquit» given «class why?»:«constant ****rlgo»'], capture_output=True, text=True, timeout=20)
        print("EVENT", out.returncode, out.stderr.strip()[:200], flush=True)
    elif way == "sign-out":
        print("SIGNOUT", sign_out(child.pid), flush=True)
    else:
        T, H = signal.SIGTERM, getattr(signal, "SIGHUP", None)
        for how in {"term": (T,), "hup": (H,), "both": (T, H)}[way.split("-")[0]]:
            for pid in [child.pid] if way.endswith("-main") else everyone:
                try:
                    os.kill(pid, how)
                except ProcessLookupError:
                    pass


BUSY = os.environ.get("BUSY") == "1"


def one(way, wait_s, turn):
    global phase
    phase = "before"
    seen.clear()
    data = (pathlib.Path(os.environ["TEMP"]) if WIN else pathlib.Path.home()) / f"l{int(time.time())}"
    os.mkdir(data)
    state = {"version": 2, "profiles": {"default": {"id": "default", "name": "Personal", "color": "#007AFF", "icon": None, "createdAt": 1}}, "profileOrder": ["default"],
             "windows": [{"id": "w1", "profileId": "default", "incognito": False, "sidebarOpen": True, "frame": [20, 40, 960, 600], "createdAt": 1, "tabIds": [], "activeTabIds": {}}],
             "windowOrder": ["w1"], "focusedWindowId": "w1", "tabs": [], "groups": [], "splits": [], "closedTabs": [], "closedWindows": [], "closedGroups": [], "cleanedTabs": [],
             "settings": {"defaultProfileId": "default", "onboardingCompleted": True, "restoreSession": True, "warnBeforeQuitting": False, "warnBeforeClosingWindow": False, "cliControl": True}}
    (data / "session.json").write_text(json.dumps(state))
    (data / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
    control, child = start(data)
    time.sleep(float(os.environ.get("SETTLE", "6")))
    everyone = family(child.pid)
    control("new_tab", url=SITE + "set.html")
    until = time.monotonic() + 15
    while time.monotonic() < until and not seen:
        time.sleep(0.02)
    cpu = None
    if WIN:
        q = subprocess.run(["powershell", "-NoProfile", "-Command", f"$a=0; foreach ($i in {','.join(map(str, family(child.pid)))}) {{ $p=Get-Process -Id $i -EA SilentlyContinue; if ($p) {{ $a+=$p.TotalProcessorTime.TotalSeconds }} }}; Start-Sleep 2; $b=0; foreach ($i in {','.join(map(str, family(child.pid)))}) {{ $p=Get-Process -Id $i -EA SilentlyContinue; if ($p) {{ $b+=$p.TotalProcessorTime.TotalSeconds }} }}; [math]::Round(($b-$a)/2,2)"], capture_output=True, text=True)
        cpu = q.stdout.strip()[-20:]
    second = None
    if os.environ.get("SECOND") == "1":
        made = control("profiles.create", name="Second")
        second = made.get("id") or made.get("profile") or (made.get("created") or {}).get("id")
        control("windows.create", profile=second, url=SITE + "read.html")
        time.sleep(4)
        control("bookmarks.addFolder", title="SecondFolder", profile=second)
    load = [subprocess.Popen([sys.executable, "-c", "while True: pass"]) for _ in range(int((os.cpu_count() or 2) * float(os.environ.get('LOAD', '4'))))] if BUSY else []
    if BUSY:
        time.sleep(4)
    control("bookmarks.addFolder", title="LateFolder")
    live = "LateFolder" in json.dumps(control("bookmarks.search", query="LateFolder"))
    time.sleep(wait_s)
    began = time.monotonic()
    end(way, child, everyone)
    while child.poll() is None and time.monotonic() - began < float(os.environ.get('GIVE', '12')):
        time.sleep(0.02)
    took = round(time.monotonic() - began, 2) if child.poll() is not None else None
    for one_load in load:
        one_load.kill()
    for pid in [p for p in everyone if p != child.pid] + ([child.pid] if took is None else []):
        try:
            os.kill(pid, signal.SIGTERM if WIN else signal.SIGKILL)
        except OSError:
            pass
    time.sleep(3)
    files = "".join(f.read_text(errors="replace") for f in (data / "Chromium").rglob("Bookmarks"))
    first, phase = dict(seen[0]) if seen else {}, "after"
    control, again = start(data)
    time.sleep(3)
    before = len(seen)
    control("new_tab", url=SITE + "read.html")
    until = time.monotonic() + 15
    while time.monotonic() < until and len(seen) == before:
        time.sleep(0.05)
    read = [s for s in seen if s["phase"] == "after"][-1:] or [{}]
    rows = control("tabs.list")
    rows = rows if isinstance(rows, list) else rows["tabs"]
    print("RESULT", json.dumps({"os": sys.platform, "way": way, "wait_s": wait_s, "try": turn, "ended_s": took, "set": first.get("cookie", ""), "cpu_before": cpu, "busy": BUSY and os.environ.get("LOAD", "4"), "second_back": (("SecondFolder" in json.dumps(control("bookmarks.search", query="SecondFolder", profile=second))) if second else None), "bookmark_live": live, "bookmark_on_disk": "LateFolder" in files,
          "bookmark_back": "LateFolder" in json.dumps(control("bookmarks.search", query="LateFolder")), "cookie_back": "late=1" in read[0].get("cookie", ""), "storage_back": read[0].get("storage") == "1",
          "history_back": "set.html" in json.dumps(control("history.search", query="set.html")), "tab_back": any("set.html" in (r.get("url") or "") for r in rows)}), flush=True)
    for pid in family(again.pid)[::-1]:
        try:
            os.kill(pid, signal.SIGTERM if WIN else signal.SIGKILL)
        except OSError:
            pass
    time.sleep(2)
    shutil.rmtree(data, ignore_errors=True)


WAYS = os.environ["WAYS"].split(",")
for turn in range(1, TRIES + 1):
    for way in WAYS:
        for wait_s in [float(w) for w in os.environ.get("WAITS", "0.3,6").split(",")]:
            try:
                one(way, wait_s, turn)
            except Exception as problem:
                print("RESULT", json.dumps({"os": sys.platform, "way": way, "wait_s": wait_s, "try": turn, "problem": repr(problem)[:300]}), flush=True)
