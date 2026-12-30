import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, matches, production, read, state, sync } from "../../../scripts/lib/gpui-source.mjs";

test("sync records every user history deletion and never treats an engine notification as a request (#18266)", () => {
  const dispatch = functionBody(production(read(`${app}/held_windows.rs`)), "dispatch_to_store");
  assert.match(dispatch, /HistoryRemoval::from_action\([\s\S]*?self\.commit_to_store\(action\)\?[\s\S]*?note_history_removal\(self, removal\)/, "a removal is recorded once it is committed");
  const actions = production(read(`${state}/actions/mod.rs`));
  const deletes = matches(actions, /Action::((?:Remove|Clear)History\w*)\s*\{/g);
  assert.ok(deletes.length >= 3);
  const capture = functionBody(production(read(`${sync}/adapters/history/removal.rs`)), "from_action");
  assert.deepEqual(matches(capture, /Action::(\w+)/g).sort(), deletes.sort());
});
