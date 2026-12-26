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


def start(data, url):
    env = dict(os.environ)
    return subprocess.Popen([APP, "--no-first-run", "--no-default-browser-check", "--password-store=basic", f"--user-data-dir={data}", url], env=env, stdin=subprocess.DEVNULL, stdout=open(OUT / "app.log", "ab"), stderr=subprocess.STDOUT)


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
    for message, first in ((0x11, 0), (0x16, 1)):
        for h in handles:
            answers.append(user.SendMessageTimeoutW(h, message, first, 0x80000000 - (1 << 32) if ctypes.sizeof(ctypes.c_void_p) == 4 else 0x80000000, 2, 5000, None))
    return len(handles), sum(1 for a in answers if a)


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
            for pid in [child.pid] if way.endswith("-main") else [p for p in everyone if p not in helper(child.pid)] if way.endswith("-sparing") else everyone:
                try:
                    os.kill(pid, how)
                except ProcessLookupError:
                    pass


def helper(pid):
    rows = [l.split(None, 1) for l in subprocess.run(["ps", "-axo", "pid=,args="], capture_output=True, text=True).stdout.splitlines()]
    mine = set(family(pid))
    return [int(r[0]) for r in rows if int(r[0]) in mine and "network.mojom.NetworkService" in r[1]]


def there(pid):
    try:
        os.kill(pid, 0)
        return subprocess.run(["ps", "-o", "stat=", "-p", str(pid)], capture_output=True, text=True).stdout.strip()[:1] not in ("", "Z")
    except OSError:
        return False


def one(way, wait_s, turn):
    global phase
    phase = "before"
    seen.clear()
    data = pathlib.Path.home() / f"c{int(time.time())}"
    os.mkdir(data)
    child = start(data, SITE + "first.html")
    time.sleep(8)
    seen.clear()
    subprocess.run([APP, "--password-store=basic", f"--user-data-dir={data}", SITE + "set.html"], capture_output=True, timeout=30)
    until = time.monotonic() + 15
    while time.monotonic() < until and not any(s["set"] == "true" for s in seen):
        time.sleep(0.02)
    first = next((s for s in seen if s["set"] == "true"), {})
    everyone, network, network_gone = family(child.pid), helper(child.pid), None
    time.sleep(wait_s)
    began = time.monotonic()
    end(way, child, everyone)
    while child.poll() is None and time.monotonic() - began < 12:
        if network_gone is None and not any(there(p) for p in network):
            network_gone = round(time.monotonic() - began, 3)
        time.sleep(0.001)
    main_gone = round(time.monotonic() - began, 3)
    for pid in everyone:
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass
    time.sleep(2)
    phase = "after"
    again = start(data, SITE + "read.html")
    until = time.monotonic() + 25
    while time.monotonic() < until and not any(s["phase"] == "after" for s in seen):
        time.sleep(0.05)
    read = next((s for s in seen if s["phase"] == "after"), {})
    print("RESULT", json.dumps({"app": "chrome", "way": way, "wait_s": wait_s, "try": turn, "set": first.get("cookie", ""), "read_page": bool(read), "main_gone": main_gone, "network_gone": network_gone, "network_processes": len(network), "cookie_back": "late=1" in read.get("cookie", ""), "storage_back": read.get("storage") == "1"}), flush=True)
    for pid in family(again.pid)[::-1]:
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass
    time.sleep(1)
    shutil.rmtree(data, ignore_errors=True)


WAYS = ["term-main", "hup-main", "term-all", "hup-all", "both-all", "term-sparing"]
for turn in range(1, TRIES + 1):
    for way in WAYS:
        for wait_s in [float(w) for w in os.environ.get("WAITS", "0.3,6").split(",")]:
            try:
                one(way, wait_s, turn)
            except Exception as problem:
                print("RESULT", json.dumps({"os": sys.platform, "way": way, "wait_s": wait_s, "try": turn, "problem": repr(problem)[:300]}), flush=True)
