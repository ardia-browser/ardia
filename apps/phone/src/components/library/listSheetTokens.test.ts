import assert from "node:assert/strict";
import { test } from "node:test";
import { libraryLayout, librarySegmentAt, librarySwitcherShowsName, libraryToolbarSwitcherBudget, listRowLayout, listRowTitleLines } from "./listSheetTokens.ts";

const roomy = 320;

test("a native list row's title takes one line at normal sizes and up to three from the large-text threshold, for Spaces, Archive and the Library alike", () => {
  assert.equal(listRowTitleLines({ fontScale: 1, titleWidth: roomy }), 1);
  assert.equal(listRowTitleLines({ fontScale: 1, titleWidth: null }), 1);
  assert.equal(listRowTitleLines({ fontScale: listRowLayout.largeTextScale - 0.01, titleWidth: roomy * listRowLayout.largeTextScale }), 1);
  assert.equal(listRowTitleLines({ fontScale: listRowLayout.largeTextScale, titleWidth: roomy }), 3);
  assert.equal(listRowTitleLines({ fontScale: 3, titleWidth: roomy }), 3);
});

test("a narrow row's title gets a second line at ordinary text sizes, measured against the width the text scale needs, and large text keeps its three lines however narrow the row", () => {
  assert.equal(listRowTitleLines({ fontScale: 1, titleWidth: listRowLayout.narrowTitleWidth - 1 }), listRowLayout.narrowTitleLines);
  assert.equal(listRowTitleLines({ fontScale: 1, titleWidth: listRowLayout.narrowTitleWidth }), 1);
  assert.equal(listRowTitleLines({ fontScale: 1.2, titleWidth: listRowLayout.narrowTitleWidth }), listRowLayout.narrowTitleLines);
  assert.equal(listRowTitleLines({ fontScale: 1.2, titleWidth: listRowLayout.narrowTitleWidth * 1.2 }), 1);
  assert.equal(listRowTitleLines({ fontScale: listRowLayout.largeTextScale, titleWidth: 100 }), listRowLayout.largeTextTitleLines);
  assert.ok(listRowLayout.narrowTitleLines > listRowLayout.titleLines && listRowLayout.narrowTitleLines <= listRowLayout.largeTextTitleLines);
});

test("the library switcher names its selected section only when the name, the other two icons and Done with the menu all fit beside it", () => {
  assert.equal(librarySwitcherShowsName("Bookmarks", 1, 3, libraryToolbarSwitcherBudget(402)), true);
  assert.equal(librarySwitcherShowsName("Downloads", 1, 3, libraryToolbarSwitcherBudget(320)), false);
  assert.equal(librarySwitcherShowsName("History", 1, 3, 3 * libraryLayout.switcherTarget), false);
  const roomyBudget = libraryToolbarSwitcherBudget(430);
  assert.ok(librarySwitcherShowsName("Downloads", 1, 3, roomyBudget));
  assert.equal(librarySwitcherShowsName("Downloads", 4, 3, roomyBudget), librarySwitcherShowsName("Downloads", libraryLayout.switcherNameScaleCap, 3, roomyBudget));
});

test("a touch or drag on the library switcher picks the segment under the finger, and the nearest one past either end", () => {
  const frames = [{ x: 2, width: 44 }, { x: 46, width: 110 }, { x: 156, width: 44 }];
  assert.equal(librarySegmentAt(10, frames), 0);
  assert.equal(librarySegmentAt(100, frames), 1);
  assert.equal(librarySegmentAt(160, frames), 2);
  assert.equal(librarySegmentAt(-20, frames), 0);
  assert.equal(librarySegmentAt(260, frames), 2);
  assert.equal(librarySegmentAt(10, []), -1);
});
