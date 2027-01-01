import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { build } from "../../src/scripts/build.ts";

const FAKE_ESBUILD = `#!/bin/sh
for arg; do
  case "$arg" in
    --metafile=*) printf '{"inputs":{}}' > "\${arg#--metafile=}" ;;
    --outfile=*) : > "\${arg#--outfile=}" ;;
  esac
done
`;

test.skipIf(process.platform === "win32")("a userscript saved with a byte order mark keeps its header", async () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-script-bom-"));
  const esbuild = path.join(folder, "esbuild");
  const script = path.join(folder, "notes.user.js");
  const saved = process.env.ARDIA_TEST_ESBUILD;
  fs.writeFileSync(esbuild, FAKE_ESBUILD, { mode: 0o755 });
  fs.writeFileSync(script, "\ufeff// ==UserScript==\r\n// @name Page Notes\r\n// @match https://example.com/*\r\n// ==/UserScript==\r\n");
  process.env.ARDIA_TEST_ESBUILD = esbuild;
  try {
    const { meta } = await build(script);
    assert.equal(meta.name, "Page Notes");
    assert.deepEqual(meta.matches, ["https://example.com/*"]);
    assert.deepEqual(meta.warnings, []);
  } finally {
    if (saved === undefined) delete process.env.ARDIA_TEST_ESBUILD;
    else process.env.ARDIA_TEST_ESBUILD = saved;
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
