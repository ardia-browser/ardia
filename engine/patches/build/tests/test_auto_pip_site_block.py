from pathlib import Path
import os
import re
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-auto-pip-global-switch.patch'
PATCH = REPO / 'engine/patches' / NAME
SERIES = REPO / 'engine/patches/series'
WINDOWS_ACCEPTED = REPO / 'engine/windows/accepted-patches.txt'
ENV = REPO / 'engine/patches/build/env.sh'
FIXTURE = Path(__file__).resolve().parent / 'fixtures/pip-window-manager'
SOURCE = 'chrome/browser/picture_in_picture/picture_in_picture_window_manager.cc'
COMPILER = shutil.which('clang++') or shutil.which('g++')
OWNER = 'PictureInPictureWindowManager'
FUNCTIONS = ['EnterPictureInPictureWithController', 'EnterDocumentPictureInPicture', 'EnterVideoPictureInPicture',
             'ExitPictureInPictureViaWindowUi', 'ExitPictureInPicture', 'CreateWindowInternal', 'CloseWindowInternal',
             'DocumentWebContentsDestroyed', 'GetChildWebContents']

HARNESS = r'''#include <algorithm>
#include <cstdio>
#include <map>
#include <memory>
#include <string>
#include <vector>

#define BUILDFLAG(flag) (flag())
#define IS_ANDROID() 0

namespace base {
template <class T>
using raw_ptr = T*;
template <class T>
struct WeakPtr {
  T* p;
  explicit operator bool() const { return p; }
};
struct Bound {};
template <class... A>
Bound BindOnce(A...) { return {}; }
template <class T>
T* Unretained(T* p) { return p; }
}
using base::raw_ptr;

namespace content {
struct Page {};
class WebContents;
class WebContentsObserver {
 public:
  explicit WebContentsObserver(WebContents* contents);
  virtual ~WebContentsObserver();
  virtual void PrimaryPageChanged(Page&) {}
  virtual void WebContentsDestroyed() {}

 private:
  WebContents* contents_;
};
class PictureInPictureWindowController;
class WebContents {
 public:
  base::WeakPtr<WebContents> GetWeakPtr() { return {this}; }
  bool HasPictureInPictureVideo();
  std::vector<WebContentsObserver*> observers;
  std::unique_ptr<PictureInPictureWindowController> video;
  std::unique_ptr<PictureInPictureWindowController> document;
};
WebContentsObserver::WebContentsObserver(WebContents* contents) : contents_(contents) {
  contents_->observers.push_back(this);
}
WebContentsObserver::~WebContentsObserver() {
  auto& all = contents_->observers;
  all.erase(std::remove(all.begin(), all.end(), this), all.end());
}
class PictureInPictureWindowController {
 public:
  explicit PictureInPictureWindowController(WebContents* contents) : contents_(contents) {}
  static PictureInPictureWindowController* GetOrCreateVideoPictureInPictureController(WebContents* contents) {
    if (!contents->video) contents->video = std::make_unique<PictureInPictureWindowController>(contents);
    return contents->video.get();
  }
  static PictureInPictureWindowController* GetOrCreateDocumentPictureInPictureController(WebContents* contents) {
    if (!contents->document) contents->document = std::make_unique<PictureInPictureWindowController>(contents);
    return contents->document.get();
  }
  void SetChildWebContents(WebContents* child) { child_ = child; }
  WebContents* GetChildWebContents() const { return child_; }
  void SetOnWindowCreatedNotifyObserversCallback(base::Bound) { shown = true; }
  void Show() { shown = true; }
  void Close(bool) { shown = false; }
  void CloseAndFocusInitiator() { shown = false; }
  WebContents* GetWebContents() { return contents_; }
  bool shown = false;

 private:
  WebContents* contents_;
  WebContents* child_ = nullptr;
};
bool WebContents::HasPictureInPictureVideo() { return video && video->shown; }
enum class PictureInPictureResult { kSuccess, kNotSupported };
}

struct AutoPictureInPictureTabHelper {
  static AutoPictureInPictureTabHelper* FromWebContents(content::WebContents*) { return nullptr; }
  void OnUserClosedWindow() {}
};
struct Host {
  void Close() {}
};
struct Display {
  void reset() {}
};

class PictureInPictureWindowManager {
 public:
  enum class UiBehavior { kCloseWindowOnly, kCloseWindowAndPauseVideo, kCloseWindowAndFocusOpener };
  enum class PictureInPictureDisallowedType { kNewWindowClosed };
  class VideoWebContentsObserver;
  class DocumentWebContentsObserver;
  void EnterPictureInPictureWithController(content::PictureInPictureWindowController*);
  void EnterDocumentPictureInPicture(content::WebContents*, content::WebContents*);
  content::PictureInPictureResult EnterVideoPictureInPicture(content::WebContents*);
  bool ExitPictureInPictureViaWindowUi(UiBehavior);
  bool ExitPictureInPicture();
  void CreateWindowInternal(content::WebContents*);
  void CloseWindowInternal();
  void DocumentWebContentsDestroyed();
  content::WebContents* GetChildWebContents() const;
  void NotifyObserversOnEnterPictureInPicture() {}
  void NotifyObserversOnExitPictureInPicture() {}
  void MaybeRecordPictureInPictureChanged(bool) {}
  void ExitPictureInPictureSoon() {}
  void RecordPictureInPictureDisallowed(PictureInPictureDisallowedType) {}
  int number_of_existing_scoped_disallow_picture_in_pictures_ = 0;
  Host* document_pip_host_ = nullptr;
  Display opener_display_;
  std::unique_ptr<VideoWebContentsObserver> video_web_contents_observer_;
  std::unique_ptr<DocumentWebContentsObserver> document_web_contents_observer_;
  content::PictureInPictureWindowController* pip_window_controller_ = nullptr;
};

namespace ardia {
content::WebContents* blocked = nullptr;
int explicit_requests = 0;
bool ShouldBlockHiddenPictureInPicture(content::WebContents* contents) {
  return contents == blocked && explicit_requests == 0;
}
bool BlockHiddenPictureInPicture(content::WebContents* contents) {
  if (explicit_requests > 0) {
    --explicit_requests;
    return false;
  }
  return contents == blocked;
}
}

struct BrowserWindowInterface {
  enum class Type { TYPE_NORMAL, TYPE_FLOATING };
  Type type = Type::TYPE_NORMAL;
  Type GetType() const { return type; }
  enum class CreationStatus { kOk };
};

struct Profile {};
Profile opener_profile;
BrowserWindowInterface::CreationStatus GetBrowserWindowCreationStatusForProfile(const Profile&) {
  return BrowserWindowInterface::CreationStatus::kOk;
}

struct PictureInPictureWindowManagerUmaHelper {
  enum class DocumentPipCreateResult { kInvalidOpener };
  static void RecordDocumentPipCreateResult(DocumentPipCreateResult) {}
};
using DocumentPipCreateResult = PictureInPictureWindowManagerUmaHelper::DocumentPipCreateResult;

struct NavigateParams {
  BrowserWindowInterface* browser = nullptr;
  content::WebContents* source_contents = nullptr;
  std::unique_ptr<content::WebContents> contents_to_insert;
  Profile* initiating_profile = &opener_profile;
};

static bool IsChildWebContentsForTest(PictureInPictureWindowManager* manager, content::WebContents* contents) {
  return manager->GetChildWebContents() == contents;
}

SOURCE_PARTS

struct NavigatorResult {
  BrowserWindowInterface* browser = nullptr;
  int browsers_created = 0;
  int enter_calls = 0;
  bool child_destroyed = false;
};

NavigatorResult NavigateNewPictureInPicture(PictureInPictureWindowManager* manager,
                                            NavigateParams* params) {
  NavigatorResult result;
  struct BrowserHolder {
    BrowserWindowInterface* browser = nullptr;
  };
  auto check = [&]() -> void* {
    NavigateParams local{params->browser, params->source_contents, nullptr};
    local.browser = params->browser;
    auto* pip_manager = manager;
    (void)pip_manager;
    struct PictureInPictureWindowManager {
      static bool IsChildWebContents(content::WebContents* contents) {
        return contents == nullptr ? false : false;
      }
    };
    NAVIGATOR_GUARD
    params->browser = local.browser;
    return &result;
  };
  if (!check()) {
    result.browser = nullptr;
    result.child_destroyed = params->contents_to_insert != nullptr;
    params->contents_to_insert.reset();
    params->browser = nullptr;
    return result;
  }
  ++result.enter_calls;
  manager->EnterDocumentPictureInPicture(params->source_contents, params->contents_to_insert.get());
  if (manager->GetChildWebContents() != params->contents_to_insert.get()) {
    params->browser = nullptr;
    result.child_destroyed = params->contents_to_insert != nullptr;
    params->contents_to_insert.reset();
    return result;
  }
  ++result.browsers_created;
  result.browser = params->browser;
  return result;
}

constexpr int kSteps = 6;
constexpr int kActions = 7;
const char* kNames[] = {"documentA", "videoA", "videoB", "closeButton", "exit", "destroyA", "destroyB"};

struct World {
  content::WebContents child;
  std::unique_ptr<content::WebContents> tabs[2] = {std::make_unique<content::WebContents>(),
                                                   std::make_unique<content::WebContents>()};
  PictureInPictureWindowManager manager;

  bool Shown() const {
    for (const auto& tab : tabs)
      if (tab && ((tab->video && tab->video->shown) || (tab->document && tab->document->shown))) return true;
    return false;
  }
  void Destroy(int index) {
    content::WebContents* tab = tabs[index].get();
    const auto observers = tab->observers;
    for (auto* observer : observers)
      if (std::count(tab->observers.begin(), tab->observers.end(), observer)) observer->WebContentsDestroyed();
    tabs[index].reset();
  }
  bool Take(int action) {
    switch (action) {
      case 0:
        if (!tabs[0]) return false;
        manager.EnterDocumentPictureInPicture(tabs[0].get(), &child);
        return true;
      case 1:
      case 2:
        if (!tabs[action - 1]) return false;
        manager.EnterVideoPictureInPicture(tabs[action - 1].get());
        return true;
      case 3:
        if (!Shown()) return false;
        manager.ExitPictureInPictureViaWindowUi(
            PictureInPictureWindowManager::UiBehavior::kCloseWindowAndPauseVideo);
        return true;
      case 4:
        manager.ExitPictureInPicture();
        return true;
      default:
        if (!tabs[action - 5]) return false;
        Destroy(action - 5);
        return true;
    }
  }
};

int main() {
  World test;
  test.Take(2);
  ardia::blocked = test.tabs[0].get();
  const bool refused = test.manager.EnterVideoPictureInPicture(ardia::blocked) ==
                       content::PictureInPictureResult::kNotSupported;
  test.Take(0);
  const bool accepted = test.manager.GetChildWebContents() == &test.child;
  const bool kept = test.tabs[1]->HasPictureInPictureVideo() &&
                    !test.tabs[0]->video && !test.tabs[0]->document;
  ardia::blocked = nullptr;
  ardia::explicit_requests = 0;
  test.Take(0);
  const bool allowed = test.manager.GetChildWebContents() == &test.child;
  std::printf("refused=%d kept=%d accepted=%d allowed=%d ", refused, kept, accepted, allowed);
  World nav_world;
  nav_world.Take(2);
  ardia::blocked = nav_world.tabs[0].get();
  ardia::explicit_requests = 0;
  BrowserWindowInterface opener_browser;
  NavigateParams blocked_params{&opener_browser, ardia::blocked, std::make_unique<content::WebContents>()};
  const auto blocked_nav = NavigateNewPictureInPicture(&nav_world.manager, &blocked_params);
  const bool nav_kept = nav_world.tabs[1]->HasPictureInPictureVideo() && !nav_world.tabs[0]->document;
  ardia::explicit_requests = 1;
  NavigateParams manual_params{&opener_browser, ardia::blocked, std::make_unique<content::WebContents>()};
  const auto manual_nav = NavigateNewPictureInPicture(&nav_world.manager, &manual_params);
  const int nav_manual_remaining = ardia::explicit_requests;
  NavigateParams second_params{&opener_browser, ardia::blocked, std::make_unique<content::WebContents>()};
  const auto second_nav = NavigateNewPictureInPicture(&nav_world.manager, &second_params);
  ardia::blocked = nullptr;
  ardia::explicit_requests = 0;
  std::printf("nav_blocked_null=%d nav_blocked_enter=%d nav_blocked_browsers=%d nav_child_destroyed=%d nav_kept=%d "
              "nav_manual_browsers=%d nav_manual_remaining=%d nav_second_browsers=%d nav_second_enter=%d ",
              blocked_nav.browser == nullptr && blocked_params.browser == nullptr,
              blocked_nav.enter_calls,
              blocked_nav.browsers_created,
              blocked_nav.child_destroyed,
              nav_kept,
              manual_nav.browsers_created,
              nav_manual_remaining,
              second_nav.browsers_created,
              second_nav.enter_calls);
  int walked = 0;
  int stuck = 0;
  std::string first;
  for (int length = 1; length <= kSteps; ++length) {
    int total = 1;
    for (int i = 0; i < length; ++i) total *= kActions;
    for (int code = 0; code < total; ++code) {
      World world;
      std::string path;
      int rest = code;
      bool possible = true;
      for (int i = 0; i < length && possible; ++i, rest /= kActions) {
        possible = world.Take(rest % kActions);
        path += (path.empty() ? "" : ",") + std::string(kNames[rest % kActions]);
      }
      if (!possible || !world.Shown()) continue;
      ++walked;
      world.manager.ExitPictureInPictureViaWindowUi(
          PictureInPictureWindowManager::UiBehavior::kCloseWindowAndPauseVideo);
      if (world.Shown()) {
        ++stuck;
        if (first.empty()) first = path;
      }
    }
  }
  std::printf("walked=%d stuck=%d first=%s\n", walked, stuck, first.c_str());
}
'''


def closing(text, start):
    depth = 0
    for index in range(text.index('{', start), len(text)):
        if text[index] == '{':
            depth += 1
        elif text[index] == '}':
            depth -= 1
            if depth == 0:
                return index + 1
    raise AssertionError(f'unbalanced braces after {start}')


def function(text, name):
    found = re.search(rf'^(?:[\w:]+\*? )?(?:[\w:]+\n)?{OWNER}::{name}\(', text, re.M)
    return text[found.start():closing(text, found.start())]


def observer(text, name):
    start = text.index(f'class {OWNER}::{name} final')
    return text[start:closing(text, start)] + ';'


def navigator_guard(patched):
    sections = PATCH.read_text().split('diff --git ')
    section = next(s for s in sections if s.startswith('a/chrome/browser/ui/navigator/browser_navigator.cc '))
    hunks = re.split(r'(?m)^@@ [^\n]+\n', section)[1:]
    guard = next(h for h in hunks if 'IsChildWebContents(' in h)
    lines = []
    for raw in guard.splitlines():
        if patched and raw.startswith((' ', '+')):
            lines.append(raw[1:])
        elif not patched and raw.startswith((' ', '-')):
            lines.append(raw[1:])
    body = '\n'.join(lines).replace('params->', 'local.')
    if 'if (!local.browser ||' not in body:
        body = '    if (!local.browser ||\n' + body
    return body


def outcome(scratch, patched):
    root = scratch / ('patched' if patched else 'upstream') / 'src'
    shutil.copytree(FIXTURE, root, ignore=shutil.ignore_patterns('CHROMIUM_VERSION'))
    if patched:
        env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(root.parent))
        subprocess.run(['git', 'apply', '--include=' + SOURCE, str(PATCH)],
                       cwd=root, check=True, capture_output=True, env=env)
    text = (root / SOURCE).read_text()
    parts = [observer(text, 'VideoWebContentsObserver'), observer(text, 'DocumentWebContentsObserver')]
    parts += [function(text, name) for name in FUNCTIONS]
    source = root.parent / 'harness.cc'
    rendered = HARNESS.replace('SOURCE_PARTS', '\n\n'.join(parts)).replace('NAVIGATOR_GUARD', navigator_guard(patched))
    source.write_text(rendered)
    binary = root.parent / 'harness'
    compiled = subprocess.run([COMPILER, '-std=c++20', '-w', '-o', str(binary), str(source)], capture_output=True,
                              text=True)
    if compiled.returncode:
        raise AssertionError(compiled.stderr)
    ran = subprocess.run([str(binary)], capture_output=True, text=True, timeout=60)
    if ran.returncode:
        raise AssertionError(f'the walk exited {ran.returncode}: {ran.stderr}')
    return dict(field.split('=', 1) for field in ran.stdout.split())


class Structure(unittest.TestCase):
    def test_series_applies_it_on_every_platform_before_the_layers(self):
        lines = [raw.split() for raw in SERIES.read_text().splitlines()]
        names = [fields[1] for fields in lines if len(fields) >= 2]
        self.assertIn(['chromium', NAME], lines)
        self.assertLess(names.index(NAME), names.index('engine/chromium'))

    def test_windows_accepts_it(self):
        self.assertIn(NAME, WINDOWS_ACCEPTED.read_text().split())

    def test_the_fixture_is_the_pinned_chromium(self):
        pinned = re.search(r'CHROMIUM_VERSION=(\S+)', ENV.read_text()).group(1)
        self.assertEqual((FIXTURE / 'CHROMIUM_VERSION').read_text().strip(), pinned,
                         'refresh the pip-window-manager fixture')


@unittest.skipUnless(COMPILER, 'requires a C++ compiler')
class Walk(unittest.TestCase):
    def test_every_window_on_screen_can_be_closed(self):
        with tempfile.TemporaryDirectory() as scratch:
            patched = outcome(Path(scratch), True)
            upstream = outcome(Path(scratch), False)
        self.assertEqual((upstream['refused'], upstream['kept']), ('0', '0'))
        self.assertEqual((patched['refused'], patched['kept']), ('1', '1'))
        self.assertEqual((upstream['accepted'], patched['accepted']), ('1', '0'))
        self.assertEqual((upstream['allowed'], patched['allowed']), ('1', '1'))
        self.assertEqual(
            (upstream['nav_blocked_null'], upstream['nav_blocked_enter'], upstream['nav_blocked_browsers']),
            ('0', '1', '1'),
        )
        self.assertEqual(
            (patched['nav_blocked_null'], patched['nav_blocked_enter'], patched['nav_blocked_browsers'],
             patched['nav_child_destroyed'], patched['nav_kept']),
            ('1', '0', '0', '1', '1'),
        )
        self.assertEqual((patched['nav_manual_browsers'], patched['nav_manual_remaining']), ('1', '0'))
        self.assertEqual((patched['nav_second_browsers'], patched['nav_second_enter']), ('0', '0'))
        self.assertGreater(int(patched['walked']), 1000)
        self.assertEqual((patched['stuck'], patched['first']), ('0', ''))
        self.assertEqual((upstream['stuck'], upstream['first']), ('0', ''))


if __name__ == '__main__':
    unittest.main()
