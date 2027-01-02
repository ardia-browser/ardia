import assert from "node:assert/strict";
import { test } from "node:test";
import { allFiles, production, read, readCode, rust } from "../../../scripts/lib/gpui-source.mjs";

const FIRST = /\bNAME_FIRST\b|\bfield\(3\)|"first_name"|"given-name"/;
const MIDDLE = /\bNAME_MIDDLE\b|\bfield\(4\)|"middle_name"|"additional-name"/;
const LAST = /\bNAME_LAST\b|\bfield\(5\)|"last_name"|"family-name"/;

const nameLists = (code) =>
  [...code.matchAll(/\[[^[\]{}]*\]|\{[^[\]{}]*\}/g)].map(([list]) => list).filter((list) => FIRST.test(list) && LAST.test(list));

const dropsMiddle = (list) => {
  const [first, middle, last] = [FIRST, MIDDLE, LAST].map((part) => list.search(part));
  return !(first < middle && middle < last);
};

const dropped = (code) => nameLists(code).filter(dropsMiddle);

test("every importer that joins a first and a last name puts the middle name between them (#21001)", () => {
  const sources = [
    ...rust("crates/import-readers/src").map((path) => [path, production(read(path))]),
    ...allFiles("engine/linux/src/ardia/linux", (path) => /\/ac_linux_import[^/]*\.cc$/.test(path)).map((path) => [path, readCode(path)]),
  ];
  const joins = sources.flatMap(([path, code]) => nameLists(code).map(() => path));
  assert.deepEqual(joins.sort(), [
    "crates/import-readers/src/chromium_autofill.rs",
    "crates/import-readers/src/chromium_autofill.rs",
    "engine/linux/src/ardia/linux/ac_linux_import_secrets.cc",
    "engine/linux/src/ardia/linux/ac_linux_import_secrets.cc",
    "engine/linux/src/ardia/linux/ac_linux_import_secrets.cc",
  ]);
  assert.deepEqual(sources.flatMap(([path, code]) => dropped(code).map((list) => `${path}: ${list}`)), []);
});

test("the middle name check rejects the old joins and accepts the fixes", () => {
  const rejected = [
    'joined(&[f.get(&NAME_FIRST), f.get(&NAME_LAST)], " ")',
    'JoinParts({field(3), field(5)}, " ")',
    'JoinParts({JsonText(record, "given-name"), JsonText(record, "family-name")}, " ")',
    'let parts = [row.text("first_name"), row.text("last_name"), row.text("middle_name")];',
  ];
  for (const code of rejected) assert.equal(dropped(code).length, 1, code);
  const accepted = [
    'joined(&[f.get(&NAME_FIRST), f.get(&NAME_MIDDLE), f.get(&NAME_LAST)], " ")',
    'JoinParts({field(3), field(4), field(5)}, " ")',
  ];
  for (const code of accepted) {
    assert.equal(nameLists(code).length, 1, code);
    assert.deepEqual(dropped(code), [], code);
  }
});
