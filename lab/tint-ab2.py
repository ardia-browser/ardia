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
source = source[:a] + '''RESTYLE = "html,body{background:#103820!important}header{background:#103820!important}"
KINDS = {
    "meta": ("<meta name=theme-color content='#7a1fa2'>", "header{background:#7a1fa2}", ""),
    "header": ("", "header{background:#0b5394}", ""),
    "body": ("", "body{background:#8a4b08}header{background:none}", ""),
    "stale-meta-light": ("<meta name=theme-color content='#ffffff'>", "body{background:#121212}header{background:#121212}", ""),
    "stale-meta-dark": ("<meta name=theme-color content='#1e2328'>", "header{background:#c62828}", ""),
    "style-at-start": ("<style>RESTYLE</style>", "", ""),
    "style-late": ("", "header{background:#ffffff}", "setTimeout(()=>{const s=document.createElement('style');s.textContent=RESTYLE;document.documentElement.append(s)},4500)"),
    "style-late-with-meta": ("<meta name=theme-color content='#ffffff'>", "header{background:#ffffff}", "setTimeout(()=>{const s=document.createElement('style');s.textContent=RESTYLE;document.documentElement.append(s)},4500)"),
    "style-in-body": ("", "header{background:#ffffff}", "setTimeout(()=>{const s=document.createElement('style');s.textContent=RESTYLE;document.body.append(s)},4500)"),
    "adopted-late": ("", "header{background:#ffffff}", "setTimeout(()=>{const s=new CSSStyleSheet();s.replaceSync(RESTYLE);document.adoptedStyleSheets.push(s)},4500)"),
    "extension-late": ("", "header{background:#ffffff}", ""),
    "fixed-picture": ("", "header{height:500px}", "addEventListener('load',()=>{const W=innerWidth,H=innerHeight,s=W/100,off=(400*s-H)/2-30;let r='';for(let n=-60;n<120;n++)r+=`<rect x='0' y='${(off+n*100)/s}' width='100' height='${100/s}' fill='${n%2?'#c62828':'#0b5394'}'/>`;const svg=`<svg xmlns='http://www.w3.org/2000/svg' width='100' height='400' viewBox='0 0 100 400'>${r}</svg>`;document.querySelector('header').style.background=`url(${JSON.stringify('data:image/svg+xml,'+encodeURIComponent(svg))}) 50% 50%/cover fixed`})"),
    "style-toggled-off": ("", "header{background:#ffffff}", "const s=document.createElement('style');s.textContent=RESTYLE;document.documentElement.append(s);setTimeout(()=>s.remove(),4500)"),
}


def page(path, query):
    head, css, script = KINDS.get(query.partition("=")[2], ("", "", ""))
    return ("<!doctype html><title>tint</title>" + head + "<style>*{margin:0}body{font:26px sans-serif;height:2000px;background:#fff}header{height:90px}" + css + "</style><header></header><main>" + query + "</main><script>const RESTYLE='RESTYLE';" + script + ";addEventListener('load',()=>fetch('/hit?what=loaded&" + query + "'))</script>").replace("<style>RESTYLE", "<style>" + RESTYLE).replace("'RESTYLE'", "'" + RESTYLE + "'")''' + source[b:]
swap('PAGE.encode()', 'page(url.path, url.query).encode()')
swap('control("new_tab", url=SITE + "/")', 'control("new_tab", url=SITE + "/?k=none")')
swap('"commands": {"_execute_action": {"suggested_key": {"default": "Ctrl+Shift+Y"}}}}', '"permissions": ["scripting", "tabs"], "commands": {"_execute_action": {"suggested_key": {"default": "Ctrl+Shift+Y"}}}}')
swap('READY.replace("NAME", "popup")', 'READY.replace("NAME", "popup") + "chrome.tabs.onUpdated.addListener((id,change,tab)=>{if(change.status===\'complete\'&&(tab.url||\'\').includes(\'k=extension-late\'))setTimeout(()=>chrome.scripting.insertCSS({target:{tabId:id},css:RESTYLE}).then(()=>tell(\'inserted\')),4500)});const RESTYLE=\'html,body{background:#103820!important}header{background:#103820!important}\';"')
exec(compile(source, "keys.py", "exec"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "kit/scripts/agent"))
import collections
import real_input as ri
from PIL import Image

platform, Screen = ri.PLATFORMS[sys.platform]
hand = ri.Hand(Screen(), platform, child.pid, wait=15)


def common(picture, box):
    return "#%02x%02x%02x" % collections.Counter(picture.crop(box).convert("RGB").getdata()).most_common(1)[0][0]


def far(a, b):
    return max(abs(int(a[i:i + 2], 16) - int(b[i:i + 2], 16)) for i in (1, 3, 5))


def look(name, note):
    _, (x0, y0, x1, y1) = hand.still_window()
    shot(f"{SIDE}-{name}.png")
    picture = Image.open(OUT / f"{SIDE}-{name}.png")
    bar, page = common(picture, (x1 - 420, y0 + 14, x1 - 240, y0 + 20)), common(picture, (x1 - 420, y0 + 76, x1 - 240, y0 + 100))
    print("RESULT", json.dumps({"side": SIDE, "page": name, **note, "bar": bar, "top of the page": page, "same": far(bar, page) <= 6}), flush=True)


hand.take_front()
control("settings.set", values={"extendWebsiteColor": True, "appearance": "light"})
time.sleep(0.5)
try:
    for kind in KINDS:
        if WIN and kind == "extension-late":
            continue
        hits.clear()
        control("new_tab", url=f"{SITE}/?k={kind}")
        until = time.monotonic() + 10
        while time.monotonic() < until and not any(h["what"] == "loaded" and h.get("k") == kind for h in hits):
            time.sleep(0.1)
        time.sleep(4)
        if "late" in kind or "toggled" in kind or "in-body" in kind:
            look(kind + "-before", {})
            time.sleep(2.6)
        look(kind, {"inserted": any(h["what"] == "inserted" for h in hits)} if kind == "extension-late" else {})
        if kind in ("extension-late", "adopted-late"):
            rows = control("tabs.list")
            rows = rows if isinstance(rows, list) else rows["tabs"]
            here = next(t["id"] for t in rows if f"k={kind}" in (t.get("url") or ""))
            control("activate_tab", tab=next(t["id"] for t in rows if "k=none" in (t.get("url") or "")))
            time.sleep(1)
            control("activate_tab", tab=here)
            time.sleep(1.8)
            look(kind + "-shown-again", {})
    rows = control("tabs.list")
    rows = rows if isinstance(rows, list) else rows["tabs"]
    where = next(t.get("window") or t.get("windowId") for t in rows)
    control("new_tab", url=f"{SITE}/?k=fixed-picture")
    time.sleep(5)
    look("resized-only-start", {})
    frame = control("windows.geometry", window=where)["frame"]
    x, y, w, h = (frame[k] for k in ("x", "y", "width", "height")) if isinstance(frame, dict) else frame
    for step, height in (("shorter", h - 200), ("back", h)):
        if sys.platform == "linux":
            subprocess.run(["xdotool", "windowsize", str(hand.still_window()[0]), str(int(w)), str(int(height))])
        else:
            control("windows.setFrame", window=where, frame=[x, y, w, height])
        time.sleep(3)
        look("resized-only-" + step, {"height": height})
    for site in ("https://en.wikipedia.org/wiki/Color", "https://github.com/ardia-browser", "https://developer.mozilla.org/en-US/"):
        control("new_tab", url=site)
        time.sleep(6)
        look(site.split("/")[2], {"site": site})
    grab = ["-f", "gdigrab", "-framerate", "60", "-i", "desktop"] if WIN else ["-f", "x11grab", "-framerate", "60", "-video_size", "1100x760", "-i", os.environ["DISPLAY"]]
    film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", *grab, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart", str(OUT / f"{SIDE}.mp4")], stdin=subprocess.PIPE)
    time.sleep(1)
    for kind in ("style-late", "style-toggled-off"):
        control("new_tab", url=f"{SITE}/?k={kind}")
        time.sleep(7)
    film.communicate(b"q")
    print("RESULT-FILM", film.returncode, flush=True)
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
