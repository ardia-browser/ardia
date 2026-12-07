import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'src'
LINUX = SOURCE / 'ardia/linux'
HOST = LINUX / 'ac_linux_app_host.cc'


def between(text, start, end):
    return text[text.index(start):text.index(end, text.index(start))]


class ComponentExtensionTests(unittest.TestCase):
    def test_the_path_policy_keeps_loads_inside_the_launchers_extensions_folder(self):
        with tempfile.TemporaryDirectory(prefix='ardia-component-extension-') as directory:
            binary = Path(directory) / 'component-extension-policy'
            subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror', '-g',
                            '-fsanitize=address,undefined', '-fno-omit-frame-pointer', '-I', str(SOURCE),
                            str(ROOT / 'tests/component_extension_policy_test.cc'), '-o', str(binary)],
                           check=True, text=True, timeout=180)
            result = subprocess.run([str(binary)], text=True, timeout=60, capture_output=True,
                                    env={**os.environ, 'UBSAN_OPTIONS': 'halt_on_error=1'})
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertEqual(result.stdout, 'ok\n')

    def test_the_host_checks_the_folder_off_the_ui_thread_and_never_loads_into_a_private_profile(self):
        host = HOST.read_text()
        dispatch = between(host, 'void DispatchProfileOp(', 'void LoadIntoProfile(')
        self.assertIn('op == "loadComponentExtension"', dispatch)
        self.assertIn('base::ThreadPool::PostTaskAndReplyWithResult(', dispatch)
        self.assertIn('base::MayBlock()', dispatch)
        self.assertIn('&BundledComponentExtension', dispatch)
        bundled = between(host, 'std::optional<base::FilePath> BundledComponentExtension(', 'class LinuxAppHost;')
        for check in ('path.ReferencesParent()', 'policy::InsideFolder(folder->value(), root->value())',
                      'policy::IsManifestOf(root->value(), manifest->value())', 'HasUsableKey(*manifest)'):
            self.assertIn(check, bundled)
        canonical = between(host, 'std::optional<base::FilePath> CanonicalPath(', 'std::optional<base::FilePath> BundledExtensionsFolder(')
        self.assertIn('base::MakeAbsoluteFilePath(path)', canonical)
        key = between(host, 'bool HasUsableKey(', 'std::optional<base::FilePath> BundledComponentExtension(')
        for check in ('component_extension::kManifestLimit', 'ParsePEMKeyBytes', 'crx_file::id_util::IdIsValid'):
            self.assertIn(check, key)
        load = between(host, 'void LoadComponentExtension(', 'void CreateHiddenParent(')
        self.assertIn('profile->IsOffTheRecord()', load)
        self.assertLess(load.index('profile->IsOffTheRecord()'), load.index('AddOrReplace(root)'))
        self.assertIn('"//components/crx_file"', (LINUX / 'BUILD.gn').read_text())

    def test_a_hidden_parent_is_a_host_handle_that_tab_create_accepts_and_window_op_releases(self):
        host = HOST.read_text()
        create = between(host, 'void CreateHiddenParent(', 'void DispatchWindowOp(')
        self.assertIn('hidden_parents_.Mint()', create)
        self.assertIn('attached_windows_.Attach(*parent)', create)
        self.assertIn('FormatDecimalUint64(*parent)', create)
        self.assertIn('if (verb == "window.hidden") {', host)
        window_op = between(host, 'void DispatchWindowOp(', 'void DispatchHostCall(')
        self.assertIn('DetachWindow(window_handle)', window_op)
        self.assertIn('linux_app::IsHiddenParent(window_handle)', window_op)
        tab_create = between(host, 'void CreateTab(', 'void FinishCreateTab(')
        self.assertIn('attached_windows_.Contains(parent)', tab_create)


if __name__ == '__main__':
    unittest.main()
