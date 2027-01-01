import assert from "node:assert/strict";
import { test } from "node:test";
import { fixStatus, type Issue } from "./fix-status.ts";
import type { Release } from "./github.ts";

const release: Release = { tag: "v0.2.45", version: "0.2.45", name: "0.2.45", published: "2026-11-06T00:00:00Z", prerelease: false, url: "", dmg: 0, zip: 0, appcast: 0, total: 0, assets: [] };
const issue: Issue = { number: 7, state: "closed", reason: "duplicate", closedAt: Date.parse("2026-11-02T00:00:00Z"), title: "", url: "" };

test("a report whose issue was closed as a duplicate isn't called fixed by the next release", () => {
  const status = fixStatus({ at: Date.parse("2026-11-01T00:00:00Z"), issueNumber: 7, channel: "stable" }, issue, [release], undefined);
  assert.deepEqual([status.state, status.version, status.label], ["duplicate", null, "Closed · duplicate"]);
});
