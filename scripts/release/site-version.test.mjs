import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const script = join(root, ".agents/skills/release/scripts/site-version.mjs");

const windowsInstallers = (version) => ["x64", "arm64"].map((cpu) => `Ardia-${version}-windows-${cpu}-setup.exe`);
const linuxTarball = (version) => `Ardia-${version}-linux-x64.tar.xz`;

function siteWith(t, data) {
  const repo = mkdtempSync(join(tmpdir(), "site version "));
  t.after(() => rmSync(repo, { recursive: true, force: true }));
  mkdirSync(join(repo, "apps/site/src/data"), { recursive: true });
  mkdirSync(join(repo, "bin"));
  execFileSync("git", ["init", "-q"], { cwd: repo });
  writeFileSync(join(repo, "apps/site/src/data/release.json"), `${JSON.stringify(data)}\n`);
  writeFileSync(join(repo, "README.md"), "[Download Ardia 0.2.50](https://github.com/ardia-browser/ardia/releases/download/v0.2.50/Ardia-0.2.50.dmg) is a 135 MB DMG.\n");
  const gh = join(repo, "bin/gh");
  writeFileSync(gh, '#!/bin/sh\ncat "$ASSETS_JSON"\n');
  chmodSync(gh, 0o755);
  return repo;
}

function run(repo, version, assetNames) {
  const assets = join(repo, "assets.json");
  writeFileSync(assets, JSON.stringify({ assets: assetNames.map((name) => ({ name, size: 140_000_000 })) }));
  const result = spawnSync(process.execPath, [script, version], {
    cwd: repo,
    encoding: "utf8",
    env: { ...process.env, ASSETS_JSON: assets, PATH: `${join(repo, "bin")}${delimiter}${process.env.PATH}` },
  });
  const release = JSON.parse(readFileSync(join(repo, "apps/site/src/data/release.json"), "utf8"));
  return { ...result, release };
}

const before = { version: "0.2.50", dmgBytes: 135565668, linux: "0.2.51-nightly.3", windows: "0.2.51-nightly.3", android: "1.0.2" };

test("a nightly that carries both GPUI Windows installers moves the site's Windows download to it", (t) => {
  const nightly = "0.2.51-nightly.4";
  const result = run(siteWith(t, before), nightly, [linuxTarball(nightly), ...windowsInstallers(nightly)]);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.release.windows, nightly);
  assert.equal(result.release.linux, nightly);
  assert.equal(result.release.version, "0.2.50");
});

test("a release without both Windows installers leaves the Windows download where it was", (t) => {
  const nightly = "0.2.51-nightly.5";
  for (const [name, installers] of [["none", []], ["x64 only", windowsInstallers(nightly).slice(0, 1)], ["arm64 only", windowsInstallers(nightly).slice(1)]]) {
    const result = run(siteWith(t, before), nightly, [linuxTarball(nightly), ...installers]);
    assert.equal(result.status, 0, `${name}: ${result.stderr}`);
    assert.equal(result.release.windows, before.windows, name);
    assert.equal(result.release.linux, nightly, name);
    assert.match(result.stdout, new RegExp(`note: v${nightly} lacks .*windows.*the Windows download stays on ${before.windows}`), name);
  }
});

test("a stable moves the Windows download along with the Mac one when it carries both installers", (t) => {
  const stable = "0.2.51";
  const result = run(siteWith(t, before), stable, [`Ardia-${stable}.dmg`, linuxTarball(stable), ...windowsInstallers(stable)]);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.release.version, stable);
  assert.equal(result.release.windows, stable);
});

test("the Windows installers the Release workflow attaches are the names the site script looks for", () => {
  const workflow = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  for (const cpu of ["x64", "arm64"]) assert.ok(workflow.includes(`Ardia-$VERSION-windows-${cpu}-setup.exe`), cpu);
});

function sourcesUnder(folder) {
  const found = [];
  for (const entry of readdirSync(join(root, folder), { withFileTypes: true })) {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) found.push(...sourcesUnder(path));
    else if (/\.(ts|mjs|astro|mdx?|json)$/.test(entry.name)) found.push(path);
  }
  return found;
}

test("no page links the windows-alpha prerelease's installers, which hold the retired WebUI build", () => {
  const linking = [...sourcesUnder("apps/site/src"), ...sourcesUnder("apps/docs/docs")].filter((file) =>
    /windows-alpha|Ardia-Setup-(?:x64|arm64)\.exe/.test(readFileSync(join(root, file), "utf8")),
  );
  assert.deepEqual(linking, [], "Windows downloads are the versioned Ardia-<version>-windows-<cpu>-setup.exe assets of release.json's windows");
});

test("the site builds its Windows links from release.json's windows version", () => {
  const release = JSON.parse(readFileSync(join(root, "apps/site/src/data/release.json"), "utf8"));
  assert.match(release.windows, /^\d+\.\d+\.\d+(?:-nightly\.\d+)?$/);
  const source = readFileSync(join(root, "apps/site/src/data/release.ts"), "utf8");
  assert.match(source, /export const WINDOWS_VERSION = release\.windows;/);
  for (const cpu of ["x64", "arm64"]) {
    assert.ok(source.includes(`\${DOWNLOADS}/v\${WINDOWS_VERSION}/Ardia-\${WINDOWS_VERSION}-windows-${cpu}-setup.exe`), cpu);
  }
});

const hardCodedWindowsNightly = {
  "apps/site/src/components/DownloadButton.astro": [/meta: "Nightly/, /pc \|\| nightly/],
  "apps/site/src/components/Header.astro": [/version: "nightly"/, /windows-only"><span>Nightly/],
  "apps/site/src/components/PcNote.astro": [/"data-track-(?:version|channel)": "nightly"/, /A nightly, and not signed yet/],
  "apps/site/src/pages/downloads.astro": [/data-track-(?:version|channel)="nightly"/, /version-badge">Nightly</],
};

test("a stable Windows release is not shown or reported as a nightly", () => {
  const release = readFileSync(join(root, "apps/site/src/data/release.ts"), "utf8");
  assert.ok(release.includes('export const WINDOWS_NIGHTLY = WINDOWS_VERSION.includes("-nightly.");'));
  for (const [file, patterns] of Object.entries(hardCodedWindowsNightly)) {
    const page = readFileSync(join(root, file), "utf8");
    const source = file.endsWith("downloads.astro") ? page.slice(page.indexOf('data-platform="windows"'), page.indexOf('data-platform="linux"')) : page;
    assert.ok(source.includes("WINDOWS_NIGHTLY") || source.includes("WINDOWS_VERSION"), `${file} must follow the Windows version`);
    for (const pattern of patterns) assert.doesNotMatch(source, pattern, `${file} hard-codes the Windows nightly channel`);
  }
});
