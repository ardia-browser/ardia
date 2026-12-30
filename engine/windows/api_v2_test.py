#!/usr/bin/env python3
import pathlib
import re
import shutil
import subprocess
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[1]
WIN = HERE / 'src/ardia/win'
DESKTOP = REPO / 'engine/desktop/src/ardia/desktop'
COMPILER = shutil.which('clang++') or shutil.which('g++')
PAGE_UI_PATCH = REPO / 'engine/patches/chromium-escape-closing-page-ui-is-used.patch'

PAGE_UI_STAND_INS = r'''
#include <algorithm>
#include <iostream>
#include <memory>
#include <ranges>
#include <vector>

constexpr int VKEY_ESCAPE = 0x1B;
struct KeyboardEvent {
  bool handled = false;
  bool DefaultHandled() const { return handled; }
  void SetDefaultHandled() { handled = true; }
  bool isTrusted() const { return true; }
  int keyCode() const { return VKEY_ESCAPE; }
};
class CloseWatcher {
 public:
  explicit CloseWatcher(bool enabled) : enabled_(enabled) {}
  struct WatcherStack {
    std::vector<std::vector<std::unique_ptr<CloseWatcher>>> watcher_groups_;
    bool AnyEnabledWatchers() {
      return std::ranges::any_of(watcher_groups_, [](const auto& group) {
        return std::ranges::any_of(group, [](const auto& watcher) { return watcher->enabled_; });
      });
    }
    void Signal() {}
    void EscapeKeyHandler(KeyboardEvent* event);
  };

 private:
  bool enabled_;
};
struct Document {
  std::vector<int> elements_with_interest;
  std::vector<int>& ElementsWithInterest() { return elements_with_interest; }
  bool InDesignMode() const { return false; }
};
struct Element {
  static void LoseInterestInAllElements(Document& document) { document.elements_with_interest.clear(); }
};
struct SpatialNavigationController {
  void HandleEscapeKeyboardEvent(KeyboardEvent*) {}
};
struct Page {
  SpatialNavigationController controller;
  SpatialNavigationController& GetSpatialNavigationController() { return controller; }
};
struct LocalDOMWindow {
  CloseWatcher::WatcherStack stack;
  CloseWatcher::WatcherStack* closewatcher_stack() { return &stack; }
};
struct LocalFrame {
  Page page;
  Document document;
  LocalDOMWindow window;
  Page* GetPage() { return &page; }
  Document* GetDocument() { return &document; }
  LocalDOMWindow* DomWindow() { return &window; }
};
bool IsSpatialNavigationEnabled(LocalFrame*) { return false; }
struct KeyboardEventManager {
  LocalFrame* frame_;
  void DefaultEscapeEventHandler(KeyboardEvent* event);
};
'''

PAGE_UI_PRESSES = r'''
int main() {
  const struct {
    const char* name;
    std::vector<std::vector<bool>> watcher_groups;
    int elements_with_interest;
  } pages[] = {
      {"nothing open", {}, 0},
      {"dialog or popover", {{true}}, 0},
      {"dialog with closedby=none", {{false}}, 0},
      {"closedby=none dialog over a dialog", {{true}, {false}}, 0},
      {"dialog over a closedby=none dialog", {{false}, {true}}, 0},
      {"element with interest", {}, 1},
  };
  for (const auto& page : pages) {
    LocalFrame frame;
    frame.document.elements_with_interest.resize(page.elements_with_interest);
    for (const auto& group : page.watcher_groups) {
      auto& watchers = frame.window.stack.watcher_groups_.emplace_back();
      for (const bool enabled : group) watchers.push_back(std::make_unique<CloseWatcher>(enabled));
    }
    KeyboardEvent event;
    KeyboardEventManager{&frame}.DefaultEscapeEventHandler(&event);
    if (event.handled) std::cout << page.name << '\n';
  }
}
'''

UNUSED_KEY_STAND_INS = r'''
#include <iostream>
#include <map>
#include <string>

struct Window {};
using HWND = Window*;
constexpr int GA_ROOT = 2;
Window page_window, app_window;
HWND GetFocus() { return &page_window; }
HWND GetAncestor(HWND window, int) { return window; }
bool IsWindowEnabled(HWND) { return true; }

namespace blink {
struct WebInputEvent {
  enum class Type { kRawKeyDown, kKeyUp };
  enum { kShiftKey = 1, kControlKey = 2, kAltKey = 4, kMetaKey = 8, kAltGrKey = 16, kIsAutoRepeat = 32, kNumLockOn = 64 };
};
}
namespace ui {
enum KeyboardCode { VKEY_RETURN = 0x0D, VKEY_ESCAPE = 0x1B, VKEY_F1 = 0x70, VKEY_F12 = 0x7B, VKEY_F24 = 0x87, VKEY_PROCESSKEY = 0xE5 };
}
namespace input {
struct NativeWebKeyboardEvent {
  blink::WebInputEvent::Type type;
  int modifiers;
  int windows_key_code;
  blink::WebInputEvent::Type GetType() const { return type; }
  int GetModifiers() const { return modifiers; }
};
}
namespace content { struct WebContents {}; }
namespace base {
struct DictValue {
  void Set(const char*, std::string) {}
  void Set(const char*, DictValue) {}
};
std::string NumberToString(int number) { return std::to_string(number); }
}
namespace ardia::desktop {
base::DictValue KeyEventDict(const input::NativeWebKeyboardEvent&, const char*) { return {}; }
}

struct Browser {};
Browser page_browser;
struct Hosted {
  HWND parent;
  std::string shown;
};
struct Host {
  std::map<Browser*, Hosted> hosted_{{&page_browser, {&app_window, "t-1"}}};
  static Host* Get() {
    static Host host;
    return &host;
  }
  Browser* BrowserOf(content::WebContents*) { return &page_browser; }
};
struct TabState {
  static TabState* FromWebContents(content::WebContents*) {
    static TabState state;
    return &state;
  }
  std::string key() const { return "t-1"; }
};
HWND WindowOf(Browser*) { return &page_window; }
int ParentId(HWND) { return 7; }

int asked = 0;
std::string answer;
std::string AskQuestion(const base::DictValue&) {
  ++asked;
  return answer;
}
'''

UNUSED_KEY_PRESSES = r'''
int main() {
  using Event = blink::WebInputEvent;
  constexpr auto kDown = Event::Type::kRawKeyDown;
  const struct {
    const char* name;
    input::NativeWebKeyboardEvent event;
  } presses[] = {
      {"Escape", {kDown, 0, ui::VKEY_ESCAPE}},
      {"Escape with Num Lock", {kDown, Event::kNumLockOn, ui::VKEY_ESCAPE}},
      {"held Escape", {kDown, Event::kIsAutoRepeat, ui::VKEY_ESCAPE}},
      {"Shift+Escape", {kDown, Event::kShiftKey, ui::VKEY_ESCAPE}},
      {"released Escape", {Event::Type::kKeyUp, 0, ui::VKEY_ESCAPE}},
      {"input method key", {kDown, 0, ui::VKEY_PROCESSKEY}},
      {"AltGr+E", {kDown, Event::kAltGrKey | Event::kControlKey | Event::kAltKey, 'E'}},
      {"E", {kDown, 0, 'E'}},
      {"Enter", {kDown, 0, ui::VKEY_RETURN}},
      {"F12", {kDown, 0, ui::VKEY_F12}},
      {"Ctrl+R", {kDown, Event::kControlKey, 'R'}},
  };
  content::WebContents contents;
  for (const auto& press : presses) {
    for (const bool taken : {true, false}) {
      asked = 0;
      answer = taken ? "true" : "false";
      if (hook(&contents, press.event) != (asked == 1 && taken)) return 1;
    }
    if (asked == 1) std::cout << press.name << '\n';
  }
}
'''


def method_body(source, signature):
    start = source.index(signature)
    return source[start:source.index('\n}\n', start)]


def compiled_output(program):
    with tempfile.TemporaryDirectory(prefix='ardia-unused-key-') as folder:
        source, binary = pathlib.Path(folder, 'keys.cc'), pathlib.Path(folder, 'keys')
        source.write_text(program)
        subprocess.run([COMPILER, '-std=c++20', '-Wall', '-Werror', str(source), '-o', str(binary)], check=True)
        return subprocess.run([str(binary)], check=True, capture_output=True, text=True, timeout=10).stdout.splitlines()


class WindowsApiV2Tests(unittest.TestCase):
    def setUp(self):
        self.api_header = (HERE / 'inputs/EngineApi.h').read_bytes()
        self.canonical_header = (REPO / 'crates/engine/include/ardia_engine_api.h').read_bytes()
        self.api = (WIN / 'api.cc').read_text()
        self.main = (WIN / 'main.cc').read_text()
        self.host = (WIN / 'host.cc').read_text()
        self.host_visibility = (WIN / 'host_visibility.cc').read_text()
        self.profiles = (WIN / 'profiles.cc').read_text()
        self.profile_ops = (WIN / 'profile_ops.cc').read_text()
        self.tab_calls = (WIN / 'tab_calls.cc').read_text()
        self.desktop_tab_calls = (DESKTOP / 'ac_desktop_tab_calls.cc').read_text()
        self.extension_view = (DESKTOP / 'ac_desktop_extension_view.cc').read_text()

    def test_every_host_entry_point_outside_the_class_is_public(self):
        header = (WIN / 'host.h').read_text()
        body = header[header.index('class Host '):]
        public = body[body.index(' public:'):body.index(' private:')]
        declared = set(re.findall(r'\b([A-Z][A-Za-z0-9]*)\(', public))
        called = set()
        for source in sorted(WIN.glob('*.cc')):
            called.update(re.findall(r'Host::Get\(\)\s*->\s*([A-Za-z0-9]+)\s*\(', source.read_text()))
        self.assertIn('ExtensionViewPlaced', called)
        self.assertEqual(called - declared, set())

    def test_moving_any_window_on_the_ui_thread_keeps_pages_running(self):
        for header in ('base/task/current_thread.h', 'base/win/current_module.h'):
            self.assertIn(f'#include "{header}"', self.host)
        self.assertRegex(method_body(self.host, 'void CALLBACK MoveLoopStarting('),
                         r'\) \{\s*if \(base::CurrentThread::Get\(\)->ApplicationTasksAllowedInNativeNestedLoop\(\)\) \{\s*'
                         r'base::CurrentThread::ScopedAllowApplicationTasksInNativeNestedLoop \w+;\s*\}$')
        self.assertRegex(method_body(self.host, 'void Host::Start('),
                         r'move_loop_hook_ = ::SetWinEventHook\(\s*'
                         r'EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZESTART, CURRENT_MODULE\(\),\s*'
                         r'&MoveLoopStarting, ::GetCurrentProcessId\(\), ::GetCurrentThreadId\(\),\s*'
                         r'WINEVENT_INCONTEXT\);')
        self.assertIn('::UnhookWinEvent(move_loop_hook_);', method_body(self.host, 'void Host::Stop('))

    def test_devtools_uses_shared_tab_observation_and_close(self):
        state = (WIN / 'tab_state.cc').read_text()
        self.assertIn('using TabState = ardia::desktop::DesktopTabObserver;', (WIN / 'tab_state.h').read_text())
        self.assertIn('TabState::Attach(contents,', state)
        self.assertIn('delegate.send = base::BindRepeating(&Emit);', state)
        self.assertIn('ardia::desktop::DispatchDesktopTabOp(', self.tab_calls)
        self.assertNotIn('"closeDevTools"', self.tab_calls)

    def test_windows_engine_api_header_matches_canonical_v2_abi(self):
        self.assertEqual(self.api_header, self.canonical_header)
        self.assertIn('kApiV1', self.api)
        self.assertIn('kApiV2', self.api)
        for fn in ('&PostTask', '&AttachWindow', '&DetachWindow',
                   '&SetQuestionHandler', '&SetDisplayDispatch'):
            self.assertIn(fn, self.api)
        for absent in ('&WatchFd', '&UnwatchFd', '&Display'):
            self.assertNotIn(absent, self.api)
        k_api_v2 = self.api[self.api.index('const ArdiaEngineApi kApiV2 = {'):]
        k_api_v2 = k_api_v2[:k_api_v2.index('};')]
        self.assertIn('&PostTask,\n    nullptr,\n    nullptr,\n    nullptr,\n    &AttachWindow,', k_api_v2)
        start_app = method_body(self.main, 'bool StartApp(')
        self.assertIn('ARDIA_APP_ABI_VERSION_SYMBOL', start_app)
        self.assertIn('EngineApiV1()', start_app)
        self.assertIn('EngineApi()', start_app)

    def test_unhandled_page_shortcuts_ask_the_app_for_the_shown_tab(self):
        start = method_body(self.host, 'void Host::Start(')
        self.assertIn('g_ardia_linux_unhandled_key =', start)
        self.assertIn('g_ardia_linux_unhandled_key = nullptr', method_body(self.host, 'void Host::Stop('))
        self.assertIn('kRawKeyDown', start)
        self.assertIn('kAltGrKey', start)
        self.assertIn('hosted.shown != state->key()', start)
        self.assertIn('question.Set("window", base::NumberToString(ParentId(hosted.parent)))', start)
        self.assertIn('question.Set("question", "handleKey")', start)
        self.assertIn('question.Set("event", ardia::desktop::KeyEventDict(event, "down"))', start)
        self.assertIn('AskQuestion(question)', start)

    @unittest.skipUnless(COMPILER, 'needs a C++ compiler')
    def test_the_app_is_asked_about_an_escape_the_page_left_unused(self):
        start = self.host.index('[]', self.host.index('g_ardia_linux_unhandled_key = []'))
        hook = self.host[start:self.host.index('\n  };\n', start)] + '\n  };\n'
        asked = compiled_output(f'{UNUSED_KEY_STAND_INS}\nauto hook = {hook}{UNUSED_KEY_PRESSES}')
        self.assertEqual(asked, ['Escape', 'Escape with Num Lock', 'held Escape', 'F12', 'Ctrl+R'])

    @unittest.skipUnless(COMPILER, 'needs a C++ compiler')
    def test_an_escape_that_closes_page_ui_is_used_by_the_page(self):
        patched = '\n'.join(line[1:] for line in PAGE_UI_PATCH.read_text().splitlines() if line.startswith((' ', '+')))
        functions = [method_body(patched, f'void {name}(KeyboardEvent* event)') + '\n}\n'
                     for name in ('CloseWatcher::WatcherStack::EscapeKeyHandler',
                                  'KeyboardEventManager::DefaultEscapeEventHandler')]
        used = compiled_output(PAGE_UI_STAND_INS + ''.join(functions) + PAGE_UI_PRESSES)
        self.assertEqual(used, ['dialog or popover', 'dialog over a closedby=none dialog', 'element with interest'])

    def test_windows_host_wires_v2_ops_and_extension_views(self):
        call = method_body(self.host, 'void Host::Call(')
        for verb in ('"tab.op"', '"window.op"', '"engine.op"', '"profile.op"', '"tab.call"'):
            self.assertIn(verb, call)

        tab_op = method_body(self.host, 'void Host::DispatchTabOp(')
        self.assertLess(tab_op.index('extension_views_.find(key)'), tab_op.index('Find(key)'))
        self.assertIn('CallTabOp(', tab_op)

        ext_op = method_body(self.host, 'void Host::DispatchExtensionViewOp(')
        self.assertIn('op == "nativeView"', ext_op)
        self.assertIn('WindowOfNative(hosted.view->native_window())', ext_op)
        self.assertIn('ardia::desktop::WantsDesktopPageView(args)', ext_op)
        self.assertIn('ardia::desktop::DesktopNativeViewReply(', ext_op)
        self.assertNotIn('result.Set("handle"', ext_op)
        self.assertIn('op == "hasLiveFrame"', ext_op)
        self.assertIn('ardia::desktop::HasLiveDesktopFrame(hosted.view->contents(), args)', ext_op)

        window_op = method_body(self.host, 'void Host::DispatchWindowOp(')
        for op in ('"close"', '"setInternal"', '"setAutomation"', '"openExtensionView"'):
            self.assertIn(op, window_op)
        self.assertIn('ardia::desktop::DispatchDesktopWindowOp(op, args, ParentId(window),', window_op)
        engine_op = method_body(self.host, 'void Host::DispatchEngineOp(')
        self.assertIn('ardia::desktop::DispatchDesktopEngineOp(', engine_op)
        self.assertIn('ardia::desktop::DesktopEngineOpHooks())', engine_op)

        open_ext = method_body(self.host, 'void Host::OpenExtensionView(')
        self.assertIn('FindLoadedProfile(', open_ext)
        self.assertNotIn('ResolveProfile(', open_ext)
        self.assertIn('FinishOpenExtensionView(', open_ext)

        find_loaded = method_body(self.profiles, 'Profile* FindLoadedProfile(')
        self.assertIn('ParseDesktopProfile(', find_loaded)
        self.assertIn('DesktopProfilePath(manager, *parsed)', find_loaded)
        self.assertIn('IsProfileDeletionPending(path)', find_loaded)
        self.assertNotIn('parsed.directory.empty()', find_loaded)

        self.assertIn('Host::Get()->IsAutomationBrowser(browser)', self.host_visibility)
        self.assertIn('Host::Get()->InAutomationWindow(contents)', self.host_visibility)
        self.assertIn('automation_parents_.contains(', method_body(self.host, 'bool Host::IsAutomationBrowser('))

        app_refusal = method_body(self.main, 'std::wstring AppRefusal(')
        self.assertIn('} else if (auto narrow =', app_refusal)
        self.assertIn('if (reason.empty())', app_refusal)

        create_tab = method_body(self.host, 'void Host::CreateTab(')
        self.assertIn('attach_generation_.find(parent)', create_tab)
        create_in_profile = method_body(self.host, 'void Host::CreateTabInProfile(')
        self.assertLess(create_in_profile.index('attach_generation_.find(parent)'),
                        create_in_profile.index('BrowserFor(parent, profile)'))

        finish = method_body(self.host, 'void Host::FinishOpenExtensionView(')
        self.assertIn('BrowserOf(Find(source))', finish)
        self.assertIn('kind == ardia::desktop::DesktopExtensionViewKind::kPopup', finish)
        self.assertIn('DesktopExtensionView::Open(', finish)
        self.assertLess(finish.index('MakeBareExtensionView('), finish.index('view->ShowInactive()'))

        self.assertLess(finish.index('MakeBareExtensionView('),
                        finish.index('::SetWindowSubclass(hwnd, &ExtensionViewProcedure'))
        self.assertIn('view->SetMaximumWidth(PopupMaxWidthIn(parent, *view))', finish)
        max_width = method_body(self.host, 'int PopupMaxWidthIn(')
        self.assertIn('view.ContentScale()', max_width)

        procedure = method_body(self.host, 'LRESULT CALLBACK ExtensionViewProcedure(')
        self.assertIn('HostedAsChild(window)', procedure)
        self.assertNotIn('::SetFocus(', procedure)
        self.assertIn('AddPreTargetHandler(PressFocus(),', finish)
        self.assertIn('ui::EventTarget::Priority::kSystem', finish)
        take_focus = method_body(self.host, '  static void TakeFocusFor(ui::Event* event) {')
        self.assertLess(take_focus.index('TakesFocusOnPress('), take_focus.index('::SetFocus(window)'))
        self.assertLess(procedure.rindex('::DefSubclassProc(window, message'),
                        procedure.index('ExtensionViewFocusChanged('))
        self.assertIn('::RemoveWindowSubclass(window, &ExtensionViewProcedure, id)', procedure)

        focus_changed = method_body(self.host, 'void Host::ExtensionViewFocusChanged(')
        self.assertIn('DesktopNativeWidgetAura::ForWindow(', focus_changed)
        self.assertLess(focus_changed.index('HandleActivationChanged(focused)'),
                        focus_changed.index('contents()->Focus()'))

        moved = method_body(self.host, 'void Host::ParentMoved(')
        self.assertIn('FitExtensionViewsTo(parent)', moved)
        fit = method_body(self.host, 'void Host::FitExtensionViewsTo(')
        self.assertIn('RefreshExtensionViewScales(parent);', fit)
        self.assertIn('base::BindOnce(&Host::RefreshExtensionViewScales', fit)
        refresh = method_body(self.host, 'void Host::RefreshExtensionViewScales(')
        self.assertLess(refresh.index('PopupMaxWidthIn(parent, *entry.second.view)'),
                        refresh.index('RefreshContentScale()'))
        placed = method_body(self.host, 'void Host::ExtensionViewPlaced(')
        self.assertIn('base::BindOnce(&Host::RefreshExtensionViewScales', placed)
        self.assertIn('RefreshesScaleOn(message)', procedure)
        self.assertLess(procedure.index('::DefSubclassProc(window, message'),
                        procedure.index('ExtensionViewPlaced(window)'))
        self.assertIn('static_assert(extension_view_policy::kWindowPosChanged == WM_WINDOWPOSCHANGED);',
                      self.host)
        self.assertIn('EnableAutoResize(kPopupMinimum, maximum_size_)', self.extension_view)

        detach = method_body(self.host, 'void Host::DetachWindow(')
        self.assertLess(detach.index('UnwatchParent(window)'), detach.index('CloseExtensionViewsOf(window)'))
        self.assertLess(detach.index('CloseExtensionViewsOf(window)'), detach.index('for (auto& entry : hosted_)'))
        self.assertIn('attach_generation_.erase(window)', detach)
        self.assertIn('extension_view_browsers_.erase(window)', detach)

        unwatch = method_body(self.host, 'void Host::UnwatchParent(')
        self.assertIn('parents_.erase(parent)', unwatch)
        self.assertIn('::RemoveWindowSubclass(parent, &ParentProcedure, kParentSubclass)', unwatch)

        destroying = method_body(self.host, 'void Host::ParentDestroying(')
        self.assertIn('DetachWindow(parent)', destroying)
        self.assertNotIn('parents_.erase(parent)', destroying)

        close_tab = method_body(self.host, 'base::DictValue Host::CloseTab(')
        self.assertLess(close_tab.index('extension_views_.erase(key)'), close_tab.index('core_.CloseTab('))

        closed = method_body(self.host, 'void Host::ExtensionViewClosed(')
        self.assertIn('std::unique_ptr<ardia::desktop::DesktopExtensionView> view =', closed)
        self.assertLess(closed.index('std::move(found->second.view)'), closed.index('extension_views_.erase(found)'))
        self.assertLess(closed.index('extension_views_.erase(found)'), closed.index('"windowClose"'))

        resized = method_body(self.host, 'void Host::ExtensionViewResized(')
        self.assertIn('ardia::desktop::PreferredSizeEvent(', resized)
        self.assertIn('ContentScale()', resized)
        self.assertLess(resized.index('SetMaximumWidth(PopupMaxWidthIn('),
                        resized.index('PreferredSizeEvent('))
        auto_resize = self.extension_view[self.extension_view.index('void DesktopExtensionView::ResizeDueToAutoResize('):]
        auto_resize = auto_resize[:auto_resize.index('\n}\n')]
        self.assertIn('report_.Take(new_size.width(), new_size.height(), ContentScale())', auto_resize)
        rescale = self.extension_view[self.extension_view.index('void DesktopExtensionView::RefreshContentScale('):]
        rescale = rescale[:rescale.index('\n}\n')]
        self.assertIn('report_.Rescale(ContentScale())', rescale)
        metrics = self.extension_view[self.extension_view.index('void DesktopExtensionView::OnDisplayMetricsChanged('):]
        metrics = metrics[:metrics.index('\n}\n')]
        self.assertIn('DISPLAY_METRIC_DEVICE_SCALE_FACTOR', metrics)
        self.assertIn('&DesktopExtensionView::RefreshContentScale', metrics)
        event = self.extension_view[self.extension_view.index('base::DictValue PreferredSizeEvent('):]
        event = event[:event.index('\n}\n')]
        self.assertIn('"preferredSize"', event)
        self.assertIn('event.Set("scale"', event)
        scale = self.extension_view[self.extension_view.index('float DesktopExtensionView::ContentScale('):]
        scale = scale[:scale.index('\n}\n')]
        self.assertIn('GetDeviceScaleFactor()', scale)

        info = method_body(self.host, 'base::DictValue Host::Info(')
        self.assertNotIn('"askBeforeTerminating"', info)
        self.assertNotIn('"reportsQuitCancelled"', info)

        engine_op = method_body(self.host, 'void Host::DispatchEngineOp(')
        for op in ('"chromiumVersion"', '"keepAliveState"', '"readClipboardText"',
                   '"writeClipboardText"'):
            self.assertIn(op, engine_op)
        self.assertNotIn('"askBeforeTerminating"', engine_op)
        self.assertNotIn('"answerTerminate"', engine_op)
        self.assertIn('Error("unsupported")', engine_op)

    def test_windows_api_lifecycle_guards_tasks_and_replies(self):
        admit = method_body(self.api, 'bool TryAdmitUiTask(')
        self.assertIn('\n  std::lock_guard<std::mutex> lock(state.mutex);\n', admit)
        self.assertNotIn('\n  {\n', admit)
        self.assertLess(admit.index('\n  std::lock_guard<std::mutex> lock(state.mutex);\n'),
                        admit.index('state.ui_runner->PostTask'))
        self.assertLess(admit.index('\n  std::lock_guard<std::mutex> lock(state.mutex);\n'),
                        admit.index('state.ui_runner->PostDelayedTask'))

        post_task = method_body(self.api, 'int32_t ARDIA_CALL PostTask(')
        self.assertIn('TryAdmitUiTask(delay, std::move(closure))', post_task)

        can_reply = method_body(self.api, 'bool CanDeliverReply(')
        self.assertIn('state.phase == ApiPhase::kStopping && is_inline', can_reply)
        self.assertIn('state.inline_call_depth > 0', can_reply)

        host_call = method_body(self.api, 'void ARDIA_CALL HostCall(')
        self.assertIn('DeliverWrongThread(reply, context)', host_call)
        self.assertIn('ScopedInlineCall inline_scope;', host_call)
        self.assertIn('std::make_unique<AppReply>(reply, context, inline_flag)', host_call)
        self.assertIn('*inline_flag = false;', host_call)

        engine_call = method_body(self.api, 'void ARDIA_CALL EngineCall(')
        self.assertIn('DeliverWrongThread(reply, context)', engine_call)
        self.assertIn('ScopedInlineCall inline_scope;', engine_call)
        self.assertIn('&ServiceReplyTrampoline', engine_call)
        self.assertNotIn('call(directory.c_str(), arguments.c_str(), reply,', engine_call)
        self.assertIn('*inline_flag = false;', engine_call)

        trampoline = method_body(self.api, 'void ServiceReplyTrampoline(')
        self.assertIn('reply->SendSecretJson(', trampoline)

        finish_start = method_body(self.api, 'void FinishApiStart(')
        self.assertIn('state.ui_runner.reset();', finish_start)

        deliver = method_body(self.api, 'void DeliverValue(')
        self.assertIn('reply->SendValue(result);', deliver)

        tab_op = method_body(self.desktop_tab_calls, 'bool DispatchDesktopTabOp(')
        self.assertLess(tab_op.index('args.FindDouble("factor")'), tab_op.index('args.FindDouble("zoom")'))
        self.assertIn('HasLiveDesktopFrame(contents, args)', tab_op)

    def test_windows_profile_ops_routes_all_ops_through_desktop_layer(self):
        run_profile = method_body(self.profile_ops, 'void RunProfileOp(')
        self.assertNotIn('!= "loadComponentExtension"', run_profile)
        self.assertIn('options.service_call =', run_profile)
        self.assertIn('options.release_session =', run_profile)
        self.assertIn('DispatchDesktopProfileOp(', run_profile)

    def test_windows_tab_calls_keeps_v1_compat_and_adds_v2_tab_op(self):
        self.assertIn('bool CallTabMethod(', self.tab_calls)
        tab_op = method_body(self.tab_calls, 'bool CallTabOp(')
        self.assertIn('BuildTabCallHooks(false,', tab_op)
        self.assertIn('DispatchDesktopTabOp(', tab_op)
        self.assertNotIn('hooks.native_view', self.tab_calls)
        self.assertNotIn('hooks.discard', self.tab_calls)


if __name__ == '__main__':
    unittest.main()
