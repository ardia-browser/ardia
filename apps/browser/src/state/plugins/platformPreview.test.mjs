import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

await import("../../test-native/index.ts");
const { pluginPlatformPreview, pluginPlatformPreviewChosen, choosePluginPlatformPreview, setPluginPlatformPreviewForTests, PREVIEW_DOC } = await import("./preview.ts");
const { experimentOn, EXPERIMENTS } = await import("../../platform/killSwitches.ts");
const { readDocument } = await import("../../platform/documents.ts");
const { manifestHash, PREVIEW_APPROVAL } = await import("./appChecks.ts");

const official = JSON.parse(readFileSync(new URL("../../../official-plugins.json", import.meta.url), "utf8"));

test("Notes doesn't ship as an official plugin while the platform it needs is a preview", () => {
  const names = official.plugins.map((p) => p.name);
  assert.ok(names.length > 0);
  assert.equal(names.includes("notes"), false, `official plugins: ${names.join(", ")}`);
  assert.equal(JSON.stringify(official.comingSoon ?? []).toLowerCase().includes("\"notes\""), false);
});

test("the plugin platform preview is off unless asked for, and is decided once per launch", () => {
  assert.ok(EXPERIMENTS.pluginPlatformPreview, "registered as an experiment");
  assert.equal(experimentOn("pluginPlatformPreview"), false);
  assert.equal(readDocument(PREVIEW_DOC), null, "nothing is written until someone chooses");
  assert.equal(pluginPlatformPreview(), false);
  assert.equal(choosePluginPlatformPreview(true), true);
  assert.equal(pluginPlatformPreviewChosen(), true);
  assert.equal(pluginPlatformPreview(), false, "the choice applies at the next launch");
  setPluginPlatformPreviewForTests(null);
  assert.equal(pluginPlatformPreview(), true, "a new launch reads the choice");
  assert.equal(choosePluginPlatformPreview(false), true);
  setPluginPlatformPreviewForTests(null);
  assert.equal(pluginPlatformPreview(), false);
});

test("the approval hashes match the native side's: plain with the preview off, salted with it on", () => {
  const text = '{"name":"n"}';
  assert.equal(manifestHash(text, "F1"), "a9111ea0776a7a0ae12dadb0c4f55adbcf187eac691564ee2ecde2e7ab85c14a");
  assert.equal(manifestHash(`${text}\u0000${PREVIEW_APPROVAL}`, "F1"), "ecf39faee744ea5236e1540849443585aa21618f4b73752c5dbd00ff0389fc44", "PluginFilesTests checks the same value");
});
