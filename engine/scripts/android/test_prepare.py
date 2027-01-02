import subprocess
import tempfile
import unittest
from pathlib import Path

from prepare import ANDROID, PATCHES, SHARED, gn_args, shared_patches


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

    def test_lean_gn_args_and_clean_embedder_build(self):
        for cpu in ("arm64", "x64"):
            args = gn_args(cpu)
            for required in (
                'target_os="android"',
                f'target_cpu="{cpu}"',
                "is_official_build=true",
                "optimize_for_size=true",
                "use_thin_lto=true",
                "enable_stripping=true",
                "is_debug=false",
                "symbol_level=0",
                "blink_symbol_level=0",
                "v8_symbol_level=0",
                "exclude_unwind_tables=true",
                "safe_browsing_mode=0",
                "enable_reporting=false",
                "enable_pdf=false",
                "enable_remoting=false",
                "enable_spellcheck=false",
                "enable_libaom=false",
                "v8_enable_debugging_features=false",
            ):
                self.assertIn(required, args)
            self.assertNotIn("enable_supervised_users=false", args)
        with self.assertRaises(SystemExit):
            gn_args("mips")
        build_gn = (ANDROID / "src/BUILD.gn").read_text()
        for forbidden in ("testonly", "content_shell", "test_support", "test_trace_processor"):
            self.assertNotIn(forbidden, build_gn)

    def test_cached_native_files_survive_a_fresh_checkout_and_detect_corruption(self):
        script = Path(__file__).with_name("build.sh").read_text()
        native = script[script.index('native="$RUNNER_TEMP/'):script.index('if ! python3 "$repo/engine/scripts/android/bundle.py"')]
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            setup = """set -euo pipefail
tree="$PWD"
RUNNER_TEMP="$tree"
GITHUB_OUTPUT="$tree/output"
pin=revision
cpu=x64
mkdir -p chromium/src/out/Ardia
cd chromium/src
autoninja() {
  for file in "${files[@]}"; do
    mkdir -p "out/Ardia/$(dirname "$file")"
    echo "$file" > "out/Ardia/$file"
  done
}
"""
            subprocess.run(["bash", "-c", setup + native], cwd=root, check=True)
            (root / "chromium").rename(root / "cold")
            hit = setup + "NATIVE_HIT=true\n" + native
            subprocess.run(["bash", "-c", hit], cwd=root, check=True)
            for file in (root / "cold").rglob("*"):
                if file.is_file():
                    restored = root / "chromium" / file.relative_to(root / "cold")
                    self.assertEqual(restored.read_bytes(), file.read_bytes())
            (root / "ardia-native/ArdiaChromiumJava.aar").write_bytes(b"corrupt")
            self.assertNotEqual(subprocess.run(["bash", "-c", hit], cwd=root).returncode, 0)

    def test_depot_bootstrap_and_interpreter_run_before_sync(self):
        script = Path(__file__).with_name("build.sh").read_text()
        self.assertIn('gn check out/Ardia --root-target="//ardia/android:all" "//ardia/android:*"', script)
        bootstrap = script.split("  fi\n", 1)[1].split("  mkdir -p \"$tree/chromium\"", 1)[0]
        with tempfile.TemporaryDirectory() as folder:
            depot = Path(folder, "depot_tools")
            python = depot / "python-bin/python3"
            python.parent.mkdir(parents=True)
            setup = depot / "ensure_bootstrap"
            setup.write_text('#!/bin/bash\ncd "$(dirname "$0")"\ntest -x "$0" && touch ready\nexit 0\n')
            python.write_text('#!/bin/bash\ntest -f depot_tools/ready && touch checked\n')
            for program in (setup, python):
                program.chmod(0o755)
            command = ["bash", "-c", 'set -eu\ntree="$PWD"\n' + bootstrap]
            subprocess.run(command, cwd=folder, check=True)
            self.assertTrue(Path(folder, "checked").exists())
            setup.write_text("#!/bin/bash\nexit 0\n")
            (depot / "ready").unlink()
            self.assertNotEqual(subprocess.run(command, cwd=folder).returncode, 0)
