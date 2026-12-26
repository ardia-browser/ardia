import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nWANT = {")[0]
exec(compile(source, "keys.py", "exec"))
WANT = {"ctrl+shift+y": "popup", "ctrl+shift+period": "clicked", "ctrl+shift+9": "command"}
if WIN:
    VK.update({"f": 0x46, "a": 0x41, "b": 0x42, "BackSpace": 0x08, "End": 0x23})


WID = xdo("getactivewindow")


def window(pid):
    xdo("windowactivate", "--sync", WID)
    rows = dict(line.split("=") for line in xdo("getwindowgeometry", "--shell", WID).splitlines() if "=" in line)
    x, y, w, h = (int(rows[k]) for k in ("X", "Y", "WIDTH", "HEIGHT"))
    return x, y, x + w, y + h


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




def holder():
    if WIN:
        return ""
    return xdo("getwindowfocus") + " active " + xdo("getactivewindow")


def one(label, key, place="address"):
    focus(place)
    before = holder()
    shot(f"{SIDE}-{label}-open.png")
    hits.clear()
    chord(key)
    time.sleep(1.5)
    shot(f"{SIDE}-{label}-pressed.png")
    print("RESULT", json.dumps({"side": SIDE, "case": label, "key": key, "fired": [h["what"] for h in hits if h["what"] in WANT.values()], "page_saw": [h.get("key") for h in hits if h["what"] == "page"], "x focus": before}), flush=True)
    leave()


CODES = {"9": 18, "period": 60, "y": 29, "z": 52}


def physical(code, shift=True):
    held = [37] + ([50] if shift else [])
    for one_code in held:
        xdo("keydown", one_code)
    xdo("key", code)
    for one_code in reversed(held):
        xdo("keyup", one_code)


try:
    for layout in os.environ["LAYOUTS"].split():
        subprocess.run(["setxkbmap", layout], check=True)
        time.sleep(2)
        for place in ("page", "address"):
            by_key = {}
            for name, code in CODES.items():
                focus("page")
                if place == "address":
                    xdo("key", "ctrl+l")
                    time.sleep(0.8)
                shot(f"{layout}-{place}-{name}-open.png")
                hits.clear()
                physical(code)
                time.sleep(1.4)
                by_key[name] = [h["what"] for h in hits if h["what"] in WANT.values()] + ["page:" + (h.get("key") or "") for h in hits if h["what"] == "page"]
                shot(f"{layout}-{place}-{name}-pressed.png")
                leave()
            print("RESULT", json.dumps({"layout": layout, "focus": place, "ran": by_key}), flush=True)
finally:
    subprocess.run(["setxkbmap", "us"])
    child.kill()
