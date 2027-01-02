import pathlib
import re
import shutil
import tempfile
import unittest

from sanitized_scenarios import build_and_run


TESTS = pathlib.Path(__file__).resolve().parent
STUBS = TESTS / "renderer_memory"
CHROMIUM = TESTS.parents[3]
CORE = TESTS.parents[5] / "core/src"
OBSERVER = CORE / "ardia/core/renderer/ac_render_thread_observer.h"
BROWSER = TESTS.parent / "ac_memory_mac.cc"


@unittest.skipUnless(shutil.which("clang++"), "clang++ is required")
class RendererMemoryTests(unittest.TestCase):
    def test_showing_a_frame_cancels_renderer_reclamation(self):
        client = OBSERVER.with_name("ac_content_renderer_client.cc").read_text()
        self.assertRegex(client, r"void WasShown\(\) override\s*\{\s*ACRenderThreadObserver::CancelPendingTrim\(\);")

    def test_only_idle_renderers_reclaim_memory_on_a_worker(self):
        for enabled in (True, False):
            with self.subTest(partition_alloc=enabled), tempfile.TemporaryDirectory(prefix="ardia-renderer-trim-") as scratch:
                headers = pathlib.Path(scratch) / "headers"
                names = {"malloc/malloc.h", "partition_alloc/buildflags.h"}
                for source in (BROWSER, OBSERVER):
                    names.update(re.findall(r'^#include "([^"]+)"', source.read_text(), re.MULTILINE))
                for name in names:
                    if (CHROMIUM / name).exists() or (CORE / name).exists():
                        continue
                    header = headers / name
                    header.parent.mkdir(parents=True, exist_ok=True)
                    header.write_text('#include "fake_chromium.h"\n')
                (headers / "partition_alloc/buildflags.h").write_text(f"#define PA_BUILDFLAG(flag) {int(enabled)}\n")
                if not enabled:
                    (headers / "partition_alloc/memory_reclaimer.h").write_text("#error PartitionAlloc is disabled\n")
                build_and_run(self, [BROWSER, STUBS / "scenarios.cc"], [headers, STUBS, CHROMIUM, CORE],
                              "renderer memory scenarios passed", scratch)


if __name__ == "__main__":
    unittest.main()
