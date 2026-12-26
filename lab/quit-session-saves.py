import json, os, pathlib, pwd, re, socket, struct, subprocess, sys, time
side, turn = sys.argv[1:3]
how = sys.argv[3] if len(sys.argv) > 3 else ""
slow, shot, busy = False, True, how.endswith("busy")
scope = how.startswith("scope")
user = pwd.getpwnam("lab")
SITE = "http://127.0.0.1:8791/"
runtime = f"/run/user/{user.pw_uid}"
data = pathlib.Path(f"/home/lab/data-{side}-{turn}")
who = ["runuser", "-u", "lab", "--", "env", "HOME=/home/lab", f"XDG_RUNTIME_DIR={runtime}", f"DBUS_SESSION_BUS_ADDRESS=unix:path={runtime}/bus"]


BEGAN = time.monotonic()


def note(what):
    print("STEP", side, turn, round(time.monotonic() - BEGAN, 1), what, flush=True)


def as_lab(*args, limit=15):
    try:
        return subprocess.run([*who, *args], capture_output=True, text=True, timeout=limit, stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired as slow:
        note(f"{args[0]} took over {limit} s")
        return subprocess.CompletedProcess(args, 124, (slow.stdout or b"").decode(), (slow.stderr or b"").decode())


def wait(what, test, limit):
    until = time.monotonic() + limit
    while time.monotonic() < until:
        found = test()
        if found:
            return found
        time.sleep(0.1)
    note(f"NOTHING: no {what} in {limit} s; {globals().get('problem')}; " + subprocess.run(f"tail -c 600 /home/lab/{side}-{turn}.log", shell=True, capture_output=True, text=True).stdout.replace("\n", " / "))
    raise SystemExit(1)


class Control:
    def __init__(self, path):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(15)
        self.s.connect(str(path))
        self.rest, self.n = b"", 0
        self("hello", protocol=4)

    def __call__(self, method, **params):
        self.n += 1
        self.s.sendall((json.dumps({"id": self.n, "method": method, "params": params}) + "\n").encode())
        while True:
            while b"\n" in self.rest:
                line, self.rest = self.rest.split(b"\n", 1)
                reply = json.loads(line)
                if reply.get("id") == self.n:
                    if reply.get("error"):
                        raise RuntimeError(reply["error"])
                    return reply.get("result")
            chunk = self.s.recv(1 << 16)
            if not chunk:
                raise RuntimeError("closed")
            self.rest += chunk


def main_process():
    for entry in pathlib.Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                command = (entry / "cmdline").read_bytes()
                exe = os.readlink(entry / "exe")
            except OSError:
                continue
            if f"/home/lab/{side}/" in exe and exe.endswith("/ardia") and b"--type=" not in command:
                return int(entry.name)
    return None


def state(pid):
    try:
        return pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] not in "ZX"
    except OSError:
        return False


display = "none"
flags = ["env", "-u", "XDG_CONFIG_HOME", "HOME=/home/lab", "DISPLAY=:79", f"ARDIA_DATA_DIR={data}", "ARDIA_TEST_TELEMETRY_ENDPOINT=http://127.0.0.1:9/x"]
subprocess.run(["runuser", "-u", "lab", "--", "mkdir", "-m", "700", str(data)], check=True)
session = {"version": 2, "profiles": {"default": {"id": "default", "name": "Personal", "color": "#007AFF", "icon": None, "createdAt": 1}}, "profileOrder": ["default"], "windows": [{"id": "w1", "profileId": "default", "incognito": False, "sidebarOpen": True, "frame": [40, 40, 1080, 720], "createdAt": 1, "tabIds": [], "activeTabIds": {}}], "windowOrder": ["w1"], "focusedWindowId": "w1", "tabs": [], "groups": [], "splits": [], "closedTabs": [], "closedWindows": [], "closedGroups": [], "cleanedTabs": [], "settings": {"defaultProfileId": "default", "onboardingCompleted": True, "cliControl": True, "restoreSession": True, "warnBeforeQuitting": False}}
for name, value in {"session.json": session, "telemetry.json": {"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}}.items():
    (data / name).write_text(json.dumps(value))
    os.chown(data / name, user.pw_uid, user.pw_gid)
app = subprocess.run(["find", f"/home/lab/{side}", "-maxdepth", "3", "-path", "*bin/ardia"], capture_output=True, text=True).stdout.split()[0]
log = f"/home/lab/{side}-{turn}.log"
command = [*flags, app, "--no-onboarding", "--password-store=basic"]
login = subprocess.run(["systemd-run", "--quiet", "--collect", f"--unit=lab-plain-{side}-{turn}", "-p", "User=lab", "-p", "PAMName=login", "-p", "WorkingDirectory=/home/lab", "-p", f"StandardOutput=append:{log}", "-p", f"StandardError=append:{log}", *(["sleep", "infinity"] if scope else command)], capture_output=True, text=True)
note(f"login {login.returncode} {login.stderr.strip()[:200]}")
time.sleep(3)
note(subprocess.run(f"loginctl list-sessions --no-legend; ls -ld {runtime} {runtime}/bus", shell=True, capture_output=True, text=True).stdout.replace("\n", " / ")[:400])
if scope:
    made = subprocess.Popen([*who, "systemd-run", "--user", "--quiet", "--scope", "--slice=app.slice", f"--unit=app-ardia-{turn}.scope", *command], stdout=open(log, "ab"), stderr=subprocess.STDOUT, start_new_session=True)


problem = ""


def connect():
    global problem
    os.seteuid(user.pw_uid)
    try:
        return Control(data / "ArdiaControl.sock")
    except (OSError, RuntimeError, ValueError) as error:
        problem = repr(error)[:200]
        return None
    finally:
        os.seteuid(0)


control = wait("Ardia", connect, 45)
note("Ardia answers")
if shot:
    for page in "bc":
        control("new_tab", url=f"{SITE}{page}.html")
        time.sleep(1)
control("new_tab", url=f"{SITE}a.html")
time.sleep(9)
if slow:
    subprocess.Popen([*who, "systemd-run", "--user", "--quiet", "--scope", "--slice=app.slice", f"--unit=app-slow-{turn}.scope", "env", f"WAYLAND_DISPLAY={display}", "python3", "/home/lab/probe.py", "gnome", "10", f"/home/lab/slow-{side}-{turn}.jsonl"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    time.sleep(3)
pid = main_process()
rows = control("tabs.list")
rows = rows if isinstance(rows, list) else rows["tabs"]
ids = {(t.get("url") or "")[-6:-5]: t["id"] for t in rows if SITE in (t.get("url") or "")}
ignored = re.search(r"SigIgn:\s*(\w+)", pathlib.Path(f"/proc/{pid}/status").read_text())
place = pathlib.Path(f"/proc/{pid}/cgroup").read_text().strip().split("/")[-1]
early = f"{SITE}e.html" in (data / "session.json").read_text()
load = [subprocess.Popen(["sh", "-c", "while :; do :; done"]) for _ in range(os.cpu_count() * 6)] if busy else []
time.sleep(3 if busy else 0)
asked = time.monotonic()
if slow:
    note(f"asked at {asked:.3f}")
family = subprocess.run("ps -eo pid=,args= | grep -E 'type=(gpu-process|zygote)' | grep -v grep | cut -c1-60", shell=True, capture_output=True, text=True).stdout
note("graphics and zygote " + str(family.count("gpu-process")) + " " + str(family.count("zygote")))
kin = [r.split(None, 1) for r in subprocess.run(["ps", "-u", "lab", "-o", "pid=,args="], capture_output=True, text=True).stdout.splitlines() if f"/home/lab/{side}/" in r]
watch = {"gpu": [int(p) for p, a in kin if "--type=gpu-process" in a], "zygote": [int(p) for p, a in kin if "--type=zygote" in a]}
sessions = [line.split()[0] for line in subprocess.run(["loginctl", "list-sessions", "--no-legend"], capture_output=True, text=True).stdout.splitlines() if " lab " in line and "manager" not in line]
first = time.monotonic()
control("activate_tab", tab=ids["b"])
control("eval_command", command="togglePin")
control("close_tab", tab=ids["c"])
control("new_tab", url=f"{SITE}e.html")
burst = round(time.monotonic() - first, 3)
asked = time.monotonic()
quitting = subprocess.Popen(["loginctl", "terminate-session", *sessions], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
order = {}
saved_after = None
while time.monotonic() - asked < 40:
    if saved_after is None and f"{SITE}e.html" in (data / "session.json").read_text():
        saved_after = round(time.monotonic() - asked, 2)
    if "ardia" not in order and not state(pid):
        order["ardia"] = round(time.monotonic() - asked, 3)
    for name, pids in watch.items():
        if pids and name not in order and not any(state(p) for p in pids):
            order[name] = round(time.monotonic() - asked, 3)
    if len(order) == 1 + sum(1 for pids in watch.values() if pids):
        break
    time.sleep(0.003)
for one_load in load:
    one_load.kill()
time.sleep(2)
text = pathlib.Path(f"/home/lab/{side}-{turn}.log").read_text(errors="replace")
dumps = [str(p.relative_to(data)) for p in data.rglob("*.dmp")]
disk = json.loads((data / "session.json").read_text())
rows = disk["tabs"].values() if isinstance(disk["tabs"], dict) else disk["tabs"]
kept = {"opened": any(f"{SITE}e.html" in str(t.get("url")) for t in rows), "closed": not any(f"{SITE}c.html" in str(t.get("url")) for t in rows), "pinned": ids["b"] in json.dumps({k: v for k, v in disk.items() if k not in ("tabs",)}) or any(f"{SITE}b.html" in json.dumps(t) and any(t.get(k) for k in ("pinned", "pinnedUrl", "pinnedAt")) for t in rows)}
print("ROWB", json.dumps([t for t in rows if f"{SITE}b.html" in json.dumps(t)])[:300], flush=True)
print("RESULT", json.dumps({"disk": kept, "burst_s": burst, "session_open": json.loads((data / "telemetry.json").read_text()).get("sessionOpen"), "kind": how, "sessions": sessions, "place": place, "side": side, "try": turn, "gone_after_s": order, "dumps": dumps, "goodbye": "Goodbye" in text, "said": [l[-200:] for l in text.splitlines() if "FATAL" in l or "GPU process" in l][:4]}), flush=True)
