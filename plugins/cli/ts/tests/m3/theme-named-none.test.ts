import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { type Args, Io } from "../../src/cli-command.ts";
import { runTheme } from "../../src/theme-cli.ts";

test("theme new refuses none, the name theme use keeps for Ardia's own look", () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-theme-none-"));
  const themes = path.join(folder, "config", "themes");
  const io = new Io(false, []);
  let said = "";
  io.write = () => {};
  io.complain = (text) => void (said += text);
  const theme = (verb: string, args: Args) => runTheme(verb, { data_dir: folder, ...args }, io);
  try {
    fs.mkdirSync(themes, { recursive: true });
    fs.writeFileSync(path.join(themes, "base.json"), '{"dark":{}}');
    assert.equal(theme("new", { name: "none", source: "base" }), 1);
    assert.match(said, /none can't be a theme's name/u);
    assert.deepEqual(fs.readdirSync(themes), ["base.json"]);
    assert.equal(theme("new", { name: "none-2", source: "base" }), 0);
    said = "";
    assert.equal(theme("get", { theme: "none" }), 1);
    assert.match(said, /no theme named none/u);
    assert.doesNotMatch(said, /theme new/u);
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
