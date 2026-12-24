from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
NAME = 'chromium-linux-zygote-exits-with-browser.patch'
PATCH = REPO / 'engine/patches' / NAME

FIXTURE = r"""
#include <sys/socket.h>
#include <unistd.h>

#include <cerrno>
#include <cstdlib>
#include <iostream>
#include <string_view>

constexpr int RESULT_CODE_NORMAL_EXIT = 0;
#define PCHECK(condition) if (!(condition)) std::abort(); else std::cerr

int main(int, char** argv) {
  const std::string_view browser = argv[1];
  int sockets[2];
  if (socketpair(AF_UNIX, SOCK_SEQPACKET, 0, sockets) != 0) return 2;
  if (browser == "gone-with-unread-boot-message" && send(sockets[0], "boot", 4, MSG_NOSIGNAL) != 4) return 2;
  if (browser.starts_with("gone")) close(sockets[1]);
  if (browser == "bad-descriptor") close(sockets[0]);
  const bool r = send(sockets[0], "hello", 5, MSG_NOSIGNAL) == 5;
  const int expected = browser == "gone" ? EPIPE : browser == "gone-with-unread-boot-message" ? ECONNRESET : browser == "bad-descriptor" ? EBADF : 0;
  if (!r && errno != expected) return 3;
@LINES@
  return 42;
}
"""


class LinuxZygoteExitsWithBrowserTests(unittest.TestCase):
    def outcomes(self, lines):
        compiler = shutil.which('c++') or shutil.which('clang++')
        self.assertIsNotNone(compiler, 'needs a C++ compiler')
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / 'hello.cc'
            source.write_text(FIXTURE.replace('@LINES@', '\n'.join(lines)))
            binary = Path(directory) / 'hello'
            subprocess.run([compiler, '-std=c++20', source, '-o', binary], check=True)
            browsers = ('running', 'gone', 'gone-with-unread-boot-message', 'bad-descriptor')
            return {browser: subprocess.run(['bash', '-c', 'ulimit -c 0; exec "$@"', 'bash', binary, browser]).returncode for browser in browsers}

    def hello_lines(self, markers):
        lines = [line[1:] for line in PATCH.read_text().splitlines() if line.startswith(markers) and not line.startswith(('+++', '---'))]
        start = lines.index('#else') + 1
        return lines[start:lines.index('#endif', start)]

    def test_only_linux_gets_the_patch(self):
        self.assertIn(f'chromium {NAME} linux', (REPO / 'engine/patches/series').read_text().splitlines())

    def test_a_zygote_whose_browser_is_gone_exits_without_a_crash(self):
        self.assertEqual(self.outcomes(self.hello_lines((' ', '+'))), {
            'running': 42, 'gone': 0, 'gone-with-unread-boot-message': 0, 'bad-descriptor': -signal.SIGABRT})

    def test_without_the_patch_it_crashes(self):
        self.assertEqual(self.outcomes(self.hello_lines((' ', '-'))), {
            'running': 42, 'gone': -signal.SIGABRT, 'gone-with-unread-boot-message': -signal.SIGABRT, 'bad-descriptor': -signal.SIGABRT})


if __name__ == '__main__':
    unittest.main()
