import pathlib
import shutil
import subprocess
import tempfile
import unittest


TESTS = pathlib.Path(__file__).resolve().parent
HARNESS = TESTS / "pip_document_opener"
PATCHES = TESTS.parents[5] / "patches"
MANAGER = "chrome/browser/picture_in_picture/picture_in_picture_window_manager.cc"
COMPILER = shutil.which("clang++") or shutil.which("g++")


def series_patches_touching(path):
    found = []
    for line in (PATCHES / "series").read_text().splitlines():
        words = line.split()
        if len(words) < 2 or words[0] != "chromium":
            continue
        text = (PATCHES / words[1]).read_text(errors="surrogateescape")
        if f"\n+++ b/{path}\n" in text:
            found.append(PATCHES / words[1])
    return found


@unittest.skipUnless(COMPILER and shutil.which("git"), "a C++ compiler and git are required")
class PipDocumentOpenerTests(unittest.TestCase):
    def test_a_video_pip_outlives_the_closing_of_an_earlier_document_pip_opener_tab(self):
        with tempfile.TemporaryDirectory(prefix="ardia-pip-document-opener-") as directory:
            tree = pathlib.Path(directory) / "tree"
            manager = tree / MANAGER
            manager.parent.mkdir(parents=True)
            shutil.copy(HARNESS / "fixtures" / manager.name, manager)
            for patch in series_patches_touching(MANAGER):
                applied = subprocess.run(
                    ["git", "apply", "--whitespace=nowarn", str(patch)],
                    cwd=tree,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(applied.returncode, 0, f"{patch.name}: {applied.stderr}")
            executable = pathlib.Path(directory) / "scenarios"
            compiled = subprocess.run(
                [
                    COMPILER,
                    "-std=c++20",
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-Wno-unused-parameter",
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
            self.assertIn("pip document opener scenarios passed", result.stdout)


if __name__ == "__main__":
    unittest.main()
