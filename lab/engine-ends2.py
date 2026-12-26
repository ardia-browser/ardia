import json, os, pathlib, signal, subprocess, sys, time
source = pathlib.Path(__file__).with_name("saves.py").read_text().split("\nfor turn in range(1, TRIES + 1):")[0]
app, side, out, tries = sys.argv[1], sys.argv[2], pathlib.Path(sys.argv[3]), int(sys.argv[4])
sys.argv = ["saves.py", app, "main", str(out), "1"]
exec(compile(source, "saves.py", "exec"))


def family(pid):
    rows = [line.split(None, 2) for line in subprocess.run(["ps", "-eo", "pid=,ppid=,args="], capture_output=True, text=True).stdout.splitlines()]
    found, at = [pid], 0
    while at < len(found):
        found += [int(r[0]) for r in rows if int(r[1]) == found[at]]
        at += 1
    kind = {int(r[0]): (re.findall(r"--type=(\S+)", r[2] if len(r) > 2 else "") or [""])[0] for r in rows}
    return [p for p in found if kind.get(p) == "gpu-process"], [p for p in found if kind.get(p) == "zygote"]


def tree(pid):
    rows = [line.split() for line in subprocess.run(["ps", "-eo", "pid=,ppid="], capture_output=True, text=True).stdout.splitlines()]
    found, at = [pid], 0
    while at < len(found):
        found += [int(r[0]) for r in rows if int(r[1]) == found[at]]
        at += 1
    return found


def hit(pids, how):
    for p in pids:
        try:
            os.kill(p, how)
        except ProcessLookupError:
            pass


PAGE_LEAVE = "data:text/html,<title>leave</title><body style='font:30px sans-serif'>hold<input autofocus id=i><script>onbeforeunload=e=>{e.preventDefault();e.returnValue='x'}</script>"


def begin(name, turn):
    data = HOME / f"e-{side}-{name}-{turn}-{int(time.time())}"
    data.mkdir(mode=0o700)
    (data / "session.json").write_text(json.dumps(session()))
    (data / "telemetry.json").write_text(json.dumps({"version": 2, "sharing": False, "installId": "99999999-2222-4333-8444-555555555555", "decidedAt": 1, "askDoneAt": 1, "epoch": "q", "crashCursor": 1}))
    log = HOME / f"{data.name}.log"
    env = dict(os.environ, ARDIA_DATA_DIR=str(data), ARDIA_TEST_TELEMETRY_ENDPOINT="http://127.0.0.1:9/x", DISPLAY=":77", HOME=str(HOME))
    child = subprocess.Popen([APP, "--no-onboarding", "--password-store=basic"], env=env, stdout=open(log, "ab"), stderr=subprocess.STDOUT, start_new_session=True)
    control, until = None, time.monotonic() + 45
    while control is None and time.monotonic() < until:
        try:
            control = Control(data / "ArdiaControl.sock")
        except (OSError, RuntimeError, ValueError):
            time.sleep(0.25)
    for page in "abc":
        control("new_tab", url=f"{SITE}{page}.html")
        time.sleep(0.5)
    time.sleep(5)
    return data, log, child, control


def dumps(data):
    return len(list(data.rglob("*.dmp")))


def finish(data, log, child, name, turn, **more):
    for p in tree(child.pid)[::-1]:
        hit([p], signal.SIGKILL)
    text = log.read_text(errors="replace")
    for n, dump in enumerate(data.rglob("*.dmp")):
        shutil.copy(dump, out / f"{side}-{name}-{turn}-{n}.dmp")
    shutil.copy(log, out / f"{side}-{name}-{turn}.log")
    print("RESULT", json.dumps({"side": side, "case": name, "try": turn, "goodbye": "Goodbye" in text, "zygote_lines": text.count("Failed to send GetTerminationStatus"), **more}), flush=True)
    time.sleep(0.5)
    shutil.rmtree(data, ignore_errors=True)


def new_gpu(pid, old, limit=15):
    until = time.monotonic() + limit
    while time.monotonic() < until:
        if not alive(pid):
            return "gone"
        fresh = [p for p in family(pid)[0] if p not in old]
        if fresh:
            return round(limit - (until - time.monotonic()), 2)
        time.sleep(0.1)
    return None


def ends(name, hows, busy, turn):
    data, log, child, control = begin(name, turn)
    load = [subprocess.Popen(["sh", "-c", "while :; do :; done"]) for _ in range(os.cpu_count() * 6)] if busy else []
    time.sleep(3 if busy else 0)
    everyone, began = sorted(set(tree(child.pid))), time.monotonic()
    for how in hows:
        hit(everyone, how)
    while alive(child.pid) and time.monotonic() - began < 14:
        time.sleep(0.02)
    ended = None if alive(child.pid) else round(time.monotonic() - began, 2)
    for one_load in load:
        one_load.kill()
    time.sleep(2)
    finish(data, log, child, name, turn, ended_s=ended, exit=child.poll(), dumps=dumps(data))


def main_only(name, turn):
    data, log, child, control = begin(name, turn)
    began = time.monotonic()
    hit([child.pid], signal.SIGHUP)
    while alive(child.pid) and time.monotonic() - began < 14:
        time.sleep(0.02)
    ended = None if alive(child.pid) else round(time.monotonic() - began, 2)
    time.sleep(1)
    finish(data, log, child, name, turn, ended_s=ended, exit=child.poll(), dumps=dumps(data))


def zygotes_gone(name, turn):
    data, log, child, control = begin(name, turn)
    began = time.monotonic()
    hit(family(child.pid)[1], signal.SIGKILL)
    seen = {}
    for at in (3, 8, 13, 25):
        time.sleep(max(0, began + at - time.monotonic()))
        seen[at] = dumps(data)
        if at in (3, 13):
            try:
                control("new_tab", url=f"{SITE}d.html")
            except (OSError, RuntimeError):
                pass
    finish(data, log, child, name, turn, still_running=alive(child.pid), dumps_after_s=seen)


def gpu_gone(name, turn, first=None):
    data, log, child, control = begin(name, turn)
    more = first(control, child, turn) if first else {}
    if not alive(child.pid):
        return finish(data, log, child, name, turn, ended_before=True, **more)
    old = family(child.pid)[0]
    hit(old, signal.SIGKILL)
    back = new_gpu(child.pid, old)
    if back is None:
        try:
            control("windows.create", url=f"{SITE}d.html")
        except (OSError, RuntimeError) as problem:
            more["create"] = repr(problem)[:120]
        more["after_new_window"] = new_gpu(child.pid, old)
    time.sleep(3)
    shot(f"{side}-{name}-{turn}.png")
    finish(data, log, child, name, turn, had_gpu=len(old), gpu_back_s=back, still_running=alive(child.pid), dumps=dumps(data), **more)


def close_last(control, child, turn):
    for window in {t["window"] for t in (lambda r: r if isinstance(r, list) else r["tabs"])(control("tabs.list"))}:
        control("windows.close", window=window)
    time.sleep(5)
    if not alive(child.pid):
        return {}
    return {"windows_left": control("status").get("windows")}


def quit_without_helpers(name, turn):
    data, log, child, control = begin(name, turn)
    everyone, began = [p for p in tree(child.pid) if p != child.pid], time.monotonic()
    try:
        control.s.sendall((json.dumps({"id": 9999, "method": "quit", "params": {}}) + "\n").encode())
    except OSError:
        pass
    time.sleep(0.02)
    hit(everyone, signal.SIGTERM)
    while alive(child.pid) and time.monotonic() - began < 20:
        time.sleep(0.02)
    ended = None if alive(child.pid) else round(time.monotonic() - began, 2)
    time.sleep(1)
    finish(data, log, child, name, turn, ended_s=ended, exit=child.poll(), dumps=dumps(data))


def cancel_quit(control, child, turn):
    control("new_tab", url=f"{SITE}leave.html")
    time.sleep(3)
    keys("mousemove", "700", "500", "click", "1")
    time.sleep(0.5)
    keys("key", "a", "b", "c")
    time.sleep(0.5)
    keys("key", "ctrl+shift+q")
    time.sleep(3)
    shot(f"{side}-cancel-{turn}-asked.png")
    keys("key", "Escape")
    time.sleep(3)
    shot(f"{side}-cancel-{turn}-stayed.png")
    return {"stayed": alive(child.pid)}


T, H = signal.SIGTERM, signal.SIGHUP
CASES = {"term": lambda n, t: ends(n, (T,), False, t), "term-busy": lambda n, t: ends(n, (T,), True, t), "term-hup": lambda n, t: ends(n, (T, H), False, t), "hup": lambda n, t: ends(n, (H,), False, t), "term-hup-busy": lambda n, t: ends(n, (T, H), True, t),
         "hup-main": lambda n, t: main_only(n, t), "quit-without-helpers": quit_without_helpers, "zygotes-gone": zygotes_gone, "gpu-gone": gpu_gone, "cancelled-quit": lambda n, t: gpu_gone(n, t, cancel_quit)}
only = os.environ["ONLY"].split(",")
for turn in range(1, tries + 1):
    for name, case in ((n, CASES[n]) for n in only):
        try:
            case(name, turn)
        except Exception as problem:
            print("RESULT", json.dumps({"side": side, "case": name, "try": turn, "problem": repr(problem)[:400]}), flush=True)
            subprocess.run(["pkill", "-9", "-x", "ardia"])
            time.sleep(1)
