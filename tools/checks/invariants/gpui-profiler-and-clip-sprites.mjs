import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const scenePath = "third_party/gpui/gpui/src/fast/layers/scene.rs";

function checkClipSprites(source) {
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

test("clip moves clear monochrome sprite animation ids", () => {
  checkClipSprites(read);
  for (const source of [
    changed(
      scenePath,
      "            sprite.animation = crate::scene::SpriteAnimationId::NONE;\n",
      "",
    ),
  ]) assert.throws(() => checkClipSprites(source), assert.AssertionError);
});
