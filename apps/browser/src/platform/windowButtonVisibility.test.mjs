import assert from "node:assert/strict";
import { test } from "node:test";
import { windows } from "../test-native/shell.ts";
import { setWindowButtonsHidden } from "./windowButtonVisibility.ts";
import { setWindowButtonsHidden as setDesktopWindowButtonsHidden } from "./windowButtonVisibility.desktop.ts";

test("the Mac seam applies native visibility while the desktop seam leaves the host untouched", async () => {
  const before = windows.buttonsHidden;
  try {
    await setDesktopWindowButtonsHidden(!before);
    assert.equal(windows.buttonsHidden, before);
    await setWindowButtonsHidden(!before);
    assert.equal(windows.buttonsHidden, !before);
  } finally {
    windows.buttonsHidden = before;
  }
});
