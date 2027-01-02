import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { chmodSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { text } from "node:stream/consumers";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import "../lib/scratch-git.mjs";
import { testFolder } from "../lib/test-folder.mjs";

const root = fileURLToPath(new URL("../..", import.meta.url));
const tool = join(root, "scripts/release/official-plugins.py");
const realPin = JSON.parse(readFileSync(join(root, "spec/data/official-plugins.json"), "utf8"));

function outcome({ status, stdout, stderr }, ok) {
  if (ok) assert.equal(status, 0, stderr);
  else assert.notEqual(status, 0, `expected a refusal, got: ${stdout}`);
  return stdout + stderr;
}

function run(args, { ok = true } = {}) {
  return outcome(spawnSync("python3", ["-I", tool, ...args], { encoding: "utf8" }), ok);
}

async function runAsync(args, { ok = true } = {}) {
  const child = spawn("python3", ["-I", tool, ...args], { stdio: ["ignore", "pipe", "pipe"] });
  const [stdout, stderr, [status]] = await Promise.all([text(child.stdout), text(child.stderr), once(child, "close")]);
  return outcome({ status, stdout, stderr }, ok);
}

function startFixtureServer(artifactsDir, handler) {
  return new Promise((resolve, reject) => {
    const server = createServer((req, res) => {
      const name = req.url.replace(/^\/+/, "");
      const send = (headers = {}) => {
        const path = join(artifactsDir, name);
        if (!existsSync(path)) {
          res.writeHead(404);
          res.end("missing");
          return;
        }
        const body = readFileSync(path);
        res.writeHead(200, { "Content-Length": String(body.length), ...headers });
        res.end(body);
      };
      handler(name, res, send);
    });
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      resolve({
        url: `http://127.0.0.1:${address.port}`,
        close: () =>
          new Promise((done) => {
            server.close(done);
            server.closeAllConnections();
          }),
      });
    });
  });
}

function tarball(dir, name, top, files) {
  const work = testFolder("ac-pin-src-");
  for (const [path, body] of Object.entries(files)) {
    mkdirSync(join(work, top, path, ".."), { recursive: true });
    writeFileSync(join(work, top, path), body);
  }
  for (const program of ["bin/ardia", "bin/ardia.exe"]) if (existsSync(join(work, top, program))) chmodSync(join(work, top, program), 0o755);
  execFileSync("tar", ["-czf", join(dir, name), "-C", work, top], { env: { ...process.env, COPYFILE_DISABLE: "1" } });
}

function pluginJson(path = "bin/ardia", programs = [{ name: "ardia", path, claim: true }]) {
  return JSON.stringify({ manifest: 3, id: "cli", version: "0.3.0", contributes: { programs } });
}

function sha256Of(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function scratch() {
  const dir = testFolder("ac-pin-");
  const artifacts = join(dir, "artifacts");
  mkdirSync(artifacts);
  for (const platform of ["macos-arm64", "linux-x64"]) tarball(artifacts, `cli-plugin-0.3.0-${platform}.tar.gz`, "cli", { "plugin.json": pluginJson(), "bin/ardia": "#!/bin/sh\necho ardia 0.3.0\n" });
  tarball(artifacts, "ardia-cli-0.3.0-linux-x64.tar.gz", "ardia-cli-0.3.0", { "bin/ardia": "#!/bin/sh\necho ardia 0.3.0\n", "python/README": "python" });
  writeFileSync(join(artifacts, "install.sh"), readFileSync(join(root, "packaging/cli/install.sh")));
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
  const args = ["--pin", pin, "--from", artifacts];
  return {
    dir,
    artifacts,
    pin,
    args,
    pinCli: () => run([...args, "pin", "cli", "0.3.0"]),
    works: (...rest) => run([...args, ...rest]),
    refuses: (...rest) => run([...args, ...rest], { ok: false }),
  };
}

test("the checked-in pin is well formed and packaging/cli/install.sh is its installer", () => {
  assert.match(run(["check"]), new RegExp(`${realPin.plugins.length} pinned, ${realPin.comingSoon.length} coming soon`));
});

test("an artifact that isn't published yet is refused with what to do", () => {
  const { dir, refuses } = scratch();
  const out = refuses("fetch", "cli", "macos-arm64", join(dir, "cli.tar.gz"));
  assert.match(out, /has no SHA-256 for cli-plugin-0\.3\.0-macos-arm64\.tar\.gz: publish it from its repo, then run official-plugins\.py pin cli 0\.3\.0/);
});

test("pinned and verified: the local copy the release smoke installs from, and the pin Info.plist carries", () => {
  const { dir, pin, pinCli, works } = scratch();
  pinCli();
  const pinned = JSON.parse(readFileSync(pin, "utf8")).plugins[0];
  assert.match(pinned.artifacts["macos-arm64"].sha256, /^[0-9a-f]{64}$/);
  assert.equal(pinned.release, "https://github.com/ardia-browser/ardia/releases/download/cli-v0.3.0", "releases come from this repo, whatever repo the last pin named");
  works("fixtures", join(dir, "fixtures"));
  assert.deepEqual(readdirSync(join(dir, "fixtures")), ["cli-plugin-0.3.0-macos-arm64.tar.gz"]);
  const signed = JSON.parse(run(["--pin", pin, "signed-pin"]));
  assert.deepEqual(signed.plugins[0].artifacts["macos-arm64"], pinned.artifacts["macos-arm64"]);
  const half = JSON.parse(readFileSync(pin, "utf8"));
  half.plugins[0].artifacts["linux-x64"].sha256 = null;
  writeFileSync(pin, JSON.stringify(half));
  assert.equal(JSON.parse(run(["--pin", pin, "signed-pin"])).plugins[0].artifacts["linux-x64"], undefined, "Info.plist holds no null: an unpublished artifact is left out");
});

test("a changed artifact is refused", () => {
  const { dir, artifacts, pinCli, refuses } = scratch();
  pinCli();
  writeFileSync(join(artifacts, "cli-plugin-0.3.0-macos-arm64.tar.gz"), "swapped");
  assert.match(refuses("fixtures", join(dir, "fixtures")), /not the pinned/);
  assert.equal(existsSync(join(dir, "fixtures", "cli-plugin-0.3.0-macos-arm64.tar.gz")), false);
});

test("Linux gets the pinned command under the app's version, the name its engine's installer expects", () => {
  const { dir, pinCli, works } = scratch();
  pinCli();
  const out = join(dir, "ardia-cli-0.2.48-linux-x64.tar.gz");
  works("linux-cli", "0.2.48", out);
  const names = execFileSync("tar", ["-tzf", out], { encoding: "utf8" }).trim().split("\n").sort();
  assert.ok(names.includes("ardia-cli-0.2.48/bin/ardia"), names.join(" "));
  assert.ok(names.every((n) => n.startsWith("ardia-cli-0.2.48")), names.join(" "));
  assert.match(readFileSync(`${out}.sha256`, "utf8"), /^[0-9a-f]{64} {2}ardia-cli-0\.2\.48-linux-x64\.tar\.gz\n$/);
});

test("each CLI platform pins separate plugin and standalone archives for the same release", () => {
  const cli = realPin.plugins.find((plugin) => plugin.name === "cli");
  assert.match(cli.release, /^https:\/\/github\.com\/ardia-browser\/(ardia|plugins)\/releases\/download\/[^/]+$/);
  assert.ok(cli.release.endsWith(`/cli-v${cli.version}`), cli.release);
  for (const platform of ["macos-arm64", "linux-arm64", "linux-x64", "windows-x64", "windows-arm64"]) {
    if (platform.startsWith("windows-") && !cli.artifacts[platform] && !cli.artifacts[`${platform}-standalone`]) continue;
    assert.equal(cli.artifacts[platform].file, `cli-plugin-${cli.version}-${platform}.tar.gz`);
    assert.equal(cli.artifacts[`${platform}-standalone`].file, `ardia-cli-${cli.version}-${platform}.tar.gz`);
  }
  for (const artifact of Object.values(cli.artifacts)) assert.match(artifact.sha256, /^[0-9a-f]{64}$/);
});

test("plugin and standalone downloads are checked for their own layout", () => {
  const { dir, pin, pinCli, works, refuses } = scratch();
  pinCli();
  works("fetch", "cli", "linux-x64", join(dir, "plugin.tar.gz"));
  const names = execFileSync("tar", ["-tzf", join(dir, "plugin.tar.gz")], { encoding: "utf8" }).trim().split("\n");
  assert.ok(names.includes("cli/plugin.json"), names.join(" "));
  const swapped = JSON.parse(readFileSync(pin, "utf8"));
  const [plugin, standalone] = [swapped.plugins[0].artifacts["linux-x64"], swapped.plugins[0].artifacts["linux-x64-standalone"]];
  swapped.plugins[0].artifacts["linux-x64"] = standalone;
  swapped.plugins[0].artifacts["linux-x64-standalone"] = plugin;
  writeFileSync(pin, JSON.stringify(swapped));
  assert.match(refuses("fetch", "cli", "linux-x64", join(dir, "swapped.tar.gz")), /ardia-cli-0\.3\.0-linux-x64\.tar\.gz, pinned as cli's linux-x64 .* has 'ardia-cli-0\.3\.0' outside cli\//);
  assert.match(refuses("linux-cli", "0.2.48", join(dir, "ardia-cli-0.2.48-linux-x64.tar.gz")), /cli-plugin-0\.3\.0-linux-x64\.tar\.gz, pinned as cli's linux-x64-standalone .* has 'cli' outside ardia-cli-0\.3\.0\//);
  assert.equal(existsSync(join(dir, "swapped.tar.gz")), false);
  assert.equal(existsSync(join(dir, "ardia-cli-0.2.48-linux-x64.tar.gz")), false);
});

test("a plugin folder with a .. member, or a plugin.json that's missing, older than the pin or another plugin's, is refused", () => {
  const { dir, artifacts, pinCli, refuses } = scratch();
  const archive = "cli-plugin-0.3.0-linux-x64.tar.gz";
  const packer = "import io, json, sys, tarfile\nwith tarfile.open(sys.argv[1], 'w:gz') as t:\n  for name, body in (('cli/plugin.json', json.dumps({'manifest': 3, 'id': 'cli', 'version': '0.3.0'}).encode()), ('cli/../outside', b'x')):\n    info = tarfile.TarInfo(name); info.size = len(body); t.addfile(info, io.BytesIO(body))\n";
  const folder = (files) => () => tarball(artifacts, archive, "cli", { ...files, "bin/ardia": "#!/bin/sh\n" });
  for (const [pack, why] of [
    [folder({ README: "no manifest" }), /has no cli\/plugin\.json/],
    [folder({ "plugin.json": JSON.stringify({ manifest: 3, id: "cli", version: "9.9.9" }) }), /plugin\.json that isn't cli 0\.3\.0/],
    [folder({ "plugin.json": JSON.stringify({ manifest: 1, name: "cli", version: "0.3.0" }) }), /isn't manifest 3 with an id, as the pin says/],
    [() => execFileSync("python3", ["-I", "-c", packer, join(artifacts, archive)]), /has 'cli\/\.\.\/outside' outside cli\//],
  ]) {
    pack();
    pinCli();
    assert.match(refuses("fetch", "cli", "linux-x64", join(dir, "out.tar.gz")), why);
  }
});

test("the program registry is the pin's reservations and legacy installs, with or without anything installed", () => {
  const LEGACY = [{ owner: "cli", program: "ardia", root: "Library/Application Support/Ardia/CLI", current: "current" }];
  const registry = JSON.parse(run(["registry"]));
  assert.deepEqual(registry, { version: 1, claims: { ardia: "cli" }, legacyInstalls: LEGACY });
  run(["verify-registry", JSON.stringify(registry)]);
  assert.match(run(["verify-registry", JSON.stringify({ ...registry, claims: {} })], { ok: false }), /lost the pin's reservation of ardia/);
  assert.match(run(["verify-registry", JSON.stringify({ ...registry, legacyInstalls: [] })], { ok: false }), /doesn't match/);
  const dir = testFolder("ac-registry-");
  const unpublished = structuredClone(realPin);
  for (const plugin of unpublished.plugins) plugin.artifacts["macos-arm64"] = { file: plugin.artifacts["macos-arm64"]?.file ?? "x.tar.gz", sha256: null };
  writeFileSync(join(dir, "pin.json"), JSON.stringify(unpublished));
  assert.deepEqual(JSON.parse(run(["--pin", join(dir, "pin.json"), "registry"])), { version: 1, claims: {}, legacyInstalls: [] }, "the app derives the same from a pin with nothing published");
});

test("the pin's own fields are checked: preselected, anchor aliases and a legacy install under a known root", () => {
  const dir = testFolder("ac-pin-fields-");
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

const historyFile = join(root, "spec/data/official-plugins-history.json");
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
  const dir = testFolder("ac-history-");
  const history = JSON.parse(readFileSync(historyFile, "utf8"));
  const short = { ...history, plugins: { cli: history.plugins.cli.slice(1) } };
  writeFileSync(join(dir, "short.json"), JSON.stringify(short));
  assert.match(run(["--history", join(dir, "short.json"), "history-check"], { ok: false }), /behind the release tags/);
  writeFileSync(join(dir, "bad.json"), JSON.stringify({ version: 1, plugins: { cli: [{ release: "v0.0.1", version: "0.0.1", artifact: "nope" }] } }));
  assert.match(run(["--history", join(dir, "bad.json"), "signed-pin"], { ok: false }), /artifact must be a SHA-256/);
});

test("arm64 Linux requires its own standalone command pin", () => {
  const { dir, artifacts, pin, pinCli, works, refuses } = scratch();
  const out = join(dir, "ardia-cli-0.2.48-linux-arm64.tar.gz");
  pinCli();
  refuses("linux-cli", "--cpu", "arm64", "0.2.48", out);
  assert.equal(existsSync(out), false);
  tarball(artifacts, "ardia-cli-0.3.0-linux-arm64.tar.gz", "ardia-cli-0.3.0", { "bin/ardia": "arm64" });
  tarball(artifacts, "cli-plugin-0.3.0-linux-arm64.tar.gz", "cli", { "bin/ardia": "arm64" });
  pinCli();
  assert.match(JSON.parse(readFileSync(pin)).plugins[0].artifacts["linux-arm64"].sha256, /^[0-9a-f]{64}$/);
  works("linux-cli", "--cpu", "arm64", "0.2.48", out);
  assert.equal(readFileSync(out).readUInt32LE(4), 0, "the two release lanes need identical CLI archives regardless of build time");
  assert.equal(execFileSync("tar", ["-xOzf", out, "ardia-cli-0.2.48/bin/ardia"], { encoding: "utf8" }), "arm64");
});

function windowsRelease(artifacts, platform, { path = "bin/ardia.exe", files = { "bin/ardia.exe": "MZ" }, programs } = {}) {
  tarball(artifacts, `cli-plugin-0.3.0-${platform}.tar.gz`, "cli", { "plugin.json": pluginJson(path, programs), ...files });
  tarball(artifacts, `ardia-cli-0.3.0-${platform}.tar.gz`, "ardia-cli-0.3.0", { "bin/ardia.exe": "MZ" });
}

test("pin picks up the Windows x64 and arm64 plugin folders and commands once a release has them, then requires them", () => {
  const { dir, artifacts, pin, pinCli, works, refuses } = scratch();
  pinCli();
  const before = JSON.parse(readFileSync(pin, "utf8")).plugins[0].artifacts;
  for (const key of ["windows-x64", "windows-x64-standalone", "windows-arm64", "windows-arm64-standalone"]) assert.equal(before[key], undefined, `${key} isn't released yet, so it isn't pinned`);
  refuses("fetch", "cli", "windows-x64", join(dir, "none.tar.gz"));
  for (const platform of ["windows-x64", "windows-arm64"]) windowsRelease(artifacts, platform);
  pinCli();
  const pinned = JSON.parse(readFileSync(pin, "utf8")).plugins[0].artifacts;
  for (const platform of ["windows-x64", "windows-arm64"]) {
    assert.equal(pinned[platform].file, `cli-plugin-0.3.0-${platform}.tar.gz`);
    assert.equal(pinned[`${platform}-standalone`].file, `ardia-cli-0.3.0-${platform}.tar.gz`);
    for (const key of [platform, `${platform}-standalone`]) {
      assert.equal(pinned[key].sha256, sha256Of(join(artifacts, pinned[key].file)));
    }
    works("fetch", "cli", platform, join(dir, `${platform}.tar.gz`));
    works("fetch", "cli", `${platform}-standalone`, join(dir, `${platform}-standalone.tar.gz`));
    assert.equal(execFileSync("tar", ["-xOzf", join(dir, `${platform}.tar.gz`), "cli/bin/ardia.exe"], { encoding: "utf8" }), "MZ");
  }
  works("published", "cli", "windows-x64");
  assert.deepEqual(JSON.parse(works("signed-pin")).plugins[0].artifacts["windows-arm64"], pinned["windows-arm64"]);
  rmSync(join(artifacts, "cli-plugin-0.3.0-windows-arm64.tar.gz"));
  const kept = readFileSync(pin, "utf8");
  assert.match(refuses("pin", "cli", "0.3.0"), /cli-plugin-0\.3\.0-windows-arm64\.tar\.gz/);
  assert.equal(readFileSync(pin, "utf8"), kept, "a release that drops a pinned Windows build leaves the pin as it was");
});

test("a Windows plugin folder whose program Windows can't run, or that lacks it, is refused", () => {
  const { dir, artifacts, pinCli, works, refuses } = scratch();
  const refused = join(dir, "refused.tar.gz");
  for (const [release, why] of [
    [{ path: "bin/ardia", files: { "bin/ardia": "#!/bin/sh\n" } }, /declares the program 'bin\/ardia' in cli\/plugin\.json, which Windows can't run: it must end in \.exe/],
    [{ files: { "bin/ardia": "#!/bin/sh\n" } }, /declares the program 'bin\/ardia\.exe' in cli\/plugin\.json, and cli\/bin\/ardia\.exe isn't in it/],
    ...[{ name: "ardia", path: "bin/ardia.exe" }, "bin/ardia.exe", null].map((programs) => [{ programs }, /has a contributes\.programs in cli\/plugin\.json that isn't a list/]),
  ]) {
    windowsRelease(artifacts, "windows-x64", release);
    pinCli();
    assert.match(refuses("fetch", "cli", "windows-x64", refused), why);
    assert.equal(existsSync(refused), false);
  }
  windowsRelease(artifacts, "windows-x64");
  pinCli();
  works("fetch", "cli", "windows-x64", join(dir, "c.tar.gz"));
  works("fetch", "cli", "linux-x64", join(dir, "linux.tar.gz"));
});

function loadingElf({ align = 0x10000, machine = "EM_AARCH64" } = {}) {
  const make = `import sys; sys.path.insert(0, sys.argv[1]); import elf_fixture; sys.stdout.buffer.write(elf_fixture.elf_loading(align=int(sys.argv[2]), machine=getattr(elf_fixture, sys.argv[3])))`;
  return execFileSync("python3", ["-I", "-c", make, join(root, "scripts/platform/linux"), String(align), machine]);
}

function linuxRelease(artifacts, platform, files) {
  tarball(artifacts, `cli-plugin-0.3.0-${platform}.tar.gz`, "cli", { "plugin.json": pluginJson(), "bin/ardia-launcher.sh": "#!/bin/sh\n", ...files });
  tarball(artifacts, `ardia-cli-0.3.0-${platform}.tar.gz`, "ardia-cli-0.3.0", { "bin/ardia-launcher.sh": "#!/bin/sh\n", ...files });
}

test("a linux-arm64 plugin folder or command with an ELF built for 4K or 16K pages is refused by pin, fetch and linux-cli, naming the linker fix", () => {
  const { dir, artifacts, pin, pinCli, works, refuses } = scratch();
  const aligned = { "bin/ardia": loadingElf(), "bin/ardia-core": loadingElf(), "bin/ardia-libc.so": loadingElf(), "libexec/esbuild": loadingElf() };
  linuxRelease(artifacts, "linux-arm64", aligned);
  linuxRelease(artifacts, "linux-x64", { "bin/ardia": loadingElf({ align: 0x1000, machine: "EM_X86_64" }) });
  pinCli();
  for (const key of ["linux-arm64", "linux-arm64-standalone", "linux-x64", "linux-x64-standalone"]) works("fetch", "cli", key, join(dir, `${key}.tar.gz`));
  works("linux-cli", "--cpu", "arm64", "0.2.48", join(dir, "ardia-cli-0.2.48-linux-arm64.tar.gz"));
  const good = readFileSync(pin, "utf8");

  linuxRelease(artifacts, "linux-arm64", { ...aligned, "libexec/esbuild": loadingElf({ align: 0x1000 }), "bin/ardia-libc.so": loadingElf({ align: 0x4000 }) });
  const refused = refuses("pin", "cli", "0.3.0");
  assert.match(refused, /cli-plugin-0\.3\.0-linux-arm64\.tar\.gz, cli 0\.3\.0's linux-arm64 \(the Linux arm64 plugin folder\), has ELFs built for smaller pages/);
  assert.match(refused, /would not load on arm64 kernels with 64K pages; link them with -z max-page-size=0x10000/);
  assert.match(refused, /cli\/libexec\/esbuild aligns a loadable segment to 0x1000 bytes/);
  assert.match(refused, /cli\/bin\/ardia-libc\.so aligns a loadable segment to 0x4000 bytes/);
  assert.doesNotMatch(refused, /cli\/bin\/ardia |ardia-core|launcher|plugin\.json/);
  assert.equal(readFileSync(pin, "utf8"), good, "a release with an ELF built for 4K pages leaves the pin as it was");

  const forced = JSON.parse(good);
  for (const key of ["linux-arm64", "linux-arm64-standalone"]) forced.plugins[0].artifacts[key].sha256 = sha256Of(join(artifacts, forced.plugins[0].artifacts[key].file));
  writeFileSync(pin, JSON.stringify(forced));
  const plugin = join(dir, "refused-plugin.tar.gz");
  const fetched = refuses("fetch", "cli", "linux-arm64", plugin);
  assert.match(fetched, /pinned as cli's linux-arm64 \(the Linux arm64 plugin folder\), has ELFs built for smaller pages: .*-z max-page-size=0x10000: /);
  assert.match(fetched, /cli\/bin\/ardia-libc\.so aligns a loadable segment to 0x4000 bytes/);
  assert.match(fetched, /cli\/libexec\/esbuild aligns a loadable segment to 0x1000 bytes/);
  assert.match(refuses("fetch", "cli", "linux-arm64-standalone", join(dir, "refused-standalone.tar.gz")), /ardia-cli-0\.3\.0\/libexec\/esbuild aligns a loadable segment to 0x1000 bytes/);
  const cli = join(dir, "ardia-cli-0.2.49-linux-arm64.tar.gz");
  assert.match(refuses("linux-cli", "--cpu", "arm64", "0.2.49", cli), /-z max-page-size=0x10000/);
  for (const path of [plugin, `${plugin}.partial`, join(dir, "refused-standalone.tar.gz"), cli]) assert.equal(existsSync(path), false, `${path} is left behind`);
  works("fetch", "cli", "linux-x64", join(dir, "x64-again.tar.gz"));
  works("fetch", "cli", "macos-arm64", join(dir, "macos.tar.gz"));
});

test("a macOS release checkout without scripts/platform/linux still signs, verifies and fetches non-Linux artifacts, and a Linux check names the missing folder", () => {
  const { dir, args, pinCli } = scratch();
  pinCli();
  const sparse = join(dir, "sparse");
  for (const path of ["scripts/release/official-plugins.py", "spec/data/official-plugins.json", "spec/data/official-plugins-history.json", "packaging/cli/install.sh"]) {
    mkdirSync(dirname(join(sparse, path)), { recursive: true });
    writeFileSync(join(sparse, path), readFileSync(join(root, path)));
  }
  const sparseRun = (args, ok = true) => {
    const result = spawnSync("python3", ["-I", join(sparse, "scripts/release/official-plugins.py"), ...args], { encoding: "utf8", cwd: sparse });
    if (ok) assert.equal(result.status, 0, result.stderr);
    else assert.notEqual(result.status, 0, result.stdout);
    assert.doesNotMatch(result.stderr, /Traceback|ModuleNotFoundError/);
    return result.stdout + result.stderr;
  };
  assert.match(sparseRun(["--help"]), /history-check/);
  sparseRun(["check"]);
  sparseRun(["describe"]);
  const signed = JSON.parse(sparseRun(["signed-pin"]));
  assert.equal(signed.plugins[0].name, realPin.plugins[0].name);
  sparseRun(["verify-registry", sparseRun(["registry"]).trim()]);
  const history = JSON.parse(readFileSync(historyFile, "utf8"));
  const [{ name, version, artifacts: pinned }] = realPin.plugins;
  const upcoming = "v99.0.0";
  history.plugins[name].push({ release: upcoming, version, artifact: pinned["macos-arm64"].sha256 });
  writeFileSync(join(sparse, "spec/data/official-plugins-history.json"), JSON.stringify(history));
  assert.match(sparseRun(["history-check", "--upcoming", upcoming]), /matches the pinned plugins/);
  sparseRun([...args, "fetch", "cli", "macos-arm64", join(dir, "macos.tar.gz")]);
  sparseRun([...args, "fetch", "cli", "installer", join(dir, "install.sh")]);
  sparseRun([...args, "fixtures", join(dir, "fixtures")]);
  assert.match(sparseRun([...args, "fetch", "cli", "linux-x64", join(dir, "linux.tar.gz")], false), /needs .*scripts\/platform\/linux\/runtime_files\.py, which this checkout lacks .*add scripts\/platform\/linux to its sparse checkout/);
  assert.equal(existsSync(join(dir, "linux.tar.gz")), false);
});

test("pin fetches artifacts concurrently, preserves deterministic key order and SHA-256s, and retries transient HTTP errors", async () => {
  const { dir, artifacts, pin } = scratch();
  linuxRelease(artifacts, "linux-arm64", { "bin/ardia": "#!/bin/sh\necho arm64\n" });
  const sequentialPin = join(dir, "pin-seq.json");
  writeFileSync(sequentialPin, readFileSync(pin));

  let inFlight = 0;
  let maxConcurrent = 0;
  let barrierReleased = false;
  let retryOnce = true;
  const barrierWaiters = [];
  let barrierTimer = null;
  const hits = new Map();
  const perRequestDelayMs = 140;

  const releaseBarrier = () => {
    if (barrierReleased) return;
    barrierReleased = true;
    if (barrierTimer) clearTimeout(barrierTimer);
    const batch = barrierWaiters.splice(0);
    batch.sort((a, b) => (a.name.includes("linux-arm64-standalone") ? -1 : b.name.includes("linux-arm64-standalone") ? 1 : 0));
    for (const waiter of batch) {
      const extra = waiter.name.includes("cli-plugin-0.3.0-linux-arm64") ? 30 : 0;
      setTimeout(waiter.finish, perRequestDelayMs + extra);
    }
  };

  const server = await startFixtureServer(artifacts, (name, res, send) => {
    hits.set(name, (hits.get(name) ?? 0) + 1);
    if (retryOnce && name === "cli-plugin-0.3.0-macos-arm64.tar.gz") {
      retryOnce = false;
      res.writeHead(503);
      res.end("retry");
      return;
    }
    inFlight += 1;
    maxConcurrent = Math.max(maxConcurrent, inFlight);
    const finish = () => {
      inFlight -= 1;
      send();
    };
    if (!barrierReleased) {
      barrierWaiters.push({ name, finish });
      if (!barrierTimer) barrierTimer = setTimeout(releaseBarrier, 2000);
      if (barrierWaiters.length >= 4) releaseBarrier();
      return;
    }
    setTimeout(finish, perRequestDelayMs);
  });

  try {
    const parallelRun = await runAsync(["--pin", pin, "--from", server.url, "pin", "cli", "0.3.0"]);
    assert.ok(maxConcurrent >= 4, `expected >= 4 concurrent fetches, saw ${maxConcurrent}`);
    assert.equal(hits.get("cli-plugin-0.3.0-macos-arm64.tar.gz"), 2, "transient 503 should retry once and succeed");

    maxConcurrent = 0;
    inFlight = 0;
    barrierReleased = true;
    const sequentialRun = await runAsync(["--pin", sequentialPin, "--from", server.url, "pin", "--jobs", "1", "cli", "0.3.0"]);
    assert.equal(maxConcurrent, 1, "expected sequential mode to run 1 fetch at a time");
    assert.ok(parallelRun.includes("pinned cli 0.3.0"));
    assert.ok(sequentialRun.includes("pinned cli 0.3.0"));

    const parallelJson = readFileSync(pin, "utf8");
    const sequentialJson = readFileSync(sequentialPin, "utf8");
    assert.equal(parallelJson, sequentialJson, "parallel and sequential pins must produce byte-identical JSON");
    const parsed = JSON.parse(parallelJson).plugins[0];
    assert.deepEqual(Object.keys(parsed.artifacts), [
      "macos-arm64",
      "linux-x64",
      "linux-x64-standalone",
      "installer",
      "linux-arm64",
      "linux-arm64-standalone",
    ]);
    for (const artifact of Object.values(parsed.artifacts)) {
      assert.equal(artifact.sha256, sha256Of(join(artifacts, artifact.file)));
    }
  } finally {
    await server.close();
  }
});

test("pin --write-installer writes the verified installer once with mode 0755 and leaves no partials on failure", async () => {
  const { dir, artifacts, pin } = scratch();
  const hits = new Map();
  let failLinux = false;
  const server = await startFixtureServer(artifacts, (name, res, send) => {
    hits.set(name, (hits.get(name) ?? 0) + 1);
    if (failLinux && name === "cli-plugin-0.3.0-linux-x64.tar.gz") {
      res.writeHead(404);
      res.end("gone");
      return;
    }
    send();
  });

  try {
    const installerOut = join(dir, "synced", "install.sh");
    await runAsync(["--pin", pin, "--from", server.url, "pin", "--write-installer", installerOut, "cli", "0.3.0"]);
    assert.equal(hits.get("install.sh"), 1, "installer must be fetched exactly once during pin --write-installer");
    assert.deepEqual(readFileSync(installerOut), readFileSync(join(artifacts, "install.sh")));
    assert.equal(statSync(installerOut).mode & 0o777, 0o755);
    const pinnedInstallerSha = JSON.parse(readFileSync(pin, "utf8")).plugins[0].artifacts.installer.sha256;
    assert.equal(sha256Of(installerOut), pinnedInstallerSha);
    assert.deepEqual(readdirSync(dirname(installerOut)), ["install.sh"]);
    assert.equal(readdirSync(dirname(pin)).some((f) => f.endsWith(".partial")), false);

    const fetchedInstaller = join(dir, "fetched-install.sh");
    await runAsync(["--pin", pin, "--from", server.url, "fetch", "cli", "installer", fetchedInstaller]);
    assert.equal(statSync(fetchedInstaller).mode & 0o777, 0o755);

    failLinux = true;
    const beforePin = readFileSync(pin, "utf8");
    writeFileSync(installerOut, "keep-previous");
    const failed = await runAsync(["--pin", pin, "--from", server.url, "pin", "--write-installer", installerOut, "cli", "0.3.0"], { ok: false });
    assert.match(failed, /cli-plugin-0\.3\.0-linux-x64\.tar\.gz/);
    assert.equal(readFileSync(pin, "utf8"), beforePin, "failed pin must not modify pin file");
    assert.equal(readFileSync(installerOut, "utf8"), "keep-previous", "failed pin must not overwrite installer");
    assert.deepEqual(readdirSync(dirname(installerOut)), ["install.sh"]);
    assert.equal(readdirSync(dirname(pin)).some((f) => f.endsWith(".partial")), false);

    const sameAsPin = await runAsync(["--pin", pin, "--from", server.url, "pin", "--write-installer", pin, "cli", "0.3.0"], { ok: false });
    assert.match(sameAsPin, /--write-installer cannot target the pin file/);

    const insecure = await runAsync(["--pin", pin, "--from", "http://example.com", "pin", "cli", "0.3.0"], { ok: false });
    assert.match(insecure, /--from URL must use https:\/\/ or loopback http:\/\//);
  } finally {
    await server.close();
  }
});

test("pin retries truncated Content-Length responses even when Content-Encoding is set", async () => {
  const { dir, artifacts, pin } = scratch();
  let installerHits = 0;
  const server = await startFixtureServer(artifacts, (name, res, send) => {
    if (name !== "install.sh") {
      send();
      return;
    }
    installerHits += 1;
    if (installerHits > 1) {
      send({ "Content-Encoding": "identity" });
      return;
    }
    const body = readFileSync(join(artifacts, name));
    res.writeHead(200, { "Content-Length": String(body.length), "Content-Encoding": "identity" });
    res.write(body.subarray(0, 3), () => res.socket.destroy());
  });

  try {
    const installerOut = join(dir, "install.sh");
    await runAsync(["--pin", pin, "--from", server.url, "pin", "--write-installer", installerOut, "cli", "0.3.0"]);
    assert.equal(installerHits, 2, "truncated Content-Encoding response must be retried");
    assert.deepEqual(readFileSync(installerOut), readFileSync(join(artifacts, "install.sh")));
  } finally {
    await server.close();
  }
});
