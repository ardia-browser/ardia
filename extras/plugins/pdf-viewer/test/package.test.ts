import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { TRIPLES, notices, shippedPackages } from "../licenses.mjs";
import { officialManifest, runsOn, writePackage } from "../package.mjs";

const plugin = fileURLToPath(new URL("../", import.meta.url));
const root = join(plugin, "../../..");
const work = mkdtempSync(join(tmpdir(), "pdf-viewer-package-"));
after(() => rmSync(work, { recursive: true, force: true }));

const PLATFORMS = Object.keys(TRIPLES);

function program(platform: string): Buffer {
  const bytes = Buffer.alloc(4096);
  const arm = platform.endsWith("arm64");
  if (platform.startsWith("macos")) {
    bytes.writeUInt32LE(0xfeedfacf, 0);
    bytes.writeUInt32LE(arm ? 0x0100000c : 0x01000007, 4);
  } else if (platform.startsWith("linux")) {
    bytes.set([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1]);
    bytes.writeUInt16LE(arm ? 183 : 62, 18);
    bytes.writeBigUInt64LE(64n, 32);
    bytes.writeUInt16LE(56, 54);
    bytes.writeUInt16LE(1, 56);
    bytes.writeUInt32LE(1, 64);
    bytes.writeBigUInt64LE(0x10000n, 64 + 48);
  } else {
    bytes.write("MZ", 0, "latin1");
    bytes.writeUInt32LE(128, 60);
    bytes.write("PE\0\0", 128, "latin1");
    bytes.writeUInt16LE(arm ? 0xaa64 : 0x8664, 132);
  }
  return bytes;
}

function stand(platform: string): string {
  const path = join(work, `program-${platform}`);
  writeFileSync(path, program(platform));
  return path;
}

function pinTool(args: string[]) {
  return spawnSync("python3", ["-I", join(root, "scripts/release/official-plugins.py"), ...args], { encoding: "utf8" });
}

test("a program is only packed for the system and chip it runs on", () => {
  for (const platform of PLATFORMS) for (const other of PLATFORMS) assert.equal(runsOn(platform, program(other)), platform === other, `${other} as ${platform}`);
  assert.equal(runsOn("macos-arm64", Buffer.from("#!/bin/sh\n")), false);
  assert.throws(() => writePackage("linux-x64", stand("macos-arm64"), join(work, "wrong"), "notices"), /isn't a linux-x64 program/);
  assert.throws(() => writePackage("plan9-x64", stand("macos-arm64"), join(work, "wrong"), "notices"), /isn't one of/);
});

test("only the packed manifest says it's official, so a copy of this folder still loads as your own plugin", () => {
  const text = readFileSync(join(plugin, "plugin.json"), "utf8");
  const source = JSON.parse(text);
  assert.equal(source.official, undefined);
  assert.equal(source.telemetry, undefined);
  assert.deepEqual(officialManifest(text), { ...source, official: true });
  assert.throws(() => officialManifest(JSON.stringify({ ...source, id: "other" })), /isn't pdf-viewer's manifest/);
});

test("the catalog, plugin and engine agree on the version, title and six platforms", () => {
  const catalog = JSON.parse(readFileSync(join(root, "apps/browser/official-plugins.json"), "utf8"));
  const entry = catalog.plugins.find((found: { name: string }) => found.name === "pdf-viewer");
  const manifest = JSON.parse(readFileSync(join(plugin, "plugin.json"), "utf8"));
  assert.equal(entry.title, manifest.name);
  assert.equal(entry.preselected, true);
  assert.equal(entry.telemetry, undefined);
  assert.equal(entry.release, `https://github.com/ardia-browser/plugins/releases/download/pdf-viewer-v${entry.version}`);
  assert.deepEqual(Object.keys(entry.artifacts).sort(), [...PLATFORMS].sort());
  for (const platform of PLATFORMS) assert.equal(entry.artifacts[platform].file, `pdf-viewer-plugin-${entry.version}-${platform}.tar.gz`);
});

test("every platform's archive is reproducible, link-free and accepted by Ardia's pin tool", () => {
  const out = join(work, "assets");
  const made = PLATFORMS.map((platform) => writePackage(platform, stand(platform), out, "notices"));
  const again = PLATFORMS.map((platform) => writePackage(platform, stand(platform), join(work, "again"), "notices"));
  assert.deepEqual(again, made);
  const { version } = JSON.parse(readFileSync(join(plugin, "plugin.json"), "utf8"));
  const pin = join(work, "pin.json");
  writeFileSync(pin, readFileSync(join(root, "apps/browser/official-plugins.json")));
  const pinned = pinTool(["--pin", pin, "--from", out, "pin", "pdf-viewer", version]);
  assert.equal(pinned.status, 0, pinned.stderr);
  const entry = JSON.parse(readFileSync(pin, "utf8")).plugins.find((found: { name: string }) => found.name === "pdf-viewer");
  PLATFORMS.forEach((platform, index) => {
    assert.equal(entry.artifacts[platform].sha256, made[index].sha256);
    const fetched = pinTool(["--pin", pin, "--from", out, "fetch", "pdf-viewer", platform, join(work, `${platform}.tar.gz`)]);
    assert.equal(fetched.status, 0, fetched.stderr);
    const listing = execFileSync("tar", ["-tvzf", join(work, `${platform}.tar.gz`)], { encoding: "utf8" }).trim().split("\n");
    assert.ok(listing.every((line) => line.startsWith("-")), "only regular files");
    const suffix = platform.startsWith("windows-") ? ".exe" : "";
    assert.deepEqual(listing.filter((line) => line.startsWith("-rwxr-xr-x")).map((line) => line.split(" ").at(-1)), [`pdf-viewer/bin/ardia-darkline${suffix}`]);
    assert.ok(!listing.some((line) => /pdf-viewer\/(engine|test|build\.sh|package\.mjs|licenses\.mjs)/.test(line)));
  });
  const folder = join(work, "unpacked");
  mkdirSync(folder);
  execFileSync("tar", ["-xzf", join(work, "macos-arm64.tar.gz"), "-C", folder]);
  assert.equal(JSON.parse(readFileSync(join(folder, "pdf-viewer/plugin.json"), "utf8")).official, true);
  for (const name of ["LICENSE", "THIRD_PARTY_NOTICES.txt", "README.md", "src/main.ts"]) assert.ok(statSync(join(folder, "pdf-viewer", name)).size > 0, name);
});

test("the notices carry every shipped crate's license text once, and refuse a crate without a license", () => {
  const crates = join(work, "crates");
  const crate = (name: string, license: string | null, text: string) => {
    mkdirSync(join(crates, name), { recursive: true });
    writeFileSync(join(crates, name, "LICENSE"), text);
    return { id: name, name, version: "1.0.0", license, license_file: null, manifest_path: join(crates, name, "Cargo.toml") };
  };
  const packages = [crate("ardia-darkline", "MIT", "own terms"), crate("shipped", "MIT", "shared terms"), crate("twin", "MIT", "shared terms"), crate("builder", "MIT", "build only")];
  const deps = [{ pkg: "shipped", dep_kinds: [{ kind: null }] }, { pkg: "twin", dep_kinds: [{ kind: null }] }, { pkg: "builder", dep_kinds: [{ kind: "build" }] }];
  const nodes = packages.map((pkg) => ({ id: pkg.id, deps: pkg.id === "ardia-darkline" ? deps : [] }));
  const shipped = shippedPackages({ packages, resolve: { nodes } });
  assert.deepEqual(shipped.map((pkg: { name: string }) => pkg.name), ["ardia-darkline", "shipped", "twin"]);
  const text = notices(shipped);
  assert.equal(text.split("shared terms").length, 2);
  assert.ok(!text.includes("build only"));
  for (const font of ["LICENSE-Liberation.txt", "LICENSE-Carlito.txt", "LICENSE-Caladea.txt", "LICENSE_FOXIT", "CGATS_LICENSE.txt"]) assert.ok(text.includes(font), font);
  assert.throws(() => notices([crate("mystery", null, "?")]), /mystery 1\.0\.0/);
});
