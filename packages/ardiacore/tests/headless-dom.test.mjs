import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

import { dumpDom, dumpEnd } from "./headless-dom.mjs";

function fakeChrome(t, source) {
  const dir = mkdtempSync(join(tmpdir(), "headless-dom-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const path = join(dir, "chrome.mjs");
  writeFileSync(path, source);
  return { dir, run: (marker, timeoutMs) => dumpDom(process.execPath, [path, dir], { marker, timeoutMs }) };
}

const signalable = (pid) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error.code === "EPERM";
  }
};

const unixState = (pid) => {
  if (existsSync(`/proc/${pid}/stat`)) {
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
      return stat.slice(stat.lastIndexOf(")") + 2).split(" ")[0];
    } catch {
      return "";
    }
  }
  return spawnSync("ps", ["-o", "stat=", "-p", String(pid)], { encoding: "utf8" }).stdout.trim();
};

const alive = (pid) => {
  if (process.platform === "win32") return signalable(pid);
  const state = unixState(pid);
  return state !== "" && !state.startsWith("Z") && !state.startsWith("X");
};

async function stops(pid, withinMs = 3_000) {
  const until = performance.now() + withinMs;
  while (alive(pid)) {
    if (performance.now() > until) return false;
    await new Promise((settle) => setTimeout(settle, 50));
  }
  return true;
}

const document = (marker, body = '<pre id="out">ok</pre>') => `<html><head></head><body>${body}${marker.replace("</body></html>", "")}</body></html>\n`;

test("a Chrome that dumps the document and then hangs in its teardown answers at once, and none of its processes outlive the dump", async (t) => {
  const { marker } = dumpEnd();
  const chrome = fakeChrome(t, `
import { spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
const helper = spawn(process.execPath, ["-e", "setTimeout(() => {}, 60000)"], { stdio: "ignore" });
writeFileSync(join(process.argv[2], "helper.pid"), String(helper.pid));
process.stdout.write(${JSON.stringify(document(marker))});
setTimeout(() => process.exit(2), 60000);
`);
  const started = performance.now();
  const dom = await chrome.run(marker, 20_000);
  assert.ok(performance.now() - started < 10_000, "waited for the hung teardown");
  assert.match(dom, /<pre id="out">ok<\/pre>/);
  const helper = Number(readFileSync(join(chrome.dir, "helper.pid"), "utf8"));
  assert.equal(await stops(helper), true, `the helper ${helper} outlived the dump`);
});

test("a closing html tag inside a script, even at a chunk boundary, is not the end of the document", async (t) => {
  const { marker } = dumpEnd();
  const head = `<html><head><script>const s = "${"x".repeat(65536 - 40)}</html>`;
  const rest = `";</script></head><body><pre id="out">whole</pre>${marker.replace("</body></html>", "")}</body></html>\n`;
  const chrome = fakeChrome(t, `
process.stdout.write(${JSON.stringify(head)});
setTimeout(() => process.stdout.write(${JSON.stringify(rest)}), 300);
setTimeout(() => process.exit(0), 600);
`);
  const dom = await chrome.run(marker, 20_000);
  assert.match(dom, /<pre id="out">whole<\/pre>/);
  assert.ok(dom.includes(marker));
  assert.ok(dom.length > 65_536, `the fixture split only ${dom.length} bytes`);
});

test("a Chrome that crashes after a closing html tag inside a script fails instead of passing a partial document", async (t) => {
  const { marker } = dumpEnd();
  const chrome = fakeChrome(t, `
process.stdout.write('<html><head><script>const s = "</html>');
setTimeout(() => process.exit(2), 100);
`);
  await assert.rejects(chrome.run(marker, 20_000), /exited \(code 2, signal null\) before dumping a complete document/);
});

test("a crash fails at once even when a helper that escaped the tree kill still holds stdout open", async (t) => {
  const { marker } = dumpEnd();
  const chrome = fakeChrome(t, `
import { spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
const helper = spawn(process.execPath, ["-e", "setTimeout(() => {}, 60000)"], { detached: true, stdio: ["ignore", "inherit", "inherit"] });
writeFileSync(join(process.argv[2], "helper.pid"), String(helper.pid));
process.stdout.write("<html><head>");
setTimeout(() => process.exit(2), 100);
`);
  const started = performance.now();
  const outcome = chrome.run(marker, 20_000);
  try {
    await assert.rejects(outcome, /exited \(code 2, signal null\) before dumping a complete document/);
    assert.ok(performance.now() - started < 5_000, "waited for the helper holding stdout");
  } finally {
    const helper = Number(readFileSync(join(chrome.dir, "helper.pid"), "utf8"));
    if (signalable(helper)) process.kill(helper, "SIGKILL");
  }
});

test("a Chrome that exits before dumping a document is a failure that says why", async (t) => {
  const { marker } = dumpEnd();
  const chrome = fakeChrome(t, `
process.stderr.write("profile is locked\\n");
process.exit(21);
`);
  await assert.rejects(chrome.run(marker, 20_000), /exited \(code 21, signal null\) before dumping a complete document: profile is locked/);
});

test("a Chrome that never finishes its document fails at the timeout", async (t) => {
  const { marker } = dumpEnd();
  const chrome = fakeChrome(t, `
process.stdout.write("<html><body>");
setTimeout(() => {}, 60000);
`);
  const started = performance.now();
  await assert.rejects(chrome.run(marker, 600), /dumped no complete document within 600 ms/);
  assert.ok(performance.now() - started < 5_000);
});

test("a binary that cannot be started is reported", async () => {
  const { marker } = dumpEnd();
  await assert.rejects(dumpDom(join(tmpdir(), "no-such-chrome-binary"), [], { marker, timeoutMs: 5_000 }), /ENOENT/);
});

test("the end marker only exists once the page has run, never in the script that writes it", () => {
  const { script, marker } = dumpEnd();
  assert.ok(!script.includes(marker.slice(0, marker.indexOf("></i>"))), "the script carries the whole marker");
  assert.match(marker, /^<i id="dump-end-[0-9a-f]{24}"><\/i><\/body><\/html>$/);
});
