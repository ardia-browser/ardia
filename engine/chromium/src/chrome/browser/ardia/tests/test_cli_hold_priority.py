import pathlib
import shutil
import tempfile
import unittest

import sanitized_scenarios


TESTS = pathlib.Path(__file__).resolve().parent
ROOT = TESTS.parent
SCENARIOS = TESTS / "cli_hold_priority"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class CliHoldPriorityTests(unittest.TestCase):
    def test_held_tabs_keep_priority_without_taking_focus(self):
        patch = ROOT.parents[4] / "patches/chromium-background-cli-page-focus.patch"
        chromium = "\n".join(line[1:] for line in patch.read_text().splitlines() if line.startswith((" ", "+")))
        start = chromium.index("void RenderFrameHostImpl::FocusPage()")
        with tempfile.TemporaryDirectory(prefix="ardia-cli-hold-") as directory:
            focus = pathlib.Path(directory) / "focus_page.inc"
            focus.write_text(chromium[start:chromium.index("\n}", start) + 2] + "\n")
            sanitized_scenarios.build_and_run(
                self,
                [ROOT / "ac_cli_hold_priority.cc", ROOT / "ac_cli_visible_tabs.cc", SCENARIOS / "scenarios.cc"],
                [directory, SCENARIOS / "stubs", TESTS / "cli_fastpaths", ROOT.parents[2]],
                "held tab priority scenarios passed",
                directory=directory,
            )


if __name__ == "__main__":
    unittest.main()
