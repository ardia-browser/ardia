import assert from "node:assert/strict";
import { test } from "node:test";
import { submitLands, type SubmitFrom } from "./editing.ts";

const field = (editing: string | null, selectedId: string | null, incognito = false): SubmitFrom => ({ editing, selectedId, incognito, fromField: true });
const normalTab = () => ({ isPrivate: false, loads: true });

test("Enter while editing a page loads in that page's tab, whatever the field holds", () => {
  assert.deepEqual(submitLands(field("tab-1", "tab-1"), normalTab), { kind: "editedTab", tabId: "tab-1" });
});

test("Enter from a fresh search opens a new tab", () => {
  assert.deepEqual(submitLands(field(null, "tab-1"), normalTab), { kind: "newTab" });
});

test("an edit opens a new tab once its tab is no longer selected or can't load", () => {
  assert.deepEqual(submitLands(field("tab-1", "tab-2"), normalTab), { kind: "newTab" });
  assert.deepEqual(submitLands(field("tab-1", null), normalTab), { kind: "newTab" });
  assert.deepEqual(submitLands(field("tab-1", "tab-1"), () => ({ isPrivate: false, loads: false })), { kind: "newTab" });
  assert.deepEqual(submitLands(field("tab-1", "tab-1"), () => null), { kind: "newTab" });
});

test("switching to Incognito mid-edit sends the edit to a new private tab, and back again", () => {
  assert.deepEqual(submitLands(field("tab-1", "tab-1", true), normalTab), { kind: "newTab" });
  assert.deepEqual(submitLands(field("tab-1", "tab-1", false), () => ({ isPrivate: true, loads: true })), { kind: "newTab" });
  assert.deepEqual(submitLands(field("tab-1", "tab-1", true), () => ({ isPrivate: true, loads: true })), { kind: "editedTab", tabId: "tab-1" });
});

test("a page opened from anywhere but the search field never replaces the page being edited", () => {
  assert.deepEqual(submitLands({ ...field("tab-1", "tab-1"), fromField: false }, normalTab), { kind: "newTab" });
});

test("only the edited tab is looked up", () => {
  const asked: string[] = [];
  const look = (id: string) => (asked.push(id), normalTab());
  submitLands(field("tab-1", "tab-1"), look);
  submitLands(field("tab-1", "tab-2"), look);
  submitLands({ ...field("tab-1", "tab-1"), fromField: false }, look);
  assert.deepEqual(asked, ["tab-1"]);
});
