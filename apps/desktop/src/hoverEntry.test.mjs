import assert from "node:assert/strict";
import test from "node:test";
import { hoverEntry } from "./shims/web/motion/hoverEntry.ts";

const [child, other, portal] = [{}, {}, {}];
const node = { contains: (target) => target === child || target === other };
const over = (target, relatedTarget = {}) => ({ nativeEvent: { relatedTarget }, target });

test("a mouseover counts as an enter only when no enter reached the view, from a known element, inside the view", () => {
  const hover = hoverEntry();
  assert.equal(hover.entersByOver(over(child, null), node), false, "the pointer came from outside the window, so React enters by itself");
  assert.equal(hover.entersByOver(over(portal), node), false, "a portal's child isn't in the view");
  assert.equal(hover.entersByOver(over(child), null), false);
  assert.equal(hover.entersByOver(over(child), node), true);
  assert.equal(hover.entersByOver(over(other, child), node), false, "child to child is no enter");
  hover.left();
  assert.equal(hover.entersByOver(over(child), node), true, "a later over enters again");
});

test("one event enters once, and a later enter always enters", () => {
  const hover = hoverEntry();
  const both = over(child);
  assert.equal(hover.entersByOver(both, node), true);
  assert.equal(hover.enters(both.nativeEvent), false);
  assert.equal(hover.enters({}), true);
});
