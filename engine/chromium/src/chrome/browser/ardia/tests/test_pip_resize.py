from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class PipResizeTests(unittest.TestCase):
    def test_wayland_edge_drags(self):
        compiler = shutil.which('c++')
        if not compiler:
            self.skipTest('C++ compiler unavailable')
        tests = Path(__file__).resolve().parent
        pip = tests.parent / 'pip'
        source = (pip / 'ac_pip_wayland_linux.cc').read_text()
        window_cc = (pip / 'ac_pip_window.cc').read_text()
        with tempfile.TemporaryDirectory(prefix='ardia-pip-resize-') as scratch:
            directory = Path(scratch)
            start = source.index('class WaylandPipWindow ')
            window = source[start:source.index('\n};', start) + 3]
            (directory / 'window.inc').write_text(window)
            binary = directory / 'fixture'
            subprocess.run([compiler, '-std=c++20', '-Wall', '-Wextra', '-Werror',
                            '-I', scratch, str(tests / 'pip_resize.cc'), '-o', str(binary)], check=True)
            subprocess.run([str(binary)], check=True, timeout=5)
        self.assertIn('std::make_unique<WaylandPipWindow>(controller)', source)
        self.assertIn('supports_global_screen_coordinates', source)
        self.assertIn('IsTopLeftAnchoredEdge', source)
        self.assertNotIn('IsResizingComponent', source)
        self.assertIn('#if !BUILDFLAG(IS_LINUX)\nstd::unique_ptr<VideoOverlayWindowViews> NewArdiaVideoOverlayWindow(', window_cc)


if __name__ == '__main__':
    unittest.main()
