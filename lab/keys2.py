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
folders = [
    extension("Popup", {"action": {"default_title": "Popup", "default_popup": "popup.html"}, "background": {"service_worker": "sw.js"}, "commands": {"_execute_action": {"suggested_key": {"default": "Ctrl+Shift+Y"}}}},
              {"popup.html": "<!doctype html><body style='width:260px;font:24px sans-serif;background:#ffd84d;padding:20px'>Extension popup<script src=popup.js></script>", "popup.js": TELL + "tell('popup')", "sw.js": TELL + READY.replace("NAME", "popup")}),
    extension("Click", {"action": {"default_title": "Click"}, "background": {"service_worker": "sw.js"},
                        "commands": {"_execute_action": {"suggested_key": {"default": "Ctrl+Shift+Period", "mac": "MacCtrl+Shift+Period"}}, "named": {"suggested_key": {"default": "Ctrl+Shift+9"}, "description": "Named command"}}},
              {"sw.js": TELL + READY.replace("NAME", "click") + "chrome.action.onClicked.addListener(t=>tell('clicked','&tab='+encodeURIComponent(t.url||'')));chrome.commands.onCommand.addListener(c=>tell('command','&name='+c));"}),
]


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
STUCK = "\\\\.\\pipe\\stuck-" + str(os.getpid()) if WIN and os.environ.get("STUCK") else ""
if STUCK:
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateNamedPipeW.restype = wintypes.HANDLE
    k.CreateNamedPipeW.argtypes = [wintypes.LPCWSTR] + [wintypes.DWORD] * 6 + [wintypes.LPVOID]
    k.ConnectNamedPipe.argtypes = [wintypes.HANDLE, wintypes.LPVOID]
args = [exe, "--no-onboarding", *([f"--log-file={STUCK}"] if STUCK else []), "--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", *([] if WIN else ["--use-mock-keychain"] if MAC else ["--password-store=basic"])]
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
while time.monotonic() < until and not ({h["what"] for h in hits} >= {"loaded", "ready-popup", "ready-click"}):
    time.sleep(0.2)
time.sleep(2)
if STUCK:
    stuck_pipe = k.CreateNamedPipeW(STUCK, 1, 0, 1, 0, 0, 0, None)
    stuck_heard = threading.Event()
    threading.Thread(target=lambda: (k.ConnectNamedPipe(stuck_pipe, None), stuck_heard.set()), daemon=True).start()
    rows = control("tabs.list")
    for t in (rows if isinstance(rows, list) else rows["tabs"]):
        control("activate_tab", tab=t["id"])
    stuck_heard.wait(10)
    print("RESULT", json.dumps({"side": SIDE, "Ardia is writing to the log that never answers": stuck_heard.is_set()}), flush=True)
    if not stuck_heard.is_set():
        child.kill()
        sys.exit("RESULT not measured: the log isn't stuck")
print("READY", SIDE, json.dumps([h for h in hits if h["what"] != "page"]), flush=True)
try:
    listed = control("extensions.list")
    print("LISTED", json.dumps(listed)[:700], flush=True)
except RuntimeError as problem:
    print("LISTED", problem, flush=True)
if not {h["what"] for h in hits} >= {"loaded", "ready-popup", "ready-click"}:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
    sys.exit("RESULT not measured: the test extensions didn't load")
left, top, right, bottom = window(child.pid)
print("WINDOW", left, top, right, bottom, flush=True)
WANT = {"ctrl+shift+y": "popup", "ctrl+shift+period": "clicked", "ctrl+shift+9": "command"}
for place in ("page", "address"):
    for key, want in WANT.items():
        for turn in range(1, TRIES + 1):
            window(child.pid)
            click(right - 120, bottom - 90)
            time.sleep(0.7)
            if place == "address":
                chord("ctrl+l")
                time.sleep(0.7)
            hits.clear()
            chord(key)
            time.sleep(1.6)
            got = [h for h in hits]
            if turn == 1:
                shot(f"{SIDE}-{place}-{want}.png")
            print("RESULT", json.dumps({"side": SIDE, "focus": place, "key": key, "want": want, "try": turn, "fired": sum(1 for h in got if h["what"] == want), "page_saw": sum(1 for h in got if h["what"] == "page"), "other": [h for h in got if h["what"] not in (want, "page")]}), flush=True)
            chord("Escape")
            time.sleep(0.4)


def press(key):
    hits.clear()
    chord(key)
    time.sleep(1.6)
    return {"fired": sum(1 for h in hits if h["what"] == WANT[key]), "page_saw": sum(1 for h in hits if h["what"] == "page")}


def in_page(part, code):
    out = subprocess.run(["node", str(pathlib.Path(__file__).with_name("cdp.mjs")), PORT, part, code], capture_output=True, text=True, timeout=30)
    return (out.stdout + out.stderr).strip()[:300]


def recording(on):
    return in_page("extensions/shortcuts", f"new Promise(r=>chrome.developerPrivate.setShortcutHandlingSuspended({str(on).lower()},()=>r('set {on}')))")


test_tab = [t for t in (lambda r: r if isinstance(r, list) else r["tabs"])(control("tabs.list")) if SITE in (t.get("url") or "")][0]["id"]
control("new_tab", url=SITE + "/go-to-shortcuts")
time.sleep(2)
print("SHORTCUTS", in_page("go-to-shortcuts", "goto chrome://extensions/shortcuts"), flush=True)
time.sleep(4)
for on in () if os.environ.get("INACTIVE") else (True, False):
    state = recording(on)
    for key in WANT:
        window(child.pid)
        click(right - 60, bottom - 60)
        time.sleep(0.5)
        print("RESULT", json.dumps({"side": SIDE, "focus": "shortcuts page", "recording": on, "set": state, "key": key, **press(key)}), flush=True)
        if on and key == "ctrl+shift+y":
            shot(f"{SIDE}-recording.png")
        chord("Escape")
        time.sleep(0.4)
if os.environ.get("FILM") == "recording":
    grab = ["-f", "gdigrab", "-framerate", "60", "-i", "desktop"] if WIN else ["-f", "x11grab", "-framerate", "60", "-video_size", "1100x760", "-i", ":77"]
    film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", *grab, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart", str(OUT / f"{SIDE}.mp4")], stdin=subprocess.PIPE)
    window(child.pid)
    spot = json.loads(in_page("extensions/shortcuts", """(()=>{const all=[];const walk=r=>{for(const e of r.querySelectorAll('*')){if(e.localName==='cr-shortcut-input')all.push(e);if(e.shadowRoot)walk(e.shadowRoot)}};walk(document);const last=all[all.length-1];const b=last?.shadowRoot?.querySelector('cr-icon-button,#edit');b?.scrollIntoView();const r=b?.getBoundingClientRect();return JSON.stringify([screenX+r.x+r.width/2,screenY+r.y+r.height/2])})()"""))
    print("EDIT", spot, flush=True)
    if os.environ.get("INACTIVE"):
        chord("ctrl+l")
        time.sleep(0.8)
        chord("Escape")
        time.sleep(0.5)
    STATE_JS = """(()=>{let e=document.activeElement;const path=[];while(e){path.push(e.localName);e=e.shadowRoot?.activeElement}return JSON.stringify([path.includes('cr-shortcut-input'),path.slice(-3)])})()"""
    for clicks in range(1, 4):
        click(round(spot[0]), round(spot[1]))
        time.sleep(1.2)
        state = json.loads(in_page("extensions/shortcuts", STATE_JS))
        print("CAPTURE", SIDE, "clicks", clicks, state, flush=True)
        if state[0]:
            break
    shot(f"{SIDE}-waiting.png")
    hits.clear()
    RECKEY = os.environ.get("RECKEY", "ctrl+shift+9")
    chord(RECKEY)
    time.sleep(2.5)
    print("RESULT", json.dumps({"side": SIDE, "recorded by hand": RECKEY, "extension_ran": sum(1 for h in hits if h["what"] == WANT[RECKEY])}), flush=True)
    print("SHOWN", in_page("extensions/shortcuts", """(()=>{const out=[];const walk=r=>{for(const e of r.querySelectorAll('*')){if(e.localName==='cr-shortcut-input'){const i=e.shadowRoot?.querySelector('cr-input,input');out.push([i?.value??null,i?.errorMessage??''])}if(e.shadowRoot)walk(e.shadowRoot)}};walk(document);return JSON.stringify(out)})()"""), flush=True)
    shot(f"{SIDE}-recorded.png")
    film.communicate(b"q")
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
    sys.exit(0)
control("activate_tab", tab=test_tab)
time.sleep(1)
ran = ""
window(child.pid)
click(right - 120, bottom - 90)
grab = ["-f", "gdigrab", "-framerate", "60", "-i", "desktop"] if WIN else ["-f", "x11grab", "-framerate", "60", "-video_size", "1100x760", "-i", ":77"]
film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", *grab, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart", str(OUT / f"{SIDE}.mp4")], stdin=subprocess.PIPE)
time.sleep(1.5)
for key in ("ctrl+shift+period", "ctrl+shift+9", "ctrl+shift+y"):
    chord(key)
    time.sleep(2.5)
film.communicate(b"q")
print("FILM", film.returncode, flush=True)
if WIN:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)], capture_output=True)
else:
    child.terminate()
