import assert from "node:assert/strict";
import { test } from "node:test";
import { collapsedPinGroups } from "./collapsedPinGroups.ts";

test("parked pinned groups come back collapsed and keep their tabs and nesting", () => {
  const parked = {
    p1: {
      tabs: [{ id: "t1", groupId: "g2", url: "https://example.test/a" }],
      groups: [
        { id: "g1", name: "Work", icon: null, color: null, collapsed: false },
        { id: "g2", name: "Mail", icon: null, color: null, collapsed: false, parentId: "g1" },
      ],
    },
  };
  const out = collapsedPinGroups(parked);
  assert.deepEqual(out.p1.groups, [
    { id: "g1", name: "Work", icon: null, color: null, collapsed: true },
    { id: "g2", name: "Mail", icon: null, color: null, collapsed: true, parentId: "g1" },
  ]);
  assert.deepEqual(out.p1.tabs, parked.p1.tabs);
});

test("profiles without parked groups and the input object are left as they were", () => {
  const parked = { p1: { tabs: [], groups: [] }, p2: { tabs: [], groups: [{ id: "g", name: "A", icon: null, color: null, collapsed: false }] } };
  const before = structuredClone(parked);
  const out = collapsedPinGroups(parked);
  assert.deepEqual(out.p1, { tabs: [], groups: [] });
  assert.equal(out.p2.groups[0].collapsed, true);
  assert.deepEqual(parked, before);
});
