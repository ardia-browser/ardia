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
    after = holder()
    chord("a")
    time.sleep(0.6)
    shot(f"{SIDE}-{label}-typed.png")
    print("RESULT", json.dumps({"side": SIDE, "case": label, "x focus after": after, "letter reached the page": any(h["what"] == "page" and h.get("key") == "KeyA" for h in hits), "key": key, "fired": [h["what"] for h in hits if h["what"] in WANT.values()], "page_saw": [h.get("key") for h in hits if h["what"] == "page"], "x focus": before}), flush=True)
    leave()


names = {}
if os.environ.get("BY") == "page":
    def opened():
        focus("page")
        chord("ctrl+shift+y")
        time.sleep(1.3)
        leave()
else:
    def opened():
        focus("address")
        chord("ctrl+shift+y")
        time.sleep(1.3)
        leave()
print("TREE", subprocess.run("xwininfo -root -tree | grep -E '0x[0-9a-f]+ ' | head -30", shell=True, capture_output=True, text=True).stdout.replace("\n", " | ")[:1500], flush=True)
one("0-nine", "ctrl+shift+9")
for count in (1, 2, 3):
    for _ in range(count):
        opened()
    for n in (1, 2, 3):
        one(f"{os.environ.get('BY', 'bar')}-{count}popups-{n}", "ctrl+shift+9")
child.kill()
