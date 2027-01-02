import pathlib
import shutil
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent
ROOT = TESTS.parent
STUBS = TESTS / "site_settings_embargo"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class SiteSettingsEmbargoTests(unittest.TestCase):
    def test_auto_pip_site_blocks_and_permission_embargoes(self):
        sources = [ROOT / "ac_auto_pip.cc", ROOT / "ac_site_settings.cc", STUBS / "scenarios.cc"]
        includes = [STUBS, TESTS / "site_storage", TESTS / "cookies_import", ROOT.parents[2],
                    TESTS, TESTS / "cli_agentic_track_b/stubs"]
        build_and_run(self, sources, includes, "site settings embargo scenarios passed")


if __name__ == "__main__":
    unittest.main()
