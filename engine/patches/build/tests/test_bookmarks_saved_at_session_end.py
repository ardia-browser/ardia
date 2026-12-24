from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-bookmarks-saved-at-session-end.patch'
COMPILER = shutil.which('clang++') or shutil.which('g++')

STUBS = r'''
#include <cassert>
#include <deque>
#include <functional>
#include <iterator>
#include <memory>
#include <string>
#include <utility>
#include <vector>
#define FROM_HERE 0
std::vector<std::string> written;
namespace base {
using OnceClosure = std::function<void()>;
struct RepeatingClosure {
  std::function<void()> run;
  void Run() const { run(); }
  void operator()() const { run(); }
};
template <class F, class A>
OnceClosure BindOnce(F f, A a) { return [=] { f(a); }; }
RepeatingClosure BarrierClosure(size_t count, OnceClosure done) {
  auto left = std::make_shared<size_t>(count);
  return {[=] { assert(*left > 0); if (--*left == 0) done(); }};
}
struct SequencedTaskRunner {
  static inline SequencedTaskRunner* current = nullptr;
  std::deque<OnceClosure> tasks;
  static SequencedTaskRunner* GetCurrentDefault() { assert(current); return current; }
  void PostTask(int, OnceClosure task) { tasks.push_back(std::move(task)); }
  void Run() {
    current = this;
    while (!tasks.empty()) { auto task = std::move(tasks.front()); tasks.pop_front(); task(); }
    current = nullptr;
  }
};
}
struct BookmarkModel;
struct BookmarkStorage {
  std::string name;
  bool pending;
  base::SequencedTaskRunner runner, *backend_task_runner_ = &runner;
  BookmarkStorage(std::string name, bool pending) : name(name), pending(pending) {}
  void WriteBoth() {
    runner.PostTask(FROM_HERE, [this] {
      runner.PostTask(FROM_HERE, [this] { written.push_back(name + " second"); });
      written.push_back(name);
    });
  }
  void SaveNowIfScheduled() { if (std::exchange(pending, false)) WriteBoth(); }
  static void SaveModelNowAndRun(BookmarkModel* model, base::OnceClosure done);
  void SaveNowAndRun(base::OnceClosure done);
};
struct BookmarkModel {
  std::unique_ptr<BookmarkStorage> local_or_syncable_store_, account_store_;
};
'''

MAIN = r'''
int main() {
  for (int stores = 0; stores < 4; ++stores) {
    for (bool pending : {false, true}) {
      for (bool under_way : {false, true}) {
        written.clear();
        BookmarkModel model;
        if (stores & 1) model.local_or_syncable_store_ = std::make_unique<BookmarkStorage>("local", pending);
        if (stores & 2) model.account_store_ = std::make_unique<BookmarkStorage>("account", pending);
        BookmarkStorage* all[] = {model.local_or_syncable_store_.get(), model.account_store_.get()};
        size_t expected = 0;
        for (auto* store : all) {
          if (store && under_way) store->WriteBoth();
          if (store) expected += 2 * (under_way + pending);
        }
        int done = 0;
        size_t when_done = 0;
        BookmarkStorage::SaveModelNowAndRun(&model, [&] { ++done; when_done = written.size(); });
        for (auto* store : all) {
          if (store) { assert(done == 0); store->runner.Run(); }
        }
        assert(done == 1 && when_done == expected && written.size() == expected);
      }
    }
  }
}
'''


def added(path):
    patch = (REPO / 'engine/patches' / NAME).read_text()
    section = patch[patch.index(f'+++ b/{path}\n'):]
    end = section.find('\n--- a/')
    return '\n'.join(line[1:] for line in section[:end if end >= 0 else None].splitlines()[1:] if line.startswith('+'))


def function(text, start):
    begin = text.index(start)
    return text[begin:text.index('\n}\n', begin) + 3]


class BookmarksSavedAtSessionEndTests(unittest.TestCase):
    def test_every_engine_applies_it(self):
        self.assertIn(f'chromium {NAME}', (REPO / 'engine/patches/series').read_text().splitlines())
        self.assertIn(NAME, (REPO / 'scripts/windows/engine/accepted-patches.txt').read_text().splitlines())

    def test_the_session_end_waits_only_for_a_model_that_is_there(self):
        session_end = added('chrome/browser/browser_process_impl.cc')
        self.assertIn('GetForBrowserContextIfExists(profile)', session_end)
        self.assertIn('bookmark_model && bookmark_model->loaded()', session_end)
        self.assertIn('bookmarks_counter->GetRundownClosure()', session_end)
        self.assertIn('kBookmarksTimeout = base::Seconds(1)', session_end)
        self.assertIn('bookmarks_counter->TimedWait(kBookmarksTimeout)', session_end)

    def test_the_file_is_written_at_the_priority_of_the_preferences(self):
        self.assertIn('base::TaskPriority::USER_VISIBLE', added('components/bookmarks/browser/bookmark_storage.cc'))

    @unittest.skipUnless(COMPILER, 'needs a C++ compiler')
    def test_it_reports_once_after_both_files_of_every_store(self):
        code = added('components/bookmarks/browser/bookmark_storage.cc') + '\n'
        source = (STUBS + function(code, 'void BookmarkStorage::SaveModelNowAndRun(')
                  + function(code, 'void BookmarkStorage::SaveNowAndRun(') + MAIN)
        with tempfile.TemporaryDirectory(prefix='ardia-bookmarks-') as root:
            file, binary = Path(root, 'run.cc'), Path(root, 'run')
            file.write_text(source)
            subprocess.run([COMPILER, '-std=c++20', '-Wall', str(file), '-o', str(binary)], check=True)
            subprocess.run([str(binary)], check=True, timeout=10)


if __name__ == '__main__':
    unittest.main()
