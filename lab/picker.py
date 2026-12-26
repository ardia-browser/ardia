import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nleft, top, right, bottom = window(")[0]
for old, new, n in (('{"loaded", "ready-popup", "ready-click"}', '{"loaded"}', 2), ('"--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", ', '', 1), ('"warnBeforeClosingWindow": False', '"warnBeforeClosingWindow": True', 1)):
    assert source.count(old) == n, old
    source = source.replace(old, new)
exec(compile(source, "keys.py", "exec"))
import queue
portal = subprocess.Popen(["/usr/bin/python3", str(pathlib.Path(__file__).with_name("portal.py"))], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
said = queue.Queue()
threading.Thread(target=lambda: [said.put(line.strip()) for line in portal.stdout], daemon=True).start()
print("RESULT portal", said.get(timeout=20), flush=True)
control("new_tab", url=SITE + "/two")
time.sleep(1.5)
tabs = control("tabs.list")
tabs = tabs if isinstance(tabs, list) else tabs.get("tabs") or tabs.get("items")
where = tabs[0].get("window") or tabs[0].get("windowId")
control("windows.create", url=SITE + "/start")
time.sleep(1.5)
control("windows.focus", window=where)
time.sleep(1.5)
left, top, right, bottom = window(child.pid)
click(right - 120, bottom - 90)
time.sleep(0.7)


def close(note, wait):
    link, box, began = Control(data), [], time.monotonic()

    def ask():
        try:
            box.append(str(link("windows.close", window=where)))
        except Exception as problem:
            box.append(str(problem))
    asking = threading.Thread(target=ask, daemon=True)
    asking.start()
    asking.join(wait)
    print("RESULT", json.dumps({"side": SIDE, "when": note, "answer": box[0][:300] if box else f"nothing within {wait} s", "after": round(time.monotonic() - began, 1)}), flush=True)
    shot(f"{SIDE}-{note.replace(' ', '-')}.png")


try:
    chord("ctrl+o")
    print("RESULT", SIDE, "portal heard:", said.get(timeout=15), flush=True)
    time.sleep(1)
    close("picker open", 5)
    portal.stdin.write("x\n")
    portal.stdin.flush()
    print("RESULT", SIDE, "portal:", said.get(timeout=10), flush=True)
    time.sleep(1.5)
    if SIDE == "after":
        close("picker gone", 4)
finally:
    portal.kill()
    child.kill()
