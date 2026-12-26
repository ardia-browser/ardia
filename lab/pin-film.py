import json, os, pathlib, signal, subprocess, sys, time
source = pathlib.Path(__file__).with_name("saves.py").read_text().split("\nfor turn in range(1, TRIES + 1):")[0]
app, side, out = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
sys.argv = ["saves.py", app, "film", str(out), "1"]
exec(compile(source, "saves.py", "exec"))
data = HOME / f"film-{side}"
data.mkdir(mode=0o700)
state = session()
state["windows"][0]["frame"] = [10, 30, 790, 820]
(data / "session.json").write_text(json.dumps(state))
(data / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
log = HOME / f"{data.name}.log"
log.touch()
control, pid = start(data, log)
time.sleep(5)


def tabs():
    rows = control("tabs.list")
    return rows if isinstance(rows, list) else rows["tabs"]


def show(what):
    print("STATE", side, what, json.dumps([{k: t.get(k) for k in ("id", "window", "url", "pinned", "page", "loading", "active")} for t in tabs()]), flush=True)


def place(x):
    shown = subprocess.run(["xdotool", "getactivewindow"], capture_output=True, text=True, env=dict(os.environ, DISPLAY=":77")).stdout.strip()
    keys("windowsize", "--sync", shown, "790", "820")
    keys("windowmove", shown, str(x), "30")
    time.sleep(1)
    print("PLACED", shown, subprocess.run(["xdotool", "getwindowgeometry", "--shell", shown], capture_output=True, text=True, env=dict(os.environ, DISPLAY=":77")).stdout.split(), flush=True)


first = tabs()[0]["window"]
place(10)
show("a new tab")
keys("key", "Escape")
time.sleep(0.8)
keys("key", "ctrl+alt+shift+d")
time.sleep(1.5)
if not any(t.get("pinned") for t in tabs()):
    show("the key pinned nothing")
    control("eval_command", command="togglePin")
    time.sleep(1.5)
show("pinned")
empty = [t for t in tabs() if t.get("pinned") and not t.get("url")]
if not empty:
    shot(f"{side}-0-no-empty-pin.png")
    sys.exit("the empty tab isn't pinned")
second = control("windows.create", url="https://www.iana.org/about")
second = second.get("id") or second.get("window")
time.sleep(3)
place(830)
time.sleep(1)
for window in (second, first):
    control("windows.focus", window=window)
    time.sleep(1)
    keys("key", "ctrl+1")
    time.sleep(1.5)
show("both windows show the pin")
shot(f"{side}-1-empty-in-both.png")
film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-framerate", "60", "-video_size", "1640x900", "-i", ":77", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out / f"{side}.mp4")], stdin=subprocess.PIPE)
time.sleep(1)
keys("key", "ctrl+l")
time.sleep(0.8)
keys("type", "--delay", "90", "example.com")
time.sleep(0.8)
keys("key", "Return")
time.sleep(4)
show("the first window has the page")
shot(f"{side}-2-page-in-the-first.png")
keys("mousemove", "1300", "560")
time.sleep(0.8)
keys("click", "1")
time.sleep(3)
show("after a click into the second")
shot(f"{side}-3-after-the-click.png")
keys("mousemove", "912", "121")
time.sleep(0.6)
keys("click", "1")
time.sleep(3)
show("after a click on its tab")
shot(f"{side}-4-after-a-click-on-the-tab.png")
film.communicate(b"q")
os.killpg(os.getpgid(pid), signal.SIGKILL)
