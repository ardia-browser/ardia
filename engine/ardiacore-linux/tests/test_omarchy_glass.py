import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LINUX = ROOT / 'src/ardia/linux'
PATCHES = ROOT.parent / 'patches'
PATCH = PATCHES / 'chromium-linux-omarchy-glass.patch'
HUNK = re.compile(r'^@@ -(\d+)(?:,\d+)? \+\d+(?:,\d+)? @@')


def preimages(patch_text):
    files = {}
    lines = None
    position = 0
    for line in patch_text.splitlines():
        if line.startswith('--- a/'):
            lines = files.setdefault(line[len('--- a/'):], {})
            continue
        if lines is None or line.startswith('+++ '):
            continue
        hunk = HUNK.match(line)
        if hunk:
            position = int(hunk.group(1))
        elif line.startswith((' ', '-')) or line == '':
            lines[position] = line[1:]
            position += 1
    return {path: '\n'.join(lines.get(number, '') for number in range(1, max(lines) + 1)) + '\n'
            for path, lines in files.items()}


class OmarchyGlassTests(unittest.TestCase):
    def setUp(self):
        self.host = (LINUX / 'ac_linux_host.cc').read_text()
        self.monitor = (LINUX / 'ac_linux_omarchy_glass.cc').read_text()
        self.patch = PATCH.read_text()

    def contains(self, needle, text):
        self.assertTrue(needle in text, f'missing from the text: {needle!r}')

    def patched(self):
        with tempfile.TemporaryDirectory(prefix='ardia-omarchy-glass-') as directory:
            root = Path(directory)
            before = preimages(self.patch)
            for path, text in before.items():
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).write_text(text)
            result = subprocess.run(['git', 'apply', '--whitespace=nowarn', str(PATCH)], cwd=directory,
                                    capture_output=True, text=True, timeout=30)
            self.assertEqual(result.returncode, 0, f'{PATCH.name}: {result.stderr}')
            return {path: (root / path).read_text() for path in before}

    def test_the_patch_is_linux_only_and_follows_the_borderless_frame(self):
        names = [line.split()[1] for line in (PATCHES / 'series').read_text().splitlines() if line.startswith('chromium ')]
        self.assertEqual(names.count(PATCH.name), 1)
        self.assertGreater(names.index(PATCH.name), names.index('chromium-linux-borderless-frame.patch'))

    def test_the_wayland_opaque_region_follows_the_host_hook(self):
        patched = self.patched()['chrome/browser/ui/views/frame/browser_desktop_window_tree_host_linux.cc']
        self.contains('bool (*g_ardia_linux_omarchy_glass)(const BrowserWindowInterface*) = nullptr;\n', patched)
        clear = 'g_ardia_linux_omarchy_glass(browser_view_->browser())) {\n      opaque_region.clear();\n    }\n'
        self.contains(clear, patched)
        self.assertLess(patched.index('opaque_region.clear();'), patched.index('window->SetOpaqueRegion(opaque_region);'))
        self.assertNotIn('helium-frame-opacity', self.patch)
        self.assertNotIn('//', patched)

    def test_the_host_exposes_support_capability_initial_state_and_live_events(self):
        self.contains('if (OmarchyGlassSupported()) capabilities.Append("shell.glassBehindWindow");', self.host)
        self.contains('.Set("glassBehindWindow", omarchy_glass_active_);', self.host)
        self.contains('Event("ArdiaGlass", "behindWindow"', self.host)
        self.contains('SubscribeLinuxOmarchyGlass', self.host)
        self.contains('RefreshEngineFrame();', self.host)
        self.contains('g_ardia_linux_omarchy_glass = [](const BrowserWindowInterface* browser) {', self.host)
        self.contains('return found != Hosts().end() && found->second->OmarchyGlassActive();', self.host)

    def test_the_detector_is_omarchy_only_metadata_only_and_fail_closed(self):
        for text in ['XDG_STATE_HOME', 'window-glassy.lua', 'window-opaque.lua', 'lstat', 'S_ISREG', '/usr/share/omarchy', 'base::FilePathWatcher']:
            self.contains(text, self.monitor)
        self.contains('next.active = next.supported && RegularFile(glassy) && !PathExists(opaque);', self.monitor)
        for text in ['popen', 'system(', 'lua_', 'ReadFileToString']:
            self.assertNotIn(text, self.monitor)


if __name__ == '__main__':
    unittest.main()
