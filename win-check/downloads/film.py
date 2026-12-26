#!/usr/bin/env python3
import importlib.machinery
import importlib.util
import pathlib
import re
import subprocess
import sys

here = pathlib.Path(__file__).resolve().parent
loader = importlib.machinery.SourceFileLoader("film_android", str(here.parents[1] / "scripts/agent/film-android"))
film = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
loader.exec_module(film)
starts_with = film.found


def exact_first(tree, label):
    for node in tree.iter("node"):
        if label in (node.get("text"), node.get("content-desc")):
            left, top, right, bottom = map(int, re.findall(r"-?\d+", node.get("bounds")))
            return (left + right) // 2, (top + bottom) // 2
    return starts_with(tree, label)


film.found = exact_first
prepare = film.prepare_app


def with_another_apps_file(device, side, apks, settings):
    problems = prepare(device, side, apks, settings)
    folder = "/sdcard/Download"
    device.shell("content delete --uri content://media/external/downloads", may_fail=True)
    device.shell(f"find {folder} -type f -delete; echo 'Notes of another app' > /data/local/tmp/o; cp /data/local/tmp/o {folder}/microg-notes.txt; content call --uri content://media --method scan_file --arg {folder}/microg-notes.txt")
    print("files", side, device.shell(f"ls {folder}").split("\n"), flush=True)
    return problems


film.prepare_app = with_another_apps_file
plain_run = subprocess.run


def through_this_file(command, *rest, **options):
    if isinstance(command, list) and "--on-runner" in command:
        command = ["win-check/downloads/film.py" if part == "scripts/agent/film-android" else part for part in command]
    return plain_run(command, *rest, **options)


film.subprocess.run = through_this_file
if __name__ == "__main__":
    if "--on-runner" in sys.argv:
        subprocess.Popen([sys.executable, "-I", str(here / "server.py")])
    sys.exit(film.main())
