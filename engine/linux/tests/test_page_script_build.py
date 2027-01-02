import pathlib
import shutil
import subprocess
import tempfile
import unittest
from support import ROOT


GENERATOR = ROOT / 'src/ardia/linux/generate_page_script.py'
SHARED = ROOT.parents[1] / 'crates/engine/src/page_script.js'


class PageScriptBuildTests(unittest.TestCase):
    def test_header_compiles_with_the_linux_edits(self):
        compiler = shutil.which('clang++') or shutil.which('c++')
        if compiler is None:
            self.skipTest('C++ compiler is unavailable')
        with tempfile.TemporaryDirectory(prefix='ardia-page-script-test-') as scratch:
            scratch = pathlib.Path(scratch)
            header = scratch / 'page_script.h'
            subprocess.run(['python3', str(GENERATOR), '--input', str(SHARED), '--output', str(header)], check=True)
            cpp = scratch / 'page_script.cc'
            cpp.write_text('#include <cstdio>\n#include "page_script.h"\nint main() { std::fputs(ardia::kArdiaLinuxPageScript, stdout); }\n')
            binary = scratch / 'page_script'
            subprocess.run([compiler, '-std=c++17', str(cpp), '-o', str(binary)], check=True, capture_output=True)
            built = subprocess.check_output([str(binary)], text=True)
            self.assertIn(f'({built})ardia_page"', header.read_text())
            self.assertIn('handlers.resampleTheme = ', built)
            self.assertNotIn('watchPictureInPictureCaptions', built)

    def test_a_changed_anchor_writes_no_header(self):
        with tempfile.TemporaryDirectory(prefix='ardia-page-script-test-') as scratch:
            scratch = pathlib.Path(scratch)
            source = scratch / 'page_script.js'
            source.write_text(SHARED.read_text().replace('const neverActivated = ', 'const neverActive = '))
            result = subprocess.run(['python3', str(GENERATOR), '--input', str(source), '--output', str(scratch / 'page_script.h')], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('update LINUX_EDITS', result.stderr)
            self.assertFalse((scratch / 'page_script.h').exists())


if __name__ == '__main__':
    unittest.main()
