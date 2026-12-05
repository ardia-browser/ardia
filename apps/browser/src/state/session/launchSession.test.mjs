import assert from "node:assert/strict";
import { test } from "node:test";
import { docs } from "../../test-native/shell.ts";
import { loadSession } from "./launchSession.ts";

test("Start fresh relaunches parked pinned groups collapsed", () => {
  docs.clear();
  docs.set(
    "session.json",
    JSON.stringify({
      version: 11,
      settings: { restoreSession: false },
      parkedPins: {
        p1: {
          tabs: [{ id: "t1", groupId: "g1", url: "https://example.test/a", profileId: "p1" }],
          groups: [{ id: "g1", name: "Work", icon: null, color: null, collapsed: false }],
        },
      },
    }),
  );
  const group = loadSession({ restoreSession: false })?.parkedPins?.p1?.groups[0];
  assert.equal(group?.collapsed, true);
});
