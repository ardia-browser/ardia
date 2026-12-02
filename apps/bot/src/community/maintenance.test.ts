import assert from "node:assert/strict";
import test from "node:test";
import { searchWords, similarIssues } from "./forum.js";
import type { GitHubIssue } from "./github.js";
import { cleanupAction, syncAction, trackedIssueNumber } from "./sync.js";

test("trackedIssueNumber reads the latest linked issue", () => {
  assert.equal(trackedIssueNumber(["🔗 Tracked on GitHub: <https://github.com/ardia-browser/ardia/issues/12>", "🔗 Tracked on GitHub: <https://github.com/ardia-browser/ardia/issues/2462>"]), 2462);
  assert.equal(trackedIssueNumber(["https://github.com/other/repo/issues/5"]), undefined);
});

test("syncAction maps GitHub states", () => {
  assert.equal(syncAction({ state: "open" }), undefined);
  assert.equal(syncAction({ state: "closed", state_reason: "completed" }), "fixed");
  assert.equal(syncAction({ state: "closed", state_reason: "not_planned" }), "not_planned");
});

test("cleanupAction waits for the stale delay", () => {
  const base = { now: new Date("2026-12-10T00:00:00Z"), staleDays: 7, needsInfoTag: "Needs info", fixedTag: "Fixed" };
  assert.equal(cleanupAction({ ...base, tagNames: ["Needs info"], lastActivity: new Date("2026-12-01T00:00:00Z") }), "close-needs-info");
  assert.equal(cleanupAction({ ...base, tagNames: ["Needs info"], lastActivity: new Date("2026-12-08T00:00:00Z") }), undefined);
  assert.equal(cleanupAction({ ...base, tagNames: ["Fixed", "Needs info"], lastActivity: new Date("2026-12-01T00:00:00Z") }), "archive-fixed");
  assert.equal(cleanupAction({ ...base, tagNames: ["Windows"], lastActivity: new Date("2026-11-01T00:00:00Z") }), undefined);
});

test("similarIssues keeps matching GitHub issues", () => {
  const issues: GitHubIssue[] = [
    { number: 10, title: "Auto picture-in-picture stopped working", state: "closed", state_reason: "completed", html_url: "https://github.com/ardia-browser/ardia/issues/10" },
    { number: 11, title: "Sync passwords with iCloud", state: "open", html_url: "https://github.com/ardia-browser/ardia/issues/11" },
  ];
  const found = similarIssues("PiP no longer opens automatically when I change tab", issues);
  assert.deepEqual(found.map((issue) => issue.number), [10]);
  assert.equal(found[0]?.closed, true);
});

test("searchWords keeps the most specific words as typed", () => {
  assert.deepEqual(searchWords("Toolbar gets clipped when it opens on hover"), ["toolbar", "clipped", "opens"]);
  assert.deepEqual(searchWords("it is slow"), ["slow"]);
});
