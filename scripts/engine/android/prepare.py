import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
PATCHES = ROOT / "engine/patches"
ANDROID = ROOT / "apps/android/engine/chromium"
PHONE = ROOT / "packages/phone/android/src/main/java/com/ardia/browser"
SHARED = {
    "chromium-html-fastpath-character-references.patch",
    "chromium-regexp-interpreter-fallback.patch",
    "chromium-console-flood-limit.patch",
    "chromium-selection-direction-fast-return.patch",
    "chromium-html-fastpath-sectioning-tags.patch",
}


def shared_patches(series):
    selected = []
    for line in series.splitlines():
        fields = line.partition("#")[0].split()
        if len(fields) >= 2 and fields[1] in SHARED:
            if fields[0] != "chromium" or fields[2:] not in ([], ["all"]):
                raise SystemExit(f"Expected a platform-independent Chromium patch: {line}")
            selected.append(fields[1])
    if set(selected) != SHARED or len(selected) != len(SHARED):
        raise SystemExit(f"Check Android patches against the desktop series: {selected}")
    return [PATCHES / name for name in selected]


def prepare(src):
    shell = src / "content/shell/android"
    patches = shared_patches((PATCHES / "series").read_text())
    for patch in [*patches, ANDROID / "content-shell.patch"]:
        result = subprocess.run(
            ["git", "apply", "--verbose", "--whitespace=error", patch],
            cwd=src, env=dict(os.environ, LC_ALL="C", GIT_CEILING_DIRECTORIES=str(src.parent)),
            text=True, stderr=subprocess.PIPE,
        )
        if result.returncode or "offset " in result.stderr or "Skipped patch" in result.stderr:
            raise SystemExit(f"{patch.name}: {result.stderr}")
        print(f"Applied {patch.name}")
    package = shell / "java/src/com/ardia/browser"
    package.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(PHONE / "PageNavigation.java", package / "PageNavigation.java")
    shutil.copyfile(ANDROID / "ChromiumNavigation.java", package / "ChromiumNavigation.java")
    shutil.copy(ANDROID / "ArdiaNavigationTest.java",
                shell / "javatests/src/org/chromium/content_shell_apk")


if __name__ == "__main__":
    prepare(Path(sys.argv[1]).resolve())
