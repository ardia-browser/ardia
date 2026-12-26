import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nWANT = {")[0]
a = 'fetch("/hit?what=loaded")</script>'
assert source.count(a) == 1
source = source.replace(a, 'for(const k of ["mousedown","click"])addEventListener(k,e=>fetch("/hit?what="+k+"&on="+e.target.localName),true);' + a).replace("<input id=i", "<button style='font:28px sans-serif;position:fixed;right:60px;bottom:60px;width:220px;height:90px'>Button</button><input id=i")
exec(compile(source, "keys.py", "exec"))
bx, by = right - 60 - 118, bottom - 60 - 60
WAYS = {"only click": [], "ctrl+l, escape, click": ["ctrl+l", "Escape"], "ctrl+l, click": ["ctrl+l"], "escape, click": ["Escape"]}
for turn in range(1, 6):
    for way, before in WAYS.items():
        window(child.pid)
        click(left + 420, bottom - 100)
        time.sleep(0.6)
        for key in before:
            chord(key)
            time.sleep(0.8)
        counts = []
        for _ in range(2):
            hits.clear()
            click(bx, by)
            time.sleep(0.7)
            counts.append([sum(1 for h in hits if h["what"] == w and h.get("on") == "button") for w in ("mousedown", "click")])
        if turn == 1:
            shot(f"{SIDE}-{list(WAYS).index(way)}.png")
        print("RESULT", json.dumps({"side": SIDE, "way": way, "try": turn, "first [down, click]": counts[0], "second": counts[1]}), flush=True)
subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
