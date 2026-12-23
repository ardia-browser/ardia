from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-static-key-pins.patch'
PATCH = REPO / 'engine/patches' / NAME
SERIES = REPO / 'engine/patches/series'
TARGET = 'net/cert/key_pinning_state_chrome.cc'
GATE_LINE = 28

CHROMIUM_159_GATE = '''std::optional<DefaultOverrides> g_default_state_overrides;

constexpr bool kDefaultEnableStaticPins =
// Static pinning is only enabled for official builds to make sure that
// others don't end up with pins that cannot be easily updated. The code is
// still compiled otherwise so that tests can be run without requiring to do an
// official build.
#if !BUILDFLAG(GOOGLE_CHROME_BRANDING)
    false;
#else
    true;
#endif

class KeyPinningStateChromeCompiledIn : public KeyPinningStateChrome {
'''

HARNESS = '''#define BUILDFLAG(flag) (BUILDFLAG_##flag)
%s
int main() { return kDefaultEnableStaticPins ? 0 : 1; }
'''


class StaticKeyPins(unittest.TestCase):
    def enforced(self, source, branded):
        gate = source[source.index('constexpr bool'):source.index('#endif') + len('#endif')]
        with tempfile.TemporaryDirectory() as folder:
            code, binary = Path(folder) / 'gate.cc', Path(folder) / 'gate'
            code.write_text(HARNESS % gate)
            subprocess.run([shutil.which('clang++') or 'c++', '-std=c++20', f'-DBUILDFLAG_GOOGLE_CHROME_BRANDING={branded}',
                            str(code), '-o', str(binary)], check=True)
            return subprocess.run([str(binary)]).returncode == 0

    def patched(self):
        with tempfile.TemporaryDirectory() as folder:
            target = Path(folder) / TARGET
            target.parent.mkdir(parents=True)
            target.write_text('\n' * (GATE_LINE - 1) + CHROMIUM_159_GATE)
            subprocess.run(['git', 'apply', str(PATCH)], cwd=folder, check=True)
            return target.read_text()

    def test_every_desktop_platform_gets_the_patch(self):
        lines = [line.split() for line in SERIES.read_text().splitlines() if NAME in line]
        self.assertEqual(lines, [['chromium', NAME]])

    def test_an_unbranded_build_enforces_the_pins_a_branded_one_does(self):
        self.assertFalse(self.enforced(CHROMIUM_159_GATE, 0))
        for branded in (0, 1):
            self.assertTrue(self.enforced(self.patched(), branded))


if __name__ == '__main__':
    unittest.main()
