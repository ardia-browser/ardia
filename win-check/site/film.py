#!/usr/bin/env python3
import http.server, importlib.machinery, importlib.util, json, os, pathlib, shutil, subprocess, sys, threading, urllib.parse
root = pathlib.Path(__file__).resolve().parents[2]
loader = importlib.machinery.SourceFileLoader("film_android", str(root / "scripts/agent/film-android"))
film = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader)); loader.exec_module(film)
assert film.on_a_throwaway_runner()
pause = lambda seconds: film.until(lambda: False, seconds)
temp = pathlib.Path(os.environ["RUNNER_TEMP"]); film.OUT.mkdir(parents=True, exist_ok=True); site = root / "apps/site"
run = lambda command, log, **more: film.run(command, film.OUT / log, **more)
run(["npm", "i", "-g", "pnpm@12"], "pnpm.log"); run(["pnpm", "install", "--frozen-lockfile"], "install.log", cwd=site)
def build(side):
    run(["pnpm", "build"], f"site-{side}.log", cwd=site); shutil.copytree(site / "dist", temp / f"site-{side}")
build("after"); page = site / "src/components/MoreFeatures.astro"; kept = page.read_text(); assert kept.count("    overflow-anchor: none;\n") == 1
page.write_text(kept.replace("    overflow-anchor: none;\n", "")); build("before"); page.write_text(kept)
PROBE = """<script>addEventListener('load',async()=>{const pause=ms=>new Promise(d=>setTimeout(d,ms));const go=y=>scrollTo({top:y,behavior:'instant'});await pause(1500);const all=[];
for(const off of [-24,-18,-12,-6]){const b=document.querySelector('[data-little]').getBoundingClientRect(),line=b.top+scrollY+b.height*.4+off;go(line+120);await pause(2600);for(let n=119;n>=0;n-=7){go(line+Math.max(0,n));await pause(16)}go(line);
let last=scrollY,moves=0,turns=0,way=0;const end=performance.now()+4000;while(performance.now()<end){await new Promise(requestAnimationFrame);const by=scrollY-last;if(Math.abs(by)>=.5){moves++;if(way&&Math.sign(by)!==way)turns++;way=Math.sign(by);last=scrollY}}all.push({off,moves,turns})}
fetch('/log?'+encodeURIComponent(JSON.stringify(all)))})</script>"""
last = {}
def serve(side, port):
    class Handler(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *a, **k): super().__init__(*a, directory=str(temp / f"site-{side}"), **k)
        def log_message(self, *a): pass
        def do_GET(self):
            if self.path.startswith("/log?"): last[side] = json.loads(urllib.parse.unquote(self.path[5:])); self.send_response(204); return self.end_headers()
            if self.path.split("?")[0] != "/": return super().do_GET()
            body = (temp / f"site-{side}/index.html").read_text().replace("</body>", PROBE + "</body>").encode()
            self.send_response(200); self.send_header("Content-Type", "text/html; charset=utf-8"); self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)
    threading.Thread(target=http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever, daemon=True).start()
PORTS = {"before": 8101, "after": 8102}
for side, port in PORTS.items(): serve(side, port)
sdk = pathlib.Path(os.environ["ANDROID_HOME"]); os.environ["PATH"] = f"{sdk / 'platform-tools'}:{os.environ['PATH']}"
os.environ.update(JAVA_HOME=os.environ["JAVA_HOME_17_X64"], ARDIA_MOBILE_PROFILE="mobile-ci")
film.run(["sudo", "chmod", "666", "/dev/kvm"]); film.run(["sudo", "rm", "-rf", "/usr/share/dotnet", "/opt/ghc", "/usr/local/share/boost"])
device = film.Device(); image = film.install_sdk(sdk, "35"); apks = film.build("after", film.PREPARE_SOURCE.read_text()); film.run(["./gradlew", "--stop"], film.OUT / "stop.log", cwd=root / "apps/android")
film.boot(sdk, image, device); device.shell("settings put global hide_error_dialogs 1"); film.until(lambda: "launcher" in device.shell("dumpsys window | grep mCurrentFocus", may_fail=True).lower(), 90)
print("PREPARED", film.prepare_app(device, "after", apks, []))
for port in PORTS.values(): device.adb("reverse", f"tcp:{port}", f"tcp:{port}")
device.shell("echo 'chrome --disable-fre --no-default-browser-check --no-first-run' > /data/local/tmp/chrome-command-line; am set-debug-app --persistent com.android.chrome", may_fail=True)
missing = []
for name, package in {"ardia": film.PACKAGE, "chrome": "com.android.chrome"}.items():
    for side, port in PORTS.items():
        last.pop(side, None); clip = None
        if name == "ardia": device.shell("rm -f /sdcard/film.mp4"); clip = subprocess.Popen(["adb", "-s", f"emulator-{film.PORT}", "shell", "screenrecord --size 720x1560 --bit-rate 6000000 --time-limit 60 /sdcard/film.mp4"]); pause(1.5)
        device.shell(f"am start -W -a android.intent.action.VIEW -d http://127.0.0.1:{port}/ -p {package}"); film.until(lambda: side in last, 75)
        print("SITE", name, side, json.dumps(last.get(side)), flush=True); missing += [] if side in last else [(name, side)]
        if clip: device.shell("pkill -INT screenrecord", may_fail=True); clip.wait(timeout=30); device.adb("pull", "/sdcard/film.mp4", str(film.OUT / f"{side}.mp4"), limit=120)
        else: device.step("shot", f"chrome-{side}", film.OUT / "site")
device.adb("emu", "kill", may_fail=True); pause(8)
if missing: raise SystemExit(f"no data for {missing}")
