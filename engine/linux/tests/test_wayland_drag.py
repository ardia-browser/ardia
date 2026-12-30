from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from support import FIXTURES, REPO, ROOT

PATCH = REPO / 'engine/patches/chromium-linux-wayland-tab-drag.patch'
SOURCE = 'ui/ozone/platform/wayland/host/wayland_data_device.cc'
CHROMIUM = FIXTURES / 'chromium_159_wayland_data_device.txt'
CALLBACKS = ('OnDataOffer', 'OnEnter', 'OnMotion', 'OnDrop', 'OnLeave')


def function(source, name):
    start = source.index(f'void WaylandDataDevice::{name}(')
    return source[start:source.index('\n}\n', start) + 3]


class WaylandDragTests(unittest.TestCase):
    def test_a_drag_over_ardias_own_sidebar_is_not_cancelled(self):
        if shutil.which('git') is None:
            self.skipTest('git is unavailable')
        with tempfile.TemporaryDirectory(prefix='ardia-wayland-drag-') as directory:
            target = Path(directory) / SOURCE
            target.parent.mkdir(parents=True)
            target.write_text(CHROMIUM.read_text())
            applied = subprocess.run(['git', 'apply', '--whitespace=nowarn', f'--include={SOURCE}', str(PATCH)],
                                     cwd=directory, capture_output=True, text=True, timeout=30)
            self.assertEqual(applied.returncode, 0, applied.stderr)
            patched = target.read_text()
            (Path(directory) / 'wayland_data_device_patched.inc').write_text(
                ''.join(function(patched, name) for name in CALLBACKS))
            compiler = shutil.which('clang++') or shutil.which('c++')
            if compiler is None:
                self.skipTest('C++ compiler is unavailable')
            binary = Path(directory) / 'wayland-drag'
            built = subprocess.run([compiler, '-std=c++23', '-Wall', '-Wextra', '-Werror', '-I', directory,
                                    str(ROOT / 'tests/wayland_drag_test.cc'), '-o', str(binary)],
                                   capture_output=True, text=True, timeout=120)
            self.assertEqual(built.returncode, 0, built.stderr)
            result = subprocess.run([binary], capture_output=True, text=True, timeout=30)
        self.assertEqual(result.stdout, 'ok\n', result.stderr)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == '__main__':
    unittest.main()
