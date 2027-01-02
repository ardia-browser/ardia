import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { linuxPageScript } from "../../../scripts/lib/linux-page-script.mjs";

const SHARED = "crates/engine/src/page_script.js";
const GENERATOR = "engine/linux/src/ardia/linux/generate_page_script.py";
const MOST_LINUX_EDITS = 54;
const linesOf = (text) => new Set(text.split("\n").map((line) => line.trim()).filter((line) => line.length > 12));
const shared = linesOf(read(SHARED));
const isFork = (text) => [...linesOf(text)].filter((line) => shared.has(line)).length >= shared.size * 0.3;

function linuxFrom(source) {
  const dir = mkdtempSync(join(tmpdir(), "ardia-page-script-source-"));
  try {
    const input = join(dir, "page_script.js");
    writeFileSync(input, source);
    return linuxPageScript(new URL("../../../engine/linux/src/ardia/linux/generate_page_script.py", import.meta.url), input);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("the page script has one source, and the Linux engine builds from it", () => {
  const scripts = execFileSync("git", ["-C", root, "ls-files", "-z", "--", "*.js", "*.mjs", "*.cjs", "*.ts", ":!third_party"], { encoding: "utf8", maxBuffer: 1 << 26 })
    .split("\0").filter((path) => path && path !== SHARED && existsSync(join(root, path)));
  assert.deepEqual(scripts.filter((path) => isFork(read(path))), [], `change ${SHARED}, or add what only Linux needs to ${GENERATOR}`);
  assert.ok(isFork(linuxFrom(read(SHARED))), "the check would find the Linux script if someone committed it");
  assert.match(read("engine/linux/copies.tsv"), /^crates\/engine\/src\/page_script\.js\tardia\/core\/page_script\.js$/m);
});

test("the Linux edits only shrink", () => {
  const edits = read(GENERATOR).match(/^ {4}\(r'''$/gm).length;
  assert.equal(edits, MOST_LINUX_EDITS, "put the change in the shared script, and lower MOST_LINUX_EDITS when an edit goes away");
});

test("a shared change reaches Linux, and a change under a Linux edit fails the build", () => {
  const source = read(SHARED);
  assert.ok(linuxFrom(source.replace("\n  return receive;\n})", "\n  sharedFixture();\n  return receive;\n})")).includes("sharedFixture();"));
  for (const changed of [
    source.replace("const neverActivated = ", "const neverActive = "),
    source.replace("  const startedVideos = new WeakSet();\n", "$&$&"),
    source.replace('for (const type of ["load", "loadeddata", "playing"])', 'for (const type of ["load", "playing"])'),
  ]) {
    assert.notEqual(changed, source);
    assert.throws(() => linuxFrom(changed), /no longer has exactly one .*update LINUX_EDITS/s);
  }
});
