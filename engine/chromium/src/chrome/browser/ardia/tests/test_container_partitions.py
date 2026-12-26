import pathlib
import shutil
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent
ROOT = TESTS.parent
STUBS = TESTS / "container_partitions"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class ContainerPartitionTests(unittest.TestCase):
    def test_container_tabs_start_in_their_own_partition_whatever_they_load_first(self):
        sources = [ROOT / name for name in ["ac_container_clears.cc", "ac_container_partitions.cc"]]
        build_and_run(self, [*sources, STUBS / "scenarios.cc"], [STUBS, ROOT.parents[2]], "container partition scenarios passed")

    def test_background_container_call_sites_pass_initially_hidden(self):
        engine = ROOT.parents[4]
        mac = (engine / "ardiacore/src/ardia/core/ardiacore_window.mm").read_text()
        self.assertIn(
            "ardia::NewContainerContents(\n        profile.chromeProfile, base::SysNSStringToUTF8(container), target,\n        !foreground);",
            mac,
        )
        desktop = (engine / "ardiacore-desktop/src/ardia/desktop/ac_desktop_host_core.cc").read_text()
        self.assertIn(
            "ardia::NewContainerContents(browser->GetProfile(), container,\n                                             target, true);",
            desktop,
        )
        linux = (engine / "ardiacore-linux/src/ardia/linux/ac_linux_host.cc").read_text()
        self.assertIn(
            "ardia::NewContainerContents(profile, container, url, true);",
            linux,
        )


if __name__ == "__main__":
    unittest.main()
