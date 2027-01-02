import assert from "node:assert/strict";
import { test } from "node:test";
import { files, readCode, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const SRC = "plugins/cli/ts/src";
const OWNER = `${SRC}/browse/read/readurl.ts`;

const blockLists = (code) =>
  [...code.matchAll(/\[[^[\]]*\]/g)].filter(([list]) => ["p", "div", "section"].every((tag) => new RegExp(`(["'\`])${tag}\\1`).test(list))).length;

test("the ardia command keeps one list of the HTML tags that break a line", () => {
  assert.equal(blockLists(readCode(OWNER)), 1);
  assert.deepEqual(files(SRC, (path) => path.endsWith(".ts") && path !== OWNER).filter((path) => blockLists(readCode(path)) > 0), []);
});

test("the check finds a second tag list", () => {
  const code = (text) => withoutComments(text, "file.ts");
  assert.equal(blockLists(code('const RAW_BLOCK = new Set(["p", "div", "section", "li"]);')), 1);
  assert.equal(blockLists(code('const RAW_BLOCK = new Set([...BLOCK, "li", "td"]);')), 0);
});
