import assert from "node:assert/strict";
import { test } from "node:test";
import { windowButtonChoices, windowButtonDescription, windowButtonSearchDescription } from "./windowButtonCopy.ts";

const linux = await import("../../lib/platformChrome.desktop.ts");

test("the Mac picker offers Native and Hidden with Mac copy, while Linux keeps all three choices and its copy", () => {
  assert.deepEqual(windowButtonChoices(), [
    { value: "native", title: "Native" },
    { value: "hidden", title: "Hidden" },
  ]);
  assert.equal(windowButtonDescription("native"), "Close, minimize and zoom at the top left.");
  assert.equal(windowButtonDescription("hidden"), "No window buttons and no space kept for them.");
  assert.equal(windowButtonSearchDescription(), "Native traffic lights, or none.");
  assert.deepEqual(windowButtonChoices(linux.WINDOW_BUTTON_STYLES), [
    { value: "native", title: "Native" },
    { value: "trafficLights", title: "Traffic lights" },
    { value: "hidden", title: "Hidden" },
  ]);
  assert.equal(windowButtonDescription("native", linux.WINDOW_BUTTON_STYLES), "Follows your desktop's button layout.");
  assert.equal(windowButtonDescription("trafficLights", linux.WINDOW_BUTTON_STYLES), "Close, minimize and maximize at the top left.");
  assert.equal(windowButtonDescription("hidden", linux.WINDOW_BUTTON_STYLES), "No window buttons; keeps the menu button in the header.");
  assert.equal(windowButtonSearchDescription(linux.WINDOW_BUTTON_STYLES), "Native, traffic lights, or none.");
});
