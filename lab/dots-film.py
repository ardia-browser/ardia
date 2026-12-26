import json, os, pathlib, signal, subprocess, sys, time
source = pathlib.Path(__file__).with_name("saves.py").read_text().split("\nfor turn in range(1, TRIES + 1):")[0]
app, side, out = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3])
sys.argv = ["saves.py", app, "film", str(out), "1"]
exec(compile(source, "saves.py", "exec"))
data = HOME / f"film-{side}"
data.mkdir(mode=0o700)
state = session()
state["windows"][0]["frame"] = [40, 40, 1200, 800]
(data / "session.json").write_text(json.dumps(state))
(data / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
log = HOME / f"{data.name}.log"
log.touch()
control, pid = start(data, log)
time.sleep(5)
control("new_tab", url="https://example.com/")
time.sleep(4)
keys("mousemove", "760", "700")
keys("click", "1")
time.sleep(1)
film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-framerate", "60", "-video_size", "1280x900", "-i", ":77", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-movflags", "+faststart", str(out / f"{side}.mp4")], stdin=subprocess.PIPE)
time.sleep(1)
for n, text in enumerate(json.loads(pathlib.Path(__file__).with_name("film-texts.json").read_text()), 1):
    keys("key", "ctrl+l")
    time.sleep(0.8)
    keys("type", "--delay", "110", text)
    time.sleep(1.6)
    shot(f"{side}-{n}-typed.png")
    keys("key", "Return")
    time.sleep(5)
    shot(f"{side}-{n}-opened.png")
    print("OPENED", side, text, json.dumps([[t.get("url"), t.get("title")] for t in control("list_tabs")], ensure_ascii=False), flush=True)
film.communicate(b"q")
os.killpg(os.getpgid(pid), signal.SIGKILL)
