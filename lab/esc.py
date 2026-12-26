import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nWANT = {")[0]
source = source.replace('''"popup.js": TELL + "tell('popup')"''', '''"popup.js": TELL + "tell('popup');setInterval(()=>tell('alive'),150);addEventListener('keydown',e=>tell('popup-key','&key='+e.code),true)"''')
assert "'alive'" in source
exec(compile(source, "keys.py", "exec"))


def alive():
    hits.clear()
    time.sleep(0.8)
    return any(h["what"] == "alive" for h in hits)


def close():
    for _ in range(3):
        if not alive():
            return True
        click(right - 200, bottom - 120)
        time.sleep(0.8)
    return not alive()


popup = [e for e in (lambda r: r if isinstance(r, list) else r["extensions"])(control("extensions.list")) if e["name"] == "Popup"][0]["id"]
control("extensions.setPinned", id=popup, pinned=True)
time.sleep(1.5)
click(right - 200, bottom - 120)
shot(f"{SIDE}-pinned.png")
spot = None
for x in range(right - 24, right - 180, -14):
    hits.clear()
    click(x, (50 if not WIN else top + 30))
    time.sleep(0.9)
    if any(h["what"] == "popup" for h in hits):
        spot = x
        break
print("BUTTON", SIDE, spot, "closed", close(), flush=True)


def look(how, key):
    window(child.pid)
    click(right - 200, bottom - 120)
    time.sleep(0.5)
    hits.clear()
    if how == "click":
        click(spot, (50 if not WIN else top + 30))
    else:
        chord("ctrl+shift+y")
    time.sleep(1.6)
    opened = any(h["what"] == "popup" for h in hits)
    hits.clear()
    chord(key)
    time.sleep(0.9)
    saw = {who: [h.get("key") for h in hits if h["what"] == what] for who, what in (("popup", "popup-key"), ("page", "page"))}
    shot(f"{SIDE}-{how}-{key.replace('+', '-')}.png")
    print("RESULT", json.dumps({"side": SIDE, "opened_by": how, "opened": opened, "then": key, "popup_saw": saw["popup"], "page_saw": saw["page"], "still_open": alive(), "closed_by_click": close()}), flush=True)


for turn in range(3):
    for how in (["click"] if spot else []) + (["key"] if SIDE == "after" else []):
        for key in ("Escape", "y", "ctrl+shift+y"):
            look(how, key)
subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
