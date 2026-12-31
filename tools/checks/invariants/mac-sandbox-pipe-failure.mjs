import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

test("a Mac without free file descriptors fails one helper launch, not the browser (#20227)", () => {
  const name = "chromium-mac-sandbox-pipe-failure.patch";
  assert.match(read("engine/patches/series"), new RegExp(`^chromium ${name} mac$`, "m"));
  const patch = read(`engine/patches/${name}`);
  assert.match(patch, /^-\s+logging::PFatal\("SeatbeltExecClient: pipe failed"\);$/m);
  const added = patch.split("\n").filter((line) => /^\+(?!\+\+ )/.test(line)).join("\n");
  assert.match(added, /logging::PError\("SeatbeltExecClient: pipe failed"\);\s*\+\s*pipe_\[0\] = pipe_\[1\] = -1;/, "a failed pipe is reported and left invalid");
  assert.doesNotMatch(added, /Fatal|\bFATAL\b|\bP?CHECK\b|\babort\b/, "nothing here may stop the browser");
  assert.match(added, /mach_ports_for_rendezvous[^]*\.Destroy\(\);/, "a refused launch frees the ports it collected");
});
