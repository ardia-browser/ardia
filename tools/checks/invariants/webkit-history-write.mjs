import assert from "node:assert/strict";
import { test } from "node:test";
import { app, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("a live WebKit visit enters the history queue before a later delete or query (#18364)", () => {
  const source = read("engine/chromium/src/chrome/browser/ardia/ac_history.cc");
  const add = source.slice(source.indexOf("AC_PROFILE_CALL(ac_history_add)"), source.indexOf("AC_PROFILE_CALL(ac_history_import)"));
  assert.match(add, /local_visit = call\.Bool\("localVisit"\)/);
  assert.match(add, /local_visit \? ServiceAccessType::IMPLICIT_ACCESS/);
  const direct = add.slice(0, add.indexOf("service->ScheduleDBTask"));
  assert.match(direct, /service->AddPage\([\s\S]*if \(local_visit\) \{\s*return std::move\(add\).Run\(std::move\(pages\)\);/);
  assert.match(add, /ScheduleDBTask\([\s\S]*MissingVisitsTask>[\s\S]*std::move\(add\)/, "sync keeps its duplicate check");
});

test("every path that deletes history cancels WebKit visits still waiting for their profile (#18364)", () => {
  const cancels = /cancel_waiting_visits\(&?action\);[\s\S]*?(?:commit_action\(action\)|dispatch_batch\(actions\))/;
  for (const file of ["held_windows.rs", "history_sync.rs"]) {
    assert.match(production(read(`${app}/${file}`)), cancels, file);
  }
  const visits = production(read(`${app}/webkit/visits.rs`));
  assert.doesNotMatch(visits, /visit_times|earlier_visit/, "a pruned timestamp is not a deleted visit");
});
