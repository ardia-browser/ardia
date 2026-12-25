from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

WINDOWS = Path(__file__).resolve().parents[4] / 'scripts/windows/engine'
NAME = 'chromium-win-hosted-no-browser-shortcuts.patch'
COMPILER = shutil.which('clang++') or shutil.which('g++')
START = '  int id;\n#if BUILDFLAG(IS_WIN)\n'

STUBS = r'''
#undef NDEBUG
#include <cassert>
#include <map>
namespace base {
template <typename T> struct AutoReset {
  AutoReset(T* place, T value) : place_(place), before_(*place) { *place = value; }
  ~AutoReset() { *place_ = before_; }
  T* place_;
  T before_;
};
}
namespace blink { struct WebInputEvent { enum class Type { kRawKeyDown, kKeyUp }; }; }
namespace ui {
enum { VKEY_PROCESSKEY = 0xE5 };
using Accelerator = int;
}
namespace content { enum class KeyboardEventProcessingResult { HANDLED, NOT_HANDLED, NOT_HANDLED_IS_SHORTCUT }; }
struct Profile { bool has_commands = true; };
struct NativeWebKeyboardEvent {
  blink::WebInputEvent::Type type;
  int windows_key_code;
  blink::WebInputEvent::Type GetType() const { return type; }
};
namespace extensions {
struct ExtensionCommandsGlobalRegistry {
  bool suspended = false;
  bool shortcut_handling_suspended() const { return suspended; }
  static ExtensionCommandsGlobalRegistry* Get(Profile* profile) {
    static std::map<Profile*, ExtensionCommandsGlobalRegistry> registries;
    return profile->has_commands ? &registries[profile] : nullptr;
  }
};
}
namespace views {
struct FocusManager {
  int extension_key = 0;
  int ran = 0;
  bool IsAcceleratorRegistered(int key) const { return key == extension_key; }
  bool HasPriorityHandler(int key) const { return key == extension_key; }
  bool ProcessAccelerator(int key) { return key == extension_key && ++ran; }
};
}
struct Browser {
  Profile profile;
  Profile* GetProfile() { return &profile; }
};
bool g_ardia_win_hosts_normal_windows = true;
bool g_ardia_win_priority_shortcut_pass = false;
int offered = 0;
bool Offer(const views::FocusManager*, const ui::Accelerator&) { return ++offered < 0; }
bool (*g_ardia_win_dispatch_reserved_shortcut)(const views::FocusManager*, const ui::Accelerator&) = &Offer;
struct View {
  Browser* browser_;
  bool GetIsNormalType() const { return true; }
  content::KeyboardEventProcessingResult Press(const NativeWebKeyboardEvent& event, views::FocusManager* focus_manager,
                                               ui::Accelerator accelerator) {
'''

CHECKS = r'''
    return content::KeyboardEventProcessingResult::NOT_HANDLED;
  }
};
int main() {
  using Result = content::KeyboardEventProcessingResult;
  const NativeWebKeyboardEvent down{blink::WebInputEvent::Type::kRawKeyDown, '9'};
  Browser recording, other;
  views::FocusManager keys, other_keys;
  keys.extension_key = other_keys.extension_key = '9';
  View page{&recording}, other_page{&other};

  assert(page.Press(down, &keys, '9') == Result::HANDLED && keys.ran == 1 && offered == 1);
  extensions::ExtensionCommandsGlobalRegistry::Get(&recording.profile)->suspended = true;
  assert(page.Press(down, &keys, '9') == Result::NOT_HANDLED && keys.ran == 1 && offered == 1);
  assert(other_page.Press(down, &other_keys, '9') == Result::HANDLED && other_keys.ran == 1);
  extensions::ExtensionCommandsGlobalRegistry::Get(&recording.profile)->suspended = false;
  assert(page.Press(down, &keys, '9') == Result::HANDLED && keys.ran == 2);

  recording.profile.has_commands = false;
  assert(page.Press(down, &keys, '9') == Result::HANDLED && keys.ran == 3);
  assert(page.Press(down, &keys, 'A') == Result::NOT_HANDLED && keys.ran == 3);
}
'''


class RecordingKeepsKeysTests(unittest.TestCase):
    def test_the_windows_build_applies_it(self):
        self.assertIn(f'chromium {NAME}', (WINDOWS / 'series-win').read_text().splitlines())

    @unittest.skipUnless(COMPILER, 'needs a C++ compiler')
    def test_no_extension_shortcut_runs_while_the_shortcuts_page_records(self):
        patched = '\n'.join(line[1:] for line in (WINDOWS / 'patches' / NAME).read_text().splitlines()
                            if line.startswith((' ', '+')) and not line.startswith('+++'))
        block = patched[patched.index(START) + len(START):]
        block = block[:block.index('#endif')]
        with tempfile.TemporaryDirectory(prefix='ardia-recording-keys-') as root:
            source, binary = Path(root, 'recording.cc'), Path(root, 'recording')
            source.write_text(STUBS + block + CHECKS)
            subprocess.run([COMPILER, '-std=c++20', '-Wall', '-Werror', str(source), '-o', str(binary)], check=True)
            subprocess.run([str(binary)], check=True, timeout=10)


if __name__ == '__main__':
    unittest.main()
