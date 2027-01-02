#!/usr/bin/env python3
"""Tells which engine patches a newer Chromium would break, before Helium or anyone else has moved to it.

  roll-check.py --to VERSION [--platform linux|mac|all] [--cache DIR] [--tarball FILE]... [--chromium URL]

Takes the pinned series base (series-zero-fuzz.py says what that is), merges in what Chromium changed in those files
between the pinned version and VERSION, and carries engine/patches/series over step by step. A step that no longer
applies is merged three ways and the next one goes on from the result, so each patch is reported for its own conflicts
only. Nothing in the repository changes. Only the files the series touches are fetched, so it needs no Chromium tree.

  refresh   the patch merges cleanly but no longer applies as written: regenerate it
  conflict  Chromium changed the lines the patch changes: port it by hand
  gone      Chromium moved or deleted a file the patch changes

Helium's own changes to a file are kept as they are now. Where Chromium changed the same lines, the file is listed as
Helium's to port, and what is said about it is a guess until Helium has moved. A patch that breaks because Helium
changed its own code isn't found, whether the result compiles isn't checked, and neither are Windows's patches.

Exit 0: every step carries over. 1: a patch needs a refresh or a port. 2: something couldn't be fetched or read.
"""
import argparse
import importlib.util
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import series_base  # noqa: E402

spec = importlib.util.spec_from_file_location("series_zero_fuzz", pathlib.Path(__file__).with_name("series-zero-fuzz.py"))
zero_fuzz = importlib.util.module_from_spec(spec)
spec.loader.exec_module(zero_fuzz)

CHROMIUM = "https://github.com/chromium/chromium"
DEPENDENCIES = {
    "v8": ("v8_revision", "https://github.com/v8/v8"),
    "third_party/devtools-frontend/src": ("devtools_frontend_revision", "https://github.com/ChromeDevTools/devtools-frontend"),
    "third_party/angle": ("angle_revision", "https://chromium.googlesource.com/angle/angle"),
    "third_party/webrtc": ("src/third_party/webrtc", "https://webrtc.googlesource.com/src"),
}
ORDER = ("gone", "conflict", "refresh")
CALLERS_REPOSITORY = ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR")


def git(*args, cwd, data=None):
    result = subprocess.run(["git", *args], cwd=cwd, input=data, capture_output=True, text=True)
    if result.returncode:
        raise series_base.Problem(f"git {args[0]}: {result.stderr.strip() or f'exited {result.returncode}'}")
    return result.stdout


def fetch_files(url, ref, paths, dest):
    with tempfile.TemporaryDirectory(prefix="ac-roll-git-") as repo:
        git("init", "-q", cwd=repo)
        git("remote", "add", "origin", url, cwd=repo)
        git("fetch", "-q", "--no-tags", "--filter=blob:none", "--depth", "1", "origin", ref, cwd=repo)
        entries = (entry.partition("\t") for entry in git("ls-tree", "-r", "-z", "FETCH_HEAD", cwd=repo).split("\0") if entry)
        wanted, blobs = set(paths), {}
        for meta, _, path in entries:
            if path in wanted and meta.startswith("100"):
                blobs[path] = meta.split()[2]
        if blobs:
            git("-c", "fetch.negotiationAlgorithm=noop", "fetch", "-q", "--no-tags", "--no-write-fetch-head", "--no-filter", "--stdin", "origin",
                cwd=repo, data="\n".join(sorted(set(blobs.values()))) + "\n")
        for path, blob in blobs.items():
            write(dest, path, subprocess.run(["git", "cat-file", "blob", blob], cwd=repo, capture_output=True, check=True).stdout)


def stage_chromium(remote, version, paths, dest, dependencies=DEPENDENCIES):
    fetch_files(remote, f"refs/tags/{version}", [*paths, "DEPS"], dest)
    deps = read(dest, "DEPS")
    if deps is None:
        raise series_base.Problem(f"Chromium {version} has no DEPS file")
    deps = deps.decode()
    pins = dict(re.findall(r"^\s*'(\w+)':\s*'([0-9a-f]{40})',", deps, re.M))
    pins.update(re.findall(r"^\s*'(src/[^']+)':\s*Var\([^)]*\)[^,{]*@'?[\s+']*([0-9a-f]{40})',", deps, re.M))
    checkouts = set(re.findall(r"^\s*'src/([^']+)':", deps, re.M)) - set(dependencies)
    for path in paths:
        folder = next((str(parent) for parent in pathlib.PurePosixPath(path).parents if str(parent) in checkouts), None)
        if folder:
            raise series_base.Problem(f"{path} is in Chromium's separate {folder} checkout: add it to DEPENDENCIES")
    for folder, (pin, url) in dependencies.items():
        inside = [path[len(folder) + 1:] for path in paths if path.startswith(folder + "/")]
        if inside:
            if pin not in pins:
                raise series_base.Problem(f"Chromium {version}'s DEPS has no {pin}")
            fetch_files(url, pins[pin], inside, os.path.join(dest, folder))


def read(tree, path):
    full = pathlib.Path(tree, path)
    return full.read_bytes() if full.is_file() else None


def write(tree, path, data):
    full = pathlib.Path(tree, path)
    if data is None:
        full.unlink(missing_ok=True)
    else:
        full.parent.mkdir(parents=True, exist_ok=True)
        full.write_bytes(data)


def merge(ours, base, theirs):
    if ours == base or ours == theirs:
        return theirs, 0
    if base == theirs:
        return ours, 0
    if None in (ours, base, theirs) or any(b"\0" in data for data in (ours, base, theirs)):
        return theirs, 1
    with tempfile.TemporaryDirectory(prefix="ac-roll-merge-") as scratch:
        for name, data in (("ours", ours), ("base", base), ("theirs", theirs)):
            pathlib.Path(scratch, name).write_bytes(data)
        command = ["git", "merge-file", "-p", "ours", "base", "theirs"]
        conflicts = subprocess.run(command, cwd=scratch, capture_output=True).returncode
        if conflicts > 127:
            raise series_base.Problem(f"git merge-file exited {conflicts}")
        return subprocess.run([*command[:3], "--theirs", *command[3:]], cwd=scratch, capture_output=True).stdout, conflicts


def created_paths(steps):
    return {new for step in steps if step.kind == "chromium" for _, new, kind in series_base.patch_sections(step) if new and kind in ("create", "rename", "copy")}


def move_base(tree, before, after, paths):
    helium, gone = {}, set()
    for path in paths:
        ours, old, new = read(tree, path), read(before, path), read(after, path)
        if (old is None and new is None) or (old is not None and ours is None):
            continue
        if new is None:
            gone.add(path)
        merged, conflicts = merge(ours, old, new)
        write(tree, path, merged)
        if conflicts and new is not None:
            helium[path] = conflicts
    return helium, gone


def carry(step, old, new, gone):
    paths = [path for path, _ in step.paths()]
    paths += [source for source, _, _ in series_base.patch_sections(step) if source and source not in paths]
    before = {path: read(old, path) for path in paths}
    problems, _ = zero_fuzz.apply_strict(step.patch, old)
    if problems:
        raise series_base.Problem(f"{step.name} doesn't apply to the pinned base: {problems[0]}")
    missing = [path for path in paths if path in gone and before[path] is not None]
    gone.difference_update(path for path in paths if before[path] is None)
    if not missing and zero_fuzz.run_git_apply(["--check"], step.patch, new).returncode == 0:
        zero_fuzz.run_git_apply([], step.patch, new)
        return None, []
    conflicts = []
    for path in paths:
        if path in missing:
            continue
        merged, count = merge(read(new, path), before[path], read(old, path))
        write(new, path, merged)
        if count:
            conflicts.append(f"{path}: {count} conflict{'s' * (count > 1)}")
    if missing:
        return "gone", missing + conflicts
    return ("conflict", conflicts) if conflicts else ("refresh", [])


def unfit_hook(step, tree, env, reason):
    script = os.path.join(series_base.REPO, step.name, "apply.sh")
    if reason.partition(":")[0] not in ("ValueError", "AssertionError"):
        return reason
    checked = subprocess.run([script, "--check"], cwd=series_base.REPO, env=dict(os.environ, **env, CHROMIUM_SRC=str(tree)),
                             capture_output=True, text=True)
    missing = re.search(r"^apply\.sh --check: (.+?) is not in (.+) \(missing ", checked.stderr, re.M)
    if not missing:
        return reason
    return f"{os.path.relpath(missing[2], tree)}: the hook for {missing[1]} no longer fits ({reason}); the hooks after it weren't tried"


def carry_layer(step, old, new, env):
    problems = zero_fuzz.apply_layer(step, old, env)
    if problems:
        raise series_base.Problem(f"{step.name} doesn't apply to the pinned base: {problems[-1]}")
    problems = zero_fuzz.apply_layer(step, new, env)
    return ("conflict", [unfit_hook(step, new, env, problems[-1])]) if problems else (None, [])


def check_platform(args, platform, current):
    series = series_base.load_series()
    cpu = series_base.DEFAULT_CPU[platform]
    env = series.configuration(platform, cpu)
    steps = series.read_series(platform)
    print(f"== {platform}/{cpu}: {len(steps)} steps, Chromium {current} -> {args.to}")
    findings = []
    with tempfile.TemporaryDirectory(prefix=f"ac-roll-{platform}-") as scratch:
        old, new, before, after = (os.path.join(scratch, name) for name in ("old", "new", "before", "after"))
        os.makedirs(old)
        zero_fuzz.stage_base(args, series_base.identity(platform, cpu), old)
        paths = sorted(created_paths(steps).union(*series_base.base_paths(steps)))
        stage_chromium(args.chromium, current, paths, before)
        stage_chromium(args.chromium, args.to, paths, after)
        shutil.copytree(old, new, symlinks=True)
        helium, gone = move_base(new, before, after, paths)
        for step in steps:
            if step.kind == "chromium":
                state, details = carry(step, old, new, gone)
            else:
                state, details = carry_layer(step, old, new, env)
            if state:
                findings.append((state, step.name, details))
    for state, name, details in sorted(findings, key=lambda found: ORDER.index(found[0])):
        print(f"{state:<9} {name}")
        for detail in details:
            print(f"          {detail}")
    if helium:
        print(f"Helium's to port, {len(helium)} files the series also touches: {', '.join(sorted(helium))}")
    counts = ", ".join(f"{sum(found[0] == state for found in findings)} {state}" for state in ORDER)
    print(f"{platform}: {len(steps) - len(findings)} of {len(steps)} steps carry over as they are; {counts}")
    return bool(findings)


def main():
    for name in CALLERS_REPOSITORY:
        os.environ.pop(name, None)
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--to", required=True, metavar="VERSION", help="the Chromium version to try, such as 160.0.8195.45")
    parser.add_argument("--platform", choices=("linux", "mac", "all"), default="all")
    parser.add_argument("--cache", default=series_base.default_cache())
    parser.add_argument("--repo", default=zero_fuzz.DEFAULT_REPO, help="GitHub repo holding the base (default %(default)s)")
    parser.add_argument("--tarball", action="append", default=[], help="a local series base archive, one per platform")
    parser.add_argument("--chromium", default=CHROMIUM, metavar="URL", help="a git remote with Chromium's tags (default %(default)s)")
    args = parser.parse_args()
    args.base = None
    if not re.fullmatch(r"\d+(\.\d+){3}", args.to):
        parser.error(f"--to {args.to} is not a Chromium version")
    platforms = ["linux", "mac"] if args.platform == "all" else [args.platform]
    try:
        current = series_base.pins()["chromium"]
        found = [check_platform(args, platform, current) for platform in platforms]
    except series_base.Problem as error:
        series_base.die(str(error), 2)
    sys.exit(max(found))


if __name__ == "__main__":
    main()
