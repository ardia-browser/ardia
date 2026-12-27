import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

TESTS = Path(__file__).resolve().parent
CORE = TESTS.parent / 'src/ardia/core'
SOURCE = CORE / 'ac_extension_view.mm'
BRIDGE = TESTS.parents[2] / 'crates/ardia-engine/src/macos'


class ExtensionPopupFailureTests(unittest.TestCase):
    @unittest.skipUnless(shutil.which(os.environ.get('CXX', 'c++')), 'no C++ compiler')
    def test_a_popup_that_cannot_be_made_fails_only_its_own_call(self):
        source = SOURCE.read_text()
        start = source.index('class PendingPopup :')
        end = source.index('\nbool CloseExtensionView(', start)
        program = (TESTS / 'extension_popup_failure_test.cc').read_text()
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / 'extension-popup-failure'
            subprocess.run([
                os.environ.get('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror',
                '-I', TESTS, '-x', 'c++', '-', '-o', binary,
            ], input=program.replace('@@POPUPS@@', source[start:end]), text=True, check=True)
            subprocess.run([binary], check=True)

    def test_the_calls_number_goes_to_the_app_and_back(self):
        self.assertIn('@"request" : @(request)}', (CORE / 'ardiacore_hooks.mm').read_text())
        self.assertIn('"request": json!(kind)["request"]', (BRIDGE / 'mod.rs').read_text())
        bridge = (BRIDGE / 'bridge.mm').read_text()
        opens = bridge[bridge.index('@"openExtensionView" :'):bridge.index('@"restoreTab" :')]
        self.assertRegex(opens, r'respondsToSelector:@selector\(openExtensionView:profile:kind:request:\)\]\s+'
                                r'\? \[[^?]+request:\(int\)OptNum\(a, @"request", 0\)\]\s+: \[[^\n]+ kind:kind\];')
        window = (CORE / 'ardiacore_window.mm').read_text()
        self.assertRegex(window, r'request:\(int\)request \{[^}]+\n      request\);')
