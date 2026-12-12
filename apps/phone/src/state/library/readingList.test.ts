import assert from "node:assert/strict";
import test from "node:test";
import type { SyncedReadingListItem } from "../../platform/sync.ts";
import type { ReadingListRow } from "../store/browserDatabase.ts";
import { readingListMatches, readingListSections, reconcileReadingList, visibleReadingList } from "./readingList.ts";

const row = (url: string, extra: Partial<ReadingListRow> = {}): ReadingListRow => ({
  url,
  profileScope: "p1",
  title: url,
  addedAt: 100,
  readAt: null,
  syncState: "synced",
  ...extra,
});

const remote = (url: string, extra: Partial<SyncedReadingListItem> = {}): SyncedReadingListItem => ({
  url,
  title: url,
  addedAt: 100,
  readAt: null,
  ...extra,
});

test("visibleReadingList hides pending deletes and sorts newest first", () => {
  const items = visibleReadingList([
    row("https://old.example/", { addedAt: 10 }),
    row("https://gone.example/", { addedAt: 30, syncState: "pendingDelete" }),
    row("https://new.example/", { addedAt: 20 }),
  ]);
  assert.deepEqual(items.map((item) => item.url), ["https://new.example/", "https://old.example/"]);
});

test("readingListSections splits unread and read items and readingListMatches matches title and URL words", () => {
  const items = [
    { url: "https://a.example/rust", title: "Rust Book", addedAt: 10, readAt: null },
    { url: "https://b.example/swift", title: "Swift Guide", addedAt: 30, readAt: 40 },
    { url: "https://c.example/notes", title: "Design Notes", addedAt: 20, readAt: null },
  ];
  const sections = readingListSections(items);
  assert.deepEqual(
    sections.map((section) => [section.id, section.title, section.items.map((item) => item.url)]),
    [
      ["unread", "Unread", ["https://c.example/notes", "https://a.example/rust"]],
      ["read", "Read", ["https://b.example/swift"]],
    ],
  );
  assert.deepEqual(readingListMatches(items, "swift guide").map((item) => item.url), ["https://b.example/swift"]);
  assert.deepEqual(readingListMatches(items, "notes c.example").map((item) => item.url), ["https://c.example/notes"]);
  assert.deepEqual(readingListMatches(items, "missing"), []);
});

test("reconcileReadingList pushes local-only items, pulls new remote items, updates changed items, and removes remotely deleted items", () => {
  const local = [
    row("https://local.example/", { title: "Local", addedAt: 10, syncState: "local" }),
    row("https://kept.example/", { title: "Old Title", addedAt: 20, readAt: null, syncState: "synced" }),
    row("https://deleted-remotely.example/", { title: "Gone", addedAt: 30, syncState: "synced" }),
    row("https://unchanged.example/", { title: "Same", addedAt: 40, readAt: 50, syncState: "synced" }),
  ];
  const synced = [
    remote("https://kept.example/", { title: "New Title", addedAt: 20, readAt: 99 }),
    remote("https://unchanged.example/", { title: "Same", addedAt: 40, readAt: 50 }),
    remote("https://from-other-phone.example/", { title: "Other Phone", addedAt: 60, readAt: null }),
  ];
  const plan = reconcileReadingList(local, synced, "p1", new Set());
  assert.deepEqual(plan.push.map((r) => r.url), ["https://local.example/"]);
  assert.deepEqual(plan.remove, ["https://deleted-remotely.example/"]);
  assert.deepEqual(
    plan.upsert.map((r) => [r.url, r.title, r.readAt, r.syncState]),
    [
      ["https://kept.example/", "New Title", 99, "synced"],
      ["https://from-other-phone.example/", "Other Phone", null, "synced"],
    ],
  );
});

test("reconcileReadingList protects in-flight ops, retries interrupted pending ops, and settles handed-off ops", () => {
  const local = [
    row("https://saving-now.example/", { syncState: "pendingSave" }),
    row("https://deleting-now.example/", { syncState: "pendingDelete" }),
    row("https://saved-settled.example/", { title: "Saved", syncState: "pendingSave" }),
    row("https://deleted-settled.example/", { syncState: "pendingDelete" }),
    row("https://crashed-save.example/", { title: "Unsent", syncState: "pendingSave" }),
    row("https://crashed-delete.example/", { title: "Stale", syncState: "pendingDelete" }),
    row("https://save-lost-to-remote-delete.example/", { syncState: "pendingSave" }),
    row("https://delete-lost-to-remote-readd.example/", { syncState: "pendingDelete" }),
  ];
  const synced = [
    remote("https://deleting-now.example/"),
    remote("https://saved-settled.example/", { title: "Saved" }),
    remote("https://crashed-delete.example/", { title: "Stale" }),
    remote("https://delete-lost-to-remote-readd.example/", { title: "Re-added", addedAt: 500 }),
  ];
  const inFlight = new Set(["https://saving-now.example/", "https://deleting-now.example/"]);
  const settled = new Set(["https://save-lost-to-remote-delete.example/", "https://delete-lost-to-remote-readd.example/"]);
  const plan = reconcileReadingList(local, synced, "p1", inFlight, settled);
  assert.deepEqual(plan.push.map((r) => r.url), ["https://crashed-save.example/"]);
  assert.deepEqual(plan.pushDelete, ["https://crashed-delete.example/"]);
  assert.deepEqual(plan.remove.sort(), ["https://deleted-settled.example/", "https://save-lost-to-remote-delete.example/"]);
  assert.deepEqual(
    plan.upsert.map((r) => [r.url, r.title, r.syncState]),
    [
      ["https://saved-settled.example/", "Saved", "synced"],
      ["https://delete-lost-to-remote-readd.example/", "Re-added", "synced"],
    ],
  );
});

test("reconcileReadingList clamps long remote titles so synced rows do not upsert repeatedly", () => {
  const longTitle = "x".repeat(2000);
  const clamped = "x".repeat(1024);
  const first = reconcileReadingList([], [remote("https://long.example/", { title: longTitle })], "p1", new Set());
  assert.equal(first.upsert.length, 1);
  assert.equal(first.upsert[0]!.title, clamped);

  const second = reconcileReadingList(first.upsert, [remote("https://long.example/", { title: longTitle })], "p1", new Set());
  assert.deepEqual(second, { upsert: [], remove: [], push: [], pushDelete: [] });
});
