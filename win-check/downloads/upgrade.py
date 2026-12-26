#!/usr/bin/env python3
import os, pathlib, runpy, subprocess, sys, threading
here = pathlib.Path(__file__).resolve().parent; root = here.parents[1]
sys.argv = [str(here / "film.py")]; film = runpy.run_path(str(here / "film.py"))["film"]
assert film.on_a_throwaway_runner()
served = here.joinpath("server.py").read_bytes(); film.OUT.mkdir(parents=True, exist_ok=True); kept = pathlib.Path(os.environ["RUNNER_TEMP"]) / "server.py"; kept.write_bytes(served)
subprocess.Popen([sys.executable, "-I", str(kept)])
sdk = pathlib.Path(os.environ["ANDROID_HOME"]); os.environ["PATH"] = f"{sdk / 'platform-tools'}:{os.environ['PATH']}"
os.environ.update(JAVA_HOME=os.environ["JAVA_HOME_17_X64"], ARDIA_MOBILE_PROFILE="mobile-ci")
film.run(["sudo", "chmod", "666", "/dev/kvm"]); film.run(["sudo", "rm", "-rf", "/usr/share/dotnet", "/opt/ghc", "/usr/local/share/boost"])
prepare, device = film.PREPARE_SOURCE.read_text(), film.Device(); image = film.install_sdk(sdk, "35"); apks = {"after": film.build("after", prepare)}
film.run(["git", "fetch", "--depth", "1", "origin", "main"], cwd=root); film.run(["git", "checkout", "--force", "--quiet", "FETCH_HEAD"], cwd=root)
apks["before"] = film.build("before", prepare); film.run(["./gradlew", "--stop"], film.OUT / "stop.log", cwd=root / "apps/android")
film.boot(sdk, image, device); film.until(lambda: "launcher" in device.shell("dumpsys window | grep mCurrentFocus", may_fail=True).lower(), 90)
print("PREPARED", film.prepare_app(device, "before", apks["before"], []))
pause = lambda seconds: film.until(lambda: False, seconds)
def go(*steps):
    for verb, value in steps:
        problem = device.step(verb, value, film.OUT / "upgrade")
        if problem: raise SystemExit(f"STEP {verb} {value}: {problem[:300]}")
        pause(1.5)
LIST = [("tap", "Tabs,"), ("tap", "More"), ("tap", "Downloads"), ("tap", "microg-notes")]
go(("open", "http://10.0.2.2:8899/"), ("tap", "Get the notes"), ("tap", "Download"), ("wait", "4"), *LIST)
texts = lambda: [node.get("text") for node in device.screen().iter("node") if node.get("text")]
print("OLD APP", texts()); pause(5)
print(device.shell("content query --uri content://media/external/downloads --projection _display_name:date_added:_size", may_fail=True))
device.adb("install", "-r", "-g", str(apks["after"] / "app-debug.apk"), limit=240); go(("launch", ""), ("wait", "4"), *LIST); said = texts(); print("NEW APP", said)
device.step("shot", "upgraded", film.OUT / "upgrade"); ok = "Open with" in said; print("ALL AS EXPECTED" if ok else "THE OLD ROW STILL FAILS"); sys.exit(not ok)
