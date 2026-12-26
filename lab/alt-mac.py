import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nleft, top, right, bottom = window(")[0]


def swap(old, new, count=1):
    global source
    assert source.count(old) == count, (old, source.count(old))
    source = source.replace(old, new)


swap('{"loaded", "ready-popup", "ready-click"}', '{"loaded"}', 2)
swap('"--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", ', '')
a = source.index('PAGE = """'); b = source.index('\n\n\nclass Site')
source = source[:a] + '''STYLE = "<!doctype html><meta charset=utf-8><style>*{margin:0}body{font:26px sans-serif}a,iframe{position:fixed;right:60px;width:420px;height:60px;border:0;background:#dbe7ff;display:block;line-height:60px}</style>"
def page(path, query):
    if path == "/frame":
        return STYLE + "<style>a{right:0;top:0}</style><a href='/target?from=frame&" + query + "'>Link in a frame</a>"
    if path == "/target":
        return STYLE + "<h1>Target " + query + "</h1>"
    return STYLE + "<title>links " + query + "</title><h1>Links " + query + "</h1><a style='bottom:380px' href='/target?from=plain&" + query + "'>Plain link</a><a style='bottom:280px' download href='/target?from=download&" + query + "'>Download link</a><iframe style='bottom:180px' src='/frame?" + query + "'></iframe><a style='bottom:80px' href='http://localhost:" + str(server.server_port) + "/target?from=other&" + query + "'>Link to another site</a><script>addEventListener('load',()=>fetch('/hit?what=loaded&" + query + "'))</script>"''' + source[b:]
swap('        self.send_response(200)', '''        if url.path == "/target":
            hits.append({"what": "asked", "q": url.query, "dest": self.headers.get("Sec-Fetch-Dest"), "mode": self.headers.get("Sec-Fetch-Mode")})
        self.send_response(200)''')
swap('PAGE.encode()', 'page(url.path, url.query).encode()')
swap('control("new_tab", url=SITE + "/")', 'control("new_tab", url=SITE + "/?n=0")')
exec(compile(source, "keys.py", "exec"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "kit/scripts/agent"))
import real_input as ri

platform, Screen = ri.PLATFORMS[sys.platform]
screen = Screen()
hand = ri.Hand(screen, platform, child.pid, wait=15)
FROM_BOTTOM = {}


def click_with(keys, x, y):
    window, rect = hand.still_window()
    hand.take_front()
    aim = ri.place((x, y), rect, screen.scale(window))
    held = [e for k in keys for e in ri.key_events(k, platform) if e["down"]]
    names = list(keys)
    clicks = [{"do": "move", "x": aim[0], "y": aim[1]}, *({"do": "button", "button": "left", "down": d, "x": aim[0], "y": aim[1]} for d in (True, False))]

    def post(event):
        if MAC and event["do"] == "button":
            made = Quartz.CGEventCreateMouseEvent(None, Quartz.kCGEventLeftMouseDown if event["down"] else Quartz.kCGEventLeftMouseUp, aim, Quartz.kCGMouseButtonLeft)
            Quartz.CGEventSetFlags(made, sum(ri.MAC_FLAGS[k] for k in names))
            Quartz.CGEventPost(Quartz.kCGHIDEventTap, made)
        else:
            screen.post(event)
        time.sleep(0.06)

    post(clicks[0])
    time.sleep(0.2)
    for n, event in enumerate(held):
        post({**event, "held": names[:n + 1]})
    for event in clicks[1:]:
        post(event)
    for n, event in enumerate(reversed(held)):
        post({**event, "down": False, "held": names[:len(names) - n - 1]})


def tabs():
    rows = control("tabs.list")
    return rows if isinstance(rows, list) else rows["tabs"]


def wait_for(test, seconds=8):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        if test():
            return True
        time.sleep(0.1)
    return False


def split_ids():
    rows = control("splits.list")
    return {s["id"] for s in (rows if isinstance(rows, list) else rows["splits"])}


def files():
    folder = pathlib.Path.home() / "Downloads"
    return {f.name for f in folder.iterdir()} if folder.is_dir() else set()


SETTINGS = {"default": {"peekModifier": "shift", "splitLinkModifier": "altShift"}, "split=alt": {"peekModifier": "shift", "splitLinkModifier": "alt"}, "peek=alt": {"peekModifier": "alt", "splitLinkModifier": "altShift"}}
count = 0


def one(before, after, reload, place, keys, pin=False):
    global count
    count += 1
    control("settings.set", values=SETTINGS[before])
    time.sleep(0.4)
    made = control("new_tab", url=f"{SITE}/?n={count}")
    if not wait_for(lambda: any(h["what"] == "loaded" and h.get("n") == str(count) for h in hits)):
        return print("RESULT", json.dumps({"side": SIDE, "case": count, "problem": "page didn't load"}), flush=True)
    time.sleep(0.8)
    page_tab = next(t for t in tabs() if f"n={count}" in (t.get("url") or ""))
    control("settings.set", values=SETTINGS[after])
    time.sleep(0.6)
    if pin:
        control("eval_command", command="togglePin")
        time.sleep(0.8)
    if reload:
        hits.clear()
        control("tabs.reload", tab=page_tab["id"])
        wait_for(lambda: any(h["what"] == "loaded" for h in hits))
        time.sleep(0.8)
    old, old_splits, old_files = {t["id"] for t in tabs()}, split_ids(), files()
    hits.clear()
    click_with(keys, -278, {"plain": -423, "download": -323, "frame": -223, "other": -123}[place])
    time.sleep(1.8)
    asked = [h for h in hits if h["what"] == "asked"]
    rows = tabs()
    new = [t for t in rows if t["id"] not in old]
    here = next((t for t in rows if t["id"] == page_tab["id"]), {})
    saved = sorted(files() - old_files)
    did = "download" if saved else "split" if split_ids() - old_splits else "new tab or peek" if new else "same tab" if "/target" in (here.get("url") or "") else "asked, nothing seen" if asked else "nothing"
    print("RESULT", json.dumps({"side": SIDE, "was": before, "now": after, "pinned": pin, "reloaded": reload, "link": place, "keys": "+".join(keys), "did": did, "saved": saved, "dest": [h["dest"] for h in asked], "new": [{k: t.get(k) for k in ("url", "active", "opener", "split", "peek") if t.get(k)} for t in new]}), flush=True)
    shot(f"{SIDE}-{count:02}.png")
    time.sleep(0.2)


hand.take_front()
MATRIX = [("split=alt", "split=alt", False, "plain", ["alt"]), ("default", "split=alt", False, "plain", ["alt"]), ("default", "split=alt", True, "plain", ["alt"]), ("default", "split=alt", False, "frame", ["alt"]),
          ("default", "peek=alt", False, "plain", ["alt"]), ("default", "peek=alt", False, "plain", ["shift"]), ("split=alt", "default", False, "plain", ["alt"]), ("default", "default", False, "plain", ["alt"]),
          ("default", "default", False, "plain", ["shift"]), ("default", "default", False, "plain", ["alt", "shift"]), ("split=alt", "split=alt", False, "download", ["alt"]),
          ("default", "default", False, "other", [], True), ("default", "default", True, "other", [], True)]
try:
    film = subprocess.Popen(["screencapture", "-v", "-V", "11", "-x", str(OUT / f"{SIDE}.mov")])
    time.sleep(2.5)
    one("default", "split=alt", False, "plain", ["alt"])
    print("RESULT FILM", film.wait(timeout=40), (OUT / f"{SIDE}.mov").exists(), flush=True)
    for args in MATRIX * 2:
        one(*args)
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
