import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[4]
PATCH = ROOT / "engine/patches/chromium-persist-fresh-site-data.patch"


class FreshCookieCommitScheduleTest(unittest.TestCase):
    def test_accelerated_mutation_is_independent_of_metadata_and_batch_flush(self):
        source = "\n".join(line[1:] for line in PATCH.read_text().splitlines()
                           if line.startswith("+") and not line.startswith("+++"))
        scheduled_commit = re.search(r"^class ScheduledCookieCommit \{.*?^\};",
                                     source, re.MULTILINE | re.DOTALL)
        self.assertIsNotNone(scheduled_commit)
        self.assertIn("scheduled_commit_.Plan(accelerated)", source)
        self.assertIn("scheduled_commit_.OnTimerFired(kind)", source)
        self.assertIn("accelerated ? kWriteCommitInterval : kCommitInterval", source)
        compiler = shutil.which(os.environ.get("CXX", "c++"))
        self.assertIsNotNone(compiler)
        program = """#include <cassert>
%s
int main() {
  using Kind = ScheduledCookieCommit::Kind;
  ScheduledCookieCommit schedule;
  assert(schedule.Plan(false) == Kind::kAccessTime);
  assert(schedule.Plan(false) == Kind::kNone);
  assert(schedule.Plan(true) == Kind::kMutation);
  for (int i = 0; i < 1024; ++i) {
    assert(schedule.Plan(true) == Kind::kNone);
    assert(schedule.Plan(false) == Kind::kNone);
  }
  schedule.OnTimerFired(Kind::kAccessTime);
  assert(schedule.Plan(true) == Kind::kNone);
  assert(schedule.Plan(false) == Kind::kNone);
  schedule.OnTimerFired(Kind::kMutation);
  assert(schedule.Plan(true) == Kind::kMutation);
  schedule.OnTimerFired(Kind::kMutation);
  assert(schedule.Plan(false) == Kind::kAccessTime);
}
""" % scheduled_commit.group()
        with tempfile.TemporaryDirectory(prefix="ardia-cookie-schedule-") as tmp:
            binary = str(Path(tmp) / "schedule")
            subprocess.run([compiler, "-std=c++17", "-Wall", "-Werror",
                            "-x", "c++", "-", "-o", binary],
                           input=program, text=True, check=True, timeout=30)
            subprocess.run([binary], check=True, timeout=5)


if __name__ == "__main__":
    unittest.main()
