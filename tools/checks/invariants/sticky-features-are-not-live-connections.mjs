import assert from "node:assert/strict";
import { globSync } from "node:fs";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const added = (patch) => patch.split("\n").filter((line) => line.startsWith("+")).join("\n");

test("engine code never takes a sticky scheduler feature for something still open", () => {
  const paths = globSync(["engine/**/*.{cc,mm,h}", "engine/patches/*.patch"], { cwd: root })
    .map((file) => file.replaceAll("\\", "/"))
    .filter((file) => !/\/tests?\//.test(file));
  assert.ok(paths.includes("engine/patches/chromium-freeze-spares-live-connections.patch"), "it reads the patches");
  const reading = paths.filter((path) => {
    const code = path.endsWith(".patch") ? added(read(path)) : read(path);
    return /\b(?:WebSchedulerTrackedFeature|Feature)::\s*k\w+Sticky\b/.test(code);
  });
  assert.deepEqual(reading, [], "Blink's sticky features stay set until the page navigates, long after a connection closed: read a feature that is released when it closes");
});
