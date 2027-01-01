from pathlib import Path
import subprocess
import tempfile
import unittest


class PipResizeTests(unittest.TestCase):
    def test_wayland_edge_drags(self):
        tests = Path(__file__).resolve().parent
        source = (tests.parent / 'pip/ac_pip_linux.cc').read_text()
        with tempfile.TemporaryDirectory(prefix='ardia-pip-resize-') as scratch:
            directory = Path(scratch)
            start = source.index('class WaylandPipWindow ')
            window = source[start:source.index('\n};', start) + 3]
            (directory / 'window.inc').write_text(window)
            binary = directory / 'fixture'
            subprocess.run(['c++', '-std=c++20', '-Wall', '-Wextra', '-Werror',
                            '-I', scratch, str(tests / 'pip_resize.cc'), '-o', str(binary)], check=True)
            subprocess.run([str(binary)], check=True, timeout=5)
        self.assertIn('std::make_unique<WaylandPipWindow>(controller)', source)


if __name__ == '__main__':
    unittest.main()
