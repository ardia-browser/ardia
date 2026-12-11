import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest


TESTS = pathlib.Path(__file__).resolve().parent
ROOT = TESTS.parent
SOURCE = ROOT / "pip" / "ac_pip_window.cc"
SCENARIOS = TESTS / "pip_close_hidden_window" / "scenarios.cc"
COMPILER = shutil.which("clang++") or shutil.which("g++")

REQUIRED = ("ShowInactive", "Hide", "FinishHide", "OnNativeWidgetDestroyed")
OPTIONAL = ("IsVisible",)


def method(source, name):
    found = re.search(
        rf"^[^\n]*\bArdiaVideoOverlayWindow::{name}\([^)]*\)[^\n{{;]*\{{\n.*?^\}}\n",
        source,
        re.M | re.S,
    )
    return found.group(0) if found else None


class PipCloseHiddenWindowTests(unittest.TestCase):
    @unittest.skipUnless(COMPILER, "a C++ compiler is required")
    def test_close_ends_the_session_and_hides_the_window_whatever_the_widget_cache_says(self):
        source = SOURCE.read_text()
        bodies = {name: method(source, name) for name in REQUIRED + OPTIONAL}
        for name in REQUIRED:
            self.assertIsNotNone(bodies[name], f"{SOURCE.name} defines ArdiaVideoOverlayWindow::{name}")
        defined = [bodies[name] for name in REQUIRED + OPTIONAL if bodies[name]]
        flags = ["-DARDIA_WINDOW_OVERRIDES_IS_VISIBLE"] if bodies["IsVisible"] else []
        with tempfile.TemporaryDirectory(prefix="ardia-pip-close-hidden-window-") as directory:
            workdir = pathlib.Path(directory)
            (workdir / "ardia_window_methods.inc").write_text("\n".join(defined))
            executable = workdir / "scenarios"
            compiled = subprocess.run(
                [COMPILER, "-std=c++20", "-Wall", "-Wextra", "-Werror", "-g",
                 "-fsanitize=address,undefined", "-fno-sanitize-recover=undefined",
                 *flags, "-I", str(workdir), str(SCENARIOS), "-o", str(executable)],
                capture_output=True, text=True, timeout=180,
            )
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            result = subprocess.run([str(executable)], capture_output=True, text=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("pip close scenarios passed", result.stdout)


if __name__ == "__main__":
    unittest.main()
