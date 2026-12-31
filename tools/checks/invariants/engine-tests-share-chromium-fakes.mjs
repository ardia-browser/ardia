import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { root } from "../../../scripts/lib/gpui-source.mjs";
import baseline from "./engine-chromium-fakes-baseline.json" with { type: "json" };

const SHARED = "engine/desktop/tests/chromium/";
const LONGEST_FAKE = 12;
const LONGEST_EMBEDDED_HEADER = 40;

const heads = /^[ \t]*(?:template *<[^\n]*>\s*)?(?:class|struct) (\w+)(?:<[^\n{]*>)?(?: final)?(?: *:[^;{]*)?\s*\{/gm;
const fakes = (source) =>
  [...source.matchAll(heads)].map((head) => {
    let end = head.index + head[0].length;
    for (let depth = 1; depth && end < source.length; end++) depth += (source[end] === "{") - (source[end] === "}");
    return { type: head[1], lines: source.slice(head.index, end).trim().split("\n").length };
  });
const embeddedHeaders = (source) =>
  [...source.matchAll(/(["'])([\w./-]+\.h)\1\s*:\s*[rf]*("""|''')([\s\S]*?)\3/g)].map(([, , path, , text]) => ({ path, lines: text.trim().split("\n").length }));

const files = readdirSync(join(root, "engine"), { recursive: true })
  .map((path) => `engine/${path.replaceAll("\\", "/")}`)
  .filter((path) => /test/.test(path) && /\.(?:py|h|cc|mm)$/.test(path));
const read = (path) => readFileSync(join(root, path), "utf8");
const sharedFiles = files.filter((path) => path.startsWith(SHARED));
const sharedTypes = new Set(sharedFiles.flatMap((path) => fakes(read(path)).map(({ type }) => type)));
const longFakes = (path, source) => fakes(source).filter(({ type, lines }) => sharedTypes.has(type) && lines > LONGEST_FAKE).map(({ type }) => `${path}#${type}`);

test("engine tests take Chromium's base types from the shared headers instead of writing their own", () => {
  for (const type of ["DictValue", "GURL", "OnceCallback", "WeakPtr"]) assert.ok(sharedTypes.has(type), `${SHARED} no longer fakes ${type}`);
  const found = files.filter((path) => !path.startsWith(SHARED)).flatMap((path) => longFakes(path, read(path))).sort();
  const known = new Set(baseline);
  assert.deepEqual(found.filter((fake) => !known.has(fake)), [], `include the header from ${SHARED} (-I) and extend it there if it lacks something`);
  assert.deepEqual(baseline.filter((fake) => !found.includes(fake)), [], "remove these from engine-chromium-fakes-baseline.json: they are gone");
});

test("a fake Chromium header of an engine test is a file, not a long string in Python", () => {
  const paths = new Set(sharedFiles.map((path) => path.slice(SHARED.length)));
  const embedded = files.filter((path) => path.endsWith(".py")).flatMap((file) => embeddedHeaders(read(file)).map((header) => ({ file, ...header })));
  assert.deepEqual(embedded.filter(({ lines }) => lines > LONGEST_EMBEDDED_HEADER), [], "put the header in a folder beside the test and pass it with -I");
  assert.deepEqual(embedded.filter(({ path, lines }) => paths.has(path) && lines > LONGEST_FAKE), [], `${SHARED} already has this header`);
});

test("the check sees a copied fake in a header, a scenario and a Python string", () => {
  const fake = `template <typename T>\nclass WeakPtr {\n public:\n${"  T* get() const { return target_; }\n".repeat(LONGEST_FAKE)}};\n`;
  for (const source of [fake, `namespace base {\n${fake}}\n`, `HARNESS = r'''\n${fake}'''\n`]) assert.deepEqual(longFakes("a", source), ["a#WeakPtr"]);
  assert.deepEqual(longFakes("a", "struct WeakPtr {\n  int* value;\n};\n"), []);
  assert.deepEqual(longFakes("a", fake.replace("WeakPtr", "TabBinding")), []);
  assert.deepEqual(embeddedHeaders(`STUBS = {\n    'base/values.h': r'''\n#pragma once\nint x;\n''',\n}`), [{ path: "base/values.h", lines: 2 }]);
});
