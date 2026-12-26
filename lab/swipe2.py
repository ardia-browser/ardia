import pathlib
source = pathlib.Path(__file__).with_name("keys2.py").read_text().split("\nleft, top, right, bottom = window(")[0]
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


control("settings.set", values={"newTabLinksOpenIn": "tab"})
hand.take_front()
try:
    for turn in (1, 2):
        for kind in ("events",):
            before = fresh()
            swipe = subprocess.Popen(["node", node, PORT, "swipe", "/child", "back", kind], stdout=subprocess.PIPE, text=True)
            time.sleep(0.8)
            if turn == 1:
                shot(f"{SIDE}-arrow-{kind}.png")
            swipe.communicate(timeout=30)
            say(f"{kind}: a tab opened from a link", before, wanted=["parent"])
            before = fresh()
            cdp("go", "/child", SITE + "/second")
            time.sleep(1.8)
            cdp("swipe", "/second", "back", kind)
            time.sleep(1.4)
            say(f"{kind}: with history, goes back in the tab", before, wanted=["parent", "child"])
            if "child" in titles():
                cdp("swipe", "/child", "back", kind)
                say(f"{kind}: and then once more", before, wanted=["parent"])
            control("new_tab", url=SITE + "/second")
            time.sleep(1.8)
            before = titles()
            cdp("swipe", "/second", "back", kind)
            say(f"{kind}: a tab nobody opened from a link stays", before, wanted=before)
        before = fresh()
        cdp("swipe", "/child", "forward", "events")
        say("events: swiping forward closes nothing", before, wanted=["parent", "child"])
        before = fresh()
        subprocess.run(["node", node, PORT, "short", "/child"], timeout=30)
        say("events: a short swipe closes nothing", before, wanted=["parent", "child"])
    before = fresh()
    press_back()
    say("the Back button", before, wanted=["parent"])
    fresh()
    grab = ["-f", "gdigrab", "-framerate", "60", "-i", "desktop"] if WIN else ["-f", "x11grab", "-framerate", "60", "-video_size", "1100x760", "-i", os.environ["DISPLAY"]]
    film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", *grab, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart", str(OUT / f"{SIDE}.mp4")], stdin=subprocess.PIPE)
    time.sleep(1.2)
    cdp("swipe", "/child", "back", "events")
    time.sleep(2)
    if "child" in titles():
        press_back()
        time.sleep(2)
    film.communicate(b"q")
    print("RESULT-FILM", film.returncode, flush=True)
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
