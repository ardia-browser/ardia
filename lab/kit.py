import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split("\nleft, top, right, bottom = window(")[0]


def swap(old, new, count=1):
    global source
    assert source.count(old) == count, (old, source.count(old))
    source = source.replace(old, new)


swap('{"loaded", "ready-popup", "ready-click"}', '{"loaded"}', 2)
swap('"--load-extension=" + ",".join(folders), "--disable-features=DisableLoadExtensionCommandLineSwitch", ', '')
swap('e=>{if(!["Control","Shift","Alt"].includes(e.key))fetch("/hit?what=page&key="+encodeURIComponent(e.code)+"&repeat="+e.repeat)}',
     'e=>{e.preventDefault();n++;fetch("/hit?what=page&n="+n+"&key="+encodeURIComponent(["ctrlKey","shiftKey","altKey","metaKey"].filter(k=>e[k]).map(k=>k.slice(0,-3)+"+").join("")+e.code))}')
swap('fetch("/hit?what=loaded")</script>', 'let n=0;for(const k of ["mousedown","click","contextmenu"])addEventListener(k,e=>{if(k=="contextmenu")e.preventDefault();n++;fetch("/hit?what="+k+"&n="+n+"&on="+e.target.localName)},true);fetch("/hit?what=loaded")</script>')
swap("<input id=i", "<button style='font:28px sans-serif;position:fixed;right:60px;bottom:60px;width:220px;height:90px'>Button</button><input id=i")
exec(compile(source, "keys.py", "exec"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts" / "agent"))
import real_input

HELPER = str(pathlib.Path(real_input.__file__))
PAGE_POINT, BUTTON = "-400,-60", "-178,-118"
MAIN = "meta" if MAC else "ctrl"
CODE = {**{c: "Key" + c.upper() for c in "abcdefghijklmnopqrstuvwxyz"}, **{c: "Digit" + c for c in "0123456789"},
        "minus": "Minus", "equal": "Equal", "backspace": "Backspace", "tab": "Tab", "bracketleft": "BracketLeft", "bracketright": "BracketRight", "enter": "Enter",
        "semicolon": "Semicolon", "apostrophe": "Quote", "grave": "Backquote", "backslash": "Backslash", "comma": "Comma", "period": "Period", "slash": "Slash", "space": "Space",
        "home": "Home", "end": "End", "pageup": "PageUp", "pagedown": "PageDown", "left": "ArrowLeft", "right": "ArrowRight", "up": "ArrowUp", "down": "ArrowDown", "delete": "Delete"}


def send(*steps, pid=None):
    began = time.monotonic()
    hits.clear()
    done = subprocess.run([sys.executable, HELPER, "--pid", str(pid or child.pid), "--wait", "8", *steps], capture_output=True, text=True, timeout=120)
    time.sleep(0.8)
    got = sorted((h for h in hits if "n" in h), key=lambda h: int(h["n"]))
    return done.returncode, done.stderr.strip(), [h["what"] + ":" + (h.get("key") or h.get("on") or "") for h in got], round(time.monotonic() - began, 1)


def say(name, ok, more):
    print("RESULT", json.dumps({"os": SIDE, "check": name, "ok": ok, **more}), flush=True)


for turn in (1, 2, 3):
    code, said, got, took = send("click", BUTTON)
    say(f"click a button {turn}", got == ["mousedown:button", "click:button"], {"exit": code, "got": got, "seconds": took, "said": said})
    code, said, got, took = send("right-click", BUTTON)
    say(f"right-click a button {turn}", "contextmenu:button" in got and "click:button" not in got, {"exit": code, "got": got, "said": said})
    code, said, got, took = send("click", PAGE_POINT, "wait", "0.3", "key", "y")
    say(f"key y {turn}", got[-1:] == ["page:KeyY"], {"exit": code, "got": got, "said": said})
    if turn == 1:
        shot(f"{SIDE}-page.png")
    code, said, got, took = send("click", PAGE_POINT, "wait", "0.3", "key", "ctrl+shift+9")
    say(f"chord ctrl+shift+9 {turn}", got[-1:] == ["page:ctrl+shift+Digit9"], {"exit": code, "got": got[-4:], "said": said})
    code, said, got, took = send("click", PAGE_POINT, "wait", "0.3", "key", "mod+l", "wait", "0.8", "key", "a", "key", "b")
    shot(f"{SIDE}-address-{turn}.png")
    say(f"mod+l then typing stays out of the page {turn}", code == 0 and not [g for g in got if g in ("page:KeyA", "page:KeyB")], {"exit": code, "got": got, "said": said})
    send("key", "escape", "wait", "0.3", "key", "escape")
steps = ["click", PAGE_POINT, "wait", "0.3"]
for name in CODE:
    steps += ["key", name]
code, said, got, took = send(*steps)
keys = [g[5:] for g in got if g.startswith("page:")]
say(f"all {len(CODE)} plain keys", keys == list(CODE.values()), {"exit": code, "arrived": len(keys), "wrong": [[a, b] for a, b in zip(CODE.values(), keys) if a != b][:8], "seconds": took, "said": said})
code, said, got, took = send("click", "5000,20")
say("a point outside the window is refused", code == 1 and got == [], {"exit": code, "got": got, "said": said})
code, said, got, took = send("key", "y", pid=os.getpid())
say("a process without a window is refused", code == 1 and got == [], {"exit": code, "got": got, "seconds": took, "said": said})
WINDOW = "import tkinter as t;w=t.Tk();w.geometry('420x260+200+200');w.title('Another app');e=t.Entry(w,font=('Arial',22));e.pack(pady=60);e.focus_force();w.mainloop()"
other = subprocess.Popen([sys.executable, "-c", WINDOW] if WIN else ["open", "-a", "TextEdit"] if MAC else ["xmessage", "-center", "Another app in front"])
time.sleep(6)
platform, Screen = real_input.PLATFORMS[sys.platform]
if MAC:
    other_pid = int(subprocess.run(["pgrep", "-x", "TextEdit"], capture_output=True, text=True).stdout.split()[0])
for turn in (1, 2, 3):
    if WIN or MAC:
        real_input.Hand(Screen(), platform, other.pid if WIN else other_pid, wait=8).take_front()
    else:
        subprocess.run(["xdotool", "search", "--name", "^xmessage$", "windowactivate"])
        time.sleep(1)
    front = Screen().front_pid()
    if turn == 1:
        shot(f"{SIDE}-other-app.png")
    hits.clear()
    try:
        real_input.Hand(Screen(), platform, child.pid, wait=8).do(("key", "y"))
        refused = "sent"
    except real_input.Miss as miss:
        refused = str(miss)
    time.sleep(0.8)
    say(f"another app in front stops the key {turn}", front != child.pid and "is in front" in refused and not [h for h in hits if "n" in h], {"front": front, "ardia": child.pid, "said": refused})
    code, said, got, took = send("click", PAGE_POINT, "wait", "0.3", "key", "y")
    say(f"and the next call brings Ardia back {turn}", code == 0 and got[-1:] == ["page:KeyY"], {"exit": code, "got": got, "said": said})
other.kill()
subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)] if WIN else ["kill", str(child.pid)], capture_output=True)
