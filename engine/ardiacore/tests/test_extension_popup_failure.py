import os
from pathlib import Path
import subprocess
import tempfile
import unittest

TESTS = Path(__file__).resolve().parent
SOURCE = TESTS.parent / 'src/ardia/core/ac_extension_view.mm'


class ExtensionPopupFailureTests(unittest.TestCase):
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
