import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read, ui } from "../../../scripts/lib/gpui-source.mjs";

const startsFirst = (body) => /slide_before_profile_switch\(&?action, cx\);[\s}]*(?:self\.host\.dispatch\(action\);|let Some\(msg\) = msg\.deliver\([^;]*?else \{)\s*self\.on_store\([^;]*;\s*self\.undo_refused_slide\(slide\);/.test(body);

test("a window starts a profile's slide before it asks for the switch, so the rest of the work waits for the slide", () => {
  const source = maskLiterals(production(read(`${ui}/window/browser_window.rs`)));
  const dispatch = functionBody(source, "dispatch") ?? "";
  assert.ok(startsFirst(dispatch));
  assert.ok(startsFirst(functionBody(source, "handle") ?? ""), "the profile menu's switches arrive as messages");
  const slide = "let slide = self.slide_before_profile_switch(&action, cx);";
  assert.ok(!startsFirst(dispatch.replace(slide, "").replace("self.undo_refused_slide", `${slide} self.undo_refused_slide`)));
});
