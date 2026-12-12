import json, os, shutil, socket, subprocess, sys, time

HOME = os.path.expanduser("~")
DATA = os.path.join(HOME, "f8d", sys.argv[2] if len(sys.argv) > 2 else "a")
KIT = os.path.dirname(os.path.abspath(__file__))
SOCK = os.path.join(DATA, "ArdiaControl.sock")
CHROMIUM_URL = "http://127.0.0.1:8711/player.html"
WEBKIT_URL = "http://127.0.0.1:8712/webkit.html"


class Client:
    def __init__(self):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(30)
        self.s.connect(SOCK)
        self.buf = b""
        self.n = 0

    def call(self, method, params=None):
        self.n += 1
        self.s.sendall((json.dumps({"id": self.n, "method": method, "params": params or {}}) + "\n").encode())
        while True:
            while b"\n" not in self.buf:
                chunk = self.s.recv(1 << 20)
                if not chunk:
                    raise RuntimeError("socket closed")
                self.buf += chunk
            line, self.buf = self.buf.split(b"\n", 1)
            msg = json.loads(line)
            if msg.get("id") == self.n:
                if "error" in msg:
                    raise RuntimeError(f"{method}: {msg['error']}")
                return msg.get("result")


def seed():
    if os.path.isdir(DATA):
        shutil.rmtree(DATA)
    os.makedirs(DATA)
    now = int(time.time() * 1000)
    with open(os.path.join(DATA, "onboarding.json"), "w") as f:
        json.dump({"startedAt": now, "completedAt": now, "version": 1}, f)
    with open(os.path.join(DATA, "telemetry.json"), "w") as f:
        json.dump({"sharing": False, "installId": None, "decidedAt": now, "askDoneAt": now}, f)


def servers():
    for port in (8711, 8712):
        subprocess.Popen([sys.executable, "-m", "http.server", str(port), "--bind", "127.0.0.1", "--directory", KIT],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def launch(app, tap):
    os.makedirs(tap, exist_ok=True)
    env = dict(os.environ)
    if not os.environ.get("VISIBLE"):
        env["ARDIA_BACKGROUND"] = "1"
    env.update({"ARDIA_DATA_DIR": DATA, "ARDIA_TEST_INPUT": "1", "ARDIA_FRAME_TAP": tap,
                "ARDIA_LOG": os.environ.get("ARDIA_LOG", "info")})
    exe_dir = os.path.join(app, "Contents", "MacOS")
    exe = os.path.join(exe_dir, "ardia")
    log = open(os.path.join(os.path.dirname(DATA), os.path.basename(DATA) + ".log"), "w")
    subprocess.Popen([exe] + ([] if os.environ.get("VISIBLE") else ["--background"]) + ["--data-dir", DATA], env=env, stdout=log, stderr=log,
                     stdin=subprocess.DEVNULL, start_new_session=True)
    end = time.time() + 60
    while time.time() < end:
        if os.path.exists(SOCK):
            try:
                c = Client()
                c.call("hello", {"protocol": 1})
                return c
            except Exception:
                pass
        time.sleep(0.5)
    raise RuntimeError("no socket")


def tabs(c):
    return c.call("tabs.list", {})


def key(c, k, window=None):
    params = {"actions": [{"type": "key", "key": k, "native": True}]}
    if window:
        params["window"] = window
    return c.call("input", params)


def title_of(c, url):
    for t in flat(tabs(c)):
        if t.get("url", "").startswith(url):
            return t.get("title")


def flat(listing):
    if isinstance(listing, dict):
        for key in ("tabs", "windows"):
            if key in listing:
                out = []
                for item in listing[key]:
                    out.extend(flat(item) if "tabs" in item else [item])
                return out
    return listing if isinstance(listing, list) else []


if __name__ == "__main__":
    mode = sys.argv[1]
    if mode == "start":
        seed()
        if len(sys.argv) > 4:
            servers()
        c = launch(sys.argv[3], os.path.join(HOME, "f8d", (sys.argv[2] if len(sys.argv) > 2 else "a") + "-tap"))
        print(json.dumps(c.call("methods", {}))[:3000])
    if mode == "scenario":
        c = Client()
        player, other = sys.argv[3], sys.argv[4]
        steps = sys.argv[5].split(",") if len(sys.argv) > 5 else ["space", "ctrl-tab", "ctrl-shift-tab", "space", "k"]
        def state():
            p = c.call("tabs.get", {"tab": player})
            o = c.call("tabs.get", {"tab": other})
            return {"player": (p.get("title"), p.get("active"), p.get("engine")), "other": (o.get("title"), o.get("active"), o.get("engine"))}
        print("start", state(), flush=True)
        for step in steps:
            if step.startswith("wait"):
                time.sleep(float(step[4:] or 1))
                continue
            if step.startswith("act:"):
                c.call("apply", {"ops": [{"op": "tab.activate", "tab": step[4:]}]})
            else:
                print(" ", step, c.call("input", {"actions": [{"type": "key", "key": step, "native": True}]}), flush=True)
            time.sleep(float(os.environ.get("GAP", "1.2")))
            print(step, state(), flush=True)
    if mode == "film":
        import base64
        c = Client()
        player, other, out = sys.argv[3], sys.argv[4], sys.argv[5]
        os.makedirs(out, exist_ok=True)
        labels = {"space": "Space", "k": "K", "cmd-1": "Cmd+1  (back to the Chromium player)", "cmd-2": "Cmd+2  (switch to the WebKit tab)"}
        steps = sys.argv[6].split(",")
        record = []
        def shot(i, label):
            p = c.call("tabs.get", {"tab": player})
            active = "Chromium player" if p.get("active") else "WebKit tab"
            r = c.call("tabs.screenshot", {"tab": player, "format": "png", "scale": 0.5})
            path = os.path.join(out, f"{i:02d}.png")
            with open(path, "wb") as f:
                f.write(base64.b64decode(r["data"]))
            record.append({"image": path, "step": label, "active": active, "title": p.get("title")})
            print(i, label, active, p.get("title"), flush=True)
        shot(0, "start: Chromium player has the keyboard")
        for i, step in enumerate(steps, 1):
            c.call("input", {"actions": [{"type": "key", "key": step, "native": True}]})
            time.sleep(float(os.environ.get("GAP", "1.5")))
            shot(i, "pressed " + labels.get(step, step))
        with open(os.path.join(out, "steps.json"), "w") as f:
            json.dump(record, f, indent=1)
    if mode == "repl":
        c = Client()
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            method, _, rest = line.partition(" ")
            try:
                print(json.dumps(c.call(method, json.loads(rest) if rest else {}), indent=1)[:6000], flush=True)
            except Exception as e:
                print("ERR", e, flush=True)
