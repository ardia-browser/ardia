import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nleft, top, right, bottom = window(")[0]
def swap(old, new, count=1):
    global source
    assert source.count(old) == count, (old, source.count(old))
    source = source.replace(old, new)
swap('{"loaded", "ready-popup", "ready-click"}', '{"loaded"}', 2)
swap('"--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", ', '')
a = source.index('PAGE = """'); b = source.index('\n\n\nclass Site')
PLAYER = r"""<!doctype html><meta charset=utf-8><title>NAME</title><style>*{margin:0}body{font:26px sans-serif;background:#111;color:#fff}video{width:100vw;height:80vh;background:#000}</style><video id=v playsinline></video><p id=p></p>
<script>
const live="NAME"==="Live stream",v=document.getElementById("v");let last=0,moves=[],fault="";
const mp4=!!(self.MediaSource||self.ManagedMediaSource)?.isTypeSupported('video/mp4; codecs="avc1.64001e,mp4a.40.2"'),type=mp4?'video/mp4; codecs="avc1.64001e,mp4a.40.2"':'video/webm; codecs="vp8,opus"';
const Source=self.ManagedMediaSource||self.MediaSource,source=new Source();v.disableRemotePlayback=true;v.src=URL.createObjectURL(source);
v.addEventListener("seeking",()=>{moves.push(+(v.currentTime-last).toFixed(1));last=v.currentTime});v.addEventListener("error",()=>fault="error "+v.error?.code+" "+v.error?.message);
setInterval(()=>{if(!v.seeking)last=v.currentTime},50);
const tell=()=>fetch("/state",{method:"POST",body:JSON.stringify({page:"NAME",t:+v.currentTime.toFixed(1),length:String(v.duration).slice(0,8),paused:v.paused,ready:v.readyState,moves,fault,type,buffered:[...Array(v.buffered.length).keys()].map(n=>[+v.buffered.start(n).toFixed(2),+v.buffered.end(n).toFixed(1)])})});setInterval(tell,250);
source.addEventListener("sourceopen",async()=>{try{
const bytes=new Uint8Array(await(await fetch(mp4?"/clip.mp4":"/clip.webm")).arrayBuffer()),buffer=source.addSourceBuffer(type);
const add=part=>new Promise((done,fail)=>{buffer.addEventListener("updateend",done,{once:true});buffer.addEventListener("error",()=>fail("append"),{once:true});buffer.appendBuffer(part)});
if(!live){await add(bytes);source.endOfStream();return}
const step=Math.ceil(bytes.length/90);let at=step*AHEADSECONDS;await add(bytes.slice(0,at));source.duration=Infinity;let start=0;
const more=async()=>{if(!v.paused&&!start)start=performance.now();const want=Math.min(bytes.length,start?step*(AHEADSECONDS+(performance.now()-start)/1000):at);if(want>at){const to=Math.floor(want);await add(bytes.slice(at,to));at=to}setTimeout(more,250)};more()}catch(e){fault=String(e)}});
document.addEventListener("click",()=>{const first=v.buffered.length?v.buffered.start(0):0;if(first>v.currentTime){v.currentTime=first+.05;setTimeout(()=>moves=[],700)}v.play().catch(e=>fault=String(e))});fetch("/hit?what=loaded&page=NAME");
</script>"""
WATCH = r"""<!doctype html><meta charset=utf-8><title>What the stream does</title><style>*{margin:0}body{font:30px sans-serif;background:#f4f4f6;color:#222;padding:48px}h1{font-size:40px;margin-bottom:28px}p{margin:12px 0}b{font-size:44px}</style><h1 id=h></h1><p>Video time <b id=t></b></p><p>State <b id=s></b></p><p>Moved by the buttons <b id=m></b></p>
<script>let before=0;setInterval(async()=>{const d=await(await fetch("/state")).json();h.textContent=d.page||"";t.textContent=(d.t??0).toFixed(1)+" s";const on=!d.paused&&d.ready>2;s.textContent=on?"playing":d.paused?"paused":"stopped, no video left";s.style.color=on?"#0a7a33":"#b00020";m.textContent=(d.moves||[]).length?d.moves.map(x=>(x>0?"+":"")+x+" s").join(", "):"nothing"},150)</script>"""
source = source[:a] + '''STATE = {}


def page(path):
    if path in ("/clip.mp4", "/clip.webm"):
        return (pathlib.Path(__file__).with_name("skip") / path[1:]).read_bytes()
    if path == "/state":
        return json.dumps(STATE).encode()
    if path == "/live":
        return PLAYER.replace("NAME", "Live stream").replace("AHEADSECONDS", os.environ.get("BUFFER", "20")).encode()
    if path == "/recorded":
        return PLAYER.replace("NAME", "Recorded video").encode()
    return (WATCH if path == "/watch" else "<!doctype html><title>start</title><script>fetch('/hit?what=loaded')</script>").encode()''' + source[b:]
swap('PAGE.encode()', 'page(url.path)')
swap('    def log_message(self', '''    def do_POST(self):
        STATE.clear()
        STATE.update(json.loads(self.rfile.read(int(self.headers["content-length"]))))
        self.send_response(200)
        self.send_header("content-length", "0")
        self.end_headers()

    def log_message(self''')
exec(compile(source, "keys.py", "exec"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "kit/scripts/agent"))
import real_input as ri
platform, Screen = ri.PLATFORMS[sys.platform]
hand = ri.Hand(Screen(), platform, child.pid, wait=15)
HOVER = json.loads(os.environ.get("HOVER", "[100,-60]"))
ONLY = os.environ.get("KINDS", "live,recorded").split(",")
AHEAD, BACK = json.loads(os.environ.get("AHEAD", "[126,-40]")), json.loads(os.environ.get("BACK", "[64,-40]"))
FILM = os.environ.get("FILM", "")
TILE, MINI_AHEAD, MINI_BACK = (json.loads(os.environ.get(k, d)) for k, d in (("TILE", "[96,94]"), ("MINI_AHEAD", "[300,120]"), ("MINI_BACK", "[230,120]")))


def point(at):
    window, (x0, y0, x1, y1) = hand.still_window()
    scale = hand.screen.scale(window) or 1
    return tuple(int((a + at[i] * scale) if at[i] >= 0 else (b + at[i] * scale)) for i, (a, b) in enumerate(((x0, x1), (y0, y1))))


def move(at):
    x, y = point(at)
    hand.screen.post({"do": "move", "x": x, "y": y, "held": []})
    time.sleep(0.35)
    return x, y


def tabs():
    rows = control("tabs.list")
    return rows if isinstance(rows, list) else rows["tabs"]


def started(name):
    until = time.monotonic() + 12
    while time.monotonic() < until:
        if STATE.get("page") == name and not STATE.get("paused") and STATE.get("t", 0) > 1:
            return True
        time.sleep(0.2)
    return False


def case(kind, engine, film):
    name = {"live": "Live stream", "recorded": "Recorded video"}[kind]
    for t in tabs():
        if any(p in (t.get("url") or "") for p in ("/live", "/recorded", "/watch")):
            control("close_tab", tab=t["id"])
    STATE.clear()
    if MAC:
        control("settings.set", values={"pageEngine": engine})
    control("new_tab", url=f"{SITE}/{kind}")
    time.sleep(2.5)
    hand.take_front()
    x, y = point((600, 300))
    click(x, y)
    if not started(name):
        shot(f"{SIDE}-{engine}-{kind}-problem.png")
        return print("RESULT", json.dumps({"side": SIDE, "engine": engine, "page": kind, "problem": "didn't play", "state": STATE}), flush=True)
    row = next((t for t in tabs() if f"/{kind}" in (t.get("url") or "")), {})
    control("new_tab", url=f"{SITE}/watch")
    time.sleep(2)
    rolling = recorder(f"{SIDE}-{engine}-{kind}") if film else None
    move(HOVER)
    time.sleep(1)
    shot(f"{SIDE}-{engine}-{kind}-hover.png")
    seen = []
    listed = control("media.list")
    for what, at in (("ahead", AHEAD), ("ahead", AHEAD), ("back", BACK)):
        had, t0 = len(STATE.get("moves", [])), STATE.get("t")
        x, y = move(at)
        click(x, y)
        time.sleep(2.2)
        seen.append({"press": what, "moved": STATE.get("moves", [])[had:], "from": t0, "to": STATE.get("t"), "ready": STATE.get("ready"), "paused": STATE.get("paused")})
        shot(f"{SIDE}-{engine}-{kind}-{len(seen)}-{what}.png")
    if rolling:
        rolling()
    print("RESULT", json.dumps({"side": SIDE, "engine": row.get("engine") or engine, "page": kind, "length": STATE.get("length"), "type": STATE.get("type", "")[:10], "presses": seen, "app": [{k: m.get(k) for k in ("title", "state", "position", "duration")} for m in listed], "fault": STATE.get("fault")}), flush=True)


def mini(kind):
    row = next((t for t in tabs() if f"/{kind}" in (t.get("url") or "")), None)
    if not row:
        return
    control("apply", ops=[{"op": "tab.pin", "tabs": [row["id"]], "as": "tile"}])
    time.sleep(1.5)
    rolling = recorder(f"{SIDE}-mini-{kind}") if FILM == "yes" else None
    move(TILE)
    for step in (6, 12, 4):
        move((TILE[0] + step, TILE[1] + 2))
    time.sleep(1.6)
    shot(f"{SIDE}-mini-{kind}-card.png")
    seen = []
    for what, at in (("ahead", MINI_AHEAD), ("back", MINI_BACK)):
        had = len(STATE.get("moves", []))
        x, y = move(at)
        click(x, y)
        time.sleep(1.8)
        seen.append({"press": what, "moved": STATE.get("moves", [])[had:], "t": STATE.get("t")})
        shot(f"{SIDE}-mini-{kind}-{what}.png")
    if rolling:
        rolling()
    print("RESULT", json.dumps({"side": SIDE, "player": "mini", "page": kind, "presses": seen}), flush=True)


def recorder(name):
    if MAC:
        film = subprocess.Popen(["screencapture", "-v", "-V", "13", "-x", str(OUT / f"{name}.mov")])
        time.sleep(2)
        return lambda: film.wait(timeout=40)
    grab = ["-f", "gdigrab", "-framerate", "60", "-i", "desktop"] if WIN else ["-f", "x11grab", "-framerate", "60", "-video_size", "1100x760", "-i", os.environ["DISPLAY"]]
    film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", *grab, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart", str(OUT / f"{name}.mp4")], stdin=subprocess.PIPE)
    time.sleep(1.2)
    return lambda: film.communicate(b"q")


hand.take_front()
try:
    if os.environ.get("NARROW"):
        control("new_tab", url=SITE + "/start")
    for engine in os.environ.get("ENGINES", "chromium").split(","):
        for kind in ONLY:
            case(kind, engine, FILM == "yes")
            if os.environ.get("MINI"):
                try:
                    mini(kind)
                except RuntimeError as problem:
                    print("RESULT mini", problem, flush=True)
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
