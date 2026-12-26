import ctypes
from ctypes import wintypes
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
    env = dict(os.environ, RUST_LOG="info,ardia_state=debug,ardia_fs=debug,ardia_app::coordinator=debug,ardia_app::content_blocker=debug", RUST_BACKTRACE="0", ARDIA_DATA_DIR=str(data), ARDIA_TEST_TELEMETRY_ENDPOINT="http://127.0.0.1:9/x")
    exe = str(pathlib.Path(APP) / "Ardia.exe") if WIN else APP
    args = [exe, "--no-onboarding", *([] if WIN else ["--use-mock-keychain"] if MAC else ["--password-store=basic"])]
    child = subprocess.Popen(args, cwd=APP if WIN else None, env=env, stdin=subprocess.DEVNULL, stdout=open(OUT / f"{data.name}.log", "ab"), stderr=subprocess.STDOUT)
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


ends = []


class ThreadEntry(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("usage", wintypes.DWORD), ("id", wintypes.DWORD), ("owner", wintypes.DWORD), ("base", wintypes.LONG), ("delta", wintypes.LONG), ("flags", wintypes.DWORD)]


kernel = ctypes.WinDLL("kernel32", use_last_error=True)
kernel.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
kernel.OpenProcess.restype = wintypes.HANDLE
kernel.OpenThread.restype = wintypes.HANDLE
kernel.SetPriorityClass.argtypes = [wintypes.HANDLE, wintypes.DWORD]
kernel.SetThreadPriority.argtypes = [wintypes.HANDLE, ctypes.c_int]
kernel.CloseHandle.argtypes = [wintypes.HANDLE]
kernel.Thread32First.argtypes = kernel.Thread32Next.argtypes = [wintypes.HANDLE, ctypes.POINTER(ThreadEntry)]


def threads(pid):
    snapshot, entry, found = kernel.CreateToolhelp32Snapshot(4, 0), ThreadEntry(), []
    entry.size = ctypes.sizeof(entry)
    more = kernel.Thread32First(snapshot, ctypes.byref(entry))
    while more:
        if entry.owner == pid:
            found.append((entry.id, entry.base))
        more = kernel.Thread32Next(snapshot, ctypes.byref(entry))
    kernel.CloseHandle(snapshot)
    return found


def keep_raising(pid):
    began, seen = time.monotonic(), []
    while time.monotonic() - began < 60:
        low = [(one_id, base) for one_id, base in threads(pid) if base < 8]
        done = 0
        for one_id, base in low:
            handle = kernel.OpenThread(0x0400, False, one_id)
            if handle:
                done += bool(kernel.SetThreadPriority(handle, 0))
                kernel.CloseHandle(handle)
        if low:
            seen.append([round(time.monotonic() - began, 2), len(low), done, sorted(b for _, b in low)[:3]])
            raised.append(seen)
        time.sleep(0.1)


def by_priority(pid):
    count = {}
    for _, base in threads(pid):
        count[base] = count.get(base, 0) + 1
    return dict(sorted(count.items()))


def prepare(pid):
    if WAY == "as-is":
        return
    process = kernel.OpenProcess(0x0200, False, pid)
    done = [kernel.SetPriorityClass(process, 0x80)]
    if WAY == "every-thread":
        for one_id, _ in threads(pid):
            handle = kernel.OpenThread(0x0400, False, one_id)
            done.append(kernel.SetThreadPriority(handle, 0))
            kernel.CloseHandle(handle)
    kernel.CloseHandle(process)
    raised.append([sum(1 for d in done if d), len(done)])


control_now = None
WAY, raised = os.environ.get("WAY", "as-is"), []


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
    names = []
    for h in handles:
        text = ctypes.create_unicode_buffer(80)
        user.GetClassNameW(h, text, 80)
        names.append([text.value, bool(user.IsWindowVisible(h)), user.GetWindowThreadProcessId(h, None)])
    print("WINDOWS", json.dumps(names), flush=True)
    if WAY.startswith("quit"):
        ends.append(time.time())
        if WAY == "quit-raised":
            threading.Thread(target=keep_raising, args=(pid,), daemon=True).start()
        try:
            control_now("quit")
        except (OSError, RuntimeError):
            pass
        return len(handles), 0, "quit", [0, 0, 0]
    user.SendMessageTimeoutW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM, wintypes.UINT, wintypes.UINT, ctypes.c_void_p]
    began, marks = time.monotonic(), []
    ends.append(time.time())
    for message, first in ((0x11, 0), (0x16, 1)):
        marks.append(round(time.monotonic() - began, 3))
        if message == 0x16:
            prepare(pid)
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


SIDE, LOAD = os.environ["SIDE"], float(os.environ.get("LOAD", "1"))
WARM = pathlib.Path(os.environ["TEMP"]) / f"warm-{SIDE}"
STATE = {"version": 2, "profiles": {"default": {"id": "default", "name": "Personal", "color": "#007AFF", "icon": None, "createdAt": 1}}, "profileOrder": ["default"],
         "windows": [{"id": "w1", "profileId": "default", "incognito": False, "sidebarOpen": True, "frame": [20, 40, 960, 600], "createdAt": 1, "tabIds": [], "activeTabIds": {}}],
         "windowOrder": ["w1"], "focusedWindowId": "w1", "tabs": [], "groups": [], "splits": [], "closedTabs": [], "closedWindows": [], "closedGroups": [], "cleanedTabs": [],
         "settings": {"defaultProfileId": "default", "onboardingCompleted": True, "restoreSession": True, "warnBeforeQuitting": False, "warnBeforeClosingWindow": False, "cliControl": True}}


def blocker(control):
    try:
        return json.dumps(control("features.status").get("adBlocker"))[:160]
    except (OSError, RuntimeError, AttributeError) as problem:
        return repr(problem)[:120]


def stop_all(pids):
    for pid in pids:
        subprocess.run(["taskkill", "/F", "/PID", str(pid)], capture_output=True)


def warm():
    os.mkdir(WARM)
    (WARM / "session.json").write_text(json.dumps(STATE))
    (WARM / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
    control, child = start(WARM)
    control("new_tab", url=SITE + "read.html")
    time.sleep(30)
    state, everyone = blocker(control), family(child.pid)
    try:
        control("quit")
    except (OSError, RuntimeError) as problem:
        print("WARMQUIT", repr(problem)[:100], flush=True)
    until = time.monotonic() + 30
    while child.poll() is None and time.monotonic() < until:
        time.sleep(0.1)
    print("WARM", SIDE, "blocker", state, "exit", child.poll(), flush=True)
    stop_all(everyone)
    time.sleep(2)


def one(turn):
    seen.clear()
    ends.clear()
    data = pathlib.Path(os.environ["TEMP"]) / f"t{int(time.time())}"
    shutil.copytree(WARM, data)
    control, child = start(data)
    time.sleep(8)
    state, everyone = blocker(control), family(child.pid)
    load = [subprocess.Popen([sys.executable, "-c", "while True: pass"]) for _ in range(int((os.cpu_count() or 2) * LOAD))]
    time.sleep(4)
    opened = time.time()
    control("new_tab", url=SITE + "set.html")
    until = time.monotonic() + 20
    while time.monotonic() < until and not seen:
        time.sleep(0.02)
    control("bookmarks.addFolder", title="LateFolder")
    added = time.time()
    time.sleep(0.3)
    text = (data / "session.json").read_text(errors="replace")
    already = "set.html" in text
    began = time.monotonic()
    global control_now
    control_now = control
    began = time.monotonic()
    count, _, _, marks = sign_out(child.pid)
    sent = ends[0]
    left, next_look = [], 0
    while child.poll() is None and time.monotonic() - began < 60:
        if time.monotonic() - began >= next_look:
            left.append([round(time.monotonic() - began, 2), by_priority(child.pid)])
            next_look += 0.5 if next_look < 3 else 2
        time.sleep(0.02)
    gone = round(time.monotonic() - began, 2) if child.poll() is not None else None
    for one_load in load:
        one_load.kill()
    stop_all([child.pid, *everyone] if gone is None else everyone)
    time.sleep(1)
    files = {}
    for f in data.rglob("*"):
        try:
            at = f.stat().st_mtime
        except OSError:
            continue
        if f.is_file() and at >= opened and "Logs" not in f.parts and "Telemetry" not in f.parts:
            name = f.relative_to(data).as_posix()
            if not name.startswith("Chromium/") or name.endswith(("Bookmarks", "Preferences", "Local State", "Cookies")):
                files[name] = round(at - sent, 2)
    marks_file = "".join(f.read_text(errors="replace") for f in (data / "Chromium").rglob("Bookmarks"))
    steps = []
    for line in (OUT / f"{data.name}.log").read_text(errors="replace").splitlines():
        if "STAMP " in line:
            at, _, step = line.split("STAMP ", 1)[1].partition(" ")
            if at.isdigit() and -1.5 < int(at) / 1000 - sent < 6:
                steps.append([round(int(at) / 1000 - sent, 3), step])
    print("RESULT", json.dumps({"side": SIDE, "try": turn, "place": os.environ.get("PLACE"), "runner": os.environ.get("NUMBER"), "blocker": state, "windows": count, "tab_age_s": round(sent - opened, 2), "folder_age_s": round(sent - added, 2), "tab_saved_before": already, "save_took_s": round(marks[1] - marks[0], 2), "told_took_s": round(marks[2] - marks[1], 2), "gone_s": gone,
          "tab_kept": "set.html" in (data / "session.json").read_text(errors="replace"), "folder_kept": "LateFolder" in marks_file, "files": dict(sorted(files.items(), key=lambda x: x[1]))}), flush=True)
    print("LEFT", json.dumps({"side": SIDE, "way": WAY, "try": turn, "gone_s": gone, "raised": raised[-1:], "left": left}), flush=True)
    time.sleep(1)
    shutil.rmtree(data, ignore_errors=True)


if not WARM.exists():
    warm()
for turn in range(int(os.environ.get("FROM", "1")), int(os.environ.get("FROM", "1")) + TRIES):
    try:
        one(turn)
    except Exception as problem:
        print("RESULT", json.dumps({"side": SIDE, "try": turn, "problem": repr(problem)[:300]}), flush=True)
