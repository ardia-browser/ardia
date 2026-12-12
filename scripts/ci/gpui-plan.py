import argparse
from fnmatch import fnmatchcase
import json
import os
from pathlib import Path
import re
import runpy
import subprocess

ROOT = Path(__file__).resolve().parents[2]
WORKSPACE = (
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "rustfmt.toml", "clippy.toml",
    ".github/workflows/gpui.yml", ".github/actions/rust-*", "scripts/ci/rustup.sh",
    "scripts/ci/gpui-*", "scripts/gpui-checks.sh", "scripts/lib/runtime-shaders.sh",
)
MAC_ONLY = (
    "crates/ardia-webkit/*", "third_party/gpui/gpui_macos/*", "third_party/gpui/gpui_apple/*",
    "crates/ardia-app/swift/*", "crates/ardia-app/tests/macos_integration/*",
    "crates/ardia-app/tests/native_windows.rs", "crates/ardia-app/tests/webkit_*.rs",
    "crates/ardia-app/tests/applescript_main_thread.rs", "crates/ardia-app/tests/hosted_input.rs",
    "crates/ardia-app/tests/password_popover.rs", "crates/ardia-app/tests/quit_question_attached.rs",
    "crates/ardia-engine/tests/appkit_main_thread.rs", "crates/ardia-engine/tests/framework_load.rs",
    "*/macos/*", "*_macos.rs", "*_mac.rs",
    "*.mm", "*.swift", "scripts/build-gpui-macos*",
)
LINUX_ONLY = (
    "third_party/gpui/gpui_linux/*", "*/linux/*", "*_linux.rs", "crates/ardia-engine/src/linux.rs",
    "crates/ardia-app/src/linux_update*.rs", "scripts/linux/*", "scripts/ci/gpui-linux-*", "scripts/ci/linux-*", ".github/workflows/linux.yml",
)
WINDOWS_ONLY = (
    "third_party/gpui/gpui_windows/*", "*/windows/*", "*_windows.rs", "crates/ardia-engine/src/windows.rs",
    "crates/ardia-app/src/shared_folders/windows.rs", "scripts/windows/*", "scripts/release/windows-*",
    ".github/workflows/windows.yml",
)
READ_ON_EVERY_PLATFORM = (
    "crates/ardia-engine/src/macos/bridge.mm",
    "crates/ardia-ui/tests/fixtures/WindowTreatmentView.swift",
    "engine/chromium/src/chrome/browser/ardia/*.mm",
    "engine/ardiacore/src/ardia/core/*.mm",
)
MAC_BUNDLE = (
    "crates/ardia-app/*", "crates/ardia-ui/*", "crates/ardia-webkit/*", "crates/ardia-engine/*",
    "third_party/gpui/gpui_macos/*", "third_party/gpui/gpui_apple/*", "scripts/build-gpui-macos*",
    "scripts/release/gpui-*", "*/resources/*", "*/icons/*", "*.icns", "*.xcassets/*", "*.swift", "*.mm",
)
BACKENDS = {"linux": {"gpui_linux"}, "windows": {"gpui_windows"}, "macos": {"gpui_macos", "gpui_apple", "ardia-webkit"}}
WINDOWS_SHARDS = 4
CFG = re.compile(r'#(!?)\[cfg\(([^\]]+)\)\]|\bcfg(?:_attr)?!?\([^;{}\]]+\)|CARGO_CFG_TARGET_(?:OS|FAMILY)\b[^\n]*')
HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", re.MULTILINE)


def cargo_packages():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT,
    ))
    return {
        Path(package["manifest_path"]).parent.relative_to(ROOT).as_posix(): package
        for package in metadata["packages"]
        if package["id"] in metadata["workspace_members"]
    }


def matches(path, patterns):
    return any(fnmatchcase(path, pattern) for pattern in patterns)


def mac_only(path):
    return matches(path, MAC_ONLY) and not matches(path, READ_ON_EVERY_PLATFORM)


def platform_path(path):
    if mac_only(path):
        return "macos"
    if matches(path, LINUX_ONLY):
        return "linux"
    if matches(path, WINDOWS_ONLY) and path != "crates/ardia-app/src/hidden_windows.rs":
        return "windows"
    return None


def reverse_closure(packages, touched):
    scoped = set(touched)
    while True:
        dependents = {
            path for path, package in packages.items()
            if any(
                dependency.get("path") and Path(dependency["path"]).is_relative_to(ROOT)
                and Path(dependency["path"]).relative_to(ROOT).as_posix() in scoped
                for dependency in package["dependencies"]
            )
        }
        if dependents <= scoped:
            return scoped
        scoped |= dependents


def changed_platforms(text, ranges, brace_end):
    lines = [0, *(match.end() for match in re.finditer("\n", text)), len(text)]
    edits = [(lines[start - 1], lines[start - 1 + count]) for start, count in ranges if count]
    platforms = set()
    for match in CFG.finditer(text):
        targets = {os_name for os_name in BACKENDS if re.search(rf"\b{os_name}\b", match[0])}
        if not targets:
            continue
        start, end = match.span()
        if match[1] == "!":
            end = len(text)
        elif match[2] is not None or match[0].startswith("cfg!"):
            body = re.search(r"[;{}]", text[end:])
            if body:
                pos = end + body.start()
                end = brace_end(text, pos) if text[pos] == "{" else pos + 1
        elif text[text.rfind("\n", 0, start) + 1:start].startswith("[target."):
            next_table = re.search(r"^\[", text[end:], re.MULTILINE)
            end = end + next_table.start() if next_table else len(text)
        if any(left < end and right > start for left, right in edits):
            platforms.update(targets)
            if re.search(r'not\(\s*target_os\s*=\s*"macos"', match[0]):
                platforms.update(("linux", "windows"))
    return platforms


def code_changes(base, paths):
    brace_end = runpy.run_path(str(Path(__file__).with_name("gpui-tests.py")))["brace_end"]
    changes = {}
    for path in paths:
        if platform_path(path) or not matches(path, ("*.rs", "*Cargo.toml")):
            continue
        diff = subprocess.check_output(
            ["git", "diff", "--no-renames", "--no-color", "-U0", base, "HEAD", "--", path], cwd=ROOT,
        )
        hunks = HUNK.findall(diff.decode("utf-8", "replace"))
        platforms = set()
        for side, revision in ((0, base), (2, "HEAD")):
            ranges = [(int(h[side]), int(h[side + 1] or 1)) for h in hunks if h[side + 1] != "0"]
            if ranges:
                text = subprocess.check_output(["git", "show", f"{revision}:{path}"], cwd=ROOT)
                platforms |= changed_platforms(text.decode("utf-8", "replace"), ranges, brace_end)
        if platforms:
            changes[path] = platforms
    return changes


def input_roots(packages, path, platform):
    owners = {pkg for pkg in packages if path.startswith(pkg + "/")}
    if owners:
        return owners
    if platform:
        return {pkg for pkg in packages if packages[pkg]["name"] in BACKENDS[platform] | {"ardia-app"}}
    if path.startswith("packages/core-rs/crates/"):
        return {"/".join(path.split("/")[:4])}
    if path.startswith("packages/core/src/"):
        return {"crates/ardia-state"}
    if path.startswith("engine/"):
        return {"crates/ardia-engine"}
    if path.startswith(("apps/browser/", "extras/plugins/")):
        return {"crates/ardia-app"}
    if path.startswith("third_party/"):
        return set(packages)
    return set()


def plan(packages, paths, full=False, changes=None):
    changes = changes or {}
    only = {path: platform_path(path) for path in paths}
    roots = {path: input_roots(packages, path, only[path]) for path in paths}
    shared = [path for path in paths if not only[path]]
    workspace = full or any(matches(path, WORKSPACE) for path in shared)
    native = set(only.values()) | set().union(*changes.values())
    gpui = any(path.startswith(("third_party/gpui/gpui/", "third_party/gpui/gpui_platform/")) for path in shared)
    linux = full or bool(shared) or "linux" in native
    desktop_harness = any(path in ("crates/ardia-app/tests/refusal_dialog_attached.rs", "crates/ardia-app-host/tests/fake_engine.rs") for path in shared)
    linux_os = workspace or gpui or desktop_harness or "linux" in native
    macos = workspace or gpui or "macos" in native or any(
        path.startswith(("crates/ardia-ui/", "crates/ardia-engine/")) for path in shared
    )
    bundle = full or any(only[path] in (None, "macos") and matches(path, MAC_BUNDLE) for path in paths)
    windows = workspace or gpui or desktop_harness or "windows" in native

    def affected(inputs):
        touched = set().union(*(roots[path] for path in inputs))
        if workspace or not touched:
            return set(packages)
        return reverse_closure(packages, touched) & packages.keys() or set(packages)

    def names_for(platform, scope):
        excluded = set().union(*BACKENDS.values()) - BACKENDS[platform]
        return {packages[p]["name"] for p in scope} - excluded

    selected = affected(paths)
    linux_scope = affected(path for path in paths if only[path] != "windows") if linux else set()
    macos_scope = affected(path for path in paths if only[path] in (None, "macos")) if macos else set()
    windows_scope = affected(
        path for path in paths if only[path] == "windows" or "windows" in changes.get(path, ()) or gpui or desktop_harness
    ) if windows else set()
    linux_names = names_for("linux", linux_scope)
    windows_names = names_for("windows", windows_scope)
    if windows:
        windows_names.update(pkg["name"] for pkg in packages.values() if pkg["name"] == "gpui_windows")
    return {
        "linux_crates_csv": ",".join(sorted(linux_names)),
        "macos_crates_csv": ",".join(sorted(names_for("macos", macos_scope))),
        "windows_test_crates_csv": ",".join(sorted(windows_names)),
        "windows_lint_crates_csv": ",".join(sorted(name for name in windows_names if not name.startswith("gpui"))) or "none",
        "windows_tests": "all" if full else "focused" if windows else "none",
        "windows_shards": list(range(1, WINDOWS_SHARDS + 1)) if full else [1],
        "crates": sorted(packages[p]["name"] for p in selected),
        "crates_csv": ",".join(sorted(name for name in linux_names if not name.startswith("gpui"))) or "none",
        "full": workspace,
        "run_linux_portable": linux,
        "run_linux_os": linux_os,
        "run_macos": macos,
        "run_macos_bundle": bundle,
        "run_windows_lint": windows,
        "run_windows_tests": windows,
        "macos_all_tests": full or not linux,
        "macos_visual": full or any(path.startswith("crates/ardia-ui/") and only[path] in (None, "macos") for path in paths),
        "macos_attached": workspace or gpui or any(path.startswith("third_party/gpui/") and only[path] == "macos" for path in paths),
    }


def package_depth(platform, paths):
    release = (
        "engine/*", f"scripts/{platform}/*", f".github/workflows/{platform}.yml",
        *((".github/actions/linux-setup/*", ".github/actions/linux-update-verify/*") if platform == "linux"
          else ("scripts/verify-packaged-features.mjs", "scripts/release/windows-*")),
    )
    build = (
        ".github/actions/ubo/*", ".github/actions/rust-*", "crates/ardia-engine/*", "crates/ardia-app-host/*",
        "packages/core-rs/Cargo.toml", "packages/core-rs/Cargo.lock", "packages/core-rs/rust-toolchain.toml",
        "packages/core-rs/crates/ardia-update-verify/*", "packages/core-rs/crates/ardia-update-core/*",
        "packages/core-rs/crates/ardia-crypto/*", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml",
        "version.env", "apps/browser/official-plugins.json", "scripts/lib/instance.mjs", "scripts/ci/rustup.sh",
        "scripts/ci/gpui-plan.py", f"crates/*/{platform}_*",
    )
    if platform == "linux":
        build += (
            "packages/ardiacore/*", "apps/cli/install.sh", "scripts/release/official-plugins.py",
            "scripts/verify-packaged-features*", "scripts/ci/free-disk.sh",
        )
    relevant = [path for path in paths if platform_path(path) in (None, platform)]
    full = any(matches(path, release) for path in relevant)
    return {"full": full, "build": full or any(platform_path(path) == platform or matches(path, build) for path in relevant)}


def main():
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--base")
    group.add_argument("--full", action="store_true")
    parser.add_argument("--package", choices=("linux", "windows"))
    args = parser.parse_args()
    paths = []
    if args.base:
        changed = subprocess.check_output(
            ["git", "diff", "--name-only", "--no-renames", "-z", args.base, "HEAD"], cwd=ROOT,
        )
        paths = [os.fsdecode(path) for path in changed.split(b"\0") if path]
    if args.package:
        print(json.dumps(package_depth(args.package, paths)))
        return
    data = plan(cargo_packages(), paths, args.full, code_changes(args.base, paths) if args.base else {})
    print(json.dumps(data, indent=2))
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a") as stream:
            for name, value in data.items():
                encoded = value if isinstance(value, str) else json.dumps(value, separators=(",", ":"))
                stream.write(f"{name}={encoded}\n")


if __name__ == "__main__":
    main()
