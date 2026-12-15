import pathlib
import shutil
import subprocess
import tempfile
import unittest


TESTS = pathlib.Path(__file__).resolve().parent
HARNESS = TESTS / "audio_focus_active_session"
PATCHES = TESTS.parents[5] / "patches"
MEDIA_SESSION = "services/media_session"
FIXTURES = ("audio_focus_manager.h", "audio_focus_manager.cc", "audio_focus_request.cc")
COMPILER = shutil.which("clang++") or shutil.which("g++")


def series_patches_touching(path):
    found = []
    for line in (PATCHES / "series").read_text().splitlines():
        words = line.split("#", 1)[0].split()
        if len(words) < 2 or words[0] != "chromium":
            continue
        text = (PATCHES / words[1]).read_text(errors="surrogateescape")
        if f"\n+++ b/{path}\n" in text:
            found.append(PATCHES / words[1])
    return found


@unittest.skipUnless(COMPILER and shutil.which("git"), "a C++ compiler and git are required")
class AudioFocusActiveSessionTests(unittest.TestCase):
    def test_system_now_playing_follows_the_tab_that_is_playing(self):
        with tempfile.TemporaryDirectory(prefix="ardia-audio-focus-active-") as directory:
            tree = pathlib.Path(directory) / "tree"
            (tree / MEDIA_SESSION).mkdir(parents=True)
            for name in FIXTURES:
                path = f"{MEDIA_SESSION}/{name}"
                shutil.copy(HARNESS / "fixtures" / name, tree / path)
                for patch in series_patches_touching(path):
                    applied = subprocess.run(
                        ["git", "apply", "--whitespace=nowarn", f"--include={path}", str(patch)],
                        cwd=tree,
                        capture_output=True,
                        text=True,
                    )
                    self.assertEqual(applied.returncode, 0, f"{patch.name} on {path}: {applied.stderr}")
            executable = pathlib.Path(directory) / "scenarios"
            compiled = subprocess.run(
                [
                    COMPILER,
                    "-std=c++20",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-Wno-unused-private-field",
                    "-g",
                    "-O1",
                    "-fsanitize=address,undefined",
                    "-fno-sanitize-recover=all",
                    "-I",
                    str(HARNESS),
                    "-I",
                    str(tree),
                    str(HARNESS / "scenarios.cc"),
                    "-o",
                    str(executable),
                ],
                capture_output=True,
                text=True,
                timeout=180,
            )
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            result = subprocess.run([str(executable)], capture_output=True, text=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("audio focus active session scenarios passed", result.stdout)


if __name__ == "__main__":
    unittest.main()
