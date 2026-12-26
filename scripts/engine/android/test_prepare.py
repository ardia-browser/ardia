import subprocess
import tempfile
import unittest
from pathlib import Path

from prepare import PATCHES, SHARED, shared_patches


class AndroidPatchesTest(unittest.TestCase):
    def test_shared_patches_exist_and_keep_desktop_order(self):
        patches = shared_patches((PATCHES / "series").read_text())
        for patch in patches:
            self.assertTrue(patch.is_file(), patch)
        names = sorted(SHARED, reverse=True)
        series = "\n".join(f"chromium {name}" for name in names)
        self.assertEqual([patch.name for patch in shared_patches(series)], names)

    def test_missing_repeated_and_restricted_patches_fail(self):
        series = (PATCHES / "series").read_text()
        entry = "chromium " + sorted(SHARED)[0]
        for replacement in ("", f"{entry}\n{entry}", f"{entry} linux"):
            with self.subTest(replacement=replacement), self.assertRaises(SystemExit):
                shared_patches(series.replace(entry, replacement))

    def test_depot_bootstrap_and_interpreter_run_before_sync(self):
        script = Path(__file__).with_name("build.sh").read_text()
        bootstrap = script.split("depot_tools.git", 1)[1].split("\n", 1)[1].split("  mkdir chromium", 1)[0]
        with tempfile.TemporaryDirectory() as folder:
            depot = Path(folder, "depot_tools")
            python = depot / "python-bin/python3"
            python.parent.mkdir(parents=True)
            setup = depot / "ensure_bootstrap"
            setup.write_text('#!/bin/bash\ncd "$(dirname "$0")"\ntest -x "$0" && touch ready\nexit 0\n')
            python.write_text('#!/bin/bash\ntest -f depot_tools/ready && touch checked\n')
            for program in (setup, python):
                program.chmod(0o755)
            command = ["bash", "-c", 'set -eu\nwork="$PWD"\n' + bootstrap]
            subprocess.run(command, cwd=folder, check=True)
            self.assertTrue(Path(folder, "checked").exists())
            setup.write_text("#!/bin/bash\nexit 0\n")
            (depot / "ready").unlink()
            self.assertNotEqual(subprocess.run(command, cwd=folder).returncode, 0)
