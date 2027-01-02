import pathlib
import re
import shutil
import tempfile
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent
SOURCE = TESTS.parent / "ac_extension_summary.cc"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ExtensionSummaryIconTests(unittest.TestCase):
    def test_the_list_sends_an_icon_whatever_sizes_an_extension_sets(self):
        provided = {"chrome/browser/ardia/ac_extension_summary.h", "base/functional/bind.h"}
        with tempfile.TemporaryDirectory(prefix="ardia-extension-summary-") as directory:
            headers = set(re.findall(r'#include "(.+)"', SOURCE.read_text()))
            for name in (headers - provided) | {"chrome/browser/ardia/ac_engine.h"}:
                header = pathlib.Path(directory) / name
                header.parent.mkdir(parents=True, exist_ok=True)
                header.write_text('#include "stubs.h"\n')
            build_and_run(
                self, [SOURCE, TESTS / "extension_summary_icons/scenarios.cc"],
                [directory, TESTS / "extension_summary_icons", TESTS / "cli_fastpaths", TESTS.parents[3]],
                "extension summary icons passed", directory,
            )


if __name__ == "__main__":
    unittest.main()
