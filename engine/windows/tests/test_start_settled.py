from pathlib import Path
import os
import re
import shutil
import subprocess
import tempfile
import unittest

WIN = Path(__file__).resolve().parents[1] / 'src/ardia/win'
WAITS = 'MarkStartSettledBeforeQuit()'

STAND_INS = r"""
#include <cassert>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <string_view>

#include "ardia/win/start_settled.h"

#define LOG(level) if (false) std::cerr
#include <iostream>

std::string Narrow(const std::wstring& wide) { return {wide.begin(), wide.end()}; }
int _wfopen_s(FILE** file, const wchar_t* path, const wchar_t* mode) {
  *file = fopen(Narrow(path).c_str(), Narrow(mode).c_str());
  return *file ? 0 : 1;
}
int fscanf_s(FILE* file, const char* format, int* value, char* note, unsigned) {
  return fscanf(file, format, value, note);
}
constexpr int MOVEFILE_REPLACE_EXISTING = 1;
constexpr int MOVEFILE_WRITE_THROUGH = 2;
bool fail_moves = false;
bool MoveFileExW(const wchar_t* from, const wchar_t* to, int) {
  return !fail_moves && rename(Narrow(from).c_str(), Narrow(to).c_str()) == 0;
}
void CreateDirectoryW(const wchar_t*, void*) {}
void ReleaseMutex(void*) {}

namespace base {
struct CommandLine {
  std::string GetSwitchValueASCII(const char*) const { return ""; }
  void RemoveSwitch(const char*) {}
  void AppendSwitchASCII(const char*, const std::string&) {}
};
bool StringToInt(const std::string&, int*) { return false; }
std::string NumberToString(int value) { return std::to_string(value); }
std::string WideToUTF8(const std::wstring& wide) { return Narrow(wide); }
}

struct Facts {
  int predecessor_wait_ms = -1;
  int unfinished_starts_before = 0;
  bool profile_held_by_another = false;
  std::wstring recovered_to;
};
struct GuardState {
  void* alive = nullptr;
  bool owns_alive = true;
  ardia_win::StartSettled<> start_settled;
  int starts_without_this_one = -1;
  Facts facts;
};
GuardState* current = nullptr;
GuardState& State() { return *current; }

std::wstring folder;
int asides = 0;
int cleared = 0;
std::wstring AppDataDirectory() { return folder; }
std::wstring Joined(const std::wstring& a, const wchar_t* b) { return a + L"/" + b; }
constexpr wchar_t kStartsFile[] = L"launch-starts.txt";
constexpr const char* kWaitedForPreviousSwitch = "waited";
constexpr int kUnfinishedStartsBeforeRecovery = 2;
bool WaitForExitingPredecessor(int, const std::wstring&) { return true; }
int ProfileKey(const std::wstring&) { return 0; }
bool HandsOverToDeElevatedCopy(const base::CommandLine&) { return false; }
bool ProfileHeldByAnotherBrowser(const std::wstring&) { return false; }
void RotateLaunchLog() {}
void AppendLog(const std::string&) {}
std::wstring SetRestoreStateAside(const std::wstring&) { ++asides; return L"aside"; }
int ClearGpuCaches(const std::wstring&) { ++cleared; return 1; }
"""

STARTS = r"""
void Start() {
  delete current;
  current = new GuardState();
  asides = 0;
  cleared = 0;
  base::CommandLine command_line;
  GuardBrowserLaunch(L"profile", &command_line);
}

int main(int, char** argv) {
  folder = std::wstring(argv[1], argv[1] + std::string_view(argv[1]).size());
  for (int start = 0; start < 5; ++start) {
    Start();
    assert(asides == 0);
    assert(cleared == (start ? 1 : 0));
    assert(State().facts.unfinished_starts_before == (start ? 1 : 0));
    assert(MarkStartStoppedByGraphics());
    SettleStart(folder);
  }
  Start();
  assert(asides == 0);
  Start();
  assert(asides == 0 && cleared == 0);
  Start();
  assert(asides == 1 && cleared == 1);
  SettleStart(folder);
  assert(!MarkStartStoppedByGraphics());
  Start();
  assert(asides == 0 && cleared == 0);
  fail_moves = true;
  assert(MarkStartStoppedByGraphics());
  fail_moves = false;
  SettleStart(folder);
  Start();
  assert(State().facts.unfinished_starts_before > 0);
}
"""


def read(name):
    return (WIN / name).read_text()


def function(source, signature):
    start = source.index(signature)
    return source[start:source.index('\n}', start) + 2]


class StartSettledTests(unittest.TestCase):
    def test_only_a_quit_waits_for_the_file(self):
        callers = {str(path.relative_to(WIN)): path.read_text().count(WAITS + ';')
                   for path in WIN.rglob('*.cc') if WAITS in path.read_text() and path.name != 'launch_guard.cc'}
        self.assertEqual(callers, {'main.cc': 2, 'webui/webui_shell.cc': 2})
        main = read('main.cc')
        self.assertIn(WAITS, function(main, 'void QuitApp()'))
        self.assertIn(WAITS, function(main, 'void FailStart('))
        shell = read('webui/webui_shell.cc')
        for signature, leaves in (('void RefuseMissingBundle()', 'QuitApp()'),
                                  ('void RefuseIncompleteMigration(', 'QuitAppWithExitCode(')):
            refuse = function(shell, signature)
            self.assertLess(refuse.index(WAITS), refuse.index(leaves))

    def test_every_caller_says_whether_it_waits(self):
        names = {name for path in WIN.rglob('*') if path.suffix in ('.cc', '.h')
                 for name in re.findall(r'\bMarkStartSettled\w*', path.read_text())}
        self.assertEqual(names, {'MarkStartSettledBeforeQuit', 'MarkStartSettledOnWorker'})
        serve = function(read('main.cc'), '    if (ardia::StartIpcHost(').split('return;')[0]
        self.assertIn('MarkStartSettledOnWorker();', serve)

    def test_the_main_thread_has_to_live_for_15_seconds_and_a_worker_writes(self):
        self.assertRegex(read('main.cc'), re.compile(
            r'base::SequencedTaskRunner::GetCurrentDefault\(\)->PostDelayedTask\(\s*FROM_HERE, '
            r'base::BindOnce\(&MarkStartSettledOnWorker\),\s*base::Seconds\(kStartSettlesAfterSeconds\)\)'))
        self.assertIn('MarkStartSettledOnWorker();', read('webui/webui_host_calls.cc'))

    def test_the_worker_is_never_a_low_priority_one_and_ends_before_the_browser(self):
        worker = function(read('launch_guard.cc'), 'void MarkStartSettledOnWorker()')
        self.assertIn('base::ThreadPool::PostTask(', worker)
        self.assertIn('base::TaskPriority::USER_VISIBLE', worker)
        self.assertIn('base::TaskShutdownBehavior::BLOCK_SHUTDOWN', worker)
        self.assertNotIn('Write', worker)

    def test_starts_that_graphics_stopped_never_set_the_session_aside(self):
        compiler = os.environ.get('CXX') or shutil.which('c++') or shutil.which('clang++')
        if not compiler:
            self.skipTest('a C++ compiler is required')
        guard = read('launch_guard.cc')
        real = [function(guard, signature) for signature in (
            'int NextUnfinishedStarts(', 'int ReadUnfinishedStarts(', 'bool WriteUnfinishedStarts(',
            'void SettleStart(', 'void GuardBrowserLaunch(', 'bool MarkStartStoppedByGraphics(')]
        with tempfile.TemporaryDirectory() as scratch:
            source = Path(scratch) / 'starts.cc'
            binary = Path(scratch) / 'starts'
            source.write_text(STAND_INS + '\n'.join(real) + STARTS)
            built = subprocess.run([compiler, '-std=c++20', '-UNDEBUG', '-I', str(WIN.parents[1]),
                                    str(source), '-o', str(binary)], capture_output=True, text=True)
            self.assertEqual(built.returncode, 0, built.stderr)
            ran = subprocess.run([str(binary), scratch], capture_output=True, text=True)
            self.assertEqual(ran.returncode, 0, ran.stderr)

    def test_every_later_write_goes_through_the_one_gate(self):
        guard = read('launch_guard.cc')
        self.assertEqual(len(re.findall(r'WriteUnfinishedStarts\([^;{]*;', guard)), 3)
        self.assertIn('start_settled.Finish(', function(guard, 'void SettleStart('))
        self.assertIn('start_settled.Finish(', function(guard, 'bool MarkStartStoppedByGraphics('))
        self.assertIn('WriteUnfinishedStarts(starts, next);', function(guard, 'void GuardBrowserLaunch('))


if __name__ == '__main__':
    unittest.main()
