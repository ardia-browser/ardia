import pathlib
import re
import shutil
import tempfile
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent
SOURCE = TESTS.parent / "ac_extensions_hold_session.cc"
STUBS = TESTS / "extensions_hold_session"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ExtensionsHoldSessionTests(unittest.TestCase):
    def test_only_a_non_component_privacy_extension_with_session_holds(self):
        with tempfile.TemporaryDirectory(prefix="ardia-hold-session-") as scratch:
            headers = pathlib.Path(scratch) / "headers"
            for name in re.findall(r'^#include "([^"]+)"', SOURCE.read_text(), re.MULTILINE):
                header = headers / name
                header.parent.mkdir(parents=True, exist_ok=True)
                header.write_text('#include "fake_chromium.h"\n')
            build_and_run(self, [SOURCE, STUBS / "scenarios.cc"], [headers, STUBS], "extensions hold session scenarios passed", scratch)


if __name__ == "__main__":
    unittest.main()
