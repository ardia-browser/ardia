import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { type Args, Io } from "../../src/cli-command.ts";
import { runTheme } from "../../src/theme-cli.ts";

test("theme new refuses none, leaves none-2 working, and omits theme new hints for none", () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-theme-none-"));
  const config = path.join(folder, "config");
  const themes = path.join(config, "themes");
  const io = new Io(false, []);
  let out = "";
  let said = "";
  io.write = (text) => {
    out += text;
  };
  io.complain = (text) => {
    said += text;
  };
  const theme = (verb: string, args: Args) => runTheme(verb, { data_dir: folder, ...args }, io);
  try {
    fs.mkdirSync(themes, { recursive: true });
    fs.writeFileSync(path.join(themes, "base.json"), '{"dark":{}}');

    assert.equal(theme("new", { name: "none", source: "base" }), 1);
    assert.match(said, /none can't be a theme's name/u);
    assert.deepEqual(fs.readdirSync(themes).sort(), ["base.json"]);

    said = "";
    assert.equal(theme("new", { name: "none" }), 1);
    assert.match(said, /none can't be a theme's name/u);
    assert.deepEqual(fs.readdirSync(themes).sort(), ["base.json"]);

    assert.equal(theme("new", { name: "none-2", source: "base" }), 0);
    assert.deepEqual(fs.readdirSync(themes).sort(), ["base.json", "none-2.json"]);

    for (const [verb, args] of [
      ["get", { theme: "none" }],
      ["set", { theme: "none", key: "dark.accent", value: "#112233" }],
      ["unset", { theme: "none", key: "dark.accent" }],
    ] as [string, Args][]) {
      said = "";
      assert.equal(theme(verb, args), 1, verb);
      assert.match(said, /no theme named none/u, verb);
      assert.doesNotMatch(said, /theme new/u, verb);
    }

    said = "";
    assert.equal(theme("get", { theme: "missing" }), 1);
    assert.match(said, /no theme named missing/u);
    assert.match(said, /ardia theme new missing makes one/u);

    assert.equal(theme("use", { name: "base" }), 0);
    assert.equal(JSON.parse(fs.readFileSync(path.join(config, "config.json"), "utf8")).theme, "base");

    out = "";
    assert.equal(theme("use", { name: "none" }), 0);
    assert.match(out, /theme: none \(Ardia's own palette\)/u);
    assert.equal(JSON.parse(fs.readFileSync(path.join(config, "config.json"), "utf8")).theme, null);
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
