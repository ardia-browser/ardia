import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const wholeLists = (code) =>
  [...code.matchAll(/\bdefaults\s*\.data\(forKey:[^}]{0,200}?\.decode\(\s*\[|\b(?:decodeFrom|encodeTo)String\(\s*ListSerializer\(\s*(?!String\b)/g)].length;

test("phones read and save a stored list entry by entry, so one unreadable entry hides and deletes nothing else (#20515)", () => {
  const files = execFileSync("git", ["-C", root, "ls-files", "-z", "--", "apps/ios/*.swift", "apps/android/*.kt", "mobile/shared/android/*.kt"], { encoding: "utf8" })
    .split("\0")
    .filter((path) => path && !/\/(?:Tests|test|androidTest)\//.test(path));
  assert.ok(files.length > 100);
  const found = files.filter((path) => wholeLists(withoutComments(read(path), path)));
  assert.deepEqual(found, [], "split the stored text with storedListEntries, decode each entry and save the unreadable ones back in place");
});

test("the list check tells a whole-list read or save from that of an entry", () => {
  assert.equal(wholeLists("guard let data = defaults.data(forKey: key), let rules = try? JSONDecoder().decode([Rule].self, from: data)"), 1);
  assert.equal(wholeLists("defaults.data(forKey: key)\n  .flatMap { try? decoder.decode([String: Site].self, from: $0) }"), 1);
  assert.equal(wholeLists("json.decodeFromString(ListSerializer(Rule.serializer()), text)"), 1);
  assert.equal(wholeLists("json.encodeToString(ListSerializer(Rule.serializer()), rules)"), 1);
  assert.equal(wholeLists("json.decodeFromString(ListSerializer(String.serializer()), text)"), 0);
  assert.equal(wholeLists("json.encodeToString(ListSerializer(String.serializer()), names)"), 0);
  assert.equal(wholeLists("defaults.data(forKey: key)\ntry? JSONDecoder().decode(Rule.self, from: entry)"), 0);
});
