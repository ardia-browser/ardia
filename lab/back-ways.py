import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nleft, top, right, bottom = window(")[0]
def swap(old, new, count=1):
    global source
    assert source.count(old) == count, (old, source.count(old))
    source = source.replace(old, new)
swap('{"loaded", "ready-popup", "ready-click"}', '{"loaded"}', 2)
if __import__("os").name == "nt":
    swap('"--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", ', '')
a = source.index('PAGE = """'); b = source.index('\n\n\nclass Site')
source = source[:a] + '''def page(path, query):
    name = path.strip("/") or "start"
    color = {"parent": "#0b5394", "child": "#7a1fa2", "second": "#8a4b08"}.get(name, "#333333")
    return f"<!doctype html><title>{name}</title><style>*{{margin:0}}body{{font:34px sans-serif;height:100vh;background:{color};color:#fff}}a{{display:block;color:#fff;padding:60px}}</style><a href=/child target=_blank rel=opener>{name}: open a link in a new tab</a><script>addEventListener('load',()=>fetch('/hit?what=loaded&page={name}'))</script>"''' + source[b:]
swap('PAGE.encode()', 'page(url.path, url.query).encode()')
exec(compile(source, "keys.py", "exec"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "kit/scripts/agent"))
import real_input as ri
platform, Screen = ri.PLATFORMS[sys.platform]
hand = ri.Hand(Screen(), platform, child.pid, wait=15)
node = str(pathlib.Path(__file__).with_name("back-swipe.mjs"))


def tabs():
    rows = control("tabs.list")
    return rows if isinstance(rows, list) else rows["tabs"]


def titles():
    return [t.get("title") for t in tabs() if t.get("title") in ("parent", "child", "second")]


def shown():
    return next((t.get("title") for t in tabs() if t.get("active")), None)


def cdp(*args):
    done = subprocess.run(["node", node, PORT, *args], capture_output=True, text=True, timeout=40)
    if "STEP" in done.stdout:
        print(done.stdout.strip()[:200], flush=True)
    if done.returncode:
        print("STEP cdp", args, done.stdout[-300:], done.stderr[-300:], flush=True)
    return done.stdout.strip()


def fresh():
    for t in tabs():
        if t.get("title") in ("parent", "child", "second"):
            control("close_tab", tab=t["id"])
    time.sleep(0.8)
    control("new_tab", url=SITE + "/parent")
    time.sleep(2)
    cdp("click", "/parent", "300", "80")
    time.sleep(2.2)
    return titles()


def say(what, before, **more):
    time.sleep(1.6)
    print("RESULT", json.dumps({"side": SIDE, "what": what, "tabs before": before, "after": titles(), "shown": shown(), **more}), flush=True)


def facts(title):
    return next(({k: t.get(k) for k in ("opener", "canGoBack", "canGoForward", "active")} for t in tabs() if t.get("title") == title), None)


def press_back():
    hand.still_window()
    click(*((244, 26) if WIN else (245, 49)))


def say_again(what, before):
    print("RESULT", json.dumps({"side": SIDE, "what": what, "tabs before": before, "after": titles(), "shown": shown()}), flush=True)


def side_button():
    _, (x0, y0, x1, y1) = hand.still_window()
    x, y = (x0 + x1) // 2 + 80, (y0 + y1) // 2 + 60
    if WIN:
        user.SetCursorPos(x, y)
        time.sleep(0.2)
        user.mouse_event(0x80, 0, 0, 1, 0)
        time.sleep(0.06)
        user.mouse_event(0x100, 0, 0, 1, 0)
    else:
        subprocess.run(["xdotool", "mousemove", str(x), str(y), "click", "8"])


def alt_left():
    if WIN:
        for code, up in ((0x12, 0), (0x25, 1), (0x25, 3), (0x12, 2)):
            user.keybd_event(code, user.MapVirtualKeyW(code, 0), up, 0)
            time.sleep(0.05)
    else:
        subprocess.run(["xdotool", "key", "alt+Left"])


hand.take_front()
try:
    for turn in (1, 2):
        for name, go in (("the mouse's back button over the page", side_button), ("Alt+Left", alt_left), ("the command over the control socket", lambda: control("run", command="back")), ("the Back button", press_back)):
            before = fresh()
            cdp("go", "/child", SITE + "/second")
            time.sleep(1.8)
            go()
            say(f"{name}: with history", before, wanted=["parent", "child"])
            before = fresh()
            go()
            say(f"{name}: a tab opened from a link", before, wanted=["parent"])
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
