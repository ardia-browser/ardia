import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const profilerPath = "third_party/gpui/gpui/src/profiler.rs";
const actionsPath = "third_party/gpui/gpui/src/profiler/actions.rs";
const scenePath = "third_party/gpui/gpui/src/fast/layers/scene.rs";

function checkProfilerAndClipSprites(source) {
  const profiler = production(source(profilerPath));
  const displayStart = profiler.indexOf("impl std::fmt::Display for TaskStatistics");
  assert.ok(displayStart >= 0, "Display for TaskStatistics exists");
  const fmtBody = functionBody(profiler.slice(displayStart), "fmt") ?? "";
  assert.doesNotMatch(fmtBody, /timing\.location\.column\(\)/);
  assert.equal((fmtBody.match(/timing\.location\.line\(\)/g) ?? []).length, 2);
  const addYield = functionBody(profiler, "add_yield_timing") ?? "";
  assert.doesNotMatch(addYield, /since_spawn\(\)/);
  assert.match(addYield, /\.position_min_by_key\(\|task\| task\.poll_duration\(\)\)/);
  assert.match(addYield, /\.map\(\|task\| task\.poll_duration\(\)\)/);
  const actions = production(source(actionsPath));
  const saveAction = functionBody(actions, "save_action_timing") ?? "";
  assert.match(saveAction, /\.min_by_key\(\|action\| action\.runtime\(\)\)/);
  assert.match(
    saveAction,
    /if self\.longest_runtimes\.is_full\(\) \{\s*self\.runtime_to_beat =/,
  );
  const scene = production(source(scenePath));
  const moveWithClip = functionBody(scene, "move_with_clip") ?? "";
  assert.match(
    moveWithClip,
    /Primitive::MonochromeSprite\(sprite\) => \{[^}]*sprite\.animation = crate::scene::SpriteAnimationId::NONE;/,
  );
}

const changed = (target, from, to) => {
  const original = read(target);
  assert.ok(original.includes(from), `${target} still has ${from}`);
  const mutated = original.replace(from, to);
  return (path) => (path === target ? mutated : read(path));
};

test("profiler ranks polls and actions properly and clip moves clear monochrome sprite animation ids", () => {
  checkProfilerAndClipSprites(read);
  for (const source of [
    changed(profilerPath, "timing.location.line()", "timing.location.column()"),
    changed(
      profilerPath,
      ".position_min_by_key(|task| task.poll_duration())",
      ".position_min_by_key(|task| task.since_spawn())",
    ),
    changed(
      profilerPath,
      ".map(|task| task.poll_duration())",
      ".map(|task| task.since_spawn())",
    ),
    changed(
      actionsPath,
      ".min_by_key(|action| action.runtime())",
      ".min_by_key(|action| runtime >= action.runtime())",
    ),
    changed(
      actionsPath,
      "            if self.longest_runtimes.is_full() {\n                self.runtime_to_beat =",
      "            if true {\n                self.runtime_to_beat =",
    ),
    changed(
      scenePath,
      "            sprite.animation = crate::scene::SpriteAnimationId::NONE;\n",
      "",
    ),
  ]) assert.throws(() => checkProfilerAndClipSprites(source), assert.AssertionError);
});
