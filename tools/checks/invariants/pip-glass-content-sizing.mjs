import assert from "node:assert/strict";
import { test } from "node:test";
import { block, readCode } from "../../../scripts/lib/gpui-source.mjs";

test("PiP restores frame sizing when moving content out of Liquid Glass (#20488)", () => {
  const controls = readCode("engine/chromium/src/chrome/browser/ardia/pip/ac_pip_glass_controls_mac.mm");
  const swap = block(controls, /- \(void\)useMaterial:([\s\S]*?)\n\}/, "PiP material change");
  for (const [, view] of swap.matchAll(/\bsetContentView:\s*(\w+)\s*\]/g)) {
    if (swap.includes(`[self addSubview:${view}]`)) {
      assert.ok(swap.includes(`${view}.translatesAutoresizingMaskIntoConstraints = YES`),
        `AppKit disables autoresizing mask translation for glass content. Restore it when reusing ${view} as a frame-sized subview.`);
    }
  }
});
