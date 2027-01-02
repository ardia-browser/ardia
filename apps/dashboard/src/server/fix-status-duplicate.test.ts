import assert from "node:assert/strict";
import { test } from "node:test";
import { fixStatus, type Issue } from "./fix-status.ts";
import type { Release } from "./github.ts";

const release: Release = {
  tag: "v0.2.45",
  version: "0.2.45",
  name: "0.2.45",
  published: "2026-11-06T00:00:00Z",
  prerelease: false,
  url: "",
  dmg: 0,
  zip: 0,
  appcast: 0,
  total: 0,
  assets: [],
};

const duplicateIssue = (closedAt: string): Issue => ({
  number: 7,
  state: "closed",
  reason: "duplicate",
  closedAt: Date.parse(closedAt),
  title: "",
  url: "",
});

test("a report whose issue was closed as a duplicate isn't called fixed by the next release", () => {
  const at = Date.parse("2026-11-01T00:00:00Z");
  const report = { at, issueNumber: 7, channel: "stable" };
  const status = fixStatus(report, duplicateIssue("2026-11-02T00:00:00Z"), [release], undefined);
  assert.deepEqual([status.state, status.version, status.label], ["duplicate", null, "Closed · duplicate"]);

  const withoutReleases = fixStatus(report, duplicateIssue("2026-11-02T00:00:00Z"), null, undefined);
  assert.equal(withoutReleases.state, "duplicate");

  const afterLatest = fixStatus(report, duplicateIssue("2026-11-07T00:00:00Z"), [release], undefined);
  assert.equal(afterLatest.state, "duplicate");

  const withHistory = fixStatus(report, duplicateIssue("2026-11-02T00:00:00Z"), [release], {
    versions: ["0.2.44", "0.2.45"],
    exceptions: [
      { at: at - 60_000, version: "0.2.44", type: "EXC_BAD_ACCESS" },
      { at: at + 10 * 86_400_000, version: "0.2.45", type: "EXC_BAD_ACCESS" },
    ],
  });
  assert.deepEqual(withHistory, {
    state: "duplicate",
    version: null,
    label: "Closed · duplicate",
    errorTypes: ["EXC_BAD_ACCESS"],
  });
});
