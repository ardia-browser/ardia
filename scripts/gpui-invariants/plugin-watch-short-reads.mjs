import assert from "node:assert/strict";
import { test } from "node:test";
import { files, functionBody, production, read } from "../lib/gpui-source.mjs";

test("a plugin's watched folder that couldn't be read to the end is never compared as if it were whole (#17572)", () => {
  const host = "crates/ardia-app/src/plugins/v3/host/fs";
  const code = production(read(`${host}/watched.rs`));
  assert.doesNotMatch(code, /\.flatten\(\)|Result::ok\b/, "an entry that can't be read makes the read short, and is never just skipped");
  assert.match(functionBody(code, "update") ?? "", /let listed_all = seen\.whole && !seen\.capped;[\s\S]*None if listed_all => None,[\s\S]*is_absence\(&problem\) => None,[\s\S]*changes\(&self\.0, &now\)/, "a file missing from a list that isn't the whole folder is looked at before it counts as removed");
  const comparing = files("crates/ardia-app/src/plugins/v3/host", (path) => path.endsWith(".rs")).filter((path) => /"removed"/.test(production(read(path))));
  assert.deepEqual(comparing, [`${host}/watched.rs`], "compare watched folders with Watched::update");
  const watch = production(read(`${host}.rs`));
  assert.match(functionBody(watch, "rescan") ?? "", /let whole = seen\.whole\(\);[\s\S]*\n\s*whole\n/, "a scan says whether it was whole");
  assert.match(watch, /scan::coalesced\(scan\)/, "so a short one is tried again");
  assert.match(functionBody(watch, "watch") ?? "", /\.emit_waiting\(\s*MODULE,\s*"changed"/, "a change is noted as told, so it waits for a busy plugin instead of being dropped");
});
