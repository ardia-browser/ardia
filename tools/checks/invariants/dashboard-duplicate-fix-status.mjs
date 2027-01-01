import assert from "node:assert/strict";
import { test } from "node:test";
import { readCode, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const FIX_STATUS_PATH = "apps/dashboard/src/server/fix-status.ts";
const PEOPLE_UI_PATH = "apps/dashboard/src/components/people-ui.tsx";
const FEEDBACK_INDEX_PATH = "apps/dashboard/src/routes/_app/feedback/index.tsx";
const NON_FIX_REASONS = ["not_planned", "duplicate"];
const EXCLUDED_BUCKET_STATES = new Set(["not-planned", "duplicate"]);
const FIXED_STATES = new Set(["unreleased", "fixed", "not-seen", "came-back"]);

function braceBlock(source, open) {
  if (open < 0 || source[open] !== "{") return null;
  for (let at = open, depth = 0; at < source.length; at += 1) {
    if (source[at] === "{") depth += 1;
    else if (source[at] === "}" && (depth -= 1) === 0) return source.slice(open, at + 1);
  }
  return null;
}

function functionBodyTs(source, name) {
  const match = new RegExp(`\\bfunction\\s+${name}\\s*\\(`).exec(source);
  if (!match) return null;
  let at = match.index + match[0].length - 1;
  for (let depth = 0; at < source.length; at += 1) {
    if (source[at] === "(") depth += 1;
    else if (source[at] === ")" && (depth -= 1) === 0) break;
  }
  const open = source.indexOf("{", at + 1);
  return braceBlock(source, open);
}

function unguardedNonFixReasons(source) {
  const code = withoutComments(source, FIX_STATUS_PATH);
  const body = functionBodyTs(code, "fixStatus");
  if (!body) return ["fixStatus function missing"];
  const releaseAt = body.indexOf("fixRelease(");
  if (releaseAt < 0) return ["fixRelease call missing in fixStatus"];
  const beforeRelease = body.slice(0, releaseAt);
  const problems = [];
  for (const reason of NON_FIX_REASONS) {
    const guard = new RegExp(
      `\\bif\\s*\\([^)]*\\.reason\\s*===\\s*["']${reason}["'][^)]*\\)\\s*(?:\\{\\s*)?return\\s*\\{[^}]*\\bstate\\s*:\\s*["']([^"']+)["']`,
    );
    const matched = guard.exec(beforeRelease);
    if (!matched) {
      problems.push(`${reason}: missing early return before fixRelease`);
    } else if (FIXED_STATES.has(matched[1])) {
      problems.push(`${reason}: mapped to fixed state ${matched[1]}`);
    }
  }
  return problems;
}

function fixStatesOf(source) {
  const code = withoutComments(source, FIX_STATUS_PATH);
  const match = /\bexport\s+type\s+FixState\s*=\s*([^;]+);/.exec(code);
  if (!match) return [];
  return [...match[1].matchAll(/["']([^"']+)["']/g)].map(([, state]) => state);
}

function objectKeys(source, name) {
  const match = new RegExp(`\\bconst\\s+${name}\\b[^=]*=\\s*\\{`).exec(source);
  if (!match) return null;
  const body = braceBlock(source, match.index + match[0].length - 1);
  if (!body) return null;
  return new Set(
    [...body.matchAll(/(?:^|[{,\n])\s*(?:["']([^"']+)["']|([A-Za-z_]\w*))\s*:/g)].map(([, quoted, bare]) => quoted ?? bare),
  );
}

function missingStatusUiEntries(fixStatusSource, peopleUiSource) {
  const states = fixStatesOf(fixStatusSource);
  if (!states.length) return ["FixState union missing"];
  const uiCode = withoutComments(peopleUiSource, PEOPLE_UI_PATH);
  const problems = [];
  for (const table of ["STATUS_LOOK", "STATUS_HINT"]) {
    const keys = objectKeys(uiCode, table);
    if (!keys) {
      problems.push(`${table} missing`);
      continue;
    }
    for (const state of states) {
      if (!keys.has(state)) problems.push(`${table} missing ${state}`);
    }
  }
  return problems;
}

function leakingFeedbackBuckets(source) {
  const code = withoutComments(source, FEEDBACK_INDEX_PATH);
  const leaks = [];
  for (const [, list] of code.matchAll(/\[([^\]]*)\]\.includes\(\s*\w+\.status\.state\s*\)/g)) {
    for (const [, state] of list.matchAll(/["']([^"']+)["']/g)) {
      if (EXCLUDED_BUCKET_STATES.has(state)) leaks.push(state);
    }
  }
  return leaks;
}

test("dashboard fixStatus never maps duplicate or not_planned issues to fixed states (#20624)", () => {
  const fixStatusSource = readCode(FIX_STATUS_PATH);
  const peopleUiSource = readCode(PEOPLE_UI_PATH);
  const feedbackIndexSource = readCode(FEEDBACK_INDEX_PATH);
  assert.deepEqual(unguardedNonFixReasons(fixStatusSource), []);
  assert.deepEqual(missingStatusUiEntries(fixStatusSource, peopleUiSource), []);
  assert.deepEqual(leakingFeedbackBuckets(feedbackIndexSource), []);
});

test("the dashboard duplicate fix-status invariant rejects missing guards, fixed mappings, missing UI entries and leaking buckets (#20624)", () => {
  const missingDuplicate = `
    export function fixStatus(report: FixInput, found: Issue | null, releases: Release[] | null) {
      if (found.reason === "not_planned") return { state: "not-planned", version: null, label: "Closed · not planned", errorTypes };
      const release = fixRelease(found.closedAt, report.channel, releases);
      return { state: "fixed", version: release.version, label: "", errorTypes };
    }
  `;
  assert.deepEqual(unguardedNonFixReasons(missingDuplicate), ["duplicate: missing early return before fixRelease"]);

  const afterRelease = `
    export function fixStatus(report: FixInput, found: Issue | null, releases: Release[] | null) {
      if (found.reason === "not_planned") return { state: "not-planned", version: null, label: "Closed · not planned", errorTypes };
      const release = fixRelease(found.closedAt, report.channel, releases);
      if (found.reason === "duplicate") return { state: "duplicate", version: null, label: "Closed · duplicate", errorTypes };
      return { state: "fixed", version: release.version, label: "", errorTypes };
    }
  `;
  assert.deepEqual(unguardedNonFixReasons(afterRelease), ["duplicate: missing early return before fixRelease"]);

  const mappedToFixed = `
    export function fixStatus(report: FixInput, found: Issue | null, releases: Release[] | null) {
      if (found.reason === "not_planned") return { state: "not-planned", version: null, label: "Closed · not planned", errorTypes };
      if (found.reason === "duplicate") return { state: "fixed", version: null, label: "Fixed", errorTypes };
      const release = fixRelease(found.closedAt, report.channel, releases);
      return { state: "fixed", version: release.version, label: "", errorTypes };
    }
  `;
  assert.deepEqual(unguardedNonFixReasons(mappedToFixed), ["duplicate: mapped to fixed state fixed"]);

  const statesSrc = 'export type FixState = "open" | "not-planned" | "duplicate";';
  const missingUi = `
    const STATUS_LOOK: Record<string, string> = { open: "a", "not-planned": "b" };
    export const STATUS_HINT: Record<string, string> = { open: "a", "not-planned": "b" };
  `;
  assert.deepEqual(missingStatusUiEntries(statesSrc, missingUi), ["STATUS_LOOK missing duplicate", "STATUS_HINT missing duplicate"]);

  const leaking = 'const ok = ["fixed", "not-seen", "duplicate"].includes(r.status.state);';
  assert.deepEqual(leakingFeedbackBuckets(leaking), ["duplicate"]);
});
