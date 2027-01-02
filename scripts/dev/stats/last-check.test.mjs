import assert from "node:assert/strict";
import { test } from "node:test";
import { changesSince, snapshot } from "./last-check.mjs";

const at = (now, { visitors, dmg, zips, stars }) =>
  JSON.parse(JSON.stringify(snapshot({ now, headline: { allTime: visitors }, copies: undefined, gitHub: { dmg, zips, stars } })));

test("the report compares with the last check and skips what either one lacks", () => {
  const changes = changesSince(at(1, { visitors: 100, dmg: 50, zips: 70, stars: 9 }), at(2, { visitors: 130, dmg: 58, zips: 70, stars: 8 }));
  assert.deepEqual(changes, [["visitors", 30], ["DMG downloads", 8], ["update zips", 0], ["stars", -1]]);
});

test("downloads saved when only the first file counted aren't compared with today's sums", () => {
  const firstFileOnly = { at: 1, visitors: 100, dmg: 27259, zips: 42777, stars: 9 };
  assert.deepEqual(changesSince(firstFileOnly, at(2, { visitors: 130, dmg: 57264, zips: 144742, stars: 9 })), [["visitors", 30], ["stars", 0]]);
});
