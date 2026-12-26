#!/usr/bin/env python3
import importlib.machinery
import importlib.util
import json
import os
import pathlib
import shutil
import subprocess
import sys

here = pathlib.Path(__file__).resolve().parent
loader = importlib.machinery.SourceFileLoader("film_iphone", str(here / "film-iphone"))
film = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
loader.exec_module(film)
after, before = sys.argv[1:3]
if not film.on_a_ci_virtual_mac():
    sys.exit("only on a CI runner's virtual Mac")
out = film.OUT
shutil.rmtree(out, ignore_errors=True)
out.mkdir(parents=True)


def filmed(name, app, *rest):
    with open(out / f"{name}-server.log", "w") as log:
        server = subprocess.Popen([sys.executable, "-I", str(here / "broken-download.py")], stdout=log, stderr=subprocess.STDOUT)
        try:
            return film.film(name, app, *rest)
        finally:
            server.kill()
            server.wait()


result = {"failed": None}
try:
    xcode = max(pathlib.Path("/Applications").glob("Xcode_27*.app"), key=lambda path: [int(part) for part in film.re.findall(r"\d+", path.name)], default=None)
    if not xcode:
        raise RuntimeError("the runner has no Xcode 27")
    os.environ.update(DEVELOPER_DIR=str(xcode / "Contents/Developer"), ARDIA_MOBILE_PREBUILT="1", CARGO_TARGET_DIR=str(film.ROOT / "target"))
    work = pathlib.Path(os.environ["RUNNER_TEMP"]) / "film-iphone"
    work.mkdir()
    source, device = (here / "film-iphone-steps.swift").read_text(), film.pick_simulator()
    apps = {side: film.build(side, commit, work) for side, commit in (("after", after), ("before", before))}
    film.build_steps(work, source, device)
    film.simctl("status_bar", device, "override", "--time", "9:41", "--batteryState", "charged", "--batteryLevel", "100")
    for scenario in ("retry",):
        settings, steps = film.parse_scenario((here / f"{scenario}.txt").read_text())
        for side in ("before", "after"):
            result[f"{scenario}-{side}"] = filmed(f"{scenario}-{side}", apps[side], work, device, settings, steps)
except Exception as error:
    result["failed"] = str(error)
(out / "result.json").write_text(json.dumps(result, indent=2))
print(json.dumps(result, indent=2))
sys.exit(0 if result["failed"] is None else 1)
