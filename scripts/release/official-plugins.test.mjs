import assert from "node:assert/strict";
import { execFile, execFileSync, spawnSync } from "node:child_process";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
import { createHash, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";
import { createServer } from "node:http";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../..", import.meta.url));
const tool = join(root, "scripts/release/official-plugins.py");
const realPin = JSON.parse(execFileSync("python3", ["-I", tool, "signed-pin"], { encoding: "utf8" }));
for (const plugin of realPin.plugins) {
  delete plugin.trusted;
}

function run(args, { ok = true } = {}) {
  const result = spawnSync("python3", ["-I", tool, ...args], { encoding: "utf8" });
  if (ok) assert.equal(result.status, 0, result.stderr);
  else assert.notEqual(result.status, 0, `expected a refusal, got: ${result.stdout}`);
  return result.stdout + result.stderr;
}

function tarball(dir, name, top, files, extra = () => {}) {
  const work = mkdtempSync(join(tmpdir(), "ac-pin-src-"));
  for (const [path, body] of Object.entries(files)) {
    mkdirSync(join(work, top, path, ".."), { recursive: true });
    writeFileSync(join(work, top, path), body);
  }
  chmodSync(join(work, top, "bin/ardia"), 0o755);
  extra(join(work, top));
  execFileSync("tar", ["-czf", join(dir, name), "-C", work, top], { env: { ...process.env, COPYFILE_DISABLE: "1" } });
}

function scratch({ pluginVersion = "0.3.0", link = false } = {}) {
  const dir = mkdtempSync(join(tmpdir(), "ac-pin-"));
  const artifacts = join(dir, "artifacts");
  mkdirSync(artifacts);
  tarball(artifacts, "cli-plugin-0.3.0-macos-arm64.tar.gz", "cli", { "plugin.json": JSON.stringify({ manifest: 3, id: "cli", version: pluginVersion, contributes: { programs: [{ name: "ardia", path: "bin/ardia", claim: true }] } }), "bin/ardia": "#!/bin/sh\necho ardia 0.3.0\n" }, link ? (top) => symlinkSync("/etc/passwd", join(top, "bin/evil")) : undefined);
  tarball(artifacts, "cli-plugin-0.3.0-linux-x64.tar.gz", "cli", { "plugin.json": JSON.stringify({ manifest: 3, id: "cli", version: "0.3.0", contributes: { programs: [{ name: "ardia", path: "bin/ardia", claim: true }] } }), "bin/ardia": "#!/bin/sh\necho ardia 0.3.0\n" });
  tarball(artifacts, "ardia-cli-0.3.0-linux-x64.tar.gz", "ardia-cli-0.3.0", { "bin/ardia": "#!/bin/sh\necho ardia 0.3.0\n", "python/README": "python" });
  writeFileSync(join(artifacts, "install.sh"), readFileSync(join(root, "apps/cli/install.sh")));
  const pin = join(dir, "pin.json");
  const unpublished = structuredClone(realPin);
  unpublished.plugins = unpublished.plugins.filter((plugin) => plugin.name === "cli");
  Object.assign(unpublished.plugins[0], {
    version: "0.3.0",
    release: "https://github.com/ardia-browser/plugins/releases/download/cli-v0.3.0",
    artifacts: {
      "macos-arm64": { file: "cli-plugin-0.3.0-macos-arm64.tar.gz", sha256: null },
      "linux-x64": { file: "cli-plugin-0.3.0-linux-x64.tar.gz", sha256: null },
      "linux-x64-standalone": { file: "ardia-cli-0.3.0-linux-x64.tar.gz", sha256: null },
      installer: { file: "install.sh", sha256: null },
    },
  });
  writeFileSync(pin, JSON.stringify(unpublished));
  return { dir, artifacts, pin };
}

test("the checked-in pin is well formed and apps/cli/install.sh is its installer", () => {
  assert.match(run(["check"]), new RegExp(`${realPin.plugins.length} pinned, ${realPin.comingSoon.length} coming soon`));
});

test("an artifact that isn't published yet is refused with what to do", () => {
  const { dir, artifacts, pin } = scratch();
  const out = run(["--pin", pin, "--from", artifacts, "fetch", "cli", "macos-arm64", join(dir, "cli.tar.gz")], { ok: false });
  assert.match(out, /has no SHA-256 for cli-plugin-0\.3\.0-macos-arm64\.tar\.gz: publish it from its repo, then run official-plugins\.py pin cli 0\.3\.0/);
});

test("pinned and verified: the local copy the release smoke installs from, and the pin Info.plist carries", () => {
  const { dir, artifacts, pin } = scratch();
  run(["--pin", pin, "--from", artifacts, "pin", "cli", "0.3.0"]);
  const pinned = JSON.parse(readFileSync(pin, "utf8")).plugins[0];
  assert.match(pinned.artifacts["macos-arm64"].sha256, /^[0-9a-f]{64}$/);
  assert.equal(pinned.release, "https://github.com/ardia-browser/plugins/releases/download/cli-v0.3.0");
  run(["--pin", pin, "--from", artifacts, "fixtures", join(dir, "fixtures")]);
  assert.deepEqual(readdirSync(join(dir, "fixtures")), ["cli-plugin-0.3.0-macos-arm64.tar.gz"]);
  const signed = JSON.parse(run(["--pin", pin, "signed-pin"]));
  assert.deepEqual(signed.plugins[0].artifacts["macos-arm64"], pinned.artifacts["macos-arm64"]);
  const half = structuredClone(JSON.parse(readFileSync(pin, "utf8")));
  half.plugins[0].artifacts["linux-x64"].sha256 = null;
  writeFileSync(pin, JSON.stringify(half));
  assert.equal(JSON.parse(run(["--pin", pin, "signed-pin"])).plugins[0].artifacts["linux-x64"], undefined, "Info.plist holds no null: an unpublished artifact is left out");
});

test("a changed artifact is refused", () => {
  const changed = scratch();
  run(["--pin", changed.pin, "--from", changed.artifacts, "pin", "cli", "0.3.0"]);
  writeFileSync(join(changed.artifacts, "cli-plugin-0.3.0-macos-arm64.tar.gz"), "swapped");
  assert.match(run(["--pin", changed.pin, "--from", changed.artifacts, "fixtures", join(changed.dir, "fixtures")], { ok: false }), /not the pinned/);
  assert.equal(existsSync(join(changed.dir, "fixtures", "cli-plugin-0.3.0-macos-arm64.tar.gz")), false);
});

test("Linux gets the pinned command under the app's version, the name its engine's installer expects", () => {
  const { dir, artifacts, pin } = scratch();
  run(["--pin", pin, "--from", artifacts, "pin", "cli", "0.3.0"]);
  const out = join(dir, "ardia-cli-0.2.48-linux-x64.tar.gz");
  run(["--pin", pin, "--from", artifacts, "linux-cli", "0.2.48", out]);
  const names = execFileSync("tar", ["-tzf", out], { encoding: "utf8" }).trim().split("\n").sort();
  assert.ok(names.includes("ardia-cli-0.2.48/bin/ardia"), names.join(" "));
  assert.ok(names.every((n) => n.startsWith("ardia-cli-0.2.48")), names.join(" "));
  assert.match(readFileSync(`${out}.sha256`, "utf8"), /^[0-9a-f]{64} {2}ardia-cli-0\.2\.48-linux-x64\.tar\.gz\n$/);
});

test("Install's linux-x64 plugin folder and the Linux package's standalone command are separate pins, each checked for its own layout", () => {
  const cli = realPin.plugins.find((plugin) => plugin.name === "cli");
  assert.equal(cli.artifacts["linux-x64"].file, `cli-plugin-${cli.version}-linux-x64.tar.gz`, "Settings › Plugins installs linux-x64 as a manifest 3 plugin folder");
  assert.equal(cli.artifacts["linux-x64-standalone"].file, `ardia-cli-${cli.version}-linux-x64.tar.gz`, "linux-cli bundles the standalone command");
  const { dir, artifacts, pin } = scratch();
  run(["--pin", pin, "--from", artifacts, "pin", "cli", "0.3.0"]);
  run(["--pin", pin, "--from", artifacts, "fetch", "cli", "linux-x64", join(dir, "plugin.tar.gz")]);
  const names = execFileSync("tar", ["-tzf", join(dir, "plugin.tar.gz")], { encoding: "utf8" }).trim().split("\n");
  assert.ok(names.includes("cli/plugin.json"), names.join(" "));
  const swapped = JSON.parse(readFileSync(pin, "utf8"));
  const [plugin, standalone] = [swapped.plugins[0].artifacts["linux-x64"], swapped.plugins[0].artifacts["linux-x64-standalone"]];
  swapped.plugins[0].artifacts["linux-x64"] = standalone;
  swapped.plugins[0].artifacts["linux-x64-standalone"] = plugin;
  writeFileSync(pin, JSON.stringify(swapped));
  assert.match(run(["--pin", pin, "--from", artifacts, "fetch", "cli", "linux-x64", join(dir, "swapped.tar.gz")], { ok: false }), /ardia-cli-0\.3\.0-linux-x64\.tar\.gz, pinned as cli's linux-x64 .* has 'ardia-cli-0\.3\.0' outside cli\//);
  assert.match(run(["--pin", pin, "--from", artifacts, "linux-cli", "0.2.48", join(dir, "ardia-cli-0.2.48-linux-x64.tar.gz")], { ok: false }), /cli-plugin-0\.3\.0-linux-x64\.tar\.gz, pinned as cli's linux-x64-standalone .* has 'cli' outside ardia-cli-0\.3\.0\//);
  assert.equal(existsSync(join(dir, "swapped.tar.gz")), false);
  assert.equal(existsSync(join(dir, "ardia-cli-0.2.48-linux-x64.tar.gz")), false);
});

test("a plugin folder with a .. member, or a plugin.json that's missing, older than the pin or another plugin's, is refused", () => {
  const { dir, artifacts, pin } = scratch();
  tarball(artifacts, "cli-plugin-0.3.0-linux-x64.tar.gz", "cli", { "README": "no manifest", "bin/ardia": "#!/bin/sh\n" });
  run(["--pin", pin, "--from", artifacts, "pin", "cli", "0.3.0"]);
  assert.match(run(["--pin", pin, "--from", artifacts, "fetch", "cli", "linux-x64", join(dir, "a.tar.gz")], { ok: false }), /has no cli\/plugin\.json/);
  tarball(artifacts, "cli-plugin-0.3.0-linux-x64.tar.gz", "cli", { "plugin.json": JSON.stringify({ manifest: 3, id: "cli", version: "9.9.9" }), "bin/ardia": "#!/bin/sh\n" });
  run(["--pin", pin, "--from", artifacts, "pin", "cli", "0.3.0"]);
  assert.match(run(["--pin", pin, "--from", artifacts, "fetch", "cli", "linux-x64", join(dir, "b.tar.gz")], { ok: false }), /plugin\.json that isn't cli 0\.3\.0/);
  tarball(artifacts, "cli-plugin-0.3.0-linux-x64.tar.gz", "cli", { "plugin.json": JSON.stringify({ manifest: 1, name: "cli", version: "0.3.0" }), "bin/ardia": "#!/bin/sh\n" });
  run(["--pin", pin, "--from", artifacts, "pin", "cli", "0.3.0"]);
  assert.match(run(["--pin", pin, "--from", artifacts, "fetch", "cli", "linux-x64", join(dir, "c.tar.gz")], { ok: false }), /isn't manifest 3 with an id, as the pin says/);
  const packer = "import io, json, sys, tarfile\nwith tarfile.open(sys.argv[1], 'w:gz') as t:\n  for name, body in (('cli/plugin.json', json.dumps({'manifest': 3, 'id': 'cli', 'version': '0.3.0'}).encode()), ('cli/../outside', b'x')):\n    info = tarfile.TarInfo(name); info.size = len(body); t.addfile(info, io.BytesIO(body))\n";
  execFileSync("python3", ["-I", "-c", packer, join(artifacts, "cli-plugin-0.3.0-linux-x64.tar.gz")]);
  run(["--pin", pin, "--from", artifacts, "pin", "cli", "0.3.0"]);
  assert.match(run(["--pin", pin, "--from", artifacts, "fetch", "cli", "linux-x64", join(dir, "d.tar.gz")], { ok: false }), /has 'cli\/\.\.\/outside' outside cli\//);
});

test("the program registry is the pin's reservations and legacy installs, with or without anything installed", () => {
  const LEGACY = [{ owner: "cli", program: "ardia", root: "Library/Application Support/Ardia/CLI", current: "current" }];
  const registry = JSON.parse(run(["registry"]));
  assert.deepEqual(registry, { version: 1, claims: { ardia: "cli" }, legacyInstalls: LEGACY });
  run(["verify-registry", JSON.stringify(registry)]);
  assert.match(run(["verify-registry", JSON.stringify({ ...registry, claims: {} })], { ok: false }), /lost the pin's reservation of ardia/);
  assert.match(run(["verify-registry", JSON.stringify({ ...registry, legacyInstalls: [] })], { ok: false }), /doesn't match/);
  const dir = mkdtempSync(join(tmpdir(), "ac-registry-"));
  const unpublished = structuredClone(realPin);
  for (const plugin of unpublished.plugins) plugin.artifacts["macos-arm64"] = { file: plugin.artifacts["macos-arm64"]?.file ?? "x.tar.gz", sha256: null };
  writeFileSync(join(dir, "pin.json"), JSON.stringify(unpublished));
  assert.deepEqual(JSON.parse(run(["--pin", join(dir, "pin.json"), "registry"])), { version: 1, claims: {}, legacyInstalls: [] }, "the app derives the same from a pin with nothing published");
});

test("the pin's own fields are checked: preselected, anchor aliases and a legacy install under a known root", () => {
  const dir = mkdtempSync(join(tmpdir(), "ac-pin-fields-"));
  const bad = (change) => {
    const pin = structuredClone(realPin);
    change(pin.plugins[0]);
    writeFileSync(join(dir, "pin.json"), JSON.stringify(pin));
    return run(["--pin", join(dir, "pin.json"), "check"], { ok: false });
  };
  assert.match(bad((p) => (p.preselected = "yes")), /preselected must be true/);
  assert.match(bad((p) => (p.anchorAliases = ["no spaces"])), /anchorAliases/);
  assert.match(bad((p) => (p.legacyInstall = { program: "ardia", root: "/etc", current: "current" })), /legacyInstall.root must be one of/);
  assert.match(bad((p) => (p.legacyInstall = { program: "ardia", root: "Library/Application Support/Ardia/CLI", current: "../x" })), /legacyInstall.current must be one file name/);
  assert.match(bad((p) => (p.legacyInstall = { program: "ardia" })), /legacyInstall must have program, root and current/);
  assert.match(bad((p) => (p.reservedPrograms = ["ardia", "ardia"])), /reservedPrograms must be a list of distinct program names/);
  assert.match(bad((p) => (p.example = "")), /example must be a command/);
  assert.match(bad((p) => (p.reservedPrograms = [])), /legacyInstall.program ardia must be one of its reservedPrograms/);
});

const historyFile = join(root, "apps/browser/official-plugins-history.json");
const hasTags = spawnSync("git", ["-C", root, "tag", "-l", "v*"], { encoding: "utf8" }).stdout.trim().length > 0;

test("the signed pin carries each plugin's earlier pinned artifacts and shipped bundled digests from the history", () => {
  const signed = JSON.parse(run(["signed-pin"]));
  const history = JSON.parse(readFileSync(historyFile, "utf8"));
  for (const plugin of signed.plugins) {
    const entries = history.plugins[plugin.name] ?? [];
    if (!entries.length) continue;
    assert.deepEqual(plugin.trusted.artifacts, [...new Set(entries.map((e) => e.artifact))].sort());
    assert.deepEqual(plugin.trusted.bundledDigests, [...new Set(entries.filter((e) => e.bundledDigest).map((e) => e.bundledDigest))].sort());
  }
  assert.ok(signed.plugins.find((p) => p.name === "cli").trusted.bundledDigests.length >= 1, "0.2.47's kept Command Line is covered");
});

test("the history lists every release tag that pinned an official plugin still in the pin", { skip: !hasTags && "no v* tags in this clone" }, () => {
  assert.match(run(["history-check"]), /cover every pinned release tag/);
});

test("a history missing a pinned release fails the check, and a malformed one is refused", { skip: !hasTags && "no v* tags in this clone" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ac-history-"));
  const history = JSON.parse(readFileSync(historyFile, "utf8"));
  const short = { ...history, plugins: { cli: history.plugins.cli.slice(1) } };
  writeFileSync(join(dir, "short.json"), JSON.stringify(short));
  assert.match(run(["--history", join(dir, "short.json"), "history-check"], { ok: false }), /behind the release tags/);
  writeFileSync(join(dir, "bad.json"), JSON.stringify({ version: 1, plugins: { cli: [{ release: "v0.0.1", version: "0.0.1", artifact: "nope" }] } }));
  assert.match(run(["--history", join(dir, "bad.json"), "signed-pin"], { ok: false }), /artifact must be a SHA-256/);
});

const BOOTSTRAP = "apps/server/src/marketplace/official-bootstrap.json";
const DOMAIN = Buffer.from("ardia-marketplace-v1\0", "utf8");
const fixture = JSON.parse(readFileSync(join(root, "crates/ardia-app/src/plugins/testdata/catalog-signature.json"), "utf8"));

function rawKeyHex(publicKey) {
  const der = publicKey.export({ type: "spki", format: "der" });
  return der.subarray(der.length - 32).toString("hex");
}

function spkiOf(hex) {
  return createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), Buffer.from(hex, "hex")]), format: "der", type: "spki" });
}

function treeWithKeys(officialKeys) {
  const tree = mkdtempSync(join(tmpdir(), "ac-pin-tree-"));
  for (const path of ["scripts/release/official-plugins.py", "apps/browser/official-plugins-history.json", "apps/cli/install.sh"]) {
    mkdirSync(dirname(join(tree, path)), { recursive: true });
    copyFileSync(join(root, path), join(tree, path));
  }
  const bootstrap = JSON.parse(readFileSync(join(root, BOOTSTRAP), "utf8"));
  bootstrap.officialKeys = officialKeys;
  mkdirSync(dirname(join(tree, BOOTSTRAP)), { recursive: true });
  writeFileSync(join(tree, BOOTSTRAP), JSON.stringify(bootstrap, null, 2) + "\n");
  return { tree, tool: join(tree, "scripts/release/official-plugins.py") };
}

test("the Node-signed catalog fixture the Rust verifier checks verifies in Node and in official-plugins.py, byte for byte", () => {
  const message = Buffer.concat([DOMAIN, Buffer.from(fixture.payload, "utf8")]);
  assert.ok(verify(null, message, spkiOf(fixture.publicKeyHex), Buffer.from(fixture.signature, "base64")));
  assert.equal(JSON.parse(fixture.payload).publicKeyHex, fixture.publicKeyHex);
  const dir = mkdtempSync(join(tmpdir(), "ac-sig-"));
  writeFileSync(join(dir, "payload.json"), fixture.payload);
  writeFileSync(join(dir, "signature"), fixture.signature);
  writeFileSync(join(dir, "keys.json"), JSON.stringify({ officialKeys: [{ keyId: fixture.keyId, publicKeyHex: fixture.publicKeyHex }] }));
  assert.match(run(["verify-signature", join(dir, "payload.json"), join(dir, "signature"), join(dir, "keys.json")]), /verified official catalog seq 5 signed by fixture-throwaway/);
  writeFileSync(join(dir, "tampered.json"), fixture.payload.replace("0.9.1", "0.9.2"));
  assert.match(run(["verify-signature", join(dir, "tampered.json"), join(dir, "signature"), join(dir, "keys.json")], { ok: false }), /signature doesn't verify/);
  writeFileSync(join(dir, "other.json"), JSON.stringify({ officialKeys: [{ keyId: "someone-else", publicKeyHex: fixture.publicKeyHex }] }));
  assert.match(run(["verify-signature", join(dir, "payload.json"), join(dir, "signature"), join(dir, "other.json")], { ok: false }), /isn't one of the officialKeys/);
});

test("the bootstrap pin is the one shared JSON, and keeps the old pin's telemetry disclosure, aliases and Linux artifacts", () => {
  const bootstrap = JSON.parse(readFileSync(join(root, BOOTSTRAP), "utf8"));
  assert.ok(Array.isArray(bootstrap.officialKeys));
  for (const key of bootstrap.officialKeys) assert.match(key.publicKeyHex, /^[0-9a-f]{64}$/);
  const cli = bootstrap.catalog.plugins.find((plugin) => plugin.name === "cli");
  assert.equal(cli.telemetry.title, "The ardia command");
  assert.equal(cli.telemetry.items.length, 6);
  assert.deepEqual(cli.anchorAliases, ["commandLine"]);
  assert.ok(cli.artifacts["linux-x64-standalone"] && cli.artifacts.installer);
  assert.ok(cli.trusted.artifacts.length >= 6);
  const seed = readFileSync(join(root, "apps/server/src/db/seed.ts"), "utf8");
  assert.match(seed, /from "\.\.\/marketplace\/official-bootstrap\.json"/);
  assert.match(readFileSync(join(root, "crates/ardia-app/src/plugins/folders.rs"), "utf8"), /include_str!\("\.\.\/\.\.\/\.\.\/\.\.\/apps\/server\/src\/marketplace\/official-bootstrap\.json"\)/);
});

test("pin with no --pin bumps the bootstrap pin, the documented release flow", () => {
  const { tree, tool: copied } = treeWithKeys([]);
  const { artifacts } = scratch();
  const bootstrap = JSON.parse(readFileSync(join(tree, BOOTSTRAP), "utf8"));
  const cli = bootstrap.catalog.plugins.find((plugin) => plugin.name === "cli");
  cli.artifacts = { "macos-arm64": cli.artifacts["macos-arm64"], "linux-x64": cli.artifacts["linux-x64"], "linux-x64-standalone": cli.artifacts["linux-x64-standalone"], installer: cli.artifacts.installer };
  writeFileSync(join(tree, BOOTSTRAP), JSON.stringify(bootstrap, null, 2) + "\n");
  const result = spawnSync("python3", ["-I", copied, "--from", artifacts, "pin", "cli", "0.3.0"], { encoding: "utf8" });
  assert.equal(result.status, 0, result.stderr);
  const bumped = JSON.parse(readFileSync(join(tree, BOOTSTRAP), "utf8"));
  const pinned = bumped.catalog.plugins.find((plugin) => plugin.name === "cli");
  assert.equal(pinned.version, "0.3.0");
  assert.equal(pinned.artifacts["macos-arm64"].file, "cli-plugin-0.3.0-macos-arm64.tar.gz");
  assert.match(pinned.artifacts["macos-arm64"].sha256, /^[0-9a-f]{64}$/);
  assert.deepEqual(bumped.officialKeys, []);
  assert.equal(pinned.telemetry.title, "The ardia command");
});

async function serveCatalog(sign, mutate = (payload) => payload) {
  const { dir, artifacts } = scratch();
  const bytes = readFileSync(join(artifacts, "cli-plugin-0.3.0-macos-arm64.tar.gz"));
  const sha = createHash("sha256").update(bytes).digest("hex");
  let base = "";
  const server = createServer((req, res) => {
    if (req.url === "/api/plugins/v1/official/catalog.json") {
      const payload = JSON.stringify(mutate({
        version: 1,
        schemaVersion: 1,
        tier: "official",
        keyId: "official-test",
        seq: 1,
        publishedAt: "2026-12-01T00:00:00.000Z",
        expiresAt: "2099-01-01T00:00:00.000Z",
        plugins: [
          {
            manifest: 3,
            name: "cli",
            tier: "official",
            title: "Command Line",
            blurb: "Drive Ardia from your terminal.",
            icon: "terminal.fill",
            homepage: null,
            categories: [],
            keywords: [],
            version: "0.3.0",
            release: "https://github.com/ardia-browser/plugins/releases/tag/cli-v0.3.0",
            artifacts: {
              "macos-arm64": { file: "cli-plugin-0.3.0-macos-arm64.tar.gz", url: `${base}/downloads/cli-plugin-0.3.0-macos-arm64.tar.gz`, sha256: sha, size: bytes.length },
            },
            releases: [],
          },
        ],
        comingSoon: [],
        revoked: [],
      }));
      const headers = { "Content-Type": "application/json" };
      const signature = sign(payload);
      if (signature) headers["x-ardia-catalog-signature"] = signature;
      res.writeHead(200, headers);
      res.end(payload);
      return;
    }
    if (req.url === "/downloads/cli-plugin-0.3.0-macos-arm64.tar.gz") {
      res.writeHead(200, { "Content-Type": "application/gzip" });
      res.end(bytes);
      return;
    }
    res.writeHead(404);
    res.end();
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  base = `http://127.0.0.1:${server.address().port}`;
  return { dir, sha, url: `${base}/api/plugins/v1/official/catalog.json`, close: () => new Promise((resolve) => server.close(resolve)) };
}

async function fetchWith(tool, url, out) {
  try {
    await execFileAsync("python3", ["-I", tool, "--marketplace-url", url, "fetch", "cli", "macos-arm64", out]);
    return "";
  } catch (error) {
    return String(error.stderr);
  }
}

test("official-plugins.py fetches a signed live catalog from --marketplace-url and refuses unsigned, re-signed, expired or other-tier ones", async () => {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const { publicKey: otherPublic, privateKey: otherPrivate } = generateKeyPairSync("ed25519");
  void otherPublic;
  const { tool: copied } = treeWithKeys([{ keyId: "official-test", publicKeyHex: rawKeyHex(publicKey) }]);
  const signer = (key) => (payload) => sign(null, Buffer.concat([DOMAIN, Buffer.from(payload, "utf8")]), key).toString("base64");
  const cases = [
    { name: "signed", sign: signer(privateKey), expect: null },
    { name: "unsigned", sign: () => null, expect: /has no x-ardia-catalog-signature header/ },
    { name: "another key", sign: signer(otherPrivate), expect: /signature doesn't verify/ },
    { name: "expired", sign: signer(privateKey), mutate: (p) => ({ ...p, expiresAt: "2020-01-01T00:00:00.000Z" }), expect: /expired/ },
    { name: "community", sign: signer(privateKey), mutate: (p) => ({ ...p, tier: "community" }), expect: /tier must be official/ },
    { name: "revoked", sign: signer(privateKey), mutate: (p) => ({ ...p, revoked: [{ name: "cli", sha256: p.plugins[0].artifacts["macos-arm64"].sha256, severity: "kill", reason: "x", createdAt: p.publishedAt }] }), expect: /artifacts must name some of/ },
  ];
  for (const { name, sign: signWith, mutate, expect } of cases) {
    const served = await serveCatalog(signWith, mutate);
    try {
      const out = join(served.dir, "fetched-cli.tar.gz");
      const problem = await fetchWith(copied, served.url, out);
      if (expect) {
        assert.match(problem, expect, name);
        assert.equal(existsSync(out), false, name);
      } else {
        assert.equal(problem, "", name);
        assert.equal(createHash("sha256").update(readFileSync(out)).digest("hex"), served.sha);
      }
    } finally {
      await served.close();
    }
  }
});

test("with no officialKeys configured, a network catalog is refused even when it's signed", async () => {
  const { privateKey } = generateKeyPairSync("ed25519");
  const { tool: copied } = treeWithKeys([]);
  const served = await serveCatalog((payload) => sign(null, Buffer.concat([DOMAIN, Buffer.from(payload, "utf8")]), privateKey).toString("base64"));
  try {
    assert.match(await fetchWith(copied, served.url, join(served.dir, "out.tar.gz")), /no officialKeys/);
  } finally {
    await served.close();
  }
});

test("freeze refuses a network catalog that moved past the bootstrap pin until pin moves the bootstrap", async () => {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const { tree, tool: copied } = treeWithKeys([{ keyId: "official-test", publicKeyHex: rawKeyHex(publicKey) }]);
  const served = await serveCatalog((payload) => sign(null, Buffer.concat([DOMAIN, Buffer.from(payload, "utf8")]), privateKey).toString("base64"));
  const freezeWith = async (out) => {
    try {
      await execFileAsync("python3", ["-I", copied, "--marketplace-url", served.url, "freeze", out]);
      return "";
    } catch (error) {
      return String(error.stderr);
    }
  };
  try {
    const moved = join(served.dir, "moved.frozen.json");
    assert.match(await freezeWith(moved), /cli is 0\.3\.0 in the catalog but \d+\.\d+\.\d+[^ ]* in the bootstrap pin.*official-plugins\.py pin <name> <version>/);
    assert.equal(existsSync(moved), false);

    const bootstrap = JSON.parse(readFileSync(join(tree, BOOTSTRAP), "utf8"));
    const cli = bootstrap.catalog.plugins.find((plugin) => plugin.name === "cli");
    cli.version = "0.3.0";
    cli.artifacts["macos-arm64"] = { file: "cli-plugin-0.3.0-macos-arm64.tar.gz", sha256: "f".repeat(64) };
    writeFileSync(join(tree, BOOTSTRAP), JSON.stringify(bootstrap, null, 2) + "\n");
    const resha = join(served.dir, "resha.frozen.json");
    assert.match(await freezeWith(resha), /cli 0\.3\.0 macos-arm64 is [0-9a-f]{64} in the catalog but f{64} in the bootstrap pin/);
    assert.equal(existsSync(resha), false);

    cli.artifacts["macos-arm64"].sha256 = served.sha;
    writeFileSync(join(tree, BOOTSTRAP), JSON.stringify(bootstrap, null, 2) + "\n");
    const matched = join(served.dir, "matched.frozen.json");
    assert.equal(await freezeWith(matched), "");
    assert.equal(JSON.parse(readFileSync(matched, "utf8")).plugins[0].artifacts["macos-arm64"].sha256, served.sha);
  } finally {
    await served.close();
  }
});

test("a CI sign phase uses the frozen catalog its build phase packed and never re-freezes", () => {
  const workflow = readFileSync(join(root, ".github/workflows/release.yml"), "utf8");
  const packs = workflow.match(/tar --no-mac-metadata -cf "\$RUNNER_TEMP\/build\.tar" -C "\$DIST" [^\n]*/g) ?? [];
  assert.ok(packs.length >= 2, "both macOS builds pack their output");
  for (const pack of packs) assert.match(pack, /official-catalog\.frozen\.json/);
  assert.match(readFileSync(join(root, ".github/release/unpack-build.py"), "utf8"), /TOP_FILES = \{[^}]*"official-catalog\.frozen\.json"/);
  assert.match(readFileSync(join(root, "scripts/release.sh"), "utf8"), /\|\| die "no official-catalog\.frozen\.json in \$build_input/);
  assert.match(readFileSync(join(root, "scripts/release/export-sign.sh"), "utf8"), /\[ -z "\$\{RELEASE_BUILD_INPUT:-\}" \] \|\| die/);
});

test("freeze writes the verified catalog once, and every later read of it gives the same signed pin", () => {
  const dir = mkdtempSync(join(tmpdir(), "ac-freeze-"));
  const frozen = join(dir, "official-catalog.frozen.json");
  run(["freeze", frozen]);
  assert.deepEqual(JSON.parse(run(["--pin", frozen, "signed-pin"])), JSON.parse(run(["signed-pin"])));
  assert.deepEqual(JSON.parse(run(["--pin", frozen, "registry"])), JSON.parse(run(["registry"])));
  const verify = readFileSync(join(root, "scripts/release/verify.sh"), "utf8");
  assert.match(verify, /official-catalog\.frozen\.json/);
  assert.doesNotMatch(verify, /official-plugins\.py" signed-pin/);
  assert.match(readFileSync(join(root, "scripts/release/export-sign.sh"), "utf8"), /official-plugins\.py" freeze "\$frozen_catalog"/);
});

test("history-check reads a tag's pin from official-bootstrap.json once official-plugins.json is gone", () => {
  const { tree, tool: copied } = treeWithKeys([]);
  const git = (...args) => execFileSync("git", ["-C", tree, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", ...args], { encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "bootstrap era");
  git("tag", "v9.0.0");
  const cli = JSON.parse(readFileSync(join(tree, BOOTSTRAP), "utf8")).catalog.plugins.find((p) => p.name === "cli");
  const sha = cli.artifacts["macos-arm64"].sha256;
  const history = join(tree, "apps/browser/official-plugins-history.json");
  const check = () => spawnSync("python3", ["-I", copied, "history-check"], { encoding: "utf8" });
  writeFileSync(history, JSON.stringify({ version: 1, plugins: { cli: [] } }));
  const behind = check();
  assert.notEqual(behind.status, 0);
  assert.match(behind.stderr, new RegExp(`v9\\.0\\.0: no history entry for cli ${cli.version.replaceAll(".", "\\.")} \\(${sha}\\)`));
  writeFileSync(history, JSON.stringify({ version: 1, plugins: { cli: [{ release: "v9.0.0", version: cli.version, artifact: sha, bundledDigest: "0".repeat(64) }] } }));
  const covered = check();
  assert.equal(covered.status, 0, covered.stderr);
  assert.match(covered.stdout, /cover every pinned release tag/);
});

test("the release scripts read ARDIA_RELEASE_MARKETPLACE_URL, never the app's runtime ARDIA_MARKETPLACE_URL", () => {
  const withEnv = (env) => spawnSync("python3", ["-I", tool, "check"], { encoding: "utf8", env: { ...process.env, ARDIA_MARKETPLACE_URL: "", ARDIA_RELEASE_MARKETPLACE_URL: "", ...env } });
  const runtime = withEnv({ ARDIA_MARKETPLACE_URL: "http://127.0.0.1:9/official/catalog.json" });
  assert.equal(runtime.status, 0, runtime.stderr);
  assert.match(runtime.stdout, /^official-bootstrap: /);
  const release = withEnv({ ARDIA_RELEASE_MARKETPLACE_URL: "http://127.0.0.1:9/official/catalog.json" });
  assert.notEqual(release.status, 0);
  assert.match(release.stderr, /127\.0\.0\.1:9\/official\/catalog\.json can't be read/);
  for (const script of ["scripts/release/export-sign.sh", "scripts/linux/release.sh", "scripts/release/cli-bootstrap-smoke.sh", "scripts/release/official-plugins.py"]) {
    assert.doesNotMatch(readFileSync(join(root, script), "utf8").replaceAll("runtime ARDIA_MARKETPLACE_URL", ""), /[^_]ARDIA_MARKETPLACE_URL/, script);
  }
});

test("the Linux release freezes the catalog once and reads the ardia command and its provenance from the frozen file", () => {
  const linux = readFileSync(join(root, "scripts/linux/release.sh"), "utf8");
  assert.equal(linux.match(/official-plugins\.py freeze /g)?.length, 1);
  assert.equal(linux.match(/official-plugins\.py (?:\$\{[^}]*\} )?(?:linux-cli|describe)/g), null, "every read names --pin");
  assert.equal(linux.match(/official-plugins\.py --pin "\$frozen_catalog"/g)?.length, 2);
  assert.match(linux, /apps\/server\/src\/marketplace\/official-bootstrap\.json/);
  assert.match(readFileSync(join(root, "scripts/release.sh"), "utf8"), /status --porcelain -- [^\n]*apps\/server\/src\/marketplace\/official-bootstrap\.json/);
});

test("without node, the openssl fallback runs only on OpenSSL 3 and says what it needs otherwise", () => {
  const dir = mkdtempSync(join(tmpdir(), "ac-openssl-"));
  const python = execFileSync("python3", ["-c", "import sys; print(sys.executable)"], { encoding: "utf8" }).trim();
  writeFileSync(join(dir, "payload"), fixture.payload);
  writeFileSync(join(dir, "signature"), fixture.signature);
  writeFileSync(join(dir, "keys.json"), JSON.stringify({ officialKeys: [{ keyId: fixture.keyId, publicKeyHex: fixture.publicKeyHex }] }));
  const fakeOpenssl = (version) => {
    const bin = mkdtempSync(join(dir, "bin-"));
    writeFileSync(join(bin, "openssl"), `#!/bin/sh\nif [ "$1" = version ]; then echo "${version}"; exit 0; fi\nexit 0\n`);
    chmodSync(join(bin, "openssl"), 0o755);
    return spawnSync(python, ["-I", tool, "verify-signature", join(dir, "payload"), join(dir, "signature"), join(dir, "keys.json")], { encoding: "utf8", env: { PATH: bin } });
  };
  const libre = fakeOpenssl("LibreSSL 3.3.6");
  assert.notEqual(libre.status, 0);
  assert.match(libre.stderr, /needs node or OpenSSL 3/);
  assert.doesNotMatch(libre.stderr, /doesn't verify/);
  const old = fakeOpenssl("OpenSSL 1.1.1w  11 Sep 2023");
  assert.match(old.stderr, /needs node or OpenSSL 3/);
  const three = fakeOpenssl("OpenSSL 3.4.0 22 Oct 2024 (Library: OpenSSL 3.4.0 22 Oct 2024)");
  assert.equal(three.status, 0, three.stderr);
  assert.match(three.stdout, /verified official catalog seq 5/);
});
