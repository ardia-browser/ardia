import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

test("history sync can remove visits through a cutoff without deleting later visits (#18482)", () => {
  const engine = read("engine/chromium/src/chrome/browser/ardia/ac_history.cc");
  const request = engine.split("AC_PROFILE_CALL(ac_history_delete_urls)")[1].split("AC_PROFILE_CALL")[0];
  assert.match(request, /FindList\("through"\)/);
  assert.match(engine, /GetVisitsForURL\(.*\)[\s\S]*Ms\(visit\.visit_time\) <= through[\s\S]*RemoveVisits\(/);
  assert.match(request, /ScheduleDBTask[\s\S]*return;[\s\S]*DeleteURLs\(urls\)/);
});
