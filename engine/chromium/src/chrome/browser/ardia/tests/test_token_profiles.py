import pathlib
import shutil
import subprocess
import tempfile
import unittest


TESTS = pathlib.Path(__file__).resolve().parent
ROOT = TESTS.parent
SCENARIOS = TESTS / "token_profiles"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class TokenProfileTests(unittest.TestCase):
    def test_a_token_reaches_only_the_profiles_the_ardia_command_may_use(self):
        with tempfile.TemporaryDirectory(prefix="ardia-token-profiles-") as directory:
            executable = pathlib.Path(directory) / "token-profiles"
            compiled = subprocess.run([
                "clang++", "-std=c++20", "-Wall", "-Wextra", "-Werror", "-g", "-O0",
                "-fsanitize=address,undefined", "-fno-omit-frame-pointer",
                "-I", str(ROOT.parents[2]),
                str(ROOT / "ac_cli_token_profiles.cc"), str(SCENARIOS / "scenarios.cc"), "-o", str(executable),
            ], capture_output=True, text=True, timeout=180)
            self.assertEqual(compiled.returncode, 0, compiled.stderr)
            result = subprocess.run([str(executable)], capture_output=True, text=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("token profile scenarios passed", result.stdout)


if __name__ == "__main__":
    unittest.main()
