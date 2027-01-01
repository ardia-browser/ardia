import pathlib
import shutil
import tempfile
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ExtensionEnableTests(unittest.TestCase):
    def test_turning_on_a_stopped_extension_starts_it_again(self):
        source = (TESTS.parent / "ac_extensions.cc").read_text()
        call = source.index("AC_PROFILE_CALL(ac_extensions_set_enabled)")
        with tempfile.TemporaryDirectory(prefix="ardia-extensions-enable-") as directory:
            include = pathlib.Path(directory) / "set_enabled.inc"
            include.write_text(source[call:source.index("\n}", call) + 2])
            build_and_run(
                self, [TESTS / "extension_enable/scenarios.cc"], [directory],
                "extension enable scenarios passed", directory,
            )


if __name__ == "__main__":
    unittest.main()
