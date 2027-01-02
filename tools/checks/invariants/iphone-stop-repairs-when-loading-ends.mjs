import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const TAB = "apps/ios/ArdiaUI/Sources/ArdiaWeb/Host/WebTab.swift";

const bodyAt = (code, start) => {
  const open = code.indexOf("{", start);
  for (let at = open, depth = 0; at < code.length; at++) {
    if (code[at] === "{") depth++;
    else if (code[at] === "}" && --depth === 0) return code.slice(open, at + 1);
  }
  return code.slice(open);
};
const bodyOf = (code, head) => {
  const start = code.indexOf(head);
  return start < 0 ? "" : bodyAt(code, start);
};

const stopViolations = (source) => {
  const code = withoutComments(source, "WebTab.swift");
  const found = [];
  const senders = [...code.matchAll(/\bfunc (\w+)/g)]
    .filter((match) => /\.stopLoading\(\)/.test(bodyAt(code, match.index)) && !/self\.stopLoading\(\)/.test(bodyAt(code, match.index)))
    .map(([, name]) => name)
    .sort();
  if (senders.join() !== "sendStop,stopUnshownPage,teardown") found.push(`only sendStop, stopUnshownPage and teardown may stop WebKit, not ${senders.join(", ")}`);
  if (!/stoppedLoad\.stopSent\(stillLoading: webView\.isLoading\)/.test(bodyOf(code, "func sendStop()"))) found.push("sendStop must tell StoppedLoad whether WebKit is still loading");
  if (!/if !view\.isLoading, tab\.stoppedLoad\.owesRepair \{ tab\.afterPageTimers\(in: view\) \{ _ in tab\.repairOwedHistory\(\) \} \}/.test(bodyOf(code, "watch(\\.isLoading)"))) {
    found.push("when isLoading ends, the history repair a Stop still owes must run, after what the page's own script has asked for");
  }
  const starts = bodyOf(code, "didStartProvisionalNavigation navigation");
  if (!starts || /owesRepair/.test(starts)) found.push("an owed repair must never decide whether a page that starts is stopped");
  return found;
};

test("on iPhone, a Stop that WebKit finishes later still repairs history, and never stops a newer page (#20493)", () => {
  assert.deepEqual(stopViolations(read(TAB)), []);
});

test("the Stop check rejects a repair decided only at the Stop, and one that stops newer pages", () => {
  const source = read(TAB);
  const replaced = (from, to) => {
    assert.ok(source.includes(from), from);
    return stopViolations(source.replace(from, to)).length;
  };
  assert.equal(replaced("if !view.isLoading, tab.stoppedLoad.owesRepair { tab.afterPageTimers(in: view) { _ in tab.repairOwedHistory() } }", ""), 1);
  assert.equal(replaced("|| isReopenStopped", "|| isReopenStopped || stoppedLoad.owesRepair"), 1);
  assert.equal(replaced("private func showLoading() {", "private func showLoading() {\n    webView?.stopLoading()"), 1);
});
