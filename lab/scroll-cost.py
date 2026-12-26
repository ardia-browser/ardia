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
    if path == "/page.js":
        return "function pageScrolled(e){const t=e.target===document?document.scrollingElement:e.target;document.querySelector('header').dataset.y=t.scrollTop>2?'down':'top'}addEventListener('scroll',pageScrolled,{passive:true,capture:true})"
    kind = query.partition("=")[2]
    rows = "".join(f"<article><h3>Part {i}</h3><p>{'Some words to fill the line. ' * 6}<b>{i}</b></p></article>" for i in range(150 if kind == "small" else 2500))
    css = "main{height:100vh;overflow:auto}body{overflow:hidden}" if kind == "inner" else ""
    return "<!doctype html><title>scroll</title><style>*{margin:0}body{font:18px sans-serif}header{position:sticky;top:0;height:64px;background:#0b5394;color:#fff}header[data-y=down]{box-shadow:0 2px 6px #0004}article{padding:12px}article:nth-child(3n) b{color:#b00020}" + css + "</style><header>" + query + "</header><main>" + rows + "</main><script src=/page.js></script><script>addEventListener('load',()=>fetch('/hit?what=loaded&" + query + "'))</script>"''' + source[b:]
swap('PAGE.encode()', 'page(url.path, url.query).encode()')
swap('control("new_tab", url=SITE + "/")', 'control("new_tab", url=SITE + "/?k=none")')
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
    for kind in ("small", "long", "inner"):
        hits.clear()
        control("new_tab", url=f"{SITE}/?k={kind}")
        until = time.monotonic() + 15
        while time.monotonic() < until and not any(h["what"] == "loaded" and h.get("k") == kind for h in hits):
            time.sleep(0.1)
        time.sleep(4)
        look(kind, {})
        _, (x0, y0, x1, y1) = hand.still_window()
        subprocess.run(["node", "lab/scroll-cost.mjs", PORT, "/page.js", SIDE, kind, str(x1 - 300), str(y1 - 200), "6"], timeout=90)
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
