import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nWANT = {")[0]
exec(compile(source, "keys.py", "exec"))
if not WIN:
    subprocess.run(["setxkbmap", "us"], check=True)
    import atexit
    atexit.register(lambda: subprocess.run(["setxkbmap", "us"]))
WANT = {"ctrl+shift+y": "popup", "ctrl+shift+period": "clicked", "ctrl+shift+9": "command"}
if WIN:
    VK.update({"f": 0x46, "a": 0x41, "b": 0x42, "BackSpace": 0x08, "End": 0x23})


def focus(place):
    window(child.pid)
    click(right - 120, bottom - 90)
    time.sleep(0.6)
    if place == "address":
        chord("ctrl+l")
    elif place == "find":
        chord("ctrl+f")
    time.sleep(0.8)


def leave():
    chord("Escape")
    time.sleep(0.3)
    window(child.pid)
    click(right - 120, bottom - 90)
    time.sleep(0.4)


for place in ("page", "address", "find"):
    for key, want in WANT.items():
        for turn in range(1, 4 if place != "find" else 2):
            focus(place)
            hits.clear()
            chord(key)
            time.sleep(1.3)
            got = list(hits)
            if turn == 1:
                shot(f"{SIDE}-{place}-{want}.png")
            print("RESULT", json.dumps({"side": SIDE, "focus": place, "key": key, "try": turn, "fired": sum(1 for h in got if h["what"] == want), "page_saw": sum(1 for h in got if h["what"] == "page")}), flush=True)
            leave()
focus("address")
hits.clear()
for key in ("a", "b", "ctrl+a", "a", "a", "b", "BackSpace"):
    chord(key)
    time.sleep(0.12)
time.sleep(0.8)
print("RESULT", json.dumps({"side": SIDE, "typed aab, deleted b": "see picture", "extensions ran": [h["what"] for h in hits if h["what"] in WANT.values()], "page_saw": sum(1 for h in hits if h["what"] == "page")}), flush=True)
shot(f"{SIDE}-typing.png")
leave()
if not WIN:
    for layout in ("de", "fr", "us"):
        subprocess.run(["setxkbmap", layout], check=True)
        time.sleep(1.5)
        for place in ("page", "address"):
            focus("page")
            if place == "address":
                xdo("key", "ctrl+l")
                time.sleep(0.8)
            seen = {}
            for name, code in (("9 key", 18), ("Y key on US", 29), ("Z key on US", 52), ("period key", 60)):
                hits.clear()
                xdo("keydown", 37, "keydown", 50, "key", code, "keyup", 50, "keyup", 37)
                time.sleep(1.2)
                seen[name] = [h["what"] for h in hits if h["what"] in WANT.values()]
                if "popup" in seen[name]:
                    click(right - 120, bottom - 90)
                    time.sleep(0.5)
                    if place == "address":
                        xdo("key", "ctrl+l")
                        time.sleep(0.8)
            print("RESULT", json.dumps({"side": SIDE, "layout": layout, "focus": place, "ran": seen}), flush=True)
            leave()
focus("address")
grab = ["-f", "gdigrab", "-framerate", "60", "-i", "desktop"] if WIN else ["-f", "x11grab", "-framerate", "60", "-video_size", "1100x760", "-i", ":77"]
ran = ""
film = subprocess.Popen(["ffmpeg", "-loglevel", "error", "-y", *grab, "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf", "crop=trunc(iw/2)*2:trunc(ih/2)*2", "-movflags", "+faststart", str(OUT / f"{SIDE}.mp4")], stdin=subprocess.PIPE)
time.sleep(1.5)
for key in ("ctrl+shift+period", "ctrl+shift+9", "ctrl+shift+y"):
    chord(key)
    time.sleep(2.5)
film.communicate(b"q")
print("FILM", film.returncode, flush=True)
subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
