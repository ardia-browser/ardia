import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, readCode } from "../../../scripts/lib/gpui-source.mjs";

const DESKTOP_TAB_OPS = "spec/engine/desktop-tab-ops.json";
const ENGINE_TYPES = "crates/engine/src/types.rs";
const ENGINE_DESKTOP = "crates/engine/src/desktop.rs";
const ENGINE_MACOS_MOD = "crates/engine/src/macos/mod.rs";
const ENGINE_MACOS_BRIDGE = "crates/engine/src/macos/bridge.mm";
const DESKTOP_TAB_CALLS = "engine/desktop/src/ardia/desktop/ac_desktop_tab_calls.cc";
const SHARED_TAB_INFO = "engine/chromium/src/chrome/browser/ardia/ac_tab_info_shared.cc";
const MACOS_TAB_NAV = "engine/core/src/ardia/core/ardiacore_tab_navigation.mm";

function braceBlockAfter(source, anchor, label) {
  const index = source.indexOf(anchor);
  assert.ok(index >= 0, `${label}: missing ${anchor}`);
  const open = source.indexOf("{", index + anchor.length);
  assert.ok(open >= 0, `${label}: missing opening brace`);
  let depth = 0;
  for (let i = open; i < source.length; i += 1) {
    if (source[i] === "{") depth += 1;
    else if (source[i] === "}") {
      depth -= 1;
      if (depth === 0) return source.slice(open + 1, i);
    }
  }
  assert.fail(`${label}: unbalanced braces`);
}

function topLevelStatements(body) {
  const lines = [];
  let depth = 0;
  for (const raw of body.split("\n")) {
    const trimmed = raw.trim();
    if (depth === 0 && trimmed) lines.push(trimmed);
    for (const ch of raw) {
      if (ch === "{") depth += 1;
      else if (ch === "}") depth -= 1;
    }
  }
  return lines;
}

function checkNavigationEntryIds(sources) {
  const spec = JSON.parse(sources[DESKTOP_TAB_OPS]);
  const op = spec.ops?.navigationEntries;
  assert.ok(op, `${DESKTOP_TAB_OPS}: missing ops.navigationEntries`);
  for (const platform of ["macos", "linux", "windows"]) {
    assert.equal(
      op.platforms?.[platform],
      "supported",
      `${DESKTOP_TAB_OPS}: navigationEntries must be supported on ${platform}`,
    );
  }
  assert.equal(typeof op.replyNotes, "string", `${DESKTOP_TAB_OPS}: navigationEntries must define replyNotes`);
  assert.match(op.replyNotes, /\bid\b/, `${DESKTOP_TAB_OPS}: replyNotes must document id`);
  assert.match(op.replyNotes, /32-bit/, `${DESKTOP_TAB_OPS}: replyNotes must document 32-bit width`);

  const types = production(sources[ENGINE_TYPES]);
  const structMatch = types.match(/(#\[[^\n]*\]\s*)+pub struct NavigationEntry\s*\{([\s\S]*?)\n\}/);
  assert.ok(structMatch, `${ENGINE_TYPES}: missing pub struct NavigationEntry`);
  assert.match(
    structMatch[0],
    /#\[serde\(rename_all\s*=\s*"camelCase",\s*default\)\]/,
    `${ENGINE_TYPES}: NavigationEntry must default missing fields for older engines`,
  );
  assert.match(
    structMatch[2],
    /#\[serde\(skip_serializing_if\s*=\s*"Option::is_none"\)\]\s*pub id:\s*Option<i32>,/,
    `${ENGINE_TYPES}: NavigationEntry.id must be Option<i32> with skip_serializing_if = "Option::is_none"`,
  );

  const desktopFn = functionBody(production(sources[ENGINE_DESKTOP]), "navigation_entries");
  assert.ok(desktopFn, `${ENGINE_DESKTOP}: missing navigation_entries`);
  assert.match(
    desktopFn,
    /self\.tab_call\(tab,\s*"navigationEntries"/,
    `${ENGINE_DESKTOP}: navigation_entries must call tab_call("navigationEntries")`,
  );
  assert.match(
    desktopFn,
    /\.get\("entries"\)[\s\S]*serde_json::from_value/,
    `${ENGINE_DESKTOP}: navigation_entries must decode entries via serde_json::from_value`,
  );

  const macosModFn = functionBody(production(sources[ENGINE_MACOS_MOD]), "navigation_entries");
  assert.ok(macosModFn, `${ENGINE_MACOS_MOD}: missing navigation_entries`);
  assert.match(
    macosModFn,
    /"op":\s*"navigationEntries"/,
    `${ENGINE_MACOS_MOD}: navigation_entries must invoke the navigationEntries op`,
  );

  const macosBridge = sources[ENGINE_MACOS_BRIDGE];
  assert.match(
    macosBridge,
    /@"navigationEntries"\s*:\s*\^id\(ArdiaCoreTab\s*\*tab,\s*NSDictionary\s*\*\)\s*\{\s*return\s+tab\.navigationEntries\s*\?:\s*@\[\];\s*\}/,
    `${ENGINE_MACOS_BRIDGE}: TabOps must return tab.navigationEntries`,
  );

  const tabCalls = sources[DESKTOP_TAB_CALLS];
  const tabCallBranch = braceBlockAfter(tabCalls, 'if (method == "navigationEntries")', DESKTOP_TAB_CALLS);
  assert.match(
    tabCallBranch,
    /ardia::NavigationEntriesFor\(\s*contents,\s*hooks\.navigation_entries_display_urls\s*\)/,
    `${DESKTOP_TAB_CALLS}: navigationEntries must delegate to ardia::NavigationEntriesFor`,
  );

  const sharedInfo = sources[SHARED_TAB_INFO];
  const sharedFn = braceBlockAfter(
    sharedInfo,
    "base::ListValue NavigationEntriesFor(content::WebContents* contents,\n                                     bool use_display_url)",
    SHARED_TAB_INFO,
  );
  const sharedLoop = braceBlockAfter(sharedFn, "for (int i = 0; i < controller.GetEntryCount(); ++i)", SHARED_TAB_INFO);
  const topLines = topLevelStatements(sharedLoop);
  const idIndex = topLines.findIndex((line) => line === 'item.Set("id", entry->GetUniqueID());');
  assert.ok(
    idIndex >= 0,
    `${SHARED_TAB_INFO}: NavigationEntriesFor must unconditionally set item.Set("id", entry->GetUniqueID())`,
  );
  if (idIndex > 0) {
    assert.doesNotMatch(
      topLines[idIndex - 1],
      /^(?:if|else\s+if)\s*\(|^else$/,
      `${SHARED_TAB_INFO}: id must not be gated by a braceless conditional`,
    );
  }

  const macosNav = sources[MACOS_TAB_NAV];
  const macosNavFn = braceBlockAfter(
    macosNav,
    "- (NSArray<NSDictionary<NSString*, id>*>*)navigationEntries",
    MACOS_TAB_NAV,
  );
  const macosNavLoop = braceBlockAfter(
    macosNavFn,
    "for (int i = 0; i < controller.GetEntryCount(); ++i)",
    MACOS_TAB_NAV,
  );
  assert.match(
    macosNavLoop,
    /@"id"\s*:\s*@\(entry->GetUniqueID\(\)\),/,
    `${MACOS_TAB_NAV}: navigationEntries must include @"id" : @(entry->GetUniqueID())`,
  );
}

function loadSources() {
  return {
    [DESKTOP_TAB_OPS]: read(DESKTOP_TAB_OPS),
    [ENGINE_TYPES]: read(ENGINE_TYPES),
    [ENGINE_DESKTOP]: read(ENGINE_DESKTOP),
    [ENGINE_MACOS_MOD]: read(ENGINE_MACOS_MOD),
    [ENGINE_MACOS_BRIDGE]: readCode(ENGINE_MACOS_BRIDGE),
    [DESKTOP_TAB_CALLS]: readCode(DESKTOP_TAB_CALLS),
    [SHARED_TAB_INFO]: readCode(SHARED_TAB_INFO),
    [MACOS_TAB_NAV]: readCode(MACOS_TAB_NAV),
  };
}

test("navigationEntries exposes Chromium NavigationEntry::GetUniqueID() across spec, Rust, desktop, and macOS (#20599)", () => {
  checkNavigationEntryIds(loadSources());
});

test("navigationEntries id invariant rejects missing, non-optional, or platform-gated entry IDs", () => {
  const base = loadSources();
  const mutate = (file, from, to) => {
    const next = base[file].replace(from, to);
    assert.notEqual(next, base[file], `mutation target missing in ${file}: ${from}`);
    return { ...base, [file]: next };
  };

  const withoutReplyNotes = JSON.parse(base[DESKTOP_TAB_OPS]);
  delete withoutReplyNotes.ops.navigationEntries.replyNotes;
  assert.throws(
    () => checkNavigationEntryIds({ ...base, [DESKTOP_TAB_OPS]: JSON.stringify(withoutReplyNotes) }),
    assert.AssertionError,
  );

  const withoutIdNote = JSON.parse(base[DESKTOP_TAB_OPS]);
  withoutIdNote.ops.navigationEntries.replyNotes = "Each entry is a signed 32-bit history entry.";
  assert.throws(
    () => checkNavigationEntryIds({ ...base, [DESKTOP_TAB_OPS]: JSON.stringify(withoutIdNote) }),
    assert.AssertionError,
  );

  const mutations = [
    [ENGINE_TYPES, "    pub id: Option<i32>,\n", ""],
    [ENGINE_TYPES, "    pub id: Option<i32>,", "    pub id: i32,"],
    [
      ENGINE_TYPES,
      '    #[serde(skip_serializing_if = "Option::is_none")]\n    pub id: Option<i32>,',
      "    pub id: Option<i32>,",
    ],
    [SHARED_TAB_INFO, '    item.Set("id", entry->GetUniqueID());\n', ""],
    [MACOS_TAB_NAV, '      @"id" : @(entry->GetUniqueID()),\n', ""],
    [
      DESKTOP_TAB_CALLS,
      "ardia::NavigationEntriesFor(\n                               contents,\n                               hooks.navigation_entries_display_urls)",
      "base::ListValue()",
    ],
  ];

  for (const [file, from, to] of mutations) {
    assert.throws(() => checkNavigationEntryIds(mutate(file, from, to)), assert.AssertionError);
  }

  const withoutSharedId = mutate(SHARED_TAB_INFO, '    item.Set("id", entry->GetUniqueID());\n', "");
  const linuxOnly = withoutSharedId[SHARED_TAB_INFO].replace(
    '    if (use_display_url) {\n      item.Set("index", i);\n    }',
    '    if (use_display_url) {\n      item.Set("id", entry->GetUniqueID());\n      item.Set("index", i);\n    }',
  );
  assert.notEqual(linuxOnly, withoutSharedId[SHARED_TAB_INFO], "linux-only mutation target missing");
  assert.throws(
    () => checkNavigationEntryIds({ ...withoutSharedId, [SHARED_TAB_INFO]: linuxOnly }),
    assert.AssertionError,
  );

  const windowsOnly = withoutSharedId[SHARED_TAB_INFO].replace(
    '    if (!use_display_url) {\n      item.Set("committed", i == committed);\n    }',
    '    if (!use_display_url) {\n      item.Set("id", entry->GetUniqueID());\n      item.Set("committed", i == committed);\n    }',
  );
  assert.notEqual(windowsOnly, withoutSharedId[SHARED_TAB_INFO], "windows-only mutation target missing");
  assert.throws(
    () => checkNavigationEntryIds({ ...withoutSharedId, [SHARED_TAB_INFO]: windowsOnly }),
    assert.AssertionError,
  );

  const bracelessGuard = mutate(
    SHARED_TAB_INFO,
    '    item.Set("id", entry->GetUniqueID());\n',
    '    if (use_display_url)\n    item.Set("id", entry->GetUniqueID());\n',
  );
  assert.throws(() => checkNavigationEntryIds(bracelessGuard), assert.AssertionError);
});
