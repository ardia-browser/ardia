#!/usr/bin/env python3
import http.server, importlib.machinery, importlib.util, json, os, pathlib, re, sys, threading, urllib.parse
root = pathlib.Path(__file__).resolve().parents[2]
loader = importlib.machinery.SourceFileLoader("film_android", str(root / "scripts/agent/film-android"))
film = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader)); loader.exec_module(film)
assert film.on_a_throwaway_runner()
pause = lambda seconds: film.until(lambda: False, seconds)
prefix = film.found
def exact_first(tree, label):
    for node in tree.iter("node"):
        if label in (node.get("text"), node.get("content-desc")):
            l, t, r, b = map(int, re.findall(r"-?\d+", node.get("bounds")))
            return (l + r) // 2, (t + b) // 2
    return prefix(tree, label)
film.found = exact_first
PLAIN = "width=device-width"
KINDS = [("percent", 412, PLAIN + ",initial-scale=1", "early"), ("percent", 412, PLAIN, "early"), ("percent", 412, PLAIN, "late"), ("percent", 412, PLAIN, "dialog"), ("percent", 460, PLAIN, "dialog")]
SIZES = {"dvh": "width:100vw;height:100dvh", "inset": "inset:0;width:auto;height:auto", "percent": "width:100%;height:100%"}
def page(n):
    size, wide, viewport, when = KINDS[n]
    dialog = f"position:fixed;top:0;left:0;max-width:none;max-height:none;margin:0;border:0;padding:0;box-sizing:border-box;background:#0d1117;color:#fff;display:flex;flex-direction:column;{SIZES[size]}"
    buttons = "<label><input type=checkbox> Create more</label><button>Cancel</button><button id=create style='background:#238636;color:#fff'>Create</button>"
    row = "display:flex;gap:12px;padding:16px;justify-content:flex-end;align-items:center;white-space:nowrap"
    return f"""<!doctype html><meta name=viewport content="{viewport}"><title>Case {n}</title><style>button{{font:18px system-ui;padding:8px 18px}}</style>
<body style="margin:0;background:#0d1117;color:#fff;font:18px system-ui"><button id=open style="margin:30px" onclick="{'grow();' if when == 'dialog' else ''}d.showModal();d.style.display='flex'">Open {n}</button><div style="height:3000px;width:{wide if when == 'early' else 100}px" id=wide>wide</div>
<dialog id=d style="{dialog};display:none"><h2 style="padding:0 16px">New issue</h2><div style="flex:1;overflow:auto;padding:16px"><input id=title aria-label="Title" placeholder="Title" style="font-size:14px;width:90%"><div style="height:1200px">Body</div></div><div style="{row}">{buttons}</div></dialog>
<script>const grow=()=>{{document.getElementById('wide').style.width='{wide}px'}};{'setTimeout(grow,1200);' if when == 'late' else ''}const u=s=>{{const e=document.createElement('i');e.style.cssText='position:fixed;visibility:hidden;width:0;height:'+s;document.documentElement.append(e);const h=e.offsetHeight;e.remove();return h}};
setInterval(()=>{{const v=visualViewport,b=document.getElementById('create').getBoundingClientRect();fetch('/log?'+encodeURIComponent(JSON.stringify({{n:{n},inner:innerHeight,vv:Math.round(v.height),scale:+v.scale.toFixed(2),left:Math.round(v.offsetLeft),vw:Math.round(v.width),doc:document.documentElement.scrollWidth,client:document.documentElement.clientWidth,clientH:document.documentElement.clientHeight,top:Math.round(v.offsetTop),bottom:Math.round(b.bottom),right:Math.round(b.right),w:innerWidth,vh:u('100vh'),dvh:u('100dvh'),svh:u('100svh'),lvh:u('100lvh')}})))}},400)</script>"""
last = {}
missing = []
class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        if self.path.startswith("/log?"):
            said = json.loads(urllib.parse.unquote(self.path[5:])); last[said.pop("n")] = said; body = b"ok"
        elif re.fullmatch(r"/\d+", self.path): body = page(int(self.path[1:])).encode()
        else: return self.send_error(404)
        self.send_response(200); self.send_header("Content-Type", "text/html; charset=utf-8"); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1", 8899), Handler).serve_forever, daemon=True).start()
film.OUT.mkdir(parents=True, exist_ok=True)
sdk = pathlib.Path(os.environ["ANDROID_HOME"]); os.environ["PATH"] = f"{sdk / 'platform-tools'}:{os.environ['PATH']}"
os.environ.update(JAVA_HOME=os.environ["JAVA_HOME_17_X64"], ARDIA_MOBILE_PROFILE="mobile-ci")
film.run(["sudo", "chmod", "666", "/dev/kvm"]); film.run(["sudo", "rm", "-rf", "/usr/share/dotnet", "/opt/ghc", "/usr/local/share/boost"])
device = film.Device(); image = film.install_sdk(sdk, "35"); apks = film.build("after", film.PREPARE_SOURCE.read_text())
film.run(["./gradlew", "--stop"], film.OUT / "stop.log", cwd=root / "apps/android")
film.boot(sdk, image, device); device.shell("settings put global hide_error_dialogs 1")
film.until(lambda: "launcher" in device.shell("dumpsys window | grep mCurrentFocus", may_fail=True).lower(), 90)
print("PREPARED", film.prepare_app(device, "after", apks, [])); print("WEBVIEW", device.shell("dumpsys webviewupdate | grep -i 'current webview'", may_fail=True).strip())
def look(n, moment):
    pause(1.6); device.step("shot", f"{n}-{moment}", film.OUT / "strip"); said = last.get(n)
    cut = said and (said["bottom"] - said["top"] > said["vv"] + 1 or said["right"] - said["left"] > said["vw"] + 1)
    missing.extend([(n, moment)] if not said else []); print("SIZE", n, KINDS[n], moment, "NO DATA" if not said else "CUT" if cut else "ok", json.dumps(said), flush=True)
device.adb("reverse", "tcp:8899", "tcp:8899")
browsers = {"ardia": film.PACKAGE, "chrome": "com.android.chrome"}
device.shell("echo 'chrome --disable-fre --no-default-browser-check --no-first-run' > /data/local/tmp/chrome-command-line; am set-debug-app --persistent com.android.chrome; pm grant com.android.chrome android.permission.POST_NOTIFICATIONS", may_fail=True)
print("CHROME", device.shell("dumpsys package com.android.chrome | grep -m1 versionName", may_fail=True).strip())
for name, package in browsers.items():
    for n in range(len(KINDS)):
        last.pop(n, None); device.shell(f"am start -W -a android.intent.action.VIEW -d http://127.0.0.1:8899/{n} -p {package}"); pause(3.5); print("BROWSER", name, end=" "); look(n, f"{name}-page")
        problem = device.step("tap", f"Open {n}", film.OUT / "strip"); print("BROWSER", name, end=" "); look(n, f"{name}-dialog")
        if problem: print("STEP", name, n, problem[:260], flush=True)
device.adb("emu", "kill", may_fail=True); pause(8)
if missing: raise SystemExit(f"no data for {missing}")
