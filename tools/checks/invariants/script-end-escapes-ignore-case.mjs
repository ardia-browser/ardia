import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const OWN_FILE = "tools/checks/invariants/script-end-escapes-ignore-case.mjs";
const ESCAPES = /\.replace(?:All)?\(\s*(?:(["'`])<\\?\/(?:script|style)>?\1|\/<\\\/\(?(?:script|style)\)?>?\/(?![a-z]*i)[a-z]*)\s*,\s*(["'`])<\\/g;
const caseBound = (path, source) => [...source.matchAll(ESCAPES)].map(({ index }) => `${path}:${source.slice(0, index).split("\n").length}`);

test("escaping a closing script or style tag ignores case, as HTML does", () => {
  for (const bad of [String.raw`s.replaceAll("</script", "<\\/script")`, String.raw`s.replace(/<\/script/g, "<\\/script")`, String.raw`s.replace(/<\/(style)>/g, '<\\/$1>')`, String.raw`s.replaceAll('</script>', '<\\/script>')`])
    assert.equal(caseBound("a.mjs", bad).length, 1, bad);
  for (const good of [String.raw`s.replace(/<\/script/gi, "<\\/script")`, String.raw`s.replace(/<\/(style)/gi, "<\\/$1")`, 'page.replace("</script>", "more();</script>")', String.raw`s.replaceAll("<", "\\u003c")`])
    assert.deepEqual(caseBound("a.mjs", good), [], good);
  const files = execFileSync("git", ["ls-files", "-z", "--", "*.mjs", "*.cjs", "*.js", "*.ts", "*.tsx", "*.astro"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 }).split("\0").filter((path) => path && path !== OWN_FILE);
  assert.ok(files.includes("scripts/perf/replay.mjs"));
  assert.deepEqual(files.flatMap((path) => caseBound(path, read(path))), [], "match the tag with a regex that has the i flag");
});
