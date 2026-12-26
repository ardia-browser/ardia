import http.server, json, os, pathlib, subprocess, sys, threading, time, urllib.parse
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent / "kit/scripts/agent"))
import real_input as ri
OUT = pathlib.Path(sys.argv[1]); OUT.mkdir(parents=True, exist_ok=True)
hits = []


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        url = urllib.parse.urlparse(self.path)
        hits.append((url.path, url.query, self.headers.get("Sec-Fetch-Dest")))
        self.send_response(200); self.send_header("content-type", "text/html"); self.end_headers()
        self.wfile.write(b"""<!doctype html><title>links</title><style>*{margin:0}a{position:fixed;right:60px;width:420px;height:60px;background:#dbe7ff}</style><h1>Links</h1><a style=bottom:380px href=/target?plain>Plain</a><a style=bottom:280px download href=/target?download>Download</a><p id=p></p>
<script>for(const k of ['mousedown','mouseup','click'])addEventListener(k,e=>{p.textContent+=k+' alt '+e.altKey+'; ';fetch('/ev?'+k+'-alt-'+e.altKey)},true);onload=()=>fetch('/loaded')</script>""" if url.path == "/" else b"<h1>Target</h1>")

    def log_message(self, *_):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
threading.Thread(target=server.serve_forever, daemon=True).start()
app = next(p for p in (r"C:\Program Files\Google\Chrome\Application\chrome.exe", r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe") if os.path.exists(p))
data = pathlib.Path.home() / f"c{int(time.time())}"
child = subprocess.Popen([app, f"--user-data-dir={data}", "--no-first-run", "--no-default-browser-check", "--window-size=1000,700", f"http://127.0.0.1:{server.server_port}/"])
until = time.monotonic() + 40
while time.monotonic() < until and not any(h[0] == "/loaded" for h in hits):
    time.sleep(0.2)
time.sleep(3)
screen = ri.WindowsScreen(); hand = ri.Hand(screen, "windows", child.pid, wait=15); hand.take_front()
from PIL import ImageGrab
for name, y, keys in (("download link, no key", -323, []), ("plain link, Alt", -423, ["alt"]), ("download link, Alt", -323, ["alt"]), ("plain link, Alt", -423, ["alt"])):
    window, rect = hand.still_window(); hand.take_front(); aim = ri.place((-278, y), rect, screen.scale(window)); hits.clear()
    held = [e for k in keys for e in ri.key_events(k, "windows")]
    move, down, up = ri.step_events(("click", f"-278,{y}"), "windows", rect, screen.scale(window))
    for event in (move, *[e for e in held if e["down"]], down, up, *[e for e in held if not e["down"]]):
        screen.post(event); time.sleep(0.08)
    time.sleep(2.5)
    print("RESULT", json.dumps({"app": "Chrome", "click": name, "target": [h for h in hits if h[0] == "/target"], "events": [h[1] for h in hits if h[0] == "/ev"]}), flush=True)
ImageGrab.grab().save(OUT / "chrome.png")
subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)], capture_output=True)
