import pathlib
import shutil
import subprocess
import tempfile
import unittest

from sanitized_scenarios import RUN_SECONDS, build


TESTS = pathlib.Path(__file__).resolve().parent
ROOT = TESTS.parent
FIXTURE = TESTS.parents[6] / "crates/ardia-engine-ipc/tests/fixtures/wire-v1.tsv"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class IpcFrameTests(unittest.TestCase):
    def test_the_codec_speaks_the_bytes_the_rust_shell_does(self):
        with tempfile.TemporaryDirectory(prefix="ardia-ipc-frame-") as scratch:
            executable = build(
                self,
                scratch,
                [ROOT / "ac_ipc_frame.cc", TESTS / "ipc_frame/scenarios.cc"],
                [TESTS / "ipc_frame", ROOT.parents[2]],
                "-O0",
            )
            result = subprocess.run([str(executable), str(FIXTURE)], capture_output=True, text=True, timeout=RUN_SECONDS)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("ipc frame scenarios passed", result.stdout)


if __name__ == "__main__":
    unittest.main()
