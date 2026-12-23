import pathlib
import shutil
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent
ROOT = TESTS.parent
STUBS = TESTS / "extension_settings"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ExtensionSettingsTests(unittest.TestCase):
    def test_extension_settings_gates_and_writes(self):
        build_and_run(self, [ROOT / "ac_extension_settings.cc", STUBS / "scenarios.cc"], [STUBS], "extension settings scenarios passed")


if __name__ == "__main__":
    unittest.main()
