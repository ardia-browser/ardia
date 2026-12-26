import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nWANT = {")[0]
a = 'fetch("/hit?what=loaded")</script>'
assert source.count(a) == 1
source = source.replace(a, 'for(const k of ["mousedown","click"])addEventListener(k,e=>fetch("/hit?what="+k+"&on="+e.target.localName),true);' + a).replace("<input id=i", "<button style='font:28px sans-serif;position:fixed;right:60px;bottom:60px;width:220px;height:90px'>Button</button><input id=i")
exec(compile(source, "keys.py", "exec"))
front = subprocess.run(["lsappinfo", "front"], capture_output=True, text=True).stdout.strip()
info = subprocess.run(["lsappinfo", "info", "-only", "pid", front], capture_output=True, text=True).stdout.strip()
print("ACTIVE", front, info, "ours", child.pid, "trusted", Quartz.CGPreflightPostEventAccess(), "idle", round(Quartz.CGEventSourceSecondsSinceLastEventType(1, 0xFFFFFFFF), 1), flush=True)
shot(f"{SIDE}-start.png")
hits.clear()
click(left + 420, bottom - 40)
time.sleep(0.7)
chord("y")
time.sleep(1)
print("CONTROL a click and the key y reach the page:", [h.get("what") + ":" + (h.get("key") or h.get("on") or "") for h in hits], flush=True)
if not any(h["what"] == "page" for h in hits):
    shot(f"{SIDE}-control.png")
    child.kill()
    sys.exit("RESULT not measured: real keys don't reach the page here")
WANT = {"cmd+shift+y": "popup", "ctrl+shift+period": "clicked", "cmd+shift+9": "command"}
for place in ("page", "address"):
    for key, want in WANT.items():
        for turn in range(1, 4):
            window(child.pid)
            click(left + 420, bottom - 40)
            time.sleep(0.7)
            if place == "address":
                chord("cmd+l")
                time.sleep(0.8)
            hits.clear()
            chord(key)
            time.sleep(1.4)
            got = list(hits)
            if turn == 1:
                shot(f"{SIDE}-{place}-{want}.png")
            print("RESULT", json.dumps({"side": SIDE, "focus": place, "key": key, "want": want, "try": turn, "fired": sum(1 for h in got if h["what"] == want), "page_saw": sum(1 for h in got if h["what"] == "page")}), flush=True)
            chord("Escape")
            time.sleep(0.4)
bx, by = right - 60 - 118, bottom - 60 - 55
for turn in range(1, 6):
    for way, before in {"only click": [], "cmd+l, click": ["cmd+l"], "cmd+l, escape, click": ["cmd+l", "Escape"]}.items():
        window(child.pid)
        click(left + 420, bottom - 40)
        time.sleep(0.6)
        for key in before:
            chord(key)
            time.sleep(0.8)
        counts = []
        for n in range(2):
            hits.clear()
            click(bx, by)
            time.sleep(0.7)
            counts.append([sum(1 for h in hits if h["what"] == w and h.get("on") == "button") for w in ("mousedown", "click")])
            if turn == 1 and n == 0:
                shot(f"{SIDE}-click-{len(before)}.png")
        print("RESULT", json.dumps({"side": SIDE, "way": way, "try": turn, "first [down, click]": counts[0], "second": counts[1]}), flush=True)
child.kill()
