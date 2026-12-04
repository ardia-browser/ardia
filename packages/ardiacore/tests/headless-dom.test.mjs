import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { dumpDom } from "./headless-dom.mjs";

function fakeChrome(t, body) {
  const dir = mkdtempSync(join(tmpdir(), "headless-dom-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, "chrome");
  writeFileSync(path, `#!/bin/sh\n${body.replaceAll("$DIR", dir)}\n`);
  chmodSync(path, 0o755);
  return { path, dir };
}

const running = (pid) => {
  const state = spawnSync("ps", ["-o", "stat=", "-p", String(pid)], { encoding: "utf8" }).stdout.trim();
  return state !== "" && !state.startsWith("Z");
};

async function stopsRunning(pid, withinMs = 2_000) {
  const until = performance.now() + withinMs;
  while (running(pid)) {
    if (performance.now() > until) return false;
    await new Promise((settle) => setTimeout(settle, 50));
  }
  return true;
}

const DOM = '<html><head></head><body><pre id="out">ok</pre></body></html>';

test("a Chrome that dumps the document and then hangs in its teardown answers at once, and none of its processes outlive the dump", async (t) => {
  const { path, dir } = fakeChrome(t, `sleep 60 &\necho $! > "$DIR/helper.pid"\nprintf '%s\\n' '${DOM}'\nsleep 60\nexit 2`);
  const started = performance.now();
  const dom = await dumpDom(path, [], { timeoutMs: 20_000 });
  assert.ok(performance.now() - started < 10_000, "waited for the hung teardown");
  assert.match(dom, /<pre id="out">ok<\/pre>/);
  const helper = Number(readFileSync(join(dir, "helper.pid"), "utf8"));
  assert.equal(await stopsRunning(helper), true, `the helper ${helper} outlived the dump`);
});

test("a Chrome that exits before dumping a document is a failure that says why", async (t) => {
  const { path } = fakeChrome(t, "echo 'profile is locked' >&2\nexit 21");
  await assert.rejects(dumpDom(path, [], { timeoutMs: 20_000 }), /exited \(code 21, signal null\) before dumping a complete document: profile is locked/);
});

test("a Chrome that never finishes its document fails at the timeout", async (t) => {
  const { path } = fakeChrome(t, "printf '<html><body>'\nsleep 60");
  const started = performance.now();
  await assert.rejects(dumpDom(path, [], { timeoutMs: 600 }), /dumped no complete document within 600 ms/);
  assert.ok(performance.now() - started < 5_000);
});

test("a binary that cannot be started is reported", async () => {
  await assert.rejects(dumpDom(join(tmpdir(), "no-such-chrome-binary"), [], { timeoutMs: 5_000 }), /ENOENT/);
});
