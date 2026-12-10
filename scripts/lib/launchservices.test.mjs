import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { forgetApps, installedCopy } from "./launchservices.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../..");
const helper = join(here, "launchservices.sh");

function fixture() {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "ac-launchservices-")));
  const log = join(dir, "lsregister.log");
  const dump = join(dir, "dump.txt");
  const tool = join(dir, "lsregister");
  writeFileSync(log, "");
  writeFileSync(dump, "");
  writeFileSync(tool, `#!/usr/bin/env bash\n[ "$1" = -dump ] && { cat ${JSON.stringify(dump)}; exit 0; }\nprintf '%s\\n' "$*" >> ${JSON.stringify(log)}\n`);
  chmodSync(tool, 0o755);
  const installed = join(dir, "Installed/Ardia.app");
  mkdirSync(join(installed, "Contents"), { recursive: true });
  const env = { ...process.env, ARDIA_LSREGISTER: tool, ARDIA_INSTALLED_APP: installed, ARDIA_LS_HOME: join(dir, "home") };
  const calls = () => readFileSync(log, "utf8").split("\n").filter(Boolean);
  const run = (args, extraEnv = {}) => spawnSync("bash", [helper, ...args], { encoding: "utf8", env: { ...env, ...extraEnv } });
  const app = (path) => {
    mkdirSync(join(path, "Contents/Frameworks/Helper.app/Contents"), { recursive: true });
    return path;
  };
  const record = (path, id) => `--------------------------------------------------------------------------------\nbundle id:                  Ardia (0x1)\npath:                       ${path} (0xe56c)\nname:                       Ardia\nidentifier:                 ${id}\n`;
  return { dir, dump, tool, installed, env, calls, run, app, record };
}

test("forget unregisters each scratch app bundle, never a nested helper or the installed app, then re-registers the installed app", () => {
  const f = fixture();
  const work = join(f.dir, "work");
  const fresh = f.app(join(work, "new/Ardia.app"));
  const old = f.app(join(work, "old/Ardia Old.app"));
  const owned = f.app(join(f.dir, "home/Applications/Ardia Main.app"));
  const res = f.run(["forget", work, f.installed, owned]);
  assert.equal(res.status, 0, res.stderr);
  assert.deepEqual(f.calls().sort(), [`-f ${f.installed}`, `-u ${fresh}`, `-u ${old}`].sort());
  assert.equal(f.calls().at(-1), `-f ${f.installed}`);
});

test("forget takes an app path directly, skips missing paths and does nothing without lsregister", () => {
  const f = fixture();
  const one = f.app(join(f.dir, "one/Ardia.app"));
  assert.equal(f.run(["forget", one, join(f.dir, "missing")]).status, 0);
  assert.deepEqual(f.calls(), [`-u ${one}`, `-f ${f.installed}`]);
  const none = fixture();
  const res = none.run(["forget", one], { ARDIA_LSREGISTER: join(none.dir, "no-lsregister") });
  assert.equal(res.status, 0, res.stderr);
  assert.deepEqual(none.calls(), []);
});

test("forget skips re-registering when no app is installed", () => {
  const f = fixture();
  const one = f.app(join(f.dir, "one/Ardia.app"));
  assert.equal(f.run(["forget", one], { ARDIA_INSTALLED_APP: join(f.dir, "nowhere/Ardia.app") }).status, 0);
  assert.deepEqual(f.calls(), [`-u ${one}`]);
});

test("a sourcing script's EXIT trap forgets its scratch copies before deleting them", () => {
  const f = fixture();
  const work = join(f.dir, "trap-work");
  const copy = f.app(join(work, "installed/Ardia.app"));
  const script = `. ${JSON.stringify(helper)}\nset -euo pipefail\nwork=${JSON.stringify(work)}\ntrap 'ardia_ls_forget "$work"; rm -rf "$work"' EXIT\nfalse\n`;
  const res = spawnSync("bash", ["-c", script], { encoding: "utf8", env: f.env });
  assert.equal(res.status, 1);
  assert.deepEqual(f.calls(), [`-u ${copy}`, `-f ${f.installed}`]);
  assert.equal(existsSync(work), false);
});

function sweepFixture() {
  const f = fixture();
  const scratch = f.app(join(f.dir, "home/ardia-scratch/n5-lc/Ardia.app"));
  const stale = "/tmp/ac-gone-8263/Ardia.app";
  writeFileSync(
    f.dump,
    [
      f.record("/Applications/Ardia.app", "com.ardia.browser"),
      f.record(f.installed, "com.ardia.browser"),
      f.record("/Users/owner/Applications/Ardia Main.app", "com.ardia.browser"),
      f.record(scratch, "com.ardia.browser"),
      f.record(`${scratch}/Contents/Frameworks/Helper.app`, "com.ardia.browser"),
      f.record(join(f.dir, "home/ardia-scratch/other/Other.app"), "com.example.other"),
      f.record(stale, "com.ardia.browser"),
    ].join("\n"),
  );
  return { ...f, scratch, stale };
}

test("sweep --dry-run lists scratch com.ardia.browser bundles and changes nothing", () => {
  const f = sweepFixture();
  const res = f.run(["sweep", "--dry-run"]);
  assert.equal(res.status, 0, res.stderr);
  const lines = res.stdout.trim().split("\n").map((line) => line.replace(/\s+/, " "));
  assert.deepEqual(lines.sort(), [`would-register ${f.installed}`, `would-unregister ${f.scratch}`, `stale ${f.stale}`].sort());
  assert.deepEqual(f.calls(), []);
});

test("sweep unregisters the scratch bundles and re-registers the installed app", () => {
  const f = sweepFixture();
  const res = f.run(["sweep"]);
  assert.equal(res.status, 0, res.stderr);
  assert.match(res.stdout, new RegExp(`^unregistered +${f.scratch}$`, "m"));
  assert.match(res.stdout, new RegExp(`^registered +${f.installed}$`, "m"));
  assert.deepEqual(f.calls(), [`-u ${f.scratch}`, `-f ${f.installed}`]);
});

test("sweep reports an empty index and refuses unknown flags", () => {
  const f = fixture();
  const res = f.run(["sweep", "--dry-run"]);
  assert.equal(res.status, 0, res.stderr);
  assert.match(res.stdout, /no scratch com\.ardia\.browser bundles registered/);
  assert.equal(f.run(["sweep", "--apply"]).status, 2);
  assert.equal(f.run(["bogus"]).status, 2);
  assert.match(f.run(["--help"]).stdout, /^usage: scripts\/lib\/launchservices\.sh/);
});

test("unregister-builds re-registers the installed app after unregistering agent builds", () => {
  const f = fixture();
  const build = f.app(join(f.dir, "target/gpui-app/Ardia.app"));
  writeFileSync(f.dump, f.record(build, "com.ardia.browser"));
  const res = spawnSync(join(root, "scripts/agent/unregister-builds"), [], { encoding: "utf8", env: f.env });
  assert.equal(res.status, 0, res.stderr);
  assert.deepEqual(f.calls(), [`-u ${build}`, `-f ${f.installed}`]);
});

test("forgetApps unregisters copies, protects installed apps and re-registers the installed app", () => {
  const f = fixture();
  const calls = [];
  const copy = f.app(join(f.dir, "copy/Ardia.app"));
  const owned = f.app(join(f.dir, "home/Applications/Ardia Main.app"));
  const forgotten = forgetApps([copy, f.installed, owned, "/Applications/Other.app", ""], { tool: f.tool, installed: f.installed, home: join(f.dir, "home"), run: (tool, args) => calls.push(args.join(" ")) });
  assert.deepEqual(forgotten, [copy]);
  assert.deepEqual(calls, [`-u ${copy}`, `-f ${f.installed}`]);
  assert.deepEqual(forgetApps([copy], { tool: join(f.dir, "missing"), installed: f.installed, run: () => assert.fail("ran") }), []);
  assert.equal(installedCopy("/applications/Ardia.app", f.installed), true);
  assert.equal(installedCopy(copy, f.installed, join(f.dir, "home")), false);
});
