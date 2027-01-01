import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const STATE_FILE = "plugins/cli/ts/src/browse/state/state.ts";
const CANCEL_FILE = "plugins/cli/ts/src/browse/cdp/cancel.ts";

function extractBody(source, signature) {
  const start = source.indexOf(signature);
  if (start < 0) return null;
  const open = source.indexOf("{", start + signature.length);
  if (open < 0) return null;
  let depth = 0;
  for (let i = open; i < source.length; i += 1) {
    const ch = source[i];
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) return source.slice(open, i + 1);
    }
  }
  return null;
}

function checkPairingLifecycle(stateSource, cancelSource) {
  const problems = [];
  const pairBody = extractBody(stateSource, "pairOpenedLater(targetId: string): void");
  if (pairBody === null) problems.push("missing pairOpenedLater");
  else {
    if (!/if\s*\(\s*controlSocket\(this\)\s*===\s*null\s*\)\s*return;/.test(pairBody)) {
      problems.push("pairOpenedLater must return early when controlSocket(this) === null");
    }
    if (!/this\.pairingTabs\.set\(targetId,\s*stop\)/.test(pairBody) || !/withSignal\(stop\.signal,/.test(pairBody)) {
      problems.push("pairOpenedLater must bind an AbortController in this.pairingTabs");
    }
    if (!/await\s+sleep\(PAIR_WAIT,\s*stop\.signal,\s*true\)/.test(pairBody)) {
      problems.push("pairOpenedLater must await an unref'd sleep bound to stop.signal");
    }
  }
  const forgetBody = extractBody(stateSource, "forgetTarget(targetId: string): void");
  if (forgetBody === null || !/this\.stopPairing\(targetId\);/.test(forgetBody)) {
    problems.push("forgetTarget must call this.stopPairing(targetId)");
  }
  const disconnectBody = extractBody(stateSource, "async disconnect(): Promise<void>");
  if (disconnectBody === null || !/this\.stopAllPairing\(\);/.test(disconnectBody)) {
    problems.push("disconnect must call this.stopAllPairing()");
  }
  const laterBody = extractBody(cancelSource, "export function later(");
  if (laterBody === null || !/if\s*\(\s*unref\s*\)\s*timer\.unref\?\.\(\);/.test(laterBody)) {
    problems.push("later must unref timers when unref is true");
  }
  const sleepBody = extractBody(cancelSource, "export async function sleep(");
  if (sleepBody === null || !/later\(Math\.max\(0,\s*seconds\s*\*\s*1000\),\s*resolve,\s*unref\)/.test(sleepBody)) {
    problems.push("sleep must forward unref to later");
  }
  return problems;
}

test("CLI tab pairing stops when a target is forgotten or disconnected and uses unref'd waits (#20545)", () => {
  assert.deepEqual(checkPairingLifecycle(read(STATE_FILE), read(CANCEL_FILE)), []);
});

test("CLI tab pairing invariant catches missing guards, missing cancellation, and ref'd waits", () => {
  const state = read(STATE_FILE);
  const cancel = read(CANCEL_FILE);
  assert.ok(checkPairingLifecycle(state.replace("if (controlSocket(this) === null) return;", ""), cancel).length > 0);
  assert.ok(checkPairingLifecycle(state.replace("await sleep(PAIR_WAIT, stop.signal, true);", "await sleep(PAIR_WAIT);"), cancel).length > 0);
  assert.ok(checkPairingLifecycle(state.replace("this.stopPairing(targetId);", ""), cancel).length > 0);
  assert.ok(checkPairingLifecycle(state.replace("this.stopAllPairing();", ""), cancel).length > 0);
  assert.ok(checkPairingLifecycle(state, cancel.replace("if (unref) timer.unref?.();", "")).length > 0);
  assert.ok(checkPairingLifecycle(state, cancel.replace("later(Math.max(0, seconds * 1000), resolve, unref)", "later(Math.max(0, seconds * 1000), resolve)")).length > 0);
});
