import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

test("a Mac without free file descriptors fails one launch and keeps the network service sandboxed (#20227)", () => {
  const name = "chromium-mac-sandbox-pipe-failure.patch";
  assert.match(read("engine/patches/series"), new RegExp(`^chromium ${name} mac$`, "m"));
  const patch = read(`engine/patches/${name}`);
  assert.match(patch, /^-\s+logging::PFatal\("SeatbeltExecClient: pipe failed"\);$/m);
  const added = patch.split("\n").filter((line) => /^\+(?!\+\+ )/.test(line)).map((line) => line.slice(1)).join("\n");
  assert.match(added, /logging::PError\("SeatbeltExecClient: pipe failed"\);\s*pipe_\[0\] = pipe_\[1\] = -1;/, "a failed pipe is reported and left invalid");
  assert.doesNotMatch(added, /Fatal|\bFATAL\b|\bP?CHECK\b|\babort\b/, "nothing here may stop the browser");
  assert.match(added, /mach_ports_for_rendezvous[^]*\.Destroy\(\);/, "a refused launch frees the ports it collected");
  assert.match(added, /while \(!HasSpareFileDescriptors\(\)\) \{\s*if \(base::TimeTicks::Now\(\) - init_start_time_ > base::Seconds\(1\)\) \{[^}]*refused_without_descriptors_ = true;\s*return false;\s*\}\s*base::PlatformThread::Sleep/, "a shortage waits before it refuses, so a service that starts again at once can't spin");
  assert.match(added, /if \(!process\.process\.IsValid\(\)\) \{\s*base::PlatformThread::Sleep/, "nor can one that fails for another reason");
  assert.match(added, /if \(refused_without_descriptors_ \|\| !HasSpareFileDescriptors\(\)\) \{\s*launch_result = kHelperNeverStartedErrorCode;/);
  assert.match(added, /: kHelperNeverStartedErrorCode;/, "a process that never started isn't a sandbox problem");
  assert.match(added, /if \(info\.exit_code == content::kHelperNeverStartedErrorCode\) \{\s*return;/, "the network service keeps its sandbox");
});
