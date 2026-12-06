import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { SOCKET, SOCKET_PATH_MAX_BYTES } from "./gpui-driver.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const TYPICAL_LONG_HOME_BYTES = "/Users/".length + 20;
const macOnly = { skip: process.platform !== "darwin" && "quick-gate.sh unpacks with ditto and reads plists with PlistBuddy" };

function fakeApp(dir, version) {
  const contents = join(dir, "Ardia.app", "Contents");
  mkdirSync(contents, { recursive: true });
  writeFileSync(join(contents, "Info.plist"), `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>ArdiaMacApp</key><string>gpui</string><key>CFBundleShortVersionString</key><string>${version}</string></dict></plist>`);
  return join(dir, "Ardia.app");
}

function gate(version, extra = []) {
  const scratch = mkdtempSync("/tmp/qgh-");
  const home = join(scratch, "u".repeat(TYPICAL_LONG_HOME_BYTES - realpathSync(scratch).length - 1));
  mkdirSync(home);
  const bin = join(scratch, "bin");
  mkdirSync(bin);
  const argsFile = join(scratch, "bench-args");
  writeFileSync(join(bin, "node"), `#!/bin/sh\nprintf '%s\\n' "$@" > "${argsFile}"\nexit 1\n`);
  chmodSync(join(bin, "node"), 0o755);
  const candidate = fakeApp(join(scratch, "candidate"), version);
  const control = fakeApp(join(scratch, "control"), "0.2.50-nightly.1");
  const run = spawnSync("bash", [join(here, "quick-gate.sh"), candidate, "--control", control, ...extra], {
    encoding: "utf8",
    timeout: 60_000,
    env: { PATH: `${bin}:${process.env.PATH}`, HOME: home, QUICK_GATE_LOCKED: "1" },
  });
  const args = existsSync(argsFile) ? readFileSync(argsFile, "utf8").split("\n") : null;
  rmSync(scratch, { recursive: true, force: true });
  return { run, args };
}

test("the default --out keeps every control socket the quick gate binds inside the Unix socket path limit on a typical macOS home", macOnly, () => {
  for (const version of ["0.2.51-nightly.2", "0.2.51-nightly.12", "0.2.51"]) {
    const { run, args } = gate(version);
    assert.equal(run.status, 12, `${version}: ${run.stdout}${run.stderr}`);
    assert.ok(args, `${version}: the prepare never started: ${run.stderr}`);
    const prep = args[args.indexOf("--out") + 1];
    assert.match(prep, /\/ardia-scratch\/[^/]+\/prep$/, version);
    const out = dirname(prep);
    const sockets = ["prep/candidate/template", "prep/control/template", "round2/candidate/data/launch-9", "round2/candidate/data/quick-9"].map((d) => join(out, d, SOCKET));
    for (const socket of sockets) assert.ok(Buffer.byteLength(socket) <= SOCKET_PATH_MAX_BYTES, `${version}: ${socket} is ${Buffer.byteLength(socket)} bytes`);
  }
});

test("an --out too deep for the control socket is refused before anything is prepared", macOnly, () => {
  const deep = `/tmp/${"x".repeat(60)}`;
  try {
    const { run, args } = gate("0.2.51-nightly.2", ["--out", deep]);
    assert.equal(run.status, 64, run.stdout + run.stderr);
    assert.match(run.stderr, /too deep: .*ArdiaControl\.sock would pass macOS's 103-byte Unix socket path limit/);
    assert.equal(args, null);
  } finally {
    rmSync(deep, { recursive: true, force: true });
  }
});
