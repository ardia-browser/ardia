import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nWANT = {")[0]
exec(compile(source, "keys.py", "exec"))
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


one("1-period", "ctrl+shift+period")
one("2-nine", "ctrl+shift+9")
one("3-period-again", "ctrl+shift+period")
one("4-popup", "ctrl+shift+y")
one("5-period-after-popup", "ctrl+shift+period")
one("6-nine-after-popup", "ctrl+shift+9")
one("7-page-nine", "ctrl+shift+9", "page")
one("8-nine-after-page", "ctrl+shift+9")
one("9-popup", "ctrl+shift+y")
one("10-popup", "ctrl+shift+y")
child.kill()
