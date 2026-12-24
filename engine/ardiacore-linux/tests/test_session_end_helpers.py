import pathlib
import shutil
import subprocess
import tempfile
import unittest
from support import ROOT

PATCHES = ROOT.parent / 'patches'
NAME = 'chromium-linux-session-end-helpers.patch'
COMPILER = shutil.which('clang++') or shutil.which('g++')

STUBS = r'''
#include <atomic>
#include <cassert>
#include <cerrno>
#include <deque>
#include <functional>
#include <iostream>
#include <string>
#include <utility>
#define BUILDFLAG(flag) BUILDFLAG_##flag
#define BUILDFLAG_IS_WIN 0
#define FROM_HERE 0
#define PLOG(severity) std::cerr
int g_reports = 0, g_key = 0;
bool g_shutting_down = false, g_has_runner = true;
#define SCOPED_CRASH_KEY_NUMBER(category, name, data) \
  assert(std::string(category) + "-" + name == "zygote-send_error_10s_ago"); g_key = (data)
namespace base {
struct TimeDelta { int seconds; };
constexpr TimeDelta Seconds(int seconds) { return {seconds}; }
namespace debug { void DumpWithoutCrashing() { ++g_reports; } }
template <class F, class... A>
std::function<void()> BindOnce(F f, A... a) { return [=] { f(a...); }; }
struct SequencedTaskRunner {
  std::deque<std::pair<int, std::function<void()>>> tasks;
  static bool HasCurrentDefault() { return g_has_runner; }
  static SequencedTaskRunner* GetCurrentDefault() { static SequencedTaskRunner runner; return &runner; }
  void PostDelayedTask(int, std::function<void()> task, TimeDelta delay) { tasks.push_back({delay.seconds, task}); }
};
}
struct Browser { bool IsShuttingDown() { return g_shutting_down; } };
struct Client { Browser* browser() { static Browser browser; return &browser; } };
Client* GetContentClient() { static Client client; return &client; }
struct GpuProcessHost { static bool IsSessionEnding(); };
'''

FAILED_SEND = r'''
void FailedSend() {
  errno = 32;
  {
    {
%s
}
'''

MAIN = r'''
int main(int, char** argv) {
  auto& tasks = base::SequencedTaskRunner::GetCurrentDefault()->tasks;
  for (bool ending : {false, true, false}) {
    g_shutting_down = ending;
    assert(GpuProcessHost::IsSessionEnding() == ending);
  }
  g_has_runner = std::string(argv[1]) == "runner";
  FailedSend();
  FailedSend();
  if (!g_has_runner) {
    assert(tasks.empty() && g_reports == 1 && g_key == 32);
    return 0;
  }
  assert(g_reports == 0 && tasks.size() == 1 && tasks[0].first == 10);
  errno = 0;
  tasks[0].second();
  assert(g_reports == 1 && g_key == 32);
  FailedSend();
  assert(tasks.size() == 1 && g_reports == 1);
}
'''


def after(path):
    patch = (PATCHES / NAME).read_text()
    section = patch[patch.index(f'+++ b/{path}\n'):]
    end = section.find('\n--- a/')
    lines = section[:end if end >= 0 else None].splitlines()[1:]
    return '\n'.join(line[1:] for line in lines if line.startswith((' ', '+')))


def between(text, start, end):
    begin = text.index(start)
    return text[begin:text.index(end, begin)]


class SessionEndHelpersTests(unittest.TestCase):
    def test_only_linux_applies_it(self):
        series = (PATCHES / 'series').read_text().splitlines()
        self.assertEqual([line for line in series if NAME in line], [f'chromium {NAME} linux'])

    @unittest.skipUnless(COMPILER, 'needs a C++ compiler')
    def test_an_ending_browser_counts_no_lost_helper_and_a_running_one_reports_it_once(self):
        gpu = after('content/browser/gpu/gpu_process_host.cc')
        zygote = after('content/common/zygote/zygote_communication_linux.cc')
        session = between(gpu, 'bool GpuProcessHost::IsSessionEnding()', '#endif') + '#endif\n}\n'
        report = between(zygote, 'namespace {', 'ZygoteCommunication::ZygoteCommunication(')
        failed = between(zygote, '      const int send_error = errno;', 'ReportLostZygoteIfStillRunning(send_error);')
        failed += 'ReportLostZygoteIfStillRunning(send_error);\n    }\n  }'
        source = STUBS.replace('#define BUILDFLAG_IS_WIN 0', '#define BUILDFLAG_IS_WIN 0\n#define BUILDFLAG_IS_LINUX 1')
        with tempfile.TemporaryDirectory(prefix='ardia-session-end-') as root:
            code, binary = pathlib.Path(root, 'run.cc'), pathlib.Path(root, 'run')
            code.write_text(source + session + report + FAILED_SEND % failed + MAIN)
            subprocess.run([COMPILER, '-std=c++20', str(code), '-o', str(binary)], check=True)
            for runner in ('runner', 'none'):
                with self.subTest(runner):
                    subprocess.run([str(binary), runner], check=True, timeout=10, capture_output=True)


if __name__ == '__main__':
    unittest.main()
