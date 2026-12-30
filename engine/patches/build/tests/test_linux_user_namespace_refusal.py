from pathlib import Path
import errno
import os
import shutil
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[4]
SERIES = REPO / 'engine/patches/series'
SOURCE = 'sandbox/linux/services/credentials.cc'
COMPILER = shutil.which('clang++') or shutil.which('g++')

UPSTREAM = r'''void CheckCloneNewUserErrno(int error) {
  PCHECK(error == EPERM || error == EUSERS || error == EINVAL ||
         error == ENOSPC);
}

bool Credentials::CanCreateProcessInNewUserNS() {
#if defined(THREAD_SANITIZER)
  return false;
#else
  uid_t uid;
  gid_t gid;
  if (!GetRESIds(&uid, &gid)) {
    return false;
  }

  const pid_t pid =
      base::ForkWithFlags(CLONE_NEWUSER | SIGCHLD, nullptr, nullptr);

  if (pid == -1) {
    CheckCloneNewUserErrno(errno);
    return false;
  }

  if (pid == 0) {
    if (!SetGidAndUidMaps(gid, uid))
      _exit(kExitFailure);

    CHECK(sandbox::Credentials::DropAllCapabilities());

    if (sys_unshare(CLONE_NEWUSER))
      _exit(kExitFailure);

    _exit(kExitSuccess);
  }

  int status = -1;
  PCHECK(HANDLE_EINTR(waitpid(pid, &status, 0)) == pid);

  DCHECK(WIFEXITED(status) && (WEXITSTATUS(status) == kExitSuccess ||
                               WEXITSTATUS(status) == kExitFailure));

  return WIFEXITED(status) && WEXITSTATUS(status) == kExitSuccess;
#endif
}
'''

HARNESS = r'''#include <errno.h>
#include <signal.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>

#ifndef CLONE_NEWUSER
#define CLONE_NEWUSER 0x10000000
#endif

static int g_refusal = 0;

struct PlogLine {
  int error = errno;
  ~PlogLine() { std::fprintf(stderr, ": %s (%d)\n", std::strerror(error), error); }
  PlogLine& operator<<(const char* text) {
    std::fputs(text, stderr);
    return *this;
  }
};
#define PLOG(severity) PlogLine()
#define PCHECK(condition)                                                                   \
  do {                                                                                      \
    if (!(condition)) {                                                                     \
      std::fprintf(stderr, "%s: Check failed: %s: %s (%d)\n", __func__, #condition,         \
                   std::strerror(errno), errno);                                            \
      std::abort();                                                                         \
    }                                                                                       \
  } while (0)
#define CHECK(condition) PCHECK(condition)
#define DCHECK(condition) PCHECK(condition)
#define HANDLE_EINTR(call) (call)
#define waitpid(pid, status, options) (*(status) = 0, (pid))

namespace base {
pid_t ForkWithFlags(unsigned long, pid_t*, pid_t*) {
  if (g_refusal) {
    errno = g_refusal;
    return -1;
  }
  return 4321;
}
}

namespace sandbox {
int sys_unshare(int) { return 0; }
const int kExitSuccess = 0;
const int kExitFailure = 1;

struct Credentials {
  static bool GetRESIds(uid_t* uid, gid_t* gid) {
    *uid = 1000;
    *gid = 1000;
    return true;
  }
  static bool SetGidAndUidMaps(gid_t, uid_t) { return true; }
  static bool DropAllCapabilities() { return true; }
  static bool CanCreateProcessInNewUserNS();
};

SOURCE
}

int main(int, char** argv) {
  g_refusal = std::atoi(argv[1]);
  std::printf("namespace=%d\n", sandbox::Credentials::CanCreateProcessInNewUserNS());
}
'''


def linux_patches():
    for line in SERIES.read_text().splitlines():
        fields = line.split()
        if len(fields) < 2 or fields[0] != 'chromium':
            continue
        if len(fields) > 2 and 'linux' not in fields[2].split(','):
            continue
        patch = REPO / 'engine/patches' / fields[1]
        if f'+++ b/{SOURCE}\n' in patch.read_text():
            yield patch


def build(scratch):
    source = scratch / 'src' / SOURCE
    source.parent.mkdir(parents=True)
    source.write_text(UPSTREAM)
    env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(scratch))
    for patch in linux_patches():
        subprocess.run(['git', 'apply', f'--include={SOURCE}', str(patch)], cwd=scratch / 'src', check=True,
                       capture_output=True, env=env)
    harness = scratch / 'harness.cc'
    harness.write_text(HARNESS.replace('SOURCE', source.read_text()))
    binary = scratch / 'harness'
    compiled = subprocess.run([COMPILER, '-std=c++20', '-w', '-o', str(binary), str(harness)], capture_output=True,
                              text=True)
    if compiled.returncode:
        raise AssertionError(compiled.stderr)
    return binary


@unittest.skipUnless(COMPILER, 'needs a C++ compiler')
class LinuxUserNamespaceRefusalTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory()
        cls.binary = build(Path(cls.scratch.name))

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def probe(self, refusal):
        return subprocess.run([str(self.binary), str(refusal)], capture_output=True, text=True, timeout=60)

    def assert_answers(self, refusal, answer):
        run = self.probe(refusal)
        self.assertEqual((run.returncode, run.stdout), (0, f'namespace={answer}\n'), run.stderr)
        return run

    def test_a_refusal_chromium_does_not_list_answers_no_and_logs_the_error(self):
        for refusal in (errno.EAGAIN, errno.ENOMEM, errno.EACCES):
            with self.subTest(errno.errorcode[refusal]):
                self.assertIn(f'({refusal})', self.assert_answers(refusal, 0).stderr)

    def test_a_refusal_chromium_lists_still_answers_no(self):
        for refusal in (errno.EPERM, errno.EUSERS, errno.EINVAL, errno.ENOSPC):
            with self.subTest(errno.errorcode[refusal]):
                self.assert_answers(refusal, 0)

    def test_a_working_user_namespace_still_answers_yes(self):
        self.assertEqual(self.assert_answers(0, 1).stderr, '')


if __name__ == '__main__':
    unittest.main()
