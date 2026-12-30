import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

test("a live WebKit visit enters the history queue before a later delete or query (#18364)", () => {
  const source = read("engine/chromium/src/chrome/browser/ardia/ac_history.cc");
  const add = source.slice(source.indexOf("AC_PROFILE_CALL(ac_history_add)"), source.indexOf("AC_PROFILE_CALL(ac_history_import)"));
  assert.match(add, /local_visit = call\.Bool\("localVisit"\)/);
  assert.match(add, /local_visit \? ServiceAccessType::IMPLICIT_ACCESS/);
  const direct = add.slice(0, add.indexOf("service->ScheduleDBTask"));
  assert.match(direct, /service->AddPage\([\s\S]*if \(local_visit\) \{\s*return std::move\(add\).Run\(std::move\(pages\)\);/);
  assert.match(add, /ScheduleDBTask\([\s\S]*MissingVisitsTask>[\s\S]*std::move\(add\)/, "sync keeps its duplicate check");
});
