import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const FILE = "mobile/shared/android/src/main/java/com/ardia/blocking/FilterLists.kt";

const functions = (code) => {
  const starts = [...code.matchAll(/^    (?:(?:private|internal|override|suspend) )*fun (\w+)\(/gm)];
  return starts.map((start, at) => ({ name: start[1], body: code.slice(start.index, starts[at + 1]?.index ?? code.length) }));
};

const problems = (code) =>
  functions(code).flatMap(({ name, body }) => {
    if (name === "replaceLoaded") {
      const keepsCounts = /\bruleCount = list\.convertedLines\b/.test(body) && /\bskipped = list\.skippedLines\b/.test(body);
      return keepsCounts && /\brecord = /.test(body) && /\bsaveRecord\(\)/.test(body) ? [] : ["replaceLoaded doesn't save the counts"];
    }
    return [
      ...(/\bloaded\[[^\]]+\] = |\bloaded(?:\.put(?:All)?\(| \+= )/.test(body) ? [`${name} loads rules without replaceLoaded`] : []),
      ...(name !== "compile" && /\bcompile\(/.test(body) && !/\breplaceLoaded\(/.test(body) ? [`${name} compiles lists and doesn't call replaceLoaded`] : []),
    ];
  });

test("Android saves a filter list's rule count wherever it loads the list's rules (#20527)", () => {
  const code = withoutComments(read(FILE), FILE);
  const loaders = functions(code).filter(({ body }) => /\breplaceLoaded\(ids, output\)/.test(body)).map(({ name }) => name);
  assert.deepEqual(loaders, ["loadCompiled", "build"]);
  assert.deepEqual(problems(code), []);
});

test("the rule count check sees a load that leaves the saved counts behind", () => {
  const keep = "    private fun replaceLoaded() {\n        loaded[id] = list\n        x.copy(ruleCount = list.convertedLines, skipped = list.skippedLines)\n        record = updated\n        saveRecord()\n    }\n";
  const load = "    suspend fun load() = withContext(serial) {\n        val output = withContext(work) { compile(ids) }\n        replaceLoaded(ids, output)\n    }\n";
  assert.deepEqual(problems(keep + load), []);
  assert.equal(problems(keep.replace("        saveRecord()\n", "") + load).length, 1);
  assert.equal(problems(keep.replace("ruleCount = list.convertedLines, ", "") + load).length, 1);
  assert.equal(problems(keep + load.replace("        replaceLoaded(ids, output)\n", "")).length, 1);
  assert.equal(problems(keep + load.replace("replaceLoaded(ids, output)", "loaded[id] = list")).length, 2);
});
