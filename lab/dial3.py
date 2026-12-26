import http.server, json, os, pathlib, socket, socketserver, subprocess, sys, threading, time, urllib.parse
APP, OUT, SIDE = sys.argv[1], pathlib.Path(sys.argv[2]), sys.argv[3]
TRIES, WIN, MAC = int(os.environ.get("TRIES", "3")), os.name == "nt", sys.platform == "darwin"
OUT.mkdir(parents=True, exist_ok=True)
hits = []
ran = ""
PAGE = """<!doctype html><title>keys</title><body style="font:28px sans-serif;margin:40px"><h1>Test page</h1><input id=i style="font:28px sans-serif;width:380px" autofocus>
<p id=got style="color:#b00020"></p><p id=ran style="color:#0a7a33;font-weight:bold"></p>
<script>addEventListener("keydown",e=>{if(!["Control","Shift","Alt"].includes(e.key))got.textContent="The page got the key "+(e.ctrlKey?"Ctrl+":"")+(e.shiftKey?"Shift+":"")+e.code.replace(/Key|Digit/,"")},true);
setInterval(async()=>{ran.textContent=await(await fetch("/ran")).text()},200);addEventListener("keydown",e=>{if(!["Control","Shift","Alt"].includes(e.key))fetch("/hit?what=page&key="+encodeURIComponent(e.code)+"&repeat="+e.repeat)},true);fetch("/hit?what=loaded")</script>"""


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        global ran
        if url.path == "/hit":
            hits.append({k: v[0] for k, v in urllib.parse.parse_qs(url.query).items()})
            ran = {"popup": "The extension's popup opened", "clicked": "The extension was activated", "command": "The extension's own command ran"}.get(hits[-1]["what"], ran)
        self.send_response(200)
        self.send_header("content-type", "text/html")
        self.send_header("cache-control", "no-store")
        self.send_header("access-control-allow-origin", "*")
        self.end_headers()
        self.wfile.write(b"ok" if url.path == "/hit" else ran.encode() if url.path == "/ran" else PAGE.encode())

    def log_message(self, *_):
        pass


class Local(http.server.ThreadingHTTPServer):
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


server = Local(("127.0.0.1", 0), Site)
threading.Thread(target=server.serve_forever, daemon=True).start()
SITE = f"http://127.0.0.1:{server.server_port}"
root = pathlib.Path.home().resolve() / f"k{int(time.time())}"
root.mkdir()


def extension(name, manifest, files):
    folder = root / name
    folder.mkdir()
    (folder / "manifest.json").write_text(json.dumps({"manifest_version": 3, "name": name, "version": "1.0", "host_permissions": ["http://127.0.0.1/*"], **manifest}))
    for file, text in files.items():
        (folder / file).write_text(text.replace("SITE", SITE))
    return str(folder)


TELL = "const tell=(what,more='')=>fetch('SITE/hit?what='+what+more);"
READY = "chrome.commands.getAll(c=>tell('ready-NAME','&bound='+encodeURIComponent(c.map(x=>x.name+'='+x.shortcut).join(' '))));"
folders = [extension("Tabs", {"chrome_url_overrides": {"newtab": "tab.html"}}, {"tab.html": "<!doctype html><title>dial</title><style>body{font:40px sans-serif;margin:60px;background:#e8f0ff;height:4000px}</style><h1>A new tab page</h1><p>Top</p><script src=tab.js></script>", "tab.js": "addEventListener('keydown',e=>fetch('SITE/hit?what=page&key='+encodeURIComponent(e.code)));addEventListener('scroll',()=>fetch('SITE/hit?what=scroll&y='+Math.round(scrollY)))"})]


class Control:
    def __init__(self, data):
        if WIN:
            node = subprocess.Popen(["node", str(pathlib.Path(__file__).with_name("pipe.mjs")), str(data)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(OUT / "pipe.log", "ab"))
            time.sleep(0.7)

            def write(line):
                node.stdin.write(line)
                node.stdin.flush()
            self.read, self.write = lambda: os.read(node.stdout.fileno(), 1 << 16), write
        else:
            s = socket.socket(socket.AF_UNIX)
            s.settimeout(20)
            s.connect(str(data / "ArdiaControl.sock"))
            self.read, self.write = lambda: s.recv(1 << 16), s.sendall
        self.rest, self.n = b"", 0
        self("hello", protocol=4)

    def __call__(self, method, **params):
        self.n += 1
        self.write((json.dumps({"id": self.n, "method": method, "params": params}) + "\n").encode())
        while True:
            while b"\n" in self.rest:
                line, self.rest = self.rest.split(b"\n", 1)
                reply = json.loads(line)
                if reply.get("id") == self.n or (reply.get("id") is None and reply.get("error")):
                    if reply.get("error"):
                        raise RuntimeError(f"{method}: {reply['error']}")
                    return reply.get("result")
            chunk = self.read()
            if not chunk:
                raise RuntimeError(f"{method}: closed")
            self.rest += chunk


if WIN:
    import ctypes
    from ctypes import wintypes
    user = ctypes.WinDLL("user32", use_last_error=True)
    user.SetProcessDPIAware()
    VK = {"ctrl": 0x11, "shift": 0x10, "y": 0x59, "period": 0xBE, "9": 0x39, "l": 0x4C, "Escape": 0x1B}

    def chord(text):
        codes = [VK[k] for k in text.split("+")]
        for code in codes:
            user.keybd_event(code, user.MapVirtualKeyW(code, 0), 0, 0)
            time.sleep(0.04)
        for code in reversed(codes):
            user.keybd_event(code, user.MapVirtualKeyW(code, 0), 2, 0)
            time.sleep(0.04)

    def click(x, y):
        user.SetCursorPos(x, y)
        time.sleep(0.15)
        user.mouse_event(2, 0, 0, 0, 0)
        time.sleep(0.05)
        user.mouse_event(4, 0, 0, 0, 0)

    def window(pid):
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def each(h, _):
            owner, r = wintypes.DWORD(), wintypes.RECT()
            user.GetWindowThreadProcessId(h, ctypes.byref(owner))
            user.GetWindowRect(h, ctypes.byref(r))
            if owner.value == pid and user.IsWindowVisible(h):
                found.append(((r.right - r.left) * (r.bottom - r.top), h, r.left, r.top, r.right, r.bottom))
            return True
        user.EnumWindows(each, 0)
        best = max(found)
        user.SetForegroundWindow(best[1])
        return best[2:]

    def shot(name):
        from PIL import ImageGrab
        ImageGrab.grab().save(OUT / name)
elif MAC:
    import AppKit
    import Quartz
    CODES = {"cmd": 55, "shift": 56, "ctrl": 59, "y": 16, "period": 47, "9": 25, "l": 37, "Escape": 53}
    FLAGS = {"cmd": Quartz.kCGEventFlagMaskCommand, "shift": Quartz.kCGEventFlagMaskShift, "ctrl": Quartz.kCGEventFlagMaskControl}

    def chord(text):
        held, keys = 0, text.split("+")
        for down, order in ((True, keys), (False, keys[::-1])):
            for key in order:
                if key in FLAGS:
                    held = held | FLAGS[key] if down else held & ~FLAGS[key]
                event = Quartz.CGEventCreateKeyboardEvent(None, CODES[key], down)
                Quartz.CGEventSetFlags(event, held)
                Quartz.CGEventPost(Quartz.kCGHIDEventTap, event)
                time.sleep(0.04)

    def click(x, y):
        for kind in (Quartz.kCGEventMouseMoved, Quartz.kCGEventLeftMouseDown, Quartz.kCGEventLeftMouseUp):
            Quartz.CGEventPost(Quartz.kCGHIDEventTap, Quartz.CGEventCreateMouseEvent(None, kind, (x, y), Quartz.kCGMouseButtonLeft))
            time.sleep(0.12)

    def window(pid):
        app = AppKit.NSRunningApplication.runningApplicationWithProcessIdentifier_(pid)
        if app is not None and not app.isActive():
            app.activateWithOptions_(AppKit.NSApplicationActivateIgnoringOtherApps)
            time.sleep(0.6)
        rows = Quartz.CGWindowListCopyWindowInfo(Quartz.kCGWindowListOptionOnScreenOnly, Quartz.kCGNullWindowID)
        mine = [w["kCGWindowBounds"] for w in rows if w["kCGWindowOwnerPID"] == pid and w["kCGWindowLayer"] == 0]
        b = max(mine, key=lambda b: b["Width"] * b["Height"])
        return int(b["X"]), int(b["Y"]), int(b["X"] + b["Width"]), int(b["Y"] + b["Height"])

    def shot(name):
        subprocess.run(["screencapture", "-x", str(OUT / name)])
else:
    def xdo(*args):
        return subprocess.run(["xdotool", *map(str, args)], capture_output=True, text=True).stdout.strip()

    def chord(text):
        xdo("key", text)

    def click(x, y):
        xdo("mousemove", x, y)
        time.sleep(0.15)
        xdo("click", 1)

    def window(pid):
        rows = dict(line.split("=") for line in xdo("getwindowgeometry", "--shell", xdo("getactivewindow")).splitlines())
        x, y, w, h = (int(rows[k]) for k in ("X", "Y", "WIDTH", "HEIGHT"))
        return x, y, x + w, y + h

    def shot(name):
        subprocess.run(["import", "-window", "root", str(OUT / name)])

data = root / "d"
data.mkdir(**({} if WIN else {"mode": 0o700}))
(data / "session.json").write_text(json.dumps({"version": 2, "profiles": {"default": {"id": "default", "name": "Personal", "color": "#007AFF", "icon": None, "createdAt": 1}}, "profileOrder": ["default"],
    "windows": [{"id": "w1", "profileId": "default", "incognito": False, "sidebarOpen": True, "frame": [20, 40, 960, 640], "createdAt": 1, "tabIds": [], "activeTabIds": {}}],
    "windowOrder": ["w1"], "focusedWindowId": "w1", "tabs": [], "groups": [], "splits": [], "closedTabs": [], "closedWindows": [], "closedGroups": [], "cleanedTabs": [],
    "settings": {"defaultProfileId": "default", "onboardingCompleted": True, "restoreSession": True, "warnBeforeQuitting": False, "warnBeforeClosingWindow": False, "cliControl": True}}))
(data / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
exe = str(pathlib.Path(APP) / "Ardia.exe") if WIN else APP
args = [exe, "--no-onboarding", "--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", *([] if WIN else ["--use-mock-keychain"] if MAC else ["--password-store=basic"])]
PORT = "9333"
if not WIN:
    args += [f"--remote-debugging-port={PORT}", "--remote-allow-origins=*"]
child = subprocess.Popen(args, cwd=APP if WIN else None, env=dict(os.environ, ARDIA_DATA_DIR=str(data), ARDIA_REMOTE_DEBUGGING_PORT=PORT, ARDIA_TEST_TELEMETRY_ENDPOINT="http://127.0.0.1:9/x"), stdin=subprocess.DEVNULL, stdout=open(OUT / f"{SIDE}.log", "ab"), stderr=subprocess.STDOUT)
control, last = None, None
for _ in range(80):
    time.sleep(0.5)
    try:
        control = Control(data)
        control("status")
        break
    except (OSError, RuntimeError, ValueError) as problem:
        control, last = None, problem
if control is None:
    sys.exit(f"RESULT no answer {last!r}")
control("new_tab", url=SITE + "/")
until = time.monotonic() + 20
while time.monotonic() < until and not ({h["what"] for h in hits} >= {"loaded"}):
    time.sleep(0.2)
time.sleep(2)
print("READY", SIDE, json.dumps([h for h in hits if h["what"] != "page"]), flush=True)
try:
    listed = control("extensions.list")
    print("LISTED", json.dumps(listed)[:700], flush=True)
except RuntimeError as problem:
    print("LISTED", problem, flush=True)
if not {h["what"] for h in hits} >= {"loaded"}:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
    sys.exit("RESULT not measured: the test extensions didn't load")
subprocess.run(["setxkbmap", "us"], check=True)
CLIP = "clipboard-text"
OVER, SIDE_BAR = (650, 450), (90, 500)


def tabs():
    rows = control("tabs.list")
    return rows if isinstance(rows, list) else rows["tabs"]


def active():
    return next((t for t in tabs() if t.get("active")), {})


def tree(win):
    out = subprocess.run(["xwininfo", "-id", str(win), "-tree"], capture_output=True, text=True).stdout
    return [l.strip() for l in out.splitlines() if l.strip().startswith("0x") or "Parent" in l or "xwininfo:" in l][:8]


def shown():
    for _ in range(3):
        try:
            bar = control("omnibox.state") if OMNI else None
            return bar
        except RuntimeError:
            break
    return None


OMNI = False
subprocess.Popen(["xclip", "-selection", "clipboard", "-i"], stdin=subprocess.PIPE).communicate(CLIP.encode())


def picture(name):
    shot(name)
    out = subprocess.run(["convert", str(OUT / name), "-crop", "740x110+330+25", "+repage", "-format", "%k", "info:"], capture_output=True, text=True).stdout
    return out


def region(name):
    return subprocess.run(["convert", str(OUT / name), "-crop", "760x105+320+28", "+repage", "rgba:-"], capture_output=True).stdout


def trial(kind, key, where, turn):
    window(child.pid)
    if kind == "dial":
        xdo("mousemove", *where)
        time.sleep(0.4)
        chord("ctrl+t")
        time.sleep(2)
        if turn == 1 and key == "ctrl+l":
            print("PAGE", SIDE, kind, active().get("url"), active().get("title"), flush=True)
    elif kind == "dial-clicked":
        chord("ctrl+t")
        time.sleep(1.5)
        click(*where)
        time.sleep(0.8)
    else:
        control("new_tab", url=SITE + "/")
        time.sleep(1.8)
        xdo("mousemove", *where)
        time.sleep(0.6)
        if kind == "page-clicked":
            click(*where)
            time.sleep(0.6)
    before = f"{SIDE}-{kind}-{where[0]}-{key}-{turn}-a.png"
    after = before.replace("-a.png", "-b.png")
    focus = xdo("getwindowfocus", "-f")
    shot(before)
    hits.clear()
    chord(key)
    time.sleep(1.4)
    shot(after)
    then = xdo("getwindowfocus", "-f")
    opened = region(before) != region(after)
    print("RESULT", json.dumps({"side": SIDE, "page": kind, "pointer": "page" if where == OVER else "sidebar", "key": key, "try": turn, "bar changed": opened, "page saw": [h.get("key") for h in hits if h["what"] == "page"], "scrolled to": ([h.get("y") for h in hits if h["what"] == "scroll"] or [0])[-1], "focus": [hex(int(focus or 0)), hex(int(then or 0))], "url": (active().get("url") or "")[:40]}), flush=True)
    if turn == 1 and key == "ctrl+l":
        print("TREE", SIDE, kind, json.dumps(tree(focus)), flush=True)
    chord("Escape")
    time.sleep(0.3)
    chord("Escape")
    time.sleep(0.3)
    if (active().get("url") or "").startswith("chrome") or kind.startswith("page"):
        control("close_tab", tab=active()["id"])
    time.sleep(0.8)


def film():
    window(child.pid)
    clip = OUT / f"{SIDE}-raw.mp4"
    camera = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-framerate", "60", "-video_size", "1100x760", "-i", ":77", "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(clip)], stdin=subprocess.PIPE)
    time.sleep(1.5)
    start, notes = time.monotonic(), []

    def note(text):
        notes.append((time.monotonic() - start, text))
    for name, key, where in (("Ctrl+V", "ctrl+v", OVER), ("Ctrl+L", "ctrl+l", OVER), ("the letter g", "g", OVER), ("Ctrl+V", "ctrl+v", SIDE_BAR)):
        xdo("mousemove", *where)
        spot = "over the page" if where == OVER else "over the sidebar"
        note(f"Ctrl+T, pointer {spot}")
        chord("ctrl+t")
        time.sleep(1.4)
        note(f"Pressed {name}, pointer {spot}")
        chord(key)
        time.sleep(2.0)
        chord("Escape")
        time.sleep(0.4)
        if (active().get("url") or "").startswith("chrome"):
            control("close_tab", tab=active()["id"])
        time.sleep(0.7)
    end = time.monotonic() - start
    camera.communicate(b"q")
    (OUT / f"{SIDE}-notes.json").write_text(json.dumps({"notes": notes, "end": end, "lead": 1.5}))
    print("STEP film", SIDE, camera.returncode, round(end, 1), flush=True)


try:
    film()
    for turn in range(1, 3):
        for kind, where in (("dial", OVER), ("dial", SIDE_BAR), ("dial-clicked", OVER)):
            for key in ("space", "Down", "Next", "g", "ctrl+l", "ctrl+v"):
                trial(kind, key, where, turn)
    for key in ("space", "g", "ctrl+l"):
        trial("page", key, OVER, 1)
finally:
    child.kill()
