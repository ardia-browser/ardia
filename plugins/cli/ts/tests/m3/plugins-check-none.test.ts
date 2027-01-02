import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { Io } from "../../src/cli-command.ts";
import { runPlugins } from "../../src/plugins-cli.ts";

async function run(verb: "check" | "list", folder: string, json: boolean): Promise<{ code: number; out: string }> {
  const io = new Io(json, []);
  let out = "";
  io.write = (text) => void (out += text);
  return { code: await runPlugins(verb, { data_dir: folder, json }, io), out };
}

test("plugins check says so when there are no plugins to check", async () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-plugins-none-"));
  try {
    const pluginsDir = path.join(folder, "config", "plugins");
    assert.deepEqual(await run("check", folder, false), { code: 0, out: `No plugins in ${pluginsDir}\n` });

    fs.mkdirSync(pluginsDir, { recursive: true });
    assert.deepEqual(await run("check", folder, false), { code: 0, out: `No plugins in ${pluginsDir}\n` });

    fs.writeFileSync(path.join(pluginsDir, "notes.txt"), "");
    assert.deepEqual(await run("check", folder, false), { code: 0, out: `No plugins in ${pluginsDir}\n` });

    const multiline = path.join(folder, "two\nlines");
    const sanitized = await run("check", multiline, false);
    assert.equal(sanitized.code, 0);
    assert.equal(sanitized.out.split("\n").length, 2);
    assert.equal(sanitized.out, `No plugins in ${path.join(folder, "two\\u000alines", "config", "plugins")}\n`);

    const asJson = await run("check", folder, true);
    assert.equal(asJson.code, 0);
    assert.deepEqual(JSON.parse(asJson.out), { ok: true, plugins: [] });
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});

test("plugins list sanitizes control characters in its empty-folder message", async () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-plugins-list-"));
  const hadHost = Object.prototype.hasOwnProperty.call(process.env, "ARDIA_HOST");
  const savedHost = process.env.ARDIA_HOST;
  delete process.env.ARDIA_HOST;
  try {
    const multiline = path.join(folder, "two\nlines");
    const listed = await run("list", multiline, false);
    assert.equal(listed.code, 0);
    assert.equal(listed.out.split("\n").length, 2);
    assert.equal(listed.out, `No plugins in ${path.join(folder, "two\\u000alines", "config", "plugins")}\n`);
  } finally {
    if (hadHost && savedHost !== undefined) process.env.ARDIA_HOST = savedHost;
    else delete process.env.ARDIA_HOST;
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
