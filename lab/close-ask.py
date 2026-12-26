import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().replace('"pipe.mjs"', '"pipe-from.mjs"').split("\nleft, top, right, bottom = window(")[0]
def swap(old, new, count=1):
    global source
    assert source.count(old) == count, (old, source.count(old))
    source = source.replace(old, new)
swap('{"loaded", "ready-popup", "ready-click"}', '{"loaded"}', 2)
swap('"--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", ', '')
a = source.index('PAGE = """'); b = source.index('\n\n\nclass Site')
source = source[:a] + '''GO = []


def page(path):
    if path == "/go":
        return b"yes" if GO else b"no"
    body = {"/form": "<h1>A form with changes</h1><input id=i value='not saved yet'><script>addEventListener('beforeunload',e=>{fetch('/hit?what=asked',{keepalive:true});e.preventDefault();e.returnValue='x'})</script>",
            "/hang": "<h1>A form that hangs</h1><input id=i value='not saved yet'><script>addEventListener('beforeunload',e=>{e.preventDefault();e.returnValue='x'});setInterval(async()=>{if(await(await fetch('/go')).text()==='yes')for(;;);},200)</script>", "/files": "<h1>Files</h1><p id=s>waiting</p><script>const t=setInterval(async()=>{if(await(await fetch('/go')).text()==='yes'){clearInterval(t);s.textContent='downloading';location='/big.zip'}},200)</script>"}.get(path, "<h1>start</h1>")
    return ("<!doctype html><title>" + (path[1:] or "start") + "</title><style>body{font:28px sans-serif;margin:60px}input{font:28px sans-serif}</style>" + body + "<script>fetch('/hit?what=loaded')</script>").encode()''' + source[b:]
swap('PAGE.encode()', 'page(url.path)')
swap('''        self.send_response(200)
''', '''        if url.path == "/big.zip":
            self.send_response(200)
            self.send_header("content-type", "application/zip")
            self.send_header("content-disposition", "attachment; filename=big.zip")
            self.send_header("content-length", "60000000")
            self.end_headers()
            try:
                for _ in range(600):
                    self.wfile.write(b"x" * 100000)
                    time.sleep(0.25)
            except OSError:
                pass
            return
        self.send_response(200)
''')
exec(compile(source, "keys.py", "exec"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "kit/scripts/agent"))
import real_input as ri
platform, Screen = ri.PLATFORMS[sys.platform]
hand = ri.Hand(Screen(), platform, child.pid, wait=15)
START = time.monotonic()


def rows(method, key):
    found = control(method)
    return found if isinstance(found, list) else found.get(key) or found.get("items")


USED = [0]


class Call(threading.Thread):
    def __init__(self, name, method, **params):
        super().__init__(daemon=True)
        self.what, self.method, self.params, self.answer, self.took = name, method, params, None, None
        USED[0] += 1
        os.environ["PIPE_FROM"] = str(USED[0])
        self.link = Control(data)
        self.began = time.monotonic()
        self.start()

    def run(self):
        while self.took is None:
            try:
                self.answer = self.link(self.method, **self.params)
            except (TimeoutError, socket.timeout):
                self.link.n -= 1
                self.link.write = lambda _: None
                continue
            except Exception as problem:
                self.answer = str(problem)
            self.took = round(time.monotonic() - self.began, 1)

    def say(self, wait, note):
        self.join(wait)
        print("RESULT", json.dumps({"side": SIDE, "call": self.what, "note": note, "answered after": self.took, "answer": str(self.answer)[:260] if self.took is not None else f"nothing within {wait} s"}), flush=True)


def film(name, seconds):
    if MAC:
        rolling = subprocess.Popen(["screencapture", "-v", "-V", str(seconds), "-x", str(OUT / f"{name}.mov")])
        time.sleep(2)
        return lambda: rolling.wait(timeout=60)
    rolling = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "gdigrab", "-framerate", "60", "-i", "desktop", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart", str(OUT / f"{name}.mp4")], stdin=subprocess.PIPE)
    time.sleep(1.2)
    return lambda: rolling.communicate(b"q")


def key(name):
    try:
        ri.run(child.pid, ["key", name])
    except ri.Miss as problem:
        print("STEP key", name, problem, flush=True)


LEAVE = (571, 302)


def press(at):
    _, (x0, y0, _, _) = hand.still_window()
    click(x0 + at[0], y0 + at[1])


def open_windows():
    return sorted({t.get("window") or t.get("windowId") for t in rows("tabs.list", "tabs")})


def behind():
    where = open_windows()[0]
    control("windows.create", url=SITE + "/start")
    time.sleep(1.5)
    control("windows.focus", window=where)
    time.sleep(1)
    control("settings.set", values={"warnBeforeClosingWindow": True})
    control("new_tab", url=SITE + "/files", window=where)
    work = control("profiles.create", name="Work")
    time.sleep(1.5)
    stop = film(f"{SIDE}-behind", 16)
    first = Call("profiles.delete", "profiles.delete", profile=work["id"])
    time.sleep(2.5)
    shot(f"{SIDE}-behind-1.png")
    second = Call("windows.close", "windows.close", window=where)
    second.say(5, "while the other question is open")
    shot(f"{SIDE}-behind-2.png")
    key("escape")
    time.sleep(2.5)
    shot(f"{SIDE}-behind-3.png")
    first.say(1, "after Escape")
    second.say(0.1, "after Escape on the first question")
    key("escape")
    time.sleep(1.5)
    stop()
    second.say(3, "at the end")
    print("RESULT", json.dumps({"side": SIDE, "case": "behind", "window still open": where in open_windows()}), flush=True)


def late(answer):
    where = control("windows.create", url=SITE + "/form")["id"]
    control("settings.set", values={"warnBeforeClosingWindow": False})
    GO.clear()
    hits.clear()
    for d in rows("downloads.list", "downloads"):
        if d.get("state") == "downloading":
            control("downloads.cancel", id=d["id"])
    other = next(w for w in open_windows() if w != where)
    control("new_tab", url=SITE + "/files", window=other)
    time.sleep(1.5)
    control("windows.focus", window=where)
    time.sleep(1.5)
    hand.take_front()
    _, (x0, y0, x1, y1) = hand.still_window()
    click((x0 + x1) // 2 + 60, (y0 + y1) // 2)
    time.sleep(0.6)
    stop = film(f"{SIDE}-late-{answer}", 28 if answer == "slow-yes" else 17)
    close = Call("windows.close", "windows.close", window=where)
    time.sleep(2.5)
    shot(f"{SIDE}-late-{answer}-1-leave.png")
    if answer != "plain":
        GO.append(1)
    time.sleep(2.5)
    print("RESULT", json.dumps({"side": SIDE, "downloads": [d.get("state") for d in rows("downloads.list", "downloads")]}), flush=True)
    key("escape")
    time.sleep(1)
    press(LEAVE)
    if answer == "plain":
        pass
    close.say(3, "after Leave, with a download that started meanwhile")
    shot(f"{SIDE}-late-{answer}-2.png")
    time.sleep(1)
    if close.took is None:
        time.sleep(9 if answer == "slow-yes" else 0)
        print("RESULT", json.dumps({"case": f"late {answer}", "page asked so far": sum(h["what"] == "asked" for h in hits)}), flush=True)
        key("escape") if answer == "cancel" else press(LEAVE if ri.sys.platform != "darwin" else (512, 362))
        for n in range(12):
            shot(f"{SIDE}-late-{answer}-closing-{n:02}.png")
            time.sleep(0.1)
        print("RESULT", json.dumps({"case": f"late {answer}", "page asked in all": sum(h["what"] == "asked" for h in hits)}), flush=True)
        close.say(5, f"after {answer} on the download question")
        time.sleep(1.5)
        shot(f"{SIDE}-late-{answer}-3.png")
    stop()
    print("RESULT", json.dumps({"side": SIDE, "case": f"late {answer}", "window still open": where in open_windows()}), flush=True)


def hangs():
    where = control("windows.create", url=SITE + "/hang")["id"]
    control("settings.set", values={"warnBeforeClosingWindow": False})
    GO.clear()
    for d in rows("downloads.list", "downloads"):
        if d.get("state") == "downloading":
            control("downloads.cancel", id=d["id"])
    time.sleep(2)
    hand.take_front()
    _, (x0, y0, x1, y1) = hand.still_window()
    click((x0 + x1) // 2 + 60, (y0 + y1) // 2)
    time.sleep(0.6)
    GO.append(1)
    time.sleep(1.5)
    close = Call("windows.close", "windows.close", window=where)
    close.say(30, "a page that hangs")
    shot(f"{SIDE}-hangs.png")
    print("RESULT", json.dumps({"side": SIDE, "case": "hangs", "window still open": where in open_windows()}), flush=True)


hand.take_front()
try:
    if MAC:
        hangs()
        hangs()
    behind()
    if MAC:
        for answer in os.environ.get("LATE", "cancel,yes").split(","):
            late(answer)
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
