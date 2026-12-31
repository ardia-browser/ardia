import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

test("a Mac without free file descriptors fails one helper launch, not the browser (#20227)", () => {
  const name = "chromium-mac-sandbox-pipe-failure.patch";
  assert.match(read("engine/patches/series"), new RegExp(`^chromium ${name} mac$`, "m"));
  const patch = read(`engine/patches/${name}`);
  assert.match(patch, /^-\s+logging::PFatal\("SeatbeltExecClient: pipe failed"\);$/m);
  assert.match(patch, /^\+\s+pipe_\[0\] = pipe_\[1\] = -1;$/m, "the launcher refuses a sandboxed launch whose pipe is negative");
});
