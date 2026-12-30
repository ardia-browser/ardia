import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, matches, production, read, state, sync } from "../../../scripts/lib/gpui-source.mjs";

test("bookmark sync can distinguish every delete and undo action from an engine reload (#18270)", () => {
  const actions = production(read(`${state}/actions/mod.rs`));
  const edits = matches(actions, /Action::((?:Remove|Restore)Bookmark\w*)\s*\{/g);
  assert.ok(edits.length >= 3);
  const commit = functionBody(production(read(`${app}/idle_profiles/deletion.rs`)), "commit_action");
  assert.match(commit, /BookmarkEdit::from_action\([\s\S]*?store\.dispatch\(action\)\?[\s\S]*?\.record_bookmark_edit\(/);
  const capture = functionBody(production(read(`${sync}/adapters/bookmarks/recovery.rs`)), "from_action");
  assert.deepEqual(matches(capture, /Action::(\w+)/g).sort(), edits.sort());
});
