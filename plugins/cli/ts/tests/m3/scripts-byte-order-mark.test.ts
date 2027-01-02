import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { build, readText } from "../../src/scripts/build.ts";
import { parseMeta, ScriptError } from "../../src/scripts/userscript.ts";

const UTF8_BOM = Buffer.from([0xef, 0xbb, 0xbf]);
const HEADER_WITH_CRLF =
  "// ==UserScript==\r\n// @name Page Notes\r\n// @match https://example.com/*\r\n// ==/UserScript==\r\nconst mark = \"\ufeff\";\r\n";

const FAKE_ESBUILD = `#!/bin/sh
for arg; do
  case "$arg" in
    --metafile=*) printf '{"inputs":{}}' > "\${arg#--metafile=}" ;;
    --outfile=*) : > "\${arg#--outfile=}" ;;
  esac
done
`;

test("readText strips a leading UTF-8 BOM so parseMeta keeps the userscript header", () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-script-bom-"));
  const script = path.join(folder, "notes.user.js");
  const invalid = path.join(folder, "invalid.user.js");
  try {
    fs.writeFileSync(script, Buffer.concat([UTF8_BOM, Buffer.from(HEADER_WITH_CRLF, "utf8")]));
    const source = readText(script);
    assert.equal(source.startsWith("\ufeff"), false);
    assert.equal(source.startsWith("// ==UserScript==\n"), true);
    assert.equal(source.includes("const mark = \"\ufeff\";"), true);
    const meta = parseMeta(source, path.basename(script));
    assert.equal(meta.name, "Page Notes");
    assert.deepEqual(meta.matches, ["https://example.com/*"]);
    assert.deepEqual(meta.warnings, []);
    fs.writeFileSync(invalid, Buffer.from([0xff, 0xfe]));
    assert.throws(() => readText(invalid));
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});

test.skipIf(process.platform === "win32")("build strips a leading UTF-8 BOM so a userscript keeps its header and clean source", async () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-script-bom-"));
  const esbuild = path.join(folder, "esbuild");
  const script = path.join(folder, "notes.user.js");
  const invalid = path.join(folder, "invalid.user.js");
  const saved = process.env.ARDIA_TEST_ESBUILD;
  fs.writeFileSync(esbuild, FAKE_ESBUILD, { mode: 0o755 });
  fs.writeFileSync(script, Buffer.concat([UTF8_BOM, Buffer.from(HEADER_WITH_CRLF, "utf8")]));
  fs.writeFileSync(invalid, Buffer.from([0xff, 0xfe]));
  process.env.ARDIA_TEST_ESBUILD = esbuild;
  try {
    const built = await build(script);
    assert.equal(built.meta.name, "Page Notes");
    assert.deepEqual(built.meta.matches, ["https://example.com/*"]);
    assert.deepEqual(built.meta.warnings, []);
    assert.equal(built.source.startsWith("\ufeff"), false);
    assert.equal(built.source.startsWith("// ==UserScript==\n"), true);
    assert.equal(built.source.includes("const mark = \"\ufeff\";"), true);
    await assert.rejects(() => build(invalid), (error: unknown) => error instanceof ScriptError && /isn't UTF-8 text/.test(error.message));
  } finally {
    if (saved === undefined) delete process.env.ARDIA_TEST_ESBUILD;
    else process.env.ARDIA_TEST_ESBUILD = saved;
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
