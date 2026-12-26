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


def one(name, order, turn):
    data = HOME / f"q-{side}-{name}-{turn}"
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
    pid = control.pid
    gpu, zygotes = family(pid)
    load = [subprocess.Popen(["sh", "-c", "while :; do :; done"]) for _ in range(os.cpu_count() * 6)] if name.startswith("busy") else []
    time.sleep(3 if load else 0)
    start_at = time.monotonic()
    for wait_s, who, how in order:
        time.sleep(wait_s)
        if who == "tab":
            control("new_tab", url=f"{SITE}d.html")
        elif who == "all":
            everyone = sorted(set(tree(pid)))
            for one_signal in how if isinstance(how, tuple) else (how,):
                hit(everyone, one_signal)
        elif who == "all-main-last":
            hit([p for p in tree(pid) if p != pid] + [pid], how)
        else:
            hit({"main": [pid], "gpu": gpu, "zygote": zygotes, "both": zygotes + gpu}[who], how)
    while alive(pid) and time.monotonic() - start_at < 14:
        time.sleep(0.02)
    took = round(time.monotonic() - start_at, 2) if not alive(pid) else None
    now = family(pid) if took is None else ([], [])
    for one_load in load:
        one_load.kill()
    if took is None:
        os.kill(pid, signal.SIGKILL)
    time.sleep(1.5)
    was_open = json.loads((data / "telemetry.json").read_text()).get("sessionOpen")
    code = child.poll() if child.pid == pid else f"launcher {child.poll()}"
    text = log.read_text(errors="replace")
    dumps = [p for p in data.rglob("*.dmp")]
    for n, dump in enumerate(dumps):
        shutil.copy(dump, out / f"{side}-{name}-{turn}-{n}.dmp")
    shutil.copy(log, out / f"{side}-{name}-{turn}.log")
    print("RESULT", json.dumps({"kind": "forced", "side": side, "case": name, "try": turn, "gpu": len(gpu), "zygotes": len(zygotes), "ended_s": took, "exit": code, "new_gpu": len(now[0]), "dumps": len(dumps), "goodbye": "Goodbye" in text, "session_open": was_open, "said": [l[-200:] for l in text.splitlines() if "FATAL" in l or "GPU process" in l or "gpu_process_host" in l][:5]}), flush=True)
    try:
        os.killpg(os.getpgid(child.pid), signal.SIGKILL)
    except ProcessLookupError:
        pass
    time.sleep(0.5)
    shutil.rmtree(data, ignore_errors=True)


K, T = signal.SIGKILL, signal.SIGTERM
H, C = signal.SIGHUP, signal.SIGCONT
CASES = {
    "tab-then-term": [(0, "tab", None), (0.25, "all", T)],
    "tab-then-term-hup": [(0, "tab", None), (0.25, "all", (T, C, H))],
    "term-hup": [(0, "all", (T, C, H))],
    "hup-only": [(0, "all", H)],
    "main-term-hup": [(0, "main", T), (0, "main", H)],
}
for turn in range(1, tries + 1):
    for name, order in CASES.items():
        try:
            one(name, order, turn)
        except Exception as problem:
            print("RESULT", json.dumps({"kind": "forced", "side": side, "case": name, "try": turn, "problem": repr(problem)[:400]}), flush=True)
            subprocess.run(["pkill", "-9", "-x", "ardia"])
