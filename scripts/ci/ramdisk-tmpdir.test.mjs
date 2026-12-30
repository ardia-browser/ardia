import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { STUCK } from "../lib/stuck.mjs";

const script = fileURLToPath(new URL("./ramdisk-tmpdir.sh", import.meta.url));
const skip = process.platform !== "darwin" && "needs a Mac (hdiutil and APFS)";
const sectors = String(524_288 + (process.pid % 65_536));
const tooSmall = String(2_048 + (process.pid % 2_048));
const envFor = (size) => ({ ...process.env, TMPDIR: tmpdir(), ARDIA_RAMDISK_SECTORS: size });
const run = (command, size = sectors) =>
  spawnSync("bash", [script, "bash", "-c", command], { encoding: "utf8", env: envFor(size), timeout: STUCK });

const disks = (size) => {
  const info = spawnSync("hdiutil", ["info"], { encoding: "utf8" });
  assert.equal(info.status, 0, info.stderr);
  return info.stdout
    .split(/^=+$/m)
    .filter((image) => image.split("\n").some((line) => line.startsWith("image-path") && line.endsWith(" ram://" + size)))
    .map((image) => image.match(/^\/dev\/disk\d+/m)?.[0]);
};

after(() => {
  if (skip) return;
  for (const device of [...disks(sectors), ...disks(tooSmall)]) spawnSync("hdiutil", ["detach", device, "-force"]);
});

const inside = 'echo "$TMPDIR"; stat -f %u "$TMPDIR"; mount | grep -F " on $(dirname "$TMPDIR") "';

const assertDetached = (temporary) => {
  assert.deepEqual(disks(sectors), []);
  assert.equal(existsSync(dirname(temporary)), false, "the mount point is left behind");
};

for (const status of [0, 7]) {
  test("a command exiting " + status + " runs with its own TMPDIR on a RAM disk, then the disk goes", { skip }, () => {
    const result = run(inside + "; hdiutil info; exit " + status);
    assert.equal(result.status, status, result.stderr);
    const [temporary, owner, mounted] = result.stdout.split("\n");
    assert.match(temporary, /^\/private\/tmp\/ardia-ram\.\w+\/tmp$/);
    assert.equal(Number(owner), process.getuid());
    assert.match(mounted, /\(apfs, /);
    assert.doesNotMatch(mounted, /noowners/);
    assert.ok(result.stdout.includes(" ram://" + sectors + "\n"), "the RAM disk is not attached while the command runs");
    assert.doesNotMatch(result.stderr, /::warning::/);
    assertDetached(temporary);
  });
}

test("a command killed by SIGTERM keeps its exit code and the disk goes", { skip }, () => {
  const result = run('echo "$TMPDIR"; kill -TERM $$');
  assert.equal(result.status, 143, result.stderr);
  assertDetached(result.stdout.trim());
});

test("a cancelled step, SIGTERM to the whole process group, leaves no disk", { skip, timeout: STUCK }, async (t) => {
  const child = spawn("bash", [script, "bash", "-c", 'echo "$TMPDIR"; exec sleep ' + STUCK / 1000], {
    detached: true,
    env: envFor(sectors),
    stdio: ["ignore", "pipe", "ignore"],
  });
  const closed = new Promise((resolve) => child.on("close", (code, signal) => resolve(signal)));
  t.after(() => {
    if (child.exitCode === null && child.signalCode === null) process.kill(-child.pid, "SIGKILL");
  });
  const temporary = await new Promise((resolve) => child.stdout.once("data", (data) => resolve(String(data).trim())));
  assert.equal(disks(sectors).length, 1);
  process.kill(-child.pid, "SIGTERM");
  assert.equal(await closed, "SIGTERM");
  assertDetached(temporary);
});

for (const [name, size] of [["an invalid size", "nope"], ["a disk too small to format", tooSmall]]) {
  test(name + " warns and runs the command on the normal disk", () => {
    for (const status of [0, 5]) {
      const result = run('echo "$TMPDIR"; exit ' + status, size);
      assert.equal(result.status, status, result.stderr);
      assert.equal(result.stdout.trim(), tmpdir());
      assert.match(result.stderr, new RegExp("^::warning::Could not create APFS RAM disk \\(" + size + " sectors\\)", "m"));
      if (!skip) assert.deepEqual(disks(size), []);
    }
  });
}

test("--help prints the usage and a missing command is refused", () => {
  const help = spawnSync("bash", [script, "--help"], { encoding: "utf8" });
  assert.equal(help.status, 0, help.stderr);
  assert.match(help.stdout, /scripts\/ci\/ramdisk-tmpdir\.sh <command> \[args\.\.\.\]/);
  assert.doesNotMatch(help.stdout, /set -euo/);
  assert.equal(spawnSync("bash", [script], { encoding: "utf8" }).status, 64);
});
