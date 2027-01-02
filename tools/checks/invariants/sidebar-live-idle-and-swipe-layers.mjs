import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read, ui } from "../../../scripts/lib/gpui-source.mjs";

const bodyOf = (path, name) => functionBody(production(read(path)), name) ?? assert.fail(`${path} has no function ${name}`);

test("live folder static waits schedule a single recheck instead of 120 Hz sidebar redraws", () => {
  const completing = production(read(`${ui}/sidebar/live_folders.rs`));
  const start = completing.indexOf("impl RenderOnce for CompletingRow");
  assert.notEqual(start, -1, "CompletingRow impl exists");
  const completingRender = functionBody(completing.slice(start), "render") ?? assert.fail("CompletingRow::render");
  assert.match(completingRender, /if elapsed < delay \{\s*crate::primitives::ambient::recheck\(/);

  const footer = production(read(`${ui}/sidebar/completed_footer.rs`));
  assert.doesNotMatch(footer, /Frames::Ambient/, "completed footer debounce must not pump 120 Hz ambient frames");
  assert.match(footer, /ambient::recheck\(/, "completed footer leave debounce must schedule a single recheck");
});

test("profile swipe live-render checks and group band lookups stay scoped to each page", () => {
  const pageLive = bodyOf(`${ui}/sidebar/slots.rs`, "page_requires_live_render");
  assert.match(pageLive, /shown_for\(SlotId::SidebarTabs,\s*window,\s*Some\(profile\.as_str\(\)\)\)/);
  assert.match(pageLive, /shown_for\(SlotId::SidebarPinned,\s*window,\s*Some\(profile\.as_str\(\)\)\)/);
  assert.match(pageLive, /live_folders::folded_pinned\(/);
  assert.match(pageLive, /shown_matching\(SlotId::SidebarTabRow,/);
  assert.match(pageLive, /shown_matching\(SlotId::SidebarGroupRow,/);

  const pinnedMatch = bodyOf(`${ui}/sidebar/slots.rs`, "pinned_entry_matches");
  assert.match(pinnedMatch, /model::with_folded_pin_kept\(Some\(tab\),/);

  assert.match(bodyOf(`${ui}/sidebar/slots.rs`, "entry_shows_tab"), /folded_entry_shows_tab\(&rows, child, key\)/);

  const groupBlock = bodyOf(`${ui}/sidebar/group_list.rs`, "group_block");
  assert.match(groupBlock, /c\.sections\.profile\.as_ref\(\)\.unwrap_or\(&c\.window\.profile_id\)/);
});

test("unchanged live state reuses the previous LiveFeed and skips observer notifications", () => {
  const feed = bodyOf(`${ui}/live/feed.rs`, "for_host");
  assert.match(feed, /feed\.folders == folders && feed\.drawn\.matches\(&live\)/);

  const update = bodyOf(`${app}/live/mod.rs`, "update");
  assert.doesNotMatch(update, /Arc::clone\(&guard\)/);

  const updateIf = bodyOf(`${app}/live/mod.rs`, "update_if");
  assert.doesNotMatch(updateIf, /Arc::clone\(&guard\)/);
  assert.match(updateIf, /if !needed\(&guard\) \{\s*return false;\s*\}/);
  assert.match(updateIf, /self\.changed\(persist\);/);
});
