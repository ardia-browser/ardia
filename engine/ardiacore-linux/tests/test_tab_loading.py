import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / 'src'
LAYER_SOURCE = SOURCE.parents[1] / 'chromium' / 'src'
HOST = SOURCE / 'ardia/linux/ac_linux_host.cc'
APP_HOST = SOURCE / 'ardia/linux/ac_linux_app_host.cc'


def body(source, signature):
    start = source.index(signature)
    brace = source.index('{', start)
    depth = 1
    end = brace + 1
    while depth:
        depth += (source[end] == '{') - (source[end] == '}')
        end += 1
    return source[start:end]


PRELUDE = r'''
#include <cmath>
#include <cstdio>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <string>
#include <string_view>
#include <variant>
#include <vector>

#include "chrome/browser/ardia/ac_load_signals.h"

#define FROM_HERE 0

namespace base {
struct DictValue {
  std::map<std::string, std::variant<bool, double, std::string>> values;
  void Put(std::string_view key, bool value) { values[std::string(key)] = value; }
  void Put(std::string_view key, double value) { values[std::string(key)] = value; }
  void Put(std::string_view key, const std::string& value) { values[std::string(key)] = value; }
  template <class T> DictValue& Set(std::string_view key, T value) & { Put(key, value); return *this; }
  template <class T> DictValue&& Set(std::string_view key, T value) && { Put(key, value); return std::move(*this); }
  bool Flag(const std::string& key) const { auto found = values.find(key); return found != values.end() && std::get<bool>(found->second); }
  double Number(const std::string& key) const { return std::get<double>(values.at(key)); }
};
template <class T> class WeakPtr {
 public:
  WeakPtr() = default;
  WeakPtr(T* value, std::weak_ptr<bool> alive) : value_(value), alive_(std::move(alive)) {}
  T* get() const { return alive_.expired() ? nullptr : value_; }
  explicit operator bool() const { return get() != nullptr; }
 private:
  T* value_ = nullptr;
  std::weak_ptr<bool> alive_;
};
template <class T> class WeakPtrFactory {
 public:
  explicit WeakPtrFactory(T* value) : value_(value) {}
  WeakPtr<T> GetWeakPtr() { return WeakPtr<T>(value_, alive_); }
 private:
  T* value_;
  std::shared_ptr<bool> alive_ = std::make_shared<bool>(true);
};
template <class C> std::function<void()> BindOnce(void (C::*method)(), WeakPtr<C> target) {
  return [=]() { if (C* object = target.get()) (object->*method)(); };
}
struct SequencedTaskRunner {
  static SequencedTaskRunner* GetCurrentDefault() { static SequencedTaskRunner runner; return &runner; }
  std::vector<std::function<void()>> tasks;
  void PostTask(int, std::function<void()> task) { tasks.push_back(std::move(task)); }
};
struct Time {
  static Time Now() { return Time(); }
  long long InMillisecondsSinceUnixEpoch() const { return 1763112345678; }
};
}

namespace net {
struct HttpResponseHeaders {
  int response_code() const { return 200; }
};
}

struct GURL {
  std::string value;
  const std::string& spec() const { return value; }
  bool is_valid() const { return !value.empty(); }
};

namespace content {
struct NavigationController {
  bool back = false;
  bool forward = false;
  bool CanGoBack() const { return back; }
  bool CanGoForward() const { return forward; }
};
struct WebContents {
  NavigationController controller;
  bool shows_loading_ui = false;
  GURL visible{"https://speedometer.test/"};
  GURL committed{"https://speedometer.test/"};
  std::string title = "Speedometer";
  NavigationController& GetController() { return controller; }
  bool ShouldShowLoadingUI() const { return shows_loading_ui; }
  const GURL& GetVisibleURL() const { return visible; }
  const GURL& GetLastCommittedURL() const { return committed; }
  std::string GetTitle() const { return title; }
};
struct NavigationHandle {
  bool primary = true;
  bool committed = true;
  bool same_document = false;
  bool IsInPrimaryMainFrame() const { return primary; }
  bool HasCommitted() const { return committed; }
  bool IsSameDocument() const { return same_document; }
  const net::HttpResponseHeaders* GetResponseHeaders() const { return nullptr; }
};
}

using Log = std::vector<std::string>;

std::string Number(double value) {
  char text[32];
  std::snprintf(text, sizeof(text), "%g", value);
  return text;
}

struct Owner {
  bool ReportsCommits() const { return false; }
};

struct Commits {
  int notes = 0;
  void Note(double, int) { ++notes; }
  void Report(base::DictValue&) const {}
};

class TabBinding;

struct Page {
  TabBinding* binding = nullptr;
  Log* log = nullptr;
  bool EmitNavigation();
};

class TabBinding {
 public:
  TabBinding(content::WebContents* contents, Log* log) : contents_(contents), log_(log) {
    page_ = std::make_unique<Page>();
    page_->binding = this;
    page_->log = log;
  }
  base::DictValue Navigation() const;
  void ReportNavigation();
  void ReportLoadingChange();
  void DidFinishNavigation(content::NavigationHandle* handle);
  void DidStartLoading();
  void DidStopLoading();
  void LoadProgressChanged(double progress);
  void ReportPresentation(std::string name, base::DictValue data) { log_->push_back(name + ":" + Number(data.Number("progress"))); }
  void ReportWoke() {}
  base::WeakPtr<TabBinding> GetWeakPtr() { return weak_factory_.GetWeakPtr(); }
  content::WebContents* contents_;
  Log* log_;
  Owner* owner_ = nullptr;
  bool wake_ready_pending = false;
  Commits commits_;
  mutable ardia::LoadSignals reported_;
  std::unique_ptr<Page> page_;
  base::WeakPtrFactory<TabBinding> weak_factory_{this};
};

bool Page::EmitNavigation() {
  const base::DictValue state = binding->Navigation();
  log->push_back(std::string("nav:L") + (state.Flag("isLoading") ? "1" : "0") +
                 "B" + (state.Flag("canGoBack") ? "1" : "0") +
                 "F" + (state.Flag("canGoForward") ? "1" : "0"));
  return true;
}

class AppTabObserver {
 public:
  AppTabObserver(content::WebContents* contents, Log* log) : contents_(contents), log_(log) {}
  content::WebContents* web_contents() const { return contents_; }
  void NoteNavigation() {
    log_->push_back("nav");
    load_signals_.NoteLoadingUi(contents_->ShouldShowLoadingUI());
    load_signals_.NoteHistory(contents_->controller.CanGoBack(), contents_->controller.CanGoForward());
  }
  void Send(std::string_view name, base::DictValue data) { log_->push_back(std::string(name) + ":" + Number(data.Number("progress"))); }
  void LoadProgressChanged(double progress);
  void NoteHistoryChange();
  content::WebContents* contents_;
  Log* log_;
  ardia::LoadSignals load_signals_;
};
'''

TESTS = r'''
int failures = 0;

void Expect(bool ok, const char* what) {
  if (!ok) {
    std::printf("FAIL %s\n", what);
    ++failures;
  }
}

std::string Joined(const Log& log) {
  std::string text;
  for (const std::string& entry : log) text += entry + " ";
  return text;
}

void ExpectLog(const Log& log, const Log& expected, const char* what) {
  if (log != expected) std::printf("  got: %s\n  want: %s\n", Joined(log).c_str(), Joined(expected).c_str());
  Expect(log == expected, what);
}

struct World {
  content::WebContents contents;
  Log log;
  TabBinding binding{&contents, &log};
  World() {
    binding.Navigation();
  }
};

void SubframeStormStaysQuiet() {
  World w;
  content::NavigationHandle subframe;
  subframe.primary = false;
  for (int run = 0; run < 200; ++run) {
    w.binding.DidStartLoading();
    w.binding.LoadProgressChanged(0.4);
    w.binding.DidFinishNavigation(&subframe);
    w.binding.DidStopLoading();
  }
  ExpectLog(w.log, {}, "two hundred iframe loads report nothing");
}

void TopFrameFinishesWhileAnIframeKeepsLoading() {
  World w;
  w.contents.shows_loading_ui = true;
  w.binding.DidStartLoading();
  w.binding.LoadProgressChanged(0.1);
  w.binding.LoadProgressChanged(0.1);
  w.binding.LoadProgressChanged(0.5);
  w.contents.controller.back = true;
  content::NavigationHandle main_frame;
  w.binding.DidFinishNavigation(&main_frame);
  w.contents.shows_loading_ui = false;
  w.binding.LoadProgressChanged(1.0);
  w.binding.DidStopLoading();
  ExpectLog(w.log, {"nav:L1B0F0", "progress:0.1", "progress:0.5", "nav:L1B1F0", "progress:1", "nav:L0B1F0"},
            "the final progress lands before the loading UI turns off while an iframe still loads");
}

void TopFrameNavigationPromotesAnIframeLoad() {
  World w;
  w.binding.DidStartLoading();
  w.contents.shows_loading_ui = true;
  w.binding.LoadProgressChanged(0.1);
  ExpectLog(w.log, {"nav:L1B0F0", "progress:0.1"}, "a top-frame navigation during an iframe load shows the loading UI");
}

void InvalidProgressIsDropped() {
  World w;
  w.contents.shows_loading_ui = true;
  w.binding.DidStartLoading();
  w.binding.LoadProgressChanged(std::numeric_limits<double>::quiet_NaN());
  w.binding.LoadProgressChanged(std::numeric_limits<double>::quiet_NaN());
  w.binding.LoadProgressChanged(std::numeric_limits<double>::infinity());
  w.binding.LoadProgressChanged(1.7);
  w.binding.LoadProgressChanged(4.0);
  w.binding.LoadProgressChanged(-3.0);
  ExpectLog(w.log, {"nav:L1B0F0", "progress:1", "progress:0"}, "NaN and infinity are dropped, out-of-range progress is clamped once");
}

void IframeHistoryReachesTheHost() {
  World w;
  content::NavigationHandle subframe;
  subframe.primary = false;
  w.contents.controller.back = true;
  w.binding.DidFinishNavigation(&subframe);
  w.binding.DidFinishNavigation(&subframe);
  content::NavigationHandle unfinished = subframe;
  unfinished.committed = false;
  w.contents.controller.forward = true;
  w.binding.DidFinishNavigation(&unfinished);
  ExpectLog(w.log, {"nav:L0B1F0"}, "an iframe commit that adds history reports it once, an uncommitted one never");
  w.binding.DidStopLoading();
  ExpectLog(w.log, {"nav:L0B1F0", "nav:L0B1F1"}, "the next load edge still reports history the iframe changed");
}

void AppHostFollowsTheLoadingUi() {
  content::WebContents contents;
  Log log;
  AppTabObserver observer(&contents, &log);
  observer.NoteNavigation();
  log.clear();
  observer.LoadProgressChanged(0.3);
  contents.shows_loading_ui = true;
  observer.LoadProgressChanged(0.2);
  observer.LoadProgressChanged(std::numeric_limits<double>::quiet_NaN());
  observer.LoadProgressChanged(0.2);
  contents.shows_loading_ui = false;
  observer.LoadProgressChanged(1.0);
  ExpectLog(log, {"nav", "progress:0.2", "nav", "progress:1"},
            "the app host reports the loading UI turning on and off from progress, with the final progress");
  log.clear();
  contents.controller.back = true;
  observer.NoteHistoryChange();
  observer.NoteHistoryChange();
  ExpectLog(log, {"nav"}, "the app host reports an iframe's history change once");
}

int main() {
  SubframeStormStaysQuiet();
  TopFrameFinishesWhileAnIframeKeepsLoading();
  TopFrameNavigationPromotesAnIframeLoad();
  InvalidProgressIsDropped();
  IframeHistoryReachesTheHost();
  AppHostFollowsTheLoadingUi();
  if (failures) return 1;
  std::printf("tab loading scenarios passed\n");
  return 0;
}
'''


@unittest.skipUnless(shutil.which(os.environ.get('CXX', 'c++')), 'a C++ compiler is required')
class TabLoadingTests(unittest.TestCase):
    def test_loading_progress_and_history_follow_the_top_frame(self):
        host = HOST.read_text()
        app_host = APP_HOST.read_text()
        methods = [body(host, 'base::DictValue TabBinding::Navigation() const')]
        methods += [body(host, 'void TabBinding::' + name + '(') for name in [
            'ReportNavigation', 'ReportLoadingChange', 'DidFinishNavigation', 'DidStartLoading', 'DidStopLoading',
            'LoadProgressChanged']]
        methods += [body(app_host, 'void AppTabObserver::' + name + '(') for name in ['LoadProgressChanged', 'NoteHistoryChange']]
        with tempfile.TemporaryDirectory(prefix='ardia-tab-loading-') as directory:
            test = Path(directory) / 'loading.cc'
            test.write_text(PRELUDE + '\n'.join(methods) + TESTS)
            binary = Path(directory) / 'loading'
            build = subprocess.run([os.environ.get('CXX', 'c++'), '-std=c++20', '-Wall', '-Wextra', '-Werror', '-g',
                                    '-fsanitize=address,undefined', '-fno-omit-frame-pointer',
                                    '-I', str(LAYER_SOURCE), str(test), '-o', str(binary)],
                                   capture_output=True, text=True, timeout=120)
            self.assertEqual(build.returncode, 0, build.stderr)
            result = subprocess.run([str(binary)], capture_output=True, text=True, timeout=30,
                                    env={**os.environ, 'UBSAN_OPTIONS': 'halt_on_error=1'})
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn('tab loading scenarios passed', result.stdout)

    def test_the_app_host_wires_subframe_history_and_sends_what_it_caches(self):
        app_host = APP_HOST.read_text()
        finished = body(app_host, 'void AppTabObserver::DidFinishNavigation(')
        self.assertRegex(finished, r'if \(!handle->IsInPrimaryMainFrame\(\)\) \{\s*if \(handle->HasCommitted\(\)\) \{\s*NoteHistoryChange\(\);')
        sent = body(app_host, 'void AppTabObserver::SendNavigation(')
        self.assertIn('load_signals_.NoteLoadingUi(shows_loading_ui);', sent)
        self.assertIn('load_signals_.NoteHistory(controller.CanGoBack(), controller.CanGoForward());', sent)
        self.assertIn('data.Set("isLoading", shows_loading_ui);', sent)


if __name__ == '__main__':
    unittest.main()
