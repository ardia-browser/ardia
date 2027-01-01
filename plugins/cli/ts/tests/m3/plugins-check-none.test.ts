import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { Io } from "../../src/cli-command.ts";
import { runPlugins } from "../../src/plugins-cli.ts";

async function check(folder: string, json: boolean): Promise<{ code: number; out: string }> {
  const io = new Io(json, []);
  let out = "";
  io.write = (text) => void (out += text);
  return { code: await runPlugins("check", { data_dir: folder, json }, io), out };
}

test("plugins check says so when there are no plugins to check", async () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-plugins-none-"));
  try {
    assert.deepEqual(await check(folder, false), { code: 0, out: `No plugins in ${path.join(folder, "config", "plugins")}\n` });
    assert.equal((await check(path.join(folder, "two\nlines"), false)).out.split("\n").length, 2);
    assert.deepEqual(JSON.parse((await check(folder, true)).out), { ok: true, plugins: [] });
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
