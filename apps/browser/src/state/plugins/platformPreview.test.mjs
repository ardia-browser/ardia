import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

await import("../../test-native/index.ts");
const { pluginPlatformPreview, pluginPlatformPreviewChosen, choosePluginPlatformPreview, setPluginPlatformPreviewForTests, PREVIEW_DOC } = await import("./preview.ts");
const { experimentOn, EXPERIMENTS } = await import("../../platform/killSwitches.ts");
const { readDocument } = await import("../../platform/documents.ts");
const { manifestHash, previewManifestHash, PREVIEW_APPROVAL } = await import("./appChecks.ts");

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

test("the approval hashes match the native side's, and a preview approval is never a plain one", () => {
  const text = '{"name":"n"}';
  assert.equal(manifestHash(text, "F1"), "a9111ea0776a7a0ae12dadb0c4f55adbcf187eac691564ee2ecde2e7ab85c14a");
  assert.equal(previewManifestHash(text, "F1"), "c5dc55e6729a84277876ed865cf8843b3b635c5c85259b3c678b84ca183004a6", "PluginFilesTests checks the same value");
  assert.notEqual(previewManifestHash(text, "F1"), manifestHash(`${text}\u0000${PREVIEW_APPROVAL}`, "F1"), "the old salted layout");
  assert.throws(() => JSON.parse('{"name":"n' + String.fromCharCode(0) + '"}'), "a manifest can't hold a raw NUL, so its plain hash input has one NUL and the preview's two; native refuses text with one");
});

test("a launch switch wins over the saved choice in both directions", async () => {
  const { launch } = await import("../../test-native/shell.ts");
  const { reloadLaunchConfigForTests } = await import("../../platform/launchConfig.ts");
  const decide = (switches, chosen) => {
    launch.switches = switches;
    reloadLaunchConfigForTests();
    choosePluginPlatformPreview(chosen);
    setPluginPlatformPreviewForTests(null);
    return pluginPlatformPreview();
  };
  try {
    assert.equal(decide({ pluginPlatformPreview: false }, true), false, "an explicit off at launch beats a saved on");
    assert.equal(decide({ pluginPlatformPreview: true }, false), true, "an explicit on at launch beats a saved off");
    assert.equal(decide({}, true), true, "without a switch the saved choice decides");
    assert.equal(decide({}, false), false);
  } finally {
    launch.switches = {};
    reloadLaunchConfigForTests();
    choosePluginPlatformPreview(false);
    setPluginPlatformPreviewForTests(null);
  }
});


test("with the preview off, a manifest is admitted or refused exactly as before, with the same problems", async () => {
  const base = { manifest: 2, name: "p", title: "P", main: "dist/index.js" };
  const page = (extra) => ({ ...base, contributes: { panels: [{ id: "default", title: "P", mode: "tab", file: "page/index.html", ...extra }] } });
  const MANIFEST_CASES = [
    { ...base, permissions: { files: true } },
    { ...base, permissions: { files: true, storage: true }, activationEvents: ["onStartup"] },
    { ...base, permissions: { folders: true, files: true } },
    { ...base, permissions: { appleNotes: true } },
    { ...base, permissions: { app: true } },
    { ...base, permissions: { sites: ["www.example.com"] } },
    { ...base, permissions: { sites: ["www.example.com"], siteHeaders: ["x-example-client"] } },
    { ...base, permissions: { siteHeaders: ["x-a-b"] } },
    { ...base, permissions: "files" },
    { ...base, permissions: ["tabs", "files"] },
    page({ routes: true }),
    page({ surface: "glass" }),
    page({ surface: "card" }),
    page({ routes: false }),
    { ...base, permissions: { storage: true, tabs: "read" } },
    page({}),
  ];
  const BEFORE = [{"ok": false, "problems": ["plugin.json: permissions.files isn't a key of permissions"]}, {"ok": false, "problems": ["plugin.json: permissions.files isn't a key of permissions", "plugin.json: activationEvents[0] must be *, onStartupFinished or start with onCommand:, onView:, onPanel:, onToolbar:, onOmnibox:, onMenu:, onEvent:, onUrl:"]}, {"ok": false, "problems": ["plugin.json: permissions.folders isn't a key of permissions", "plugin.json: permissions.files isn't a key of permissions"]}, {"ok": false, "problems": ["plugin.json: permissions.appleNotes isn't a key of permissions"]}, {"ok": false, "problems": ["plugin.json: permissions.app isn't a key of permissions"]}, {"ok": false, "problems": ["plugin.json: permissions.sites isn't a key of permissions"]}, {"ok": false, "problems": ["plugin.json: permissions.sites isn't a key of permissions", "plugin.json: permissions.siteHeaders isn't a key of permissions"]}, {"ok": false, "problems": ["plugin.json: permissions.siteHeaders isn't a key of permissions"]}, {"ok": false, "problems": ["plugin.json: permissions must be an object of tabs, fullUrls, activePage, workspace, commands, storage, secrets, network, control, state"]}, {"ok": false, "problems": ["plugin.json: permissions must be an object of tabs, fullUrls, activePage, workspace, commands, storage, secrets, network, control, state"]}, {"ok": false, "problems": ["plugin.json: contributes.panels[0].routes isn't a key of contributes.panels[0]"]}, {"ok": false, "problems": ["plugin.json: contributes.panels[0].surface isn't a key of contributes.panels[0]"]}, {"ok": false, "problems": ["plugin.json: contributes.panels[0].surface isn't a key of contributes.panels[0]"]}, {"ok": false, "problems": ["plugin.json: contributes.panels[0].routes isn't a key of contributes.panels[0]"]}, {"ok": true, "problems": []}, {"ok": true, "problems": []}];
  const { readManifest } = await import("../../lib/pluginManifest.ts");
  const { listingOf } = await import("./appChecks.ts");
  const { DEFAULT_SETTINGS } = await import("../settings/settings.ts");
  setPluginPlatformPreviewForTests(false);
  try {
    MANIFEST_CASES.forEach((doc, i) => {
      const read = readManifest(JSON.stringify(doc), { preview: false });
      assert.deepEqual({ ok: !!read.manifest, problems: read.problems }, BEFORE[i], JSON.stringify(doc));
      const listing = listingOf("p", JSON.stringify(doc), null, DEFAULT_SETTINGS, "99.0.0");
      assert.equal(!!listing.manifest, BEFORE[i].ok, JSON.stringify(doc));
      for (const p of BEFORE[i].problems) assert.ok(listing.problems.includes(p), `${JSON.stringify(doc)}: ${p}`);
    });
    assert.equal(readManifest(JSON.stringify(MANIFEST_CASES[0])).manifest?.permissions.files, true, "with the preview on (the default for the pure parser) files reads");
  } finally {
    setPluginPlatformPreviewForTests(null);
  }
});
