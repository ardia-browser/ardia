import argparse
from fnmatch import fnmatchcase
import json
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[2]
FULL = (
    "Cargo.toml",
    "Cargo.lock",
    "*/Cargo.toml",
    "*/Cargo.lock",
    "rust-toolchain.toml",
    "rustfmt.toml",
    "clippy.toml",
    "third_party/*",
    ".github/workflows/*",
    ".github/actions/rust-*",
    "scripts/ci/rustup.sh",
    "scripts/ci/gpui-*",
    "scripts/gpui-checks.sh",
    "scripts/lib/runtime-shaders.sh",
)
MAC_ONLY = (
    "crates/ardia-app/swift/*",
    "crates/ardia-app/tests/macos_integration/*",
    "*.mm",
    "*.swift",
    "*_macos.rs",
    "scripts/build-gpui-macos*",
)
WINDOWS_PATHS = (
    "crates/*windows*",
    "third_party/*windows*",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".github/workflows/gpui.yml",
    ".github/actions/rust-*",
    "scripts/ci/gpui-*",
    "scripts/ci/rustup.sh",
)
WINDOWS_PLATFORM_CRATES = frozenset({"gpui_windows"})
WINDOWS_SHARDS = 4
WINDOWS_CODE = re.compile(
    r'target_(?:os|family)\s*=\s*"windows"'
    r'|\bcfg(?:_attr)?!?\([^;{}\]]*?\bwindows\b'
    r'|CARGO_CFG_TARGET_(?:OS|FAMILY)\b[^\n]*"windows"'
)
WINDOWS_CODE_FILES = ("*.rs", "*Cargo.toml")
READ_ON_EVERY_PLATFORM = (
    "crates/ardia-engine/src/macos/bridge.mm",
    "crates/ardia-ui/tests/fixtures/WindowTreatmentView.swift",
    "engine/chromium/src/chrome/browser/ardia/*.mm",
    "engine/ardiacore/src/ardia/core/*.mm",
)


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


def windows_scope(windows_names, paths, full, windows_code):
    if full or not paths or windows_code or any(matches(path, WINDOWS_PATHS) for path in paths):
        return "all", windows_names
    platform = [name for name in windows_names if name in WINDOWS_PLATFORM_CRATES]
    return ("platform" if platform else "none"), platform


def plan(packages, paths, full=False, windows_code=False):
    touched = {package for package in packages if any(path.startswith(package + "/") for path in paths)}
    if full or any(
        matches(path, FULL) or not any(path.startswith(owner + "/") for owner in packages)
        for path in paths
    ):
        selected = set(packages)
    else:
        selected = reverse_closure(packages, touched)
    names = sorted(packages[path]["name"] for path in selected)
    is_full = selected == set(packages)
    desktop = full or not paths or not all(mac_only(path) for path in paths)
    macos_attached = full or not paths or any(
        matches(path, FULL) or path.startswith("third_party/gpui/") for path in paths
    )
    platforms = {
        "linux": {"gpui_windows", "gpui_macos", "gpui_apple"},
        "windows": {"gpui_linux", "gpui_macos", "gpui_apple"},
        "macos": {"gpui_linux", "gpui_windows"},
    }
    windows_tests, windows_test_crates = windows_scope(
        [name for name in names if name not in platforms["windows"]], paths, full, windows_code,
    )
    return {
        **{f"{platform}_crates_csv": ",".join(name for name in names if name not in excluded)
           for platform, excluded in platforms.items()},
        "windows_tests": windows_tests,
        "windows_test_crates_csv": ",".join(windows_test_crates),
        "windows_shards": list(range(1, WINDOWS_SHARDS + 1)) if windows_tests == "all" else [1],
        "crates": names,
        "crates_csv": ",".join(packages[path]["name"] for path in sorted(selected) if path.startswith("crates/")),
        "full": is_full,
        "desktop": desktop,
        "macos_visual": "ardia-ui" in names,
        "macos_attached": macos_attached,
    }


def file_at(revision, path):
    shown = subprocess.run(["git", "show", f"{revision}:{path}"], cwd=ROOT, capture_output=True)
    return shown.stdout.decode("utf-8", "replace") if shown.returncode == 0 else ""


def changes_windows_code(base, paths, read=file_at):
    return any(
        WINDOWS_CODE.search(read(revision, path))
        for path in paths
        if matches(path, WINDOWS_CODE_FILES)
        for revision in (base, "HEAD")
    )


def main():
    parser = argparse.ArgumentParser()
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--base")
    group.add_argument("--full", action="store_true")
    parser.add_argument("--all-windows-tests", action="store_true")
    args = parser.parse_args()
    paths = []
    windows_code = False
    if args.base:
        changed = subprocess.check_output(
            ["git", "diff", "--name-only", "--no-renames", "-z", args.base, "HEAD"], cwd=ROOT,
        )
        paths = [os.fsdecode(path) for path in changed.split(b"\0") if path]
        windows_code = args.all_windows_tests or changes_windows_code(args.base, paths)
    data = plan(cargo_packages(), paths, args.full, windows_code)
    print(json.dumps(data, indent=2))
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a") as stream:
            for name, value in data.items():
                encoded = value if isinstance(value, str) else json.dumps(value, separators=(",", ":"))
                stream.write(f"{name}={encoded}\n")


if __name__ == "__main__":
    main()
