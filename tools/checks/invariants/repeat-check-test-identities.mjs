import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const SHOWN = /^function showName\([\s\S]*?^}$/m;
const AS_TEXT = [/\.join\(\s*(["'`]) > \1\s*\)/, /\(\$\{[^}]+\}\)`/];
const STRUCTURED = /names\.push\(JSON\.stringify\(\[kind, path, occurrence, note\]\)\)/;

function textIdentities(source) {
  const readers = source.slice(source.indexOf("function nodeReader("), source.indexOf("function readLines(")).replace(SHOWN, "");
  const joined = AS_TEXT.flatMap((pattern) => readers.match(pattern)?.[0] ?? []);
  const pushes = readers.match(/names\.push\(/g)?.length ?? 0;
  return pushes === 1 && STRUCTURED.test(readers) ? joined : [...joined, "names.push"];
}

test("repeat-check never builds a test's identity by joining text (#18594)", () => {
  const push = "names.push(JSON.stringify([kind, path, occurrence, note]));";
  const wrap = (body) => `function nodeReader(record) {\n${body}\n}\nfunction readLines() {}`;
  assert.deepEqual(textIdentities(wrap(push)), []);
  assert.deepEqual(textIdentities(wrap(`${push}\nconst node = [...suites, leaf].join(" > ");`)), ['.join(" > ")']);
  assert.deepEqual(textIdentities(wrap(`${push}\nconst again = \`\${name} (\${i + 1})\`;`)), ["(${i + 1})`"]);
  assert.deepEqual(textIdentities(wrap("names.push(name);")), ["names.push"]);
  assert.deepEqual(textIdentities(wrap(`${push}\nnames.push(name);`)), ["names.push"]);
  assert.deepEqual(textIdentities(read("scripts/dev/agent/repeat-check.mjs")), []);
});
