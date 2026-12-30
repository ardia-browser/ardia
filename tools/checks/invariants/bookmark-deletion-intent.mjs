import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, matches, production, read, state } from "../../../scripts/lib/gpui-source.mjs";

test("bookmark sync observes committed deletes and undo even for direct store dispatches (#18270)", () => {
  const actions = production(read(`${state}/actions/mod.rs`));
  const edits = matches(actions, /Action::((?:Remove|Restore)Bookmark\w*)\s*\{/g);
  assert.ok(edits.length >= 3);
  const capture = functionBody(production(read(`${state}/actions/bookmarks_edit.rs`)), "from_action");
  assert.ok(capture);
  assert.deepEqual(matches(capture, /Action::(\w+)/g).sort(), edits.sort());
  const run = functionBody(production(read(`${state}/actions/reduce.rs`)), "run_with_split_origins");
  assert.match(run, /BookmarkChange::from_action[\s\S]*?self\.run\(action\)\?[\s\S]*?bookmark_edits\.push/);
  const update = functionBody(production(read(`${app}/coordinator/pump.rs`)), "note_store_update");
  assert.match(update, /update\.changes\.bookmark_edits[\s\S]*?\.record_bookmark_edit\(/);
});
