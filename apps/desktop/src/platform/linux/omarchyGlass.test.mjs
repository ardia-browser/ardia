import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { omarchyGlassBehindWindow, omarchyGlassyActive } from "./omarchyGlass.ts";

test("Omarchy Glassy needs a regular window-glassy marker and no window-opaque entry", () => {
  assert.equal(omarchyGlassyActive("regular", "missing"), true);
  for (const glassy of ["missing", "other"]) for (const opaque of ["missing", "regular", "other"]) assert.equal(omarchyGlassyActive(glassy, opaque), false, `${glassy}/${opaque}`);
  for (const opaque of ["regular", "other"]) assert.equal(omarchyGlassyActive("regular", opaque), false, `opaque ${opaque}`);
});

test("behind-window glass is Omarchy on Wayland only", () => {
  assert.equal(omarchyGlassBehindWindow(true, true, "regular", "missing"), true);
  assert.equal(omarchyGlassBehindWindow(false, true, "regular", "missing"), false);
  assert.equal(omarchyGlassBehindWindow(true, false, "regular", "missing"), false);
});

test("the native detector uses only marker metadata and fails closed", () => {
  const source = readFileSync(new URL("../../../../../engine/ardiacore-linux/src/ardia/linux/ac_linux_omarchy_glass.cc", import.meta.url), "utf8");
  for (const text of ["XDG_STATE_HOME", ".local", "state", "omarchy", "toggles", "hypr", "window-glassy.lua", "window-opaque.lua", "lstat", "S_ISREG", "/usr/share/omarchy", "base::FilePathWatcher"]) assert.ok(source.includes(text), text);
  for (const text of ["popen", "system(", "lua_", "ReadFileToString"]) assert.equal(source.includes(text), false, text);
  assert.match(source, /next\.active = next\.supported && RegularFile\(glassy\) && !PathExists\(opaque\);/);
});

test("the Linux window glass seam is live and uses compositor blur rather than a native backdrop material", () => {
  const source = readFileSync(new URL("../windowGlass.linux.ts", import.meta.url), "utf8");
  assert.match(source, /ardiaHost\.onEvent/);
  assert.match(source, /event !== "behindWindow"/);
  assert.match(source, /nativeWindowBackdrop = \(\): boolean => false/);
  assert.equal(source.includes("backdropRegions"), false);
  assert.equal(source.includes("backdrop-filter"), false);
});
