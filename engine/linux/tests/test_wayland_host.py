import pathlib
import re
import tempfile
import unittest

from support import compile_and_run, inline_body, method, ROOT, REPO, LINUX, DESKTOP

PATCH = REPO / 'engine/patches/chromium-linux-wayland-hosted-pages.patch'


def file_sections(patch_text):
    sections = {}
    current = None
    lines = patch_text.splitlines()
    index = 0
    while index < len(lines):
        line = lines[index]
        following = lines[index + 1] if index + 1 < len(lines) else ''
        if line.startswith('--- ') and following.startswith('+++ b/') and (
                index + 2 < len(lines) and lines[index + 2].startswith('@@')):
            current = following[len('+++ b/'):]
            sections.setdefault(current, [])
            index += 2
            continue
        if current is not None:
            sections[current].append(line)
        index += 1
    return sections


def added_lines(patch_text, path):
    sections = file_sections(patch_text)
    assert path in sections, f'{path} is not in the patch'
    return '\n'.join(line[1:] for line in sections[path] if line.startswith('+'))


def surface_method(patch_text, signature):
    methods = added_lines(patch_text, 'ui/ozone/platform/wayland/host/wayland_surface.h')
    start = methods.index(signature)
    return methods[start:methods.index('\n  }', start) + 4]


def patched_function(patch_text, path, signature):
    sections = file_sections(patch_text)
    assert path in sections, f'{path} is not in the patch'
    patched = '\n'.join(line[1:] for line in sections[path] if line[:1] in (' ', '+'))
    body = patched[patched.index(signature):]
    return body[:body.index('\n}\n') + 2]


def claimed_key_harness(patch_text, main):
    host = 'ui/ozone/platform/wayland/host/'
    keyboard = host + 'wayland_keyboard.cc'
    patched = '\n'.join(line[1:] for line in file_sections(patch_text)[keyboard] if line[:1] in (' ', '+'))
    helpers = patched[patched.index('enum class ArdiaHeldKind'):patched.index('bool IsModifierKey(')]
    on_key = patched_function(patch_text, keyboard, '  static void (*const replay_held_events)()')
    marker = '  // wl_surface might have been destroyed by this time.\n'
    enter_at = patched.index(marker)
    on_enter = patched[enter_at:patched.index('\n}\n', enter_at) + 2]
    leave_at = patched.index(marker, enter_at + 1)
    reset = '  self->delegate_->OnKeyboardModifiersChanged(0);\n'
    on_leave = patched[leave_at:patched.index(reset, leave_at)] + reset + '}'
    focus = '\n'.join(patched_function(patch_text, host + 'wayland_hosted_window.cc', signature) for signature in (
        'WaylandHostedWindow* KeyboardTargetFor(',
        'void SetHostKeyboardFocus(',
        'void WaylandHostedWindow::OnForeignKeyboardFocus(',
        'void WaylandHostedWindow::OnHostedKeyboardFocus(',
        'void WaylandHostedWindow::SetHostedKeyboardFocus(',
    ))
    return r'''
#include <algorithm>
#include <cassert>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "ardia/linux/ac_linux_wayland_keys.h"

enum : uint32_t { WL_KEYBOARD_KEY_STATE_RELEASED, WL_KEYBOARD_KEY_STATE_PRESSED };
struct wl_keyboard;
struct wl_surface {};
template <class T> using raw_ptr = T*;
namespace base {
template <class T> struct WeakPtr {
  WeakPtr() {}
  WeakPtr(T* pointer_) : pointer(pointer_) {}
  T* get() const { return pointer; }
  T* pointer = nullptr;
};
template <class T> struct NoDestructor {
  T value;
  T& operator*() { return value; }
};
template <class T> struct AutoReset {
  AutoReset(T* target_, T next) : target(target_), previous(*target_) { *target = next; }
  ~AutoReset() { *target = previous; }
  T* target;
  T previous;
};
}

struct WaylandHostedWindow;
struct WaylandWindow {
  WaylandHostedWindow* hosted = nullptr;
  WaylandHostedWindow* AsWaylandHostedWindow() { return hosted; }
  base::WeakPtr<WaylandWindow> AsWeakPtr() { return {this}; }
};
namespace wl {
enum class SerialType { kKeyPress };
}
struct SerialTracker {
  void UpdateSerial(wl::SerialType, uint32_t serial) { key_press = serial; }
  uint32_t key_press = 0;
};
struct WaylandConnection {
  WaylandWindow* keyboard_focus = nullptr;
  std::vector<WaylandWindow*> windows;
  SerialTracker tracker;
  SerialTracker& serial_tracker() { return tracker; }
  WaylandConnection* window_manager() { return this; }
  const std::vector<WaylandWindow*>& GetAllWindows() { return windows; }
  WaylandWindow* GetCurrentKeyboardFocusedWindow() { return keyboard_focus; }
  WaylandWindow* GetCurrentTextInputFocusedWindow() { return nullptr; }
  void SetKeyboardFocusedWindow(WaylandWindow* window) { keyboard_focus = window; }
  void SetTextInputFocusedWindow(WaylandWindow*) {}
};
using WaylandWindowManager = WaylandConnection;
namespace wl {
WaylandWindow* RootWindowFromWlSurface(wl_surface*) { return nullptr; }
}
wl_surface* g_keyboard_host = nullptr;
wl_surface* g_keyboard_entered_surface = nullptr;
wl_surface* g_text_input_host = nullptr;
void (*held_replay)() = nullptr;
struct WaylandHostedWindow : WaylandWindow {
  WaylandHostedWindow() { hosted = this; }
  static void SetHeldEventReplay(void (*replay)()) { held_replay = replay; }
  static void OnHostedKeyboardFocus(WaylandConnection*, WaylandHostedWindow*, wl_surface*, bool);
  static void OnForeignKeyboardFocus(WaylandConnection*, wl_surface*, bool);
  void SetHostedKeyboardFocus(bool wanted);
  WaylandConnection* connection() { return connection_; }
  wl_surface* host_surface() const { return host_surface_; }
  bool wants_keyboard() const { return wants_keyboard_; }
  WaylandConnection* connection_ = nullptr;
  wl_surface* host_surface_ = nullptr;
  bool wants_keyboard_ = false;
  bool pending_activation_ = false;
};

bool shares_display = true;
void* ArdiaWaylandDisplay() { return shares_display ? &shares_display : nullptr; }

ardiacore::linux_app::ClaimedKeys claims;
const struct {
  explicit operator bool() const { return true; }
  template <class... Serial>
  bool operator()(uint32_t time, uint32_t key, Serial... serial) const {
    return claims.Take(time, key, serial...);
  }
} g_ardia_wayland_hosted_key_claimed;

template <class Claims>
void AppClaims(Claims& app_claims, uint32_t code, uint32_t serial) {
  if constexpr (requires { app_claims.Claim(0u, code, serial); }) {
    app_claims.Claim(0u, code, serial);
  } else {
    app_claims.Claim(0u, code);
  }
}

std::vector<uint32_t> page_serials;

enum class KeyEventKind { kKey };
struct WaylandKeyboard {
  struct Delegate {
    void OnKeyboardFocusChanged(WaylandWindow*, bool) {}
    void OnKeyboardModifiersChanged(int) {}
  };
  struct Repeat {
    void StopKeyRepeat() {}
  };
  static void OnEnter(void* data, wl_keyboard*, uint32_t serial,
                      wl_surface* surface, void* keys);
  static void OnLeave(void* data, wl_keyboard*, uint32_t serial,
                      wl_surface* surface);
  static void OnKey(void* data, wl_keyboard*, uint32_t serial, uint32_t time,
                    uint32_t key, uint32_t state);
  static void OnModifiers(void*, wl_keyboard*, uint32_t, uint32_t, uint32_t,
                          uint32_t, uint32_t) {}
  void ProcessKey(uint32_t serial, uint32_t, uint32_t key, uint32_t state, KeyEventKind) {
    if (state == WL_KEYBOARD_KEY_STATE_PRESSED) {
      connection_->serial_tracker().UpdateSerial(wl::SerialType::kKeyPress, serial);
    }
    if (!connection_->keyboard_focus) {
      return;
    }
    if (state == WL_KEYBOARD_KEY_STATE_PRESSED) {
      page_text += keymap[key];
      page_serials.push_back(serial);
      page_down.insert(key);
    } else {
      assert(page_down.erase(key) == 1);
    }
  }

  WaylandConnection* connection_ = nullptr;
  Delegate* delegate_ = nullptr;
  Repeat auto_repeat_handler_;
  std::map<uint32_t, char> keymap;
  std::set<uint32_t> page_down;
  std::string page_text;
};
''' + helpers + focus + r'''
void WaylandKeyboard::OnEnter(void* data, wl_keyboard*, uint32_t serial,
                              wl_surface* surface, void*) {
''' + on_enter + r'''
void WaylandKeyboard::OnLeave(void* data, wl_keyboard*, uint32_t serial,
                              wl_surface* surface) {
''' + on_leave + r'''
void WaylandKeyboard::OnKey(void* data, wl_keyboard*, uint32_t serial,
                            uint32_t time, uint32_t key, uint32_t state) {
  auto* self = static_cast<WaylandKeyboard*>(data);
''' + on_key + main


class WaylandHostTests(unittest.TestCase):
    def test_the_page_compositor_never_draws_the_empty_hidden_widget_during_a_switch(self):
        source = (LINUX / 'ac_linux_app_host.cc').read_text()
        hide = source[source.index('  void HidePage('):source.index('  bool PlacePage(')]
        show = source[source.index('  base::DictValue ShowTab('):source.index('  base::DictValue CloseTab(')]
        self.assertIn('''    if (content::WebContents* shown = FindTab(hosted.shown)) {
      if (hosted.app_owned_placement && !reparent_to_root) {
        if (auto* window = PageWindowHost(browser)) {
          window->SetPagePaused(true);
        }
      }
      NoteShownTabLeft(browser, shown);
''', hide)
        self.assertNotIn('IsRunningOn', hide[:hide.index('window->SetPagePaused(true);')])
        self.assertIn('''    contents->UpdateWebContentsVisibility(content::Visibility::VISIBLE);
    if (auto* window = PageWindowHost(browser)) {
      window->SetPagePaused(false);
    }
''', show)

    def test_claimed_keys_page_notices_and_placements(self):
        output = compile_and_run(self, 'wayland-keys', [ROOT / 'tests/wayland_keys_test.cc'])
        self.assertEqual(output, 'ok\n')

    def test_a_claimed_key_is_used_up_by_its_own_press_and_never_swallows_a_later_page_key(self):
        harness = claimed_key_harness(PATCH.read_text(), r'''
struct Desktop {
  Desktop() {
    claims.Clear();
    keyboard.connection_ = &connection;
    keyboard.delegate_ = &delegate;
  }
  ~Desktop() { ArdiaForgetKeyboard(&keyboard); }

  void FocusPage() { connection.keyboard_focus = &page; }

  uint32_t Engine(uint32_t key, uint32_t state) {
    WaylandKeyboard::OnKey(&keyboard, nullptr, ++serial, 0, key, state);
    return serial;
  }

  void AfterAppDispatch() {
    if (auto replay = std::exchange(held_replay, nullptr)) {
      replay();
    }
  }

  void VirtualKeyboard(const std::string& keys, bool app_takes, bool one_batch = false) {
    std::map<char, uint32_t> codes;
    for (char letter : keys) {
      codes.emplace(letter, static_cast<uint32_t>(codes.size() + 1));
      const uint32_t code = codes[letter];
      keyboard.keymap[code] = letter;
      const uint32_t press = Engine(code, WL_KEYBOARD_KEY_STATE_PRESSED);
      if (app_takes) {
        AppClaims(claims, code, press);
      }
      if (!one_batch) {
        AfterAppDispatch();
      }
      Engine(code, WL_KEYBOARD_KEY_STATE_RELEASED);
      if (!one_batch) {
        AfterAppDispatch();
      }
    }
    AfterAppDispatch();
  }

  void Report(const char* what) {
    assert(keyboard.page_down.empty());
    std::printf("%s:%s\n", what, keyboard.page_text.c_str());
  }

  WaylandConnection connection;
  WaylandKeyboard::Delegate delegate;
  WaylandKeyboard keyboard;
  WaylandHostedWindow page;
  uint32_t serial = 0;
};

int main() {
  {
    Desktop desktop;
    desktop.VirtualKeyboard("hello", true);
    desktop.FocusPage();
    desktop.VirtualKeyboard("world", false);
    desktop.Report("after typing in the command bar");
  }
  {
    Desktop desktop;
    desktop.FocusPage();
    desktop.VirtualKeyboard("l", true);
    desktop.VirtualKeyboard("ok", false);
    desktop.Report("after a shortcut taken from the page");
  }
  {
    Desktop desktop;
    desktop.FocusPage();
    desktop.VirtualKeyboard("Fab", true, true);
    desktop.Report("keys taken as the keyboard leaves the page");
  }
  {
    Desktop desktop;
    desktop.Engine(1, WL_KEYBOARD_KEY_STATE_PRESSED);
    desktop.Engine(1, WL_KEYBOARD_KEY_STATE_RELEASED);
    ArdiaForgetKeyboard(&desktop.keyboard);
    AppClaims(claims, 1, 1);
    desktop.AfterAppDispatch();
    desktop.FocusPage();
    desktop.VirtualKeyboard("next", false);
    desktop.Report("after the keyboard went away before the app took its key");
  }
  {
    shares_display = false;
    Desktop desktop;
    WaylandWindow own_window;
    desktop.Engine(1, WL_KEYBOARD_KEY_STATE_PRESSED);
    desktop.Engine(1, WL_KEYBOARD_KEY_STATE_RELEASED);
    desktop.connection.keyboard_focus = &own_window;
    desktop.keyboard.keymap[1] = 'k';
    desktop.Engine(1, WL_KEYBOARD_KEY_STATE_PRESSED);
    desktop.Engine(1, WL_KEYBOARD_KEY_STATE_RELEASED);
    desktop.Report("on an unshared display no key waits for the app");
  }
}
''')
        with tempfile.TemporaryDirectory() as tmp:
            source = pathlib.Path(tmp) / 'wayland_claimed_key_test.cc'
            source.write_text(harness)
            output = compile_and_run(self, 'wayland-claimed-key', [source, '-Wno-missing-field-initializers'])
        self.assertEqual(output.splitlines(), [
            'after typing in the command bar:world',
            'after a shortcut taken from the page:ok',
            'keys taken as the keyboard leaves the page:',
            'after the keyboard went away before the app took its key:next',
            'on an unshared display no key waits for the app:k',
        ])

    def test_chromium_has_a_key_press_serial_before_the_app_acts_on_the_key(self):
        harness = claimed_key_harness(PATCH.read_text(), r'''
int main() {
  claims.Clear();
  WaylandConnection connection;
  WaylandKeyboard::Delegate delegate;
  WaylandKeyboard keyboard;
  keyboard.connection_ = &connection;
  keyboard.delegate_ = &delegate;
  WaylandKeyboard::OnKey(&keyboard, nullptr, 7, 0, 1, WL_KEYBOARD_KEY_STATE_PRESSED);
  std::printf("before the app:%u\n", connection.tracker.key_press);
  AppClaims(claims, 1, 7);
  if (auto replay = std::exchange(held_replay, nullptr)) {
    replay();
  }
  WaylandKeyboard::OnKey(&keyboard, nullptr, 8, 0, 1, WL_KEYBOARD_KEY_STATE_RELEASED);
  if (auto replay = std::exchange(held_replay, nullptr)) {
    replay();
  }
  std::printf("after its release:%u\n", connection.tracker.key_press);
}
''')
        with tempfile.TemporaryDirectory() as tmp:
            source = pathlib.Path(tmp) / 'wayland_key_serial_test.cc'
            source.write_text(harness)
            output = compile_and_run(self, 'wayland-key-serial', [source, '-Wno-missing-field-initializers'])
        self.assertEqual(output.splitlines(), ['before the app:7', 'after its release:7'])

    def test_a_claim_is_never_spent_by_another_press_of_the_same_key(self):
        harness = claimed_key_harness(PATCH.read_text(), r'''
struct Page {
  Page() {
    claims.Clear();
    page_serials.clear();
    page.connection_ = &connection;
    connection.keyboard_focus = &page;
    keyboard.connection_ = &connection;
    keyboard.delegate_ = &delegate;
    keyboard.keymap[1] = 'l';
  }
  ~Page() { ArdiaForgetKeyboard(&keyboard); }

  void Tap(uint32_t press, uint32_t release) {
    WaylandKeyboard::OnKey(&keyboard, nullptr, press, 0, 1, WL_KEYBOARD_KEY_STATE_PRESSED);
    WaylandKeyboard::OnKey(&keyboard, nullptr, release, 0, 1, WL_KEYBOARD_KEY_STATE_RELEASED);
  }

  void AfterAppDispatch() {
    if (auto replay = std::exchange(held_replay, nullptr)) {
      replay();
    }
  }

  void Expect(uint32_t own_press, const char* what) {
    assert(keyboard.page_down.empty());
    if (page_serials == std::vector<uint32_t>{own_press}) {
      return;
    }
    std::printf("the page lost its own key and got the one Ardia took, when %s\n", what);
    std::exit(1);
  }

  WaylandConnection connection;
  WaylandKeyboard::Delegate delegate;
  WaylandKeyboard keyboard;
  WaylandHostedWindow page;
};

int main() {
  {
    Page page;
    page.Tap(10, 11);
    page.Tap(12, 13);
    AppClaims(claims, 1, 12);
    page.AfterAppDispatch();
    page.Expect(10, "both keyboards get the same serial");
  }
  {
    Page page;
    page.Tap(20, 22);
    page.Tap(24, 26);
    AppClaims(claims, 1, 25);
    page.AfterAppDispatch();
    page.Expect(20, "the engine's keyboard gets its serial first");
  }
  {
    Page page;
    page.Tap(31, 33);
    page.Tap(35, 37);
    AppClaims(claims, 1, 34);
    page.AfterAppDispatch();
    page.Expect(31, "the app's keyboard gets its serial first");
  }
  {
    Page page;
    page.Tap(40, 41);
    AppClaims(claims, 1, 42);
    page.AfterAppDispatch();
    page.Tap(42, 43);
    page.AfterAppDispatch();
    page.Expect(40, "the app reads a press before the engine does");
  }
  std::printf("ok\n");
}
''')
        with tempfile.TemporaryDirectory() as tmp:
            source = pathlib.Path(tmp) / 'wayland_claim_owner_test.cc'
            source.write_text(harness)
            output = compile_and_run(self, 'wayland-claim-owner', [source, '-Wno-missing-field-initializers'])
        self.assertEqual(output, 'ok\n')

    def test_every_order_of_keys_focus_moves_and_app_turns_leaves_no_claim_behind(self):
        harness = claimed_key_harness(PATCH.read_text(), r'''
enum Action { kAway, kPagesWindow, kPlainWindow, kKey, kShortcut, kGivePage, kTakePage, kDispatch, kKeyboardGone, kActions };
constexpr int kDepth = 7;
wl_surface pages_window;
wl_surface plain_window;
std::vector<int> trace;
bool one_key_code = false;
enum Serials { kSharedByBothKeyboards, kEngineFirst, kAppFirst };
Serials serials = kSharedByBothKeyboards;

void Fail(const char* what) {
  std::printf("%s after ", what);
  for (int action : trace) {
    std::printf("%c", "xabksptdg"[action]);
  }
  std::printf("\n");
  std::exit(1);
}

struct Press {
  uint32_t code;
  uint32_t engine_serial;
  uint32_t app_serial;
  bool expected_in_page;
  bool held;
  bool taken = false;
};

struct World {
  World() {
    claims.Clear();
    ArdiaHeldEvents().clear();
    ArdiaDroppedPresses().clear();
    held_replay = nullptr;
    g_keyboard_host = nullptr;
    g_keyboard_entered_surface = nullptr;
    page.connection_ = &connection;
    page.host_surface_ = &pages_window;
    connection.windows = {&page};
    NewKeyboard();
  }

  void NewKeyboard() {
    keyboard = std::make_unique<WaylandKeyboard>();
    keyboard->connection_ = &connection;
    keyboard->delegate_ = &delegate;
  }

  std::pair<uint32_t, uint32_t> Event() {
    const uint32_t first = next_serial;
    next_serial += serials == kSharedByBothKeyboards ? 1 : 2;
    switch (serials) {
      case kEngineFirst:
        return {first, first + 1};
      case kAppFirst:
        return {first + 1, first};
      default:
        return {first, first};
    }
  }

  static wl_surface* Surface(int window) {
    return window == kPagesWindow ? &pages_window : &plain_window;
  }

  bool Apply(int action) {
    switch (action) {
      case kAway:
      case kPagesWindow:
      case kPlainWindow:
        if (action == where) {
          return false;
        }
        if (where != kAway) {
          WaylandKeyboard::OnLeave(keyboard.get(), nullptr, 0, Surface(where));
        }
        if (action != kAway) {
          WaylandKeyboard::OnEnter(keyboard.get(), nullptr, 0, Surface(action), nullptr);
        }
        where = action;
        app.emplace_back(action, 0);
        return true;
      case kKey:
      case kShortcut: {
        if (where == kAway || (action == kShortcut && where != kPagesWindow)) {
          return false;
        }
        const uint32_t code = one_key_code ? 1 : static_cast<uint32_t>(presses.size() + 1);
        const bool for_page = where == kPagesWindow && page.wants_keyboard();
        keyboard->keymap[code] = 'k';
        const auto [engine_press, app_press] = Event();
        WaylandKeyboard::OnKey(keyboard.get(), nullptr, engine_press, 0, code, WL_KEYBOARD_KEY_STATE_PRESSED);
        WaylandKeyboard::OnKey(keyboard.get(), nullptr, Event().first, 0, code, WL_KEYBOARD_KEY_STATE_RELEASED);
        presses.push_back({code, engine_press, app_press, for_page, ArdiaHolds(keyboard.get())});
        app.emplace_back(action, presses.size() - 1);
        return true;
      }
      case kGivePage:
      case kTakePage:
        if (page_requested == (action == kGivePage)) {
          return false;
        }
        page_requested = action == kGivePage;
        app.emplace_back(action, 0);
        return true;
      case kDispatch:
        if (app.empty() && !held_replay) {
          return false;
        }
        Dispatch();
        return true;
      default:
        if (where == kAway) {
          return false;
        }
        ArdiaForgetKeyboard(keyboard.get());
        for (Press& press : presses) {
          press.expected_in_page &= !press.held;
        }
        NewKeyboard();
        where = kAway;
        app.emplace_back(kAway, 0);
        return true;
    }
  }

  void Dispatch() {
    bool moved = false;
    std::vector<bool> requests;
    for (const auto& [action, index] : app) {
      if (action == kKey || action == kShortcut) {
        if (app_window == kAway) {
          continue;
        }
        const bool pages = app_window == kPagesWindow;
        const bool taken = pages && app_page ? action == kShortcut || moved : pages || moved;
        if (taken) {
          AppClaims(claims, presses[index].code, presses[index].app_serial);
          presses[index].taken = true;
        }
      } else if (action == kGivePage || action == kTakePage) {
        app_page = action == kGivePage;
        moved = true;
        if (held_replay) {
          requests.push_back(app_page);
        } else {
          page.SetHostedKeyboardFocus(app_page);
        }
      } else {
        app_window = action;
      }
    }
    app.clear();
    if (auto replay = std::exchange(held_replay, nullptr)) {
      replay();
    }
    for (bool wanted : requests) {
      page.SetHostedKeyboardFocus(wanted);
    }
    for (Press& press : presses) {
      press.held = false;
    }
    if (claims.size() != 0) {
      Fail("a claimed key was left for a later press");
    }
  }

  void Check() {
    Dispatch();
    if (!keyboard->page_down.empty()) {
      Fail("a key stayed down in the page");
    }
    for (const Press& press : presses) {
      const bool got = std::count(page_serials.begin(), page_serials.end(), press.engine_serial) != 0;
      if (got != (press.expected_in_page && !press.taken)) {
        Fail(got ? "the page got a key that was not for it" : "the page lost a key");
      }
    }
  }

  WaylandConnection connection;
  WaylandKeyboard::Delegate delegate;
  WaylandHostedWindow page;
  std::unique_ptr<WaylandKeyboard> keyboard;
  std::vector<std::pair<int, size_t>> app;
  std::vector<Press> presses;
  int where = kAway;
  int app_window = kAway;
  bool app_page = false;
  bool page_requested = false;
  uint32_t next_serial = 0xFFFFFFF8u;
};

void Explore() {
  for (int action = 0; action < kActions; ++action) {
    page_serials.clear();
    World world;
    for (int earlier : trace) {
      world.Apply(earlier);
    }
    trace.push_back(action);
    if (world.Apply(action)) {
      if (trace.size() == kDepth) {
        world.Check();
      } else {
        Explore();
      }
    }
    trace.pop_back();
  }
}

int main() {
  Explore();
  one_key_code = true;
  for (Serials style : {kSharedByBothKeyboards, kEngineFirst, kAppFirst}) {
    serials = style;
    Explore();
  }
  std::printf("ok\n");
}
''')
        with tempfile.TemporaryDirectory() as tmp:
            source = pathlib.Path(tmp) / 'wayland_claimed_key_states_test.cc'
            source.write_text(harness)
            output = compile_and_run(self, 'wayland-claimed-key-states', [source, '-O1', '-Wno-missing-field-initializers'])
        self.assertEqual(output, 'ok\n')

    def test_the_engine_answers_every_call_the_app_makes_on_wayland(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        for verb in ('keyboard.claim', 'wayland.watchPages', 'wayland.dragTab', 'wayland.cancelTabDrag',
                     'page.place', 'page.attached', 'keyboard.native'):
            self.assertIn(f'verb == "{verb}"', host, verb)

    def test_the_engine_reads_every_value_the_app_sends_with_a_key_claim(self):
        app = method((REPO / 'crates/app-host/src/host_loop.rs').read_text(), 'fn claim_native_key(')
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        start = host.index('verb == "keyboard.claim"')
        engine = host[start:host.index('ClaimWaylandKey(', start)]
        sent = re.findall(r'"(\w+)":', app)
        self.assertTrue(sent)
        self.assertEqual(sorted(re.findall(r'FindDouble\("(\w+)"\)', engine)), sorted(sent))

    def test_stationary_pointer_checks_the_host_before_a_press_or_scroll(self):
        patch = PATCH.with_name('chromium-linux-wayland-tab-drag.patch').read_text()
        source = 'ui/ozone/platform/wayland/host/wayland_pointer.cc'
        code = '\n'.join(line[1:] for line in file_sections(patch)[source] if line[:1] in (' ', '+'))
        self.assertRegex(code, r'if \(type == EventType::kMousePressed\) \{\s*self->RefreshHostedPointer\(\);')
        self.assertRegex(code, r'self->RefreshHostedPointer\(\);\s*self->axis_source_received_ = true;')
        self.assertRegex(code, r'if \(!axis_source_received_\) \{\s*RefreshHostedPointer\(\);\s*\}\s*delegate_->OnPointerAxisEvent')
        device = added_lines(patch, 'ui/ozone/platform/wayland/host/wayland_data_device.cc')
        self.assertIn('pointer->RoutedPress(origin_window, serial)', device)
        self.assertIn('origin = pointer->entered_surface();', device)
        self.assertRegex(code, r'self->RefreshHostedPointer\(\);\s*self->press_serial_ = serial;')
        self.assertEqual(code.count('self->press_serial_.reset();'), 2)
        method = '\n'.join(patched_function(patch, source, signature) for signature in (
            'bool WaylandPointer::HasPressedButton()',
            'bool WaylandPointer::RoutedPress(',
            'void WaylandPointer::RefreshHostedPointer()',
        ))
        with tempfile.TemporaryDirectory() as directory:
            pathlib.Path(directory, 'pointer_target.inc').write_text(method)
            output = compile_and_run(self, 'wayland-pointer', [ROOT / 'tests/fixtures/wayland_pointer_target.cc'],
                                     extra_includes=[directory])
        self.assertEqual(output, 'ok\n')

    def test_internal_tab_drags_use_the_shared_device_and_keep_selection_separate(self):
        patch = PATCH.with_name('chromium-linux-wayland-tab-drag.patch').read_text()
        host = 'ui/ozone/platform/wayland/host/'
        device = added_lines(patch, host + 'wayland_data_device.cc')
        self.assertIn('data_device_manager()->GetDevice()', added_lines(patch, host + 'wayland_hosted_window.cc'))
        self.assertIn('wl_data_device_start_drag(data_device_.get()', device)
        self.assertNotIn('get_data_device(', patch)
        self.assertNotIn('set_selection', device)
        self.assertIn('source->Offer({TabDrag::kMime})', device)
        self.assertIn('std::ranges::contains(self->new_offer_->mime_types(), TabDrag::kMime)', device)
        self.assertIn('drag->offer->Receive(TabDrag::kMime)', device)
        self.assertIn('drag->offer->FinishOffer()', device)

    def test_only_unhandled_drags_can_become_desktop_drops(self):
        patch = PATCH.with_name('chromium-linux-wayland-tab-drag.patch').read_text()
        device = added_lines(patch, 'ui/ozone/platform/wayland/host/wayland_data_device.cc')
        self.assertIn('OnDataSourceDropPerformed', device)
        self.assertIn('drop_performed = true;', device)
        self.assertIn('drag->received_drop = true;', device)
        self.assertRegex(device, r'if \(completed && received_drop\) \{\s*std::move\(done\).Run\(surface,')
        self.assertRegex(device, r'if \(!completed && !drop_performed && !offer\) \{\s*std::move\(done\).Run\(0, 0, 0\)')

    def test_background_history_uses_the_shown_pages_viewport_before_navigation(self):
        app = (LINUX / 'ac_linux_app_host.cc').read_text()
        create = inline_body(app, 'Browser* NewHistoryPage(')
        self.assertIn('IsRunningOnWayland()', create)
        self.assertRegex(create, r'ShownBrowserIn\(\s*hosted_, extension_view_browsers_, parent, profile\)')
        self.assertIn('InheritWaylandViewport(browser, shown, parent)', create)
        wayland = (LINUX / 'ac_linux_wayland_host.cc').read_text()
        self.assertRegex(wayland, r'if \(WaylandPageAttachedTo\(shown, parent\)\) \{\s*'
                                  r'ui::ArdiaWaylandHostedInheritViewport\(WidgetOf\(browser\), WidgetOf\(shown\)\)')
        ops = (DESKTOP / 'ac_desktop_window_ops.cc').read_text()
        restore = ops[ops.index('base::Value HandleRestoreTab('):]
        for start in ('chrome::AddRestoredTab(', 'GetController().Restore('):
            self.assertLess(restore.index('hooks.create_browser.Run('), restore.index(start))
        method = patched_function(PATCH.read_text(), 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc',
                                  'void WaylandHostedWindow::InheritViewport(')
        scale = surface_method(PATCH.read_text(), '  float InheritPreferredScale(')
        with tempfile.TemporaryDirectory() as directory:
            pathlib.Path(directory, 'inherit_scale.inc').write_text(scale)
            pathlib.Path(directory, 'inherit_viewport.inc').write_text(method)
            output = compile_and_run(self, 'restore-viewport', [ROOT / 'tests/fixtures/restore_viewport.cc'],
                                     extra_includes=[directory])
        self.assertEqual(output, 'ok\n')

    def test_a_visible_page_redraws_when_its_wayland_host_changes(self):
        text = PATCH.read_text()
        host = 'ui/ozone/platform/wayland/host/'
        with tempfile.TemporaryDirectory() as directory:
            for name, method in [('attach', 'AttachToHost'), ('detach', 'DetachFromHost')]:
                body = patched_function(text, host + 'wayland_hosted_window.cc', f'void WaylandHostedWindow::{method}(')
                pathlib.Path(directory, f'{name}.inc').write_text(body)
            reparent = patched_function(text, host + 'wayland_frame_manager.cc',
                                        'void WaylandFrameManager::OnSubsurfaceReparented(')
            pathlib.Path(directory, 'reparent.inc').write_text(reparent)
            output = compile_and_run(self, 'wayland-page-reattach', [ROOT / 'tests/fixtures/wayland_page_reattach.cc'],
                                     extra_includes=[directory])
        self.assertEqual(output, 'ok\n')

    def test_a_page_is_shown_inactive_only_after_it_is_attached_and_sized(self):
        source = (LINUX / 'ac_linux_wayland_host.cc').read_text()
        body = source[source.index('bool ShowWaylandPageInParent('):]
        body = body[:body.index('\n}\n')]
        attach = body.index('ArdiaWaylandHostedAttach(')
        bounds = body.index('SetBoundsInPixels(')
        show = body.index('ShowInactiveIfHidden(browser)')
        self.assertLess(attach, bounds)
        self.assertLess(bounds, show)
        helper = source[source.index('bool ShowInactiveIfHidden('):]
        helper = helper[:helper.index('\n}\n')]
        self.assertIn('window->ShowInactive();', helper)
        self.assertIn('return window->IsVisible();', helper)

    def test_the_shared_display_is_advertised_only_with_threaded_polling(self):
        platform = added_lines(PATCH.read_text(), 'ui/ozone/platform/wayland/ozone_platform_wayland.cc')
        calls = re.findall(r'SetArdiaWaylandConnection\((.*?)\);', platform, re.S)
        self.assertEqual(len(calls), 1, calls)
        registered = ' '.join(calls[0].split())
        self.assertEqual(registered, 'shares_display ? connection_.get() : nullptr')
        self.assertRegex(platform, r'if \(shares_display\) \{\s*use_threaded_polling = true;')

    def test_a_shared_display_is_read_before_chromium_has_a_window(self):
        platform = added_lines(PATCH.read_text(), 'ui/ozone/platform/wayland/ozone_platform_wayland.cc')
        shared = platform.index('SetArdiaWaylandConnection(')
        started = platform.index('connection_->event_source()->StartProcessingEvents();')
        self.assertLess(shared, started)
        self.assertRegex(
            platform[shared:],
            r'if \(shares_display\) \{\s*connection_->event_source\(\)->StartProcessingEvents\(\);\s*\}',
        )

    def test_a_fatal_display_error_stops_polling_and_requests_shutdown_once(self):
        text = PATCH.read_text()
        watcher = 'ui/events/platform/wayland/wayland_event_watcher.cc'
        method = patched_function(text, watcher, 'void WaylandEventWatcher::WlDisplayCheckForErrors()')
        with tempfile.TemporaryDirectory() as directory:
            pathlib.Path(directory, 'display_error.inc').write_text(method)
            output = compile_and_run(self, 'wayland-display-error', [ROOT / 'tests/fixtures/wayland_display_error.cc'],
                                     extra_includes=[directory])
        self.assertEqual(output, 'ok\n')

    def test_the_polling_thread_never_waits_on_a_ui_thread_that_is_stopping_it(self):
        watcher = added_lines(PATCH.read_text(), 'ui/events/platform/wayland/wayland_event_watcher.cc')
        self.assertIn('base::WaitableEvent& ui_thread_stopping() { return ui_thread_stopping_; }', watcher)
        wait = watcher[watcher.index('base::MakeRefCounted<base::RefCountedData<base::WaitableEvent>>()'):]
        wait = wait[:wait.index('base::WaitableEvent::WaitMany(waits);')]
        self.assertIn('&UiThreadStopping(thread_.get())', wait)
        self.assertIn('weak_this_, dispatched));', wait)
        self.assertNotIn('event.Wait();', watcher)
        stop = watcher[watcher.index('base::WaitableEvent& ui_thread_stopping = UiThreadStopping(thread_.get());'):]
        signal = stop.index('ui_thread_stopping.Signal();')
        posted = stop.index('watcher->StopProcessingEventsInternal();')
        waited = stop.index('stopped.Wait();')
        reset = stop.index('ui_thread_stopping.Reset();')
        self.assertLess(signal, posted)
        self.assertLess(posted, waited)
        self.assertLess(waited, reset)

    def test_the_ui_thread_stops_a_running_polling_thread_without_reading_its_watching_flag(self):
        stop = patched_function(PATCH.read_text(), 'ui/events/platform/wayland/wayland_event_watcher.cc',
                                'void WaylandEventWatcher::StopProcessingEvents() {')
        threaded = stop[stop.index('  if (!thread_) {'):]
        before_polling_check = threaded[:threaded.index('if (polling_task_runner->BelongsToCurrentThread()) {')]
        self.assertNotIn('watching_', before_polling_check)
        ui_side = threaded[threaded.index('if (!thread_->IsRunning()) {'):threaded.index('[](WaylandEventWatcher* watcher,')]
        self.assertNotIn('watching_', ui_side)
        self.assertIn('ui_thread_stopping.Signal();', ui_side)
        polling_side = threaded[threaded.index('[](WaylandEventWatcher* watcher,'):]
        self.assertLess(polling_side.index('if (watcher->watching_) {'), polling_side.index('stopped->Signal();'))
        self.assertLess(polling_side.index('stopped->Signal();'), polling_side.index('stopped.Wait();'))

    def test_a_popup_with_no_hosted_parent_fails_instead_of_crashing(self):
        popup = added_lines(PATCH.read_text(), 'ui/ozone/platform/wayland/host/xdg_popup.cc')
        self.assertIn('return false;', popup)
        self.assertIn('host_xdg_surface()', popup)


    def test_a_refused_popup_closes_through_its_widget_so_the_browser_keeps_running(self):
        popup = '\n'.join(line for line in file_sections(PATCH.read_text())[
            'ui/ozone/platform/wayland/host/wayland_popup.cc'] if not line.startswith('@@'))
        self.assertIn('   if (!CreateShellPopup() && weak_this) {\n-    Close();\n+    OnCloseRequest();\n     return;', popup)
        for patch in PATCH.parent.glob('*.patch'):
            for path, lines in file_sections(patch.read_text()).items():
                if path.startswith('ui/ozone/platform/wayland/host/'):
                    added = '\n'.join(line[1:] for line in lines if line.startswith('+'))
                    self.assertNotRegex(added, r'(?<![.\w>:])Close\s*\(\s*\)\s*;', f'{patch.name}: {path}')

    def test_the_shared_libwayland_links_one_exported_copy_of_its_sources(self):
        gn = added_lines(PATCH.read_text(), 'third_party/wayland/BUILD.gn')
        shared = gn[gn.index('shared_library("wayland_client_shared")'):]
        shared = shared[:shared.index('\n    }\n')]
        deps = shared[shared.index('deps = ['):]
        deps = deps[:deps.index(']')]
        for linked in (':wayland_client_protocol"', ':wayland_util"', ':wayland_private"', ':wayland_protocol_c"'):
            self.assertNotIn(linked, deps, linked)
        for source in ('src/src/wayland-util.c', 'src/src/connection.c', 'src/src/wayland-client.c'):
            self.assertIn(source, shared, source)
        self.assertIn(':wayland_client_protocol_shared_header', deps)

    def test_the_hosted_window_header_includes_only_headers_that_exist(self):
        header = added_lines(PATCH.read_text(), 'ui/ozone/platform/wayland/host/wayland_hosted_window.h')
        self.assertNotIn('ui/gfx/native_widget_types.h', header)
        self.assertIn('ui/gfx/native_ui_types.h', header)


    def test_drags_over_a_page_cut_at_its_left_or_top_land_where_the_page_draws(self):
        text = PATCH.read_text()
        cc = 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc'
        header = added_lines(text, 'ui/ozone/platform/wayland/host/wayland_hosted_window.h')
        self.assertIn('void OnDragEnter(const gfx::PointF& point, int operations) override;', header)
        self.assertIn('int OnDragMotion(const gfx::PointF& point, int operations) override;', header)
        enter = patched_function(text, cc, 'void WaylandHostedWindow::OnDragEnter(')
        self.assertIn('WaylandWindow::OnDragEnter(PointInPage(point), operations);', enter)
        motion = patched_function(text, cc, 'int WaylandHostedWindow::OnDragMotion(')
        self.assertIn('return WaylandWindow::OnDragMotion(PointInPage(point), operations);', motion)
        shift = patched_function(text, cc, 'gfx::PointF WaylandHostedWindow::PointInPage(')
        self.assertIn('gfx::Vector2dF(applied_clip_dip_.x(), applied_clip_dip_.y())', shift)
        self.assertIn('applied_state().ui_scale', shift)
        pointer = patched_function(text, cc, 'uint32_t WaylandHostedWindow::DispatchEvent(')
        self.assertIn('located->set_location_f(PointInPage(located->location_f()));', pointer)
        committed = patched_function(text, cc, 'void WaylandHostedWindow::ClipRootSurface(')
        self.assertIn('applied_clip_dip_ = clip;', committed)

    def test_placed_pages_and_extension_views_are_sized_in_logical_units_before_the_surface_knows_its_scale(self):
        source = (LINUX / 'ac_linux_wayland_host.cc').read_text()
        for signature in ('bool PlaceWaylandPage(', 'bool PlaceWaylandNative('):
            body = source[source.index(signature):]
            body = body[:body.index('\n}\n')]
            self.assertIn('ui::ArdiaWaylandHostedSetGeometry(widget, frame.size(), clip_in_frame,', body, signature)
            self.assertNotIn('SetBoundsInPixels(', body, signature)
            self.assertNotIn('scale', body, signature)
        geometry = patched_function(PATCH.read_text(), 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc',
                                    'void ArdiaWaylandHostedSetGeometry(')
        self.assertIn('hosted->SetBoundsInDIP(', geometry)
        self.assertIn('1.f / hosted->applied_state().ui_scale', geometry)
        self.assertNotIn('window_scale', geometry)

    def test_a_hosted_page_never_attaches_a_buffer_that_lost_its_acquire_fence(self):
        path = 'ui/ozone/platform/wayland/host/wayland_surface.cc'
        text = PATCH.read_text()
        lines = file_sections(text)[path]
        surface = '\n'.join(line[1:] for line in lines if line[:1] in (' ', '+'))
        start = 'case WaylandBufferHandle::SyncMethod::kSyncobj:'
        self.assertIn(start, surface)
        branch = surface.split(start, 1)[1].split('break;', 1)[0].lstrip().removeprefix('{')
        cc = 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc'
        record = patched_function(text, cc, 'void WaylandHostedWindow::RecordSyncResult(')
        fallback = patched_function(text, cc, 'void WaylandHostedWindow::FallBackIfStillFailing(')
        harness = r'''
#include <cassert>
#include <cstdio>
#include <functional>
#include <optional>
#include <vector>
namespace gfx {
struct GpuFenceHandle {
  bool present = false;
  bool is_null() const { return !present; }
};
}
int fallbacks = 0;
void (*g_ardia_wayland_sync_failed)() = [] { ++fallbacks; };
std::function<void()> posted;
constexpr int FROM_HERE = 0;
namespace base {
struct SequencedTaskRunner {
  static SequencedTaskRunner* GetCurrentDefault() {
    static SequencedTaskRunner runner;
    return &runner;
  }
  void PostTask(int, std::function<void()> task) {
    assert(!posted);
    posted = task;
  }
};
template<class T> auto BindOnce(void (T::*method)(), T* target) {
  return [=] { (target->*method)(); };
}
}
struct Surface;
struct WaylandHostedWindow {
  Surface* root;
  bool hosted;
  Surface* root_surface() { return root; }
  WaylandHostedWindow* AsWaylandHostedWindow() { return hosted ? this : nullptr; }
  WaylandHostedWindow* AsHostedWeakPtr() { return this; }
  static constexpr unsigned kSyncFailureLimit = 3;
  unsigned sync_failures_ = 0;
  void RecordSyncResult(bool);
  void FallBackIfStillFailing();
};
''' + record + '\n' + fallback + r'''
struct Surface {
  WaylandHostedWindow* root_window_ = nullptr;
  bool surface_sync_ = false;
  struct {
    gfx::GpuFenceHandle acquire_fence;
    std::vector<int> damage_px;
    int buffer_id = 0;
  } pending_state_;
  int attached = 0;
  void AttachBuffer(std::nullptr_t) { pending_state_.buffer_id = 0; }
  std::optional<bool> Apply(int id, bool fence, std::optional<bool> result) {
    pending_state_.buffer_id = id;
    pending_state_.damage_px.push_back(id);
    if (fence) pending_state_.acquire_fence.present = true;
    auto SetExplicitSync = [&] { return result; };
''' + branch + r'''
    attached = pending_state_.buffer_id;
    pending_state_ = {};
    return true;
  }
};
int main() {
  Surface page;
  WaylandHostedWindow window{&page, true};
  page.root_window_ = &window;
  assert(!page.Apply(1, true, false).has_value());
  assert(page.attached == 0);
  assert(page.pending_state_.buffer_id == 0);
  assert(page.pending_state_.acquire_fence.is_null());
  assert(page.pending_state_.damage_px.empty());
  assert(page.Apply(2, false, false).value());
  assert(page.Apply(3, true, true).value());
  page.surface_sync_ = true;
  assert(!page.Apply(4, true, std::nullopt).has_value());
  assert(page.pending_state_.acquire_fence.is_null());
  assert(!page.Apply(5, false, false).has_value());
  assert(page.attached == 3);
  assert(page.Apply(6, true, true).value());
  assert(page.attached == 6);
  assert(!posted);
  for (int id = 7; id <= 9; ++id) assert(!page.Apply(id, true, false));
  assert(posted && fallbacks == 0);
  assert(page.Apply(10, true, true).value());
  posted();
  posted = {};
  assert(fallbacks == 0);
  for (int id = 11; id <= 15; ++id) assert(!page.Apply(id, true, false));
  assert(posted && fallbacks == 0 && page.attached == 10);
  posted();
  assert(fallbacks == 1);
  Surface child;
  child.root_window_ = &window;
  assert(child.Apply(16, true, false).value());
  window.hosted = false;
  assert(page.Apply(17, true, false).value());
  std::puts("ok");
}
'''
        with tempfile.TemporaryDirectory() as tmp:
            source = pathlib.Path(tmp) / 'wayland_fence_test.cc'
            source.write_text(harness)
            self.assertEqual(compile_and_run(self, 'wayland-fence', [source]), 'ok\n')

    def test_a_buffer_that_misses_a_held_resize_keeps_the_crop_it_was_drawn_for(self):
        text = PATCH.read_text()
        clip = patched_function(text, 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc', 'void WaylandHostedWindow::ClipRootSurface(')
        self.assertIn('const bool matches_held = held && buffer_size_px == expected_commit_size_px_;', clip)
        self.assertIn('if (held && !matches_held) {\n      clip = applied_clip_dip_;', clip)
        self.assertIn('visible.Intersect(clip);', clip)
        self.assertNotIn('Intersect(clip_dip_', clip)

    def test_a_page_never_shows_more_than_the_size_its_window_has_now(self):
        text = PATCH.read_text()
        cc = 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc'
        functions = '\n'.join(patched_function(text, cc, signature) for signature in (
            'void WaylandHostedWindow::ShowAtSizeNow(', 'void WaylandHostedWindow::CropShownBuffer(',
            'void WaylandHostedWindow::ExpectCommit(', 'void WaylandHostedWindow::NoteCommitted(',
            'void WaylandHostedWindow::ClipRootSurface(', 'bool CutToWholeUnits('))
        surface = added_lines(text, 'ui/ozone/platform/wayland/host/wayland_surface.cc')
        request = surface[surface.index('  if (!crop.IsEmpty() &&'):]
        request = request[:request.index('\n  }\n') + 4]
        destination = surface[surface.index('          dst_to_set[0] > 0.f'):]
        destination = destination[:destination.index(');')]
        reapply = surface_method(text, '  void ReapplyCrop(')
        fixture = (ROOT / 'tests/fixtures/hosted_page_crop.cc').read_text()
        source = fixture.replace('PATCHED_REAPPLY_CROP', reapply).replace('PATCHED_FUNCTIONS', functions).replace('PATCHED_REQUEST', request).replace('PATCHED_DESTINATION', destination)
        self.assertNotIn('PATCHED_', source)
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / 'hosted_page_crop.cc'
            path.write_text(source)
            self.assertEqual(compile_and_run(self, 'hosted-page-crop', [path]), 'ok\n')

    def test_chrome_links_one_wayland_util_through_the_shared_library(self):
        gn = added_lines(PATCH.read_text(), 'third_party/wayland/BUILD.gn')
        group = gn[gn.index('group("wayland_util")'):]
        group = group[:group.index('\n  }\n')]
        self.assertIn('current_toolchain == default_toolchain', group)
        self.assertIn('":wayland_client_shared"', group)
        self.assertIn('":wayland_util_static"', group)
        self.assertIn(':wayland_util_static', gn[gn.index('deps = [ "//third_party/expat" ]'):])

    def test_a_resized_page_waits_for_its_content_before_every_new_size(self):
        source = (LINUX / 'ac_linux_wayland_host.cc').read_text()
        helper = source[source.index('void ResizeWithPageContent('):]
        helper = helper[:helper.index('\n}\n')]
        self.assertIn('view->SetShouldUseDefaultDeadlineOnResize(true);', helper)
        place = source[source.index('bool PlaceWaylandPage('):]
        place = place[:place.index('\n}\n')]
        self.assertEqual(place.count('ArdiaWaylandHostedSetGeometry('), 1)
        self.assertLess(place.index('ResizeWithPageContent(browser);'), place.index('ArdiaWaylandHostedSetGeometry('))

    def test_a_page_has_the_size_of_the_window_that_shows_it_before_it_is_attached_there(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        source = (LINUX / 'ac_linux_wayland_host.cc').read_text()
        place = source[source.index('bool PlaceWaylandPage('):]
        native = inline_body(host, 'base::DictValue PlaceNativePage(').split('HostedBrowser& hosted = found->second;')[1]
        fixture = (ROOT / 'tests/fixtures/moved_page_size.cc').read_text()
        for name, body in (('PLACE_WAYLAND_PAGE', place[:place.index('\n}\n') + 2]),
                           ('APPLY_PLACEMENT', inline_body(host, 'bool ApplyPlacement(') + '\n}'),
                           ('PLACE_NATIVE_PAGE', native + '\n}')):
            self.assertEqual(fixture.count(name), 1)
            fixture = fixture.replace(name, body)
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / 'moved_page_size.cc'
            path.write_text(fixture)
            self.assertRegex(compile_and_run(self, 'moved-page-size', [path]), r'^ok \d{4,}\n$')

    def test_a_page_takes_the_round_corners_the_app_asks_for_and_the_host_says_it_can(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        place = inline_body(host, 'bool ApplyPlacement(')
        self.assertLess(place.index('PlaceWaylandPage('), place.index('RoundWaylandPage('))
        self.assertIn('hosted.corners = PageCornersArg(args, *placement);', host)
        corners = inline_body(host, 'static gfx::RoundedCornersF PageCornersArg(')
        self.assertIn('args.FindList("radii")', corners)
        self.assertIn('radii[i] = (*list)[i].GetIfDouble().value_or(0)', corners)
        self.assertIn('ValidPageCorners(radii, placement)', corners)
        self.assertRegex(corners, r'RoundedCornersF\(corners.upper_left, corners.upper_right,\s*corners.lower_right, corners.lower_left\)')
        view = inline_body(host, 'base::DictValue PlaceExtensionView(')
        self.assertRegex(view, r'SetCornerRadii\(gfx::ScaleRoundedCorners\(\s*corners, 1\.f / linux_app::WaylandUiScale\(native\)\)\);')
        self.assertIn('hosted->applied_state().ui_scale', patched_function(
            PATCH.read_text(), 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc', 'float ArdiaWaylandHostedUiScale('))
        source = (LINUX / 'ac_linux_wayland_host.cc').read_text()
        start = source.index('void RoundWaylandPage(')
        with tempfile.TemporaryDirectory() as directory:
            pathlib.Path(directory, 'round_page.inc').write_text(source[start:source.index('\n}\n', start) + 3])
            self.assertEqual(compile_and_run(self, 'round-page', [ROOT / 'tests/round_page_scale_test.cc'],
                                             extra_includes=[directory]), 'ok\n')
        info = inline_body(host, 'base::DictValue HostInfo() const')
        self.assertRegex(info, r'if \(IsRunningOnWayland\(\)\) \{\s*capabilities\.Append\(linux_app::kRoundPageCornersCapability\);')
        loop = (REPO / 'crates/app-host/src/host_loop.rs').read_text()
        keys = (LINUX / 'ac_linux_wayland_keys.h').read_text()
        name = re.search(r'kRoundPageCornersCapability\[\] =\s*"([^"]+)"', keys).group(1)
        self.assertIn(f'const ROUNDS_PAGES: &str = "{name}";', loop)

    def test_page_popups_anchor_on_the_placed_frame_not_its_visible_part(self):
        source = (LINUX / 'ac_linux_wayland_host.cc').read_text()
        place = source[source.index('bool PlaceWaylandPage('):]
        place = place[:place.index('\n}\n')]
        self.assertIn('host->toplevel, frame.x(), frame.y())', place)
        self.assertIn('ui::ArdiaWaylandHostedHostSurface(widget) == host->surface &&', place)
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        apply = host[host.index('bool ApplyPlacement('):]
        apply = apply[:apply.index('\n  }\n')]
        self.assertIn('PopupAnchorOffset(placement)', apply)
        show = host[host.index('base::DictValue ShowTab('):]
        show = show[:show.index('\n  }\n')]
        self.assertLess(show.index('PlacePage('), show.index('ApplyPlacement(browser, hosted, parent)'))

    def test_page_popups_open_at_the_pointer_at_every_desktop_text_scale(self):
        cc = 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc'
        patch = PATCH.read_text()
        offset = patched_function(patch, cc, 'gfx::Vector2d WaylandHostedWindow::GetWindowGeometryOffsetInDIP(')
        self.assertIn('#include "ui/gfx/geometry/vector2d_conversions.h"', added_lines(patch, cc))
        with tempfile.TemporaryDirectory() as directory:
            pathlib.Path(directory, 'hosted_offset.inc').write_text(offset)
            output = compile_and_run(self, 'popup-text-scale', [ROOT / 'tests/popup_text_scale_test.cc'],
                                     extra_includes=[directory])
        self.assertEqual(output, 'ok\n')

    def test_a_deleted_line_that_looks_like_a_file_header_keeps_later_additions(self):
        patch = (
            '--- a/x.cc\n+++ b/x.cc\n@@ -1,3 +1,3 @@\n context\n--- count;\n+++ total;\n+after\n'
            '--- a/y.cc\n+++ b/y.cc\n@@ -1 +1 @@\n+why\n')
        self.assertEqual(added_lines(patch, 'x.cc'), '++ total;\nafter')
        self.assertEqual(added_lines(patch, 'y.cc'), 'why')

    def test_the_hosted_frame_view_answers_every_frame_question_chromium_asks(self):
        header = (LINUX / 'ac_linux_hosted_frame_view.h').read_text()
        for method in ('RestoredMirroredFrameBorderInsets() const override',
                       'GetInputInsets() const override',
                       'GetRestoredClipRegion() const override'):
            self.assertIn(method, header, method)

    def test_a_wayland_page_is_shown_only_once_the_app_attached_it(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        show = host[host.index('base::DictValue ShowTab('):]
        show = show[:show.index('\n  }\n')]
        self.assertIn('!AppAttachedPage(browser, parent)', show)
        self.assertIn('waiting for the app to attach', show)
        self.assertLess(show.index('AppAttachedPage'), show.index('PlacePage('))

    def test_a_page_put_back_after_a_failed_move_gets_its_placement_again(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        show = host[host.index('base::DictValue ShowTab('):]
        show = show[:show.index('\n  }\n')]
        failed = show[show.index('const bool restored ='):show.index('return ErrorDict("could not place the page window");')]
        self.assertRegex(failed, r'PlacePage\(page_xid, hosted\.parent, hosted\.place, browser,')
        self.assertRegex(failed, r'if \(!restored\) \{\s*HidePage\(browser, hosted, false\);\s*\} else if \(IsRunningOnWayland\(\)\) \{\s*ApplyPlacement\(browser, hosted, hosted\.parent\);\s*\}')

    def test_a_delayed_focus_can_only_reach_the_shown_page_with_the_keyboard(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        calls = (DESKTOP / 'ac_desktop_tab_calls.cc').read_text()
        fixture = (ROOT / 'tests/fixtures/wayland_page_focus.cc').read_text()
        for name, source, signature in (
                ('FOCUS_TAB', host, 'void FocusTab('),
                ('NOTE_FOCUS', host, 'void NoteRequestedPageFocus('),
                ('DISPATCH_FOCUS', calls, 'if (method == "focus")')):
            self.assertEqual(fixture.count(name), 1)
            fixture = fixture.replace(name, inline_body(source, signature) + '\n  }')
        with tempfile.TemporaryDirectory() as folder:
            path = pathlib.Path(folder) / 'wayland_page_focus.cc'
            path.write_text(fixture)
            self.assertEqual(compile_and_run(self, 'wayland-page-focus', [path]), 'ok\n')

    def test_a_page_focused_before_its_first_show_gets_the_keyboard_once_shown(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        keyboard = host[host.index('bool SetNativeKeyboard('):]
        keyboard = keyboard[:keyboard.index('\n  }\n')]
        self.assertIn('wanted_keyboard_pages_.Want(window_handle, target ? page : 0)', keyboard)
        self.assertLess(keyboard.index('HostedBrowserWithSurface(page)'),
                        keyboard.index('wanted_keyboard_pages_.Want('))
        self.assertLess(keyboard.index('wanted_keyboard_pages_.Want('),
                        keyboard.index('SetWaylandPageKeyboard(target, true)'))
        show = host[host.index('base::DictValue ShowTab('):]
        show = show[:show.index('\n  }\n')]
        self.assertIn('wanted_keyboard_pages_.Wants(', show)
        self.assertLess(show.index('ApplyPlacement(browser, hosted, parent)'),
                        show.index('wanted_keyboard_pages_.Wants('))
        self.assertLess(show.index('hosted.parent = parent'),
                        show.index('wanted_keyboard_pages_.Wants('))
        self.assertIn('wanted_keyboard_pages_.ForgetPage(page)', host)
        self.assertIn('wanted_keyboard_pages_.ForgetWindow(window_handle)', host)

    def test_focus_moving_to_a_pending_page_releases_the_shown_page_at_once(self):
        host = (LINUX / 'ac_linux_app_host.cc').read_text()
        keyboard = host[host.index('bool SetNativeKeyboard('):]
        keyboard = keyboard[:keyboard.index('\n  }\n')]
        pending = keyboard[keyboard.index('KeyboardRequest::kReleaseOtherPagesUntilShown'):]
        pending = pending[:pending.index('return true;')]
        self.assertIn('ReleasePageKeyboards(window_handle, target)', pending)
        self.assertIn('ReleasePageKeyboards(window_handle, nullptr)', keyboard)
        self.assertIn('state.shown = !hosted.shown.empty()', keyboard)
        self.assertIn('state.attached_here = WaylandPageAttachedTo(target, window_handle)', keyboard)
        self.assertIn('PlanKeyboardRequest(state)', keyboard)
        release = host[host.index('void ReleasePageKeyboards('):]
        release = release[:release.index('\n  }\n')]
        self.assertIn('browser != keep && hosted.parent == window_handle', release)
        self.assertIn('++hosted.focus_generation', release)
        self.assertIn('SetWaylandPageKeyboard(browser, false)', release)

    def test_a_hosted_page_holds_the_full_screen_chromium_asks_for_until_it_leaves(self):
        text = PATCH.read_text()
        header = added_lines(text, 'ui/ozone/platform/wayland/host/wayland_hosted_window.h')
        self.assertIn('void SetFullscreen(bool fullscreen, int64_t target_display_id) override;', header)
        body = patched_function(text, 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc',
                                'void WaylandHostedWindow::SetFullscreen(')
        self.assertNotIn('xdg_toplevel', body)
        harness = '\n'.join([
            '#include <cassert>',
            '#include <cstdint>',
            '#include <cstdio>',
            '#include <utility>',
            '#include <vector>',
            'enum class PlatformWindowState { kNormal, kFullScreen };',
            'struct PlatformWindowDelegate {',
            '  struct State {',
            '    PlatformWindowState window_state = PlatformWindowState::kNormal;',
            '    int width = 800;',
            '    int height = 600;',
            '    bool operator==(const State& other) const {',
            '      return window_state == other.window_state && width == other.width && height == other.height;',
            '    }',
            '  };',
            '  const State* applied = nullptr;',
            '  std::vector<std::pair<PlatformWindowState, PlatformWindowState>> transitions;',
            '  void OnStateUpdate(const State& old_state, const State& latest_state) {',
            '    assert(*applied == latest_state);',
            '    if (old_state.window_state != latest_state.window_state) {',
            '      transitions.emplace_back(old_state.window_state, latest_state.window_state);',
            '    }',
            '  }',
            '};',
            'class WaylandHostedWindow {',
            ' public:',
            '  WaylandHostedWindow() { delegate_.applied = &applied_state_; }',
            '  void SetFullscreen(bool fullscreen, int64_t target_display_id);',
            '  void SetBoundsInPixels(int width, int height) {',
            '    PlatformWindowDelegate::State state = GetLatestRequestedState();',
            '    state.width = width;',
            '    state.height = height;',
            '    RequestStateFromClient(state);',
            '  }',
            '  const PlatformWindowDelegate::State& applied_state() const { return applied_state_; }',
            '  PlatformWindowDelegate::State GetLatestRequestedState() const {',
            '    return in_flight_requests_.empty() ? applied_state_ : in_flight_requests_.back();',
            '  }',
            '  void RequestStateFromClient(PlatformWindowDelegate::State state) {',
            '    in_flight_requests_.push_back(state);',
            '    PlatformWindowDelegate::State old_state = applied_state_;',
            '    applied_state_ = in_flight_requests_.back();',
            '    delegate_.OnStateUpdate(old_state, applied_state_);',
            '  }',
            '  PlatformWindowDelegate* delegate() { return &delegate_; }',
            ' private:',
            '  PlatformWindowDelegate::State applied_state_;',
            '  std::vector<PlatformWindowDelegate::State> in_flight_requests_;',
            '  PlatformWindowDelegate delegate_;',
            '};',
            '#pragma GCC diagnostic push',
            '#pragma GCC diagnostic ignored "-Wunused-parameter"',
            body,
            '#pragma GCC diagnostic pop',
            'int main() {',
            '  WaylandHostedWindow window;',
            '  assert(window.applied_state().window_state == PlatformWindowState::kNormal);',
            '  window.SetBoundsInPixels(900, 600);',
            '  window.SetFullscreen(true, 0);',
            '  assert(window.applied_state().window_state == PlatformWindowState::kFullScreen);',
            '  assert(window.GetLatestRequestedState().window_state == PlatformWindowState::kFullScreen);',
            '  assert(window.applied_state().width == 900);',
            '  assert(window.delegate()->transitions.size() == 1);',
            '  assert(window.delegate()->transitions[0].first == PlatformWindowState::kNormal);',
            '  assert(window.delegate()->transitions[0].second == PlatformWindowState::kFullScreen);',
            '  window.SetBoundsInPixels(1000, 600);',
            '  assert(window.applied_state().window_state == PlatformWindowState::kFullScreen);',
            '  assert(window.applied_state().width == 1000);',
            '  assert(window.delegate()->transitions.size() == 1);',
            '  window.SetFullscreen(true, 0);',
            '  assert(window.applied_state().window_state == PlatformWindowState::kFullScreen);',
            '  assert(window.delegate()->transitions.size() == 1);',
            '  window.SetFullscreen(false, 0);',
            '  assert(window.applied_state().window_state == PlatformWindowState::kNormal);',
            '  assert(window.GetLatestRequestedState().window_state == PlatformWindowState::kNormal);',
            '  assert(window.delegate()->transitions.size() == 2);',
            '  assert(window.delegate()->transitions[1].first == PlatformWindowState::kFullScreen);',
            '  assert(window.delegate()->transitions[1].second == PlatformWindowState::kNormal);',
            '  window.SetBoundsInPixels(800, 600);',
            '  assert(window.applied_state().window_state == PlatformWindowState::kNormal);',
            '  assert(window.applied_state().width == 800);',
            '  assert(window.delegate()->transitions.size() == 2);',
            '  window.SetFullscreen(false, 0);',
            '  assert(window.applied_state().window_state == PlatformWindowState::kNormal);',
            '  assert(window.delegate()->transitions.size() == 2);',
            '  std::puts("ok");',
            '  return 0;',
            '}',
            '',
        ])
        with tempfile.TemporaryDirectory() as tmp:
            source = pathlib.Path(tmp) / 'wayland_fullscreen_test.cc'
            source.write_text(harness)
            output = compile_and_run(self, 'wayland-fullscreen', [source])
            self.assertEqual(output, 'ok\n')

    def test_hosted_subsurface_keyboard_and_text_input_focus_route_through_host(self):
        text = PATCH.read_text()
        hosted_cc = added_lines(text, 'ui/ozone/platform/wayland/host/wayland_hosted_window.cc')
        self.assertIn('g_keyboard_entered_surface = entered_surface;', hosted_cc)
        self.assertIn('g_text_input_entered_surface = entered_surface;', hosted_cc)
        self.assertIn('g_keyboard_entered_surface == entered_surface', hosted_cc)
        self.assertIn('g_text_input_entered_surface == entered_surface', hosted_cc)
        self.assertIn('void WaylandHostedWindow::OnHostedKeyboardFocus(', hosted_cc)
        self.assertIn('void WaylandHostedWindow::OnHostedTextInputFocus(', hosted_cc)
        self.assertEqual(hosted_cc.count('(!host && !entered_surface) ||'), 2)

        keyboard = added_lines(text, 'ui/ozone/platform/wayland/host/wayland_keyboard.cc')
        self.assertEqual(keyboard.count('WaylandHostedWindow::OnHostedKeyboardFocus('), 3)
        self.assertIn('.hosted_surface = is_hosted,', keyboard)

        text_input = added_lines(text, 'ui/ozone/platform/wayland/host/zwp_text_input_v3.cc')
        self.assertEqual(text_input.count('WaylandHostedWindow::OnHostedTextInputFocus('), 2)


if __name__ == '__main__':
    unittest.main()
