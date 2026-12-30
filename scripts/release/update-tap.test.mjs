import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { SCRATCH_GIT_CONFIG } from "../lib/scratch-git.mjs";

const root = fileURLToPath(new URL("../..", import.meta.url));
const updateTap = join(root, "scripts/release/update-tap.sh");
const nightly = "0.2.51-nightly.4";
const nextNightly = "0.2.51-nightly.5";
const armSum = "da606bb6ede0dc03280dfd9d90248a98aebe06ca2332e1f4263082b97da5b6c8";
const intelSum = "58f7e87cd70f8007f16a39710444d5283288d476aa5b070867438ef9c53c11be";
const newArmSum = "1".repeat(64);
const newIntelSum = "2".repeat(64);
const gitIdentity = {
  GIT_AUTHOR_NAME: "tap test",
  GIT_AUTHOR_EMAIL: "tap-test@example.invalid",
  GIT_COMMITTER_NAME: "tap test",
  GIT_COMMITTER_EMAIL: "tap-test@example.invalid",
};

const zap = `  zap trash: [
    "~/Library/Application Support/Ardia",
    "~/Library/Application Support/com.ardia.browser",
    "~/Library/Caches/com.ardia.browser",
    "~/Library/HTTPStorages/com.ardia.browser",
    "~/Library/HTTPStorages/com.ardia.browser.binarycookies",
    "~/Library/Preferences/com.ardia.browser.plist",
    "~/Library/Saved Application State/com.ardia.browser.savedState",
  ]
end
`;

const nightlyBody = (dmg) => `  url "https://github.com/ardia-browser/ardia/releases/download/v#{version}/${dmg}"
  name "Ardia Nightly"
  desc "Web browser with sidebar tabs and split view"
  homepage "https://ardia.dev/nightly"

  livecheck do
    url "https://github.com/ardia-browser/ardia.git"
    regex(/^v?(\\d+(?:\\.\\d+)+-nightly\\.\\d+)$/i)
  end

  auto_updates true
  conflicts_with cask: "ardia"
`;

const stableBody = (dmg) => `  url "https://github.com/ardia-browser/ardia/releases/download/v#{version}/${dmg}"
  name "Ardia"
  desc "Web browser with sidebar tabs and split view"
  homepage "https://ardia.dev/"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  conflicts_with cask: "ardia@nightly"
`;

const casks = {
  nightly: { token: "ardia@nightly", path: "Casks/ardia@nightly.rb", body: nightlyBody },
  stable: { token: "ardia", path: "Casks/ardia.rb", body: stableBody },
};

const armCask = (kind, version, sum) => `cask "${casks[kind].token}" do
  version "${version}"
  sha256 "${sum}"

${casks[kind].body("Ardia-#{version}.dmg")}  depends_on arch: :arm64
  depends_on macos: :sonoma

  app "Ardia.app"

${zap}`;

const dualCask = (kind, version, arm, intel) => `cask "${casks[kind].token}" do
  arch intel: "-x86_64"

  version "${version}"
  sha256 arm:   "${arm}",
         intel: "${intel}"

${casks[kind].body("Ardia-#{version}#{arch}.dmg")}  depends_on macos: :sonoma

  app "Ardia.app"

${zap}`;

const gh = `#!/usr/bin/env bash
echo "gh $*" >> "$STUB_GH_LOG"
[ "$1 $2" = "release view" ] || { echo "unexpected: gh $*" >&2; exit 2; }
[ -z "\${STUB_GH_ERROR:-}" ] || { echo "$STUB_GH_ERROR" >&2; exit 1; }
[ -n "$STUB_RELEASE" ] || { echo "release not found" >&2; exit 1; }
query=""
while [ $# -gt 0 ]; do
  case "$1" in -q | --jq) query="$2"; shift ;; esac
  shift
done
printf '%s' "$STUB_RELEASE" | jq -r "$query"
`;

const unreadable = "#!/usr/bin/env bash\necho \"$0: read error\" >&2\nexit 1\n";

const hermeticGit = (work) => ({
  ...gitIdentity,
  GIT_CONFIG_GLOBAL: SCRATCH_GIT_CONFIG,
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_CONFIG_COUNT: "1",
  GIT_CONFIG_KEY_0: `url.file://${join(work, "tap.git")}.insteadOf`,
  GIT_CONFIG_VALUE_0: "https://github.com/ardia-browser/homebrew-tap.git",
});

function git(cwd, ...args) {
  const result = spawnSync("git", args, { cwd, encoding: "utf8", env: { ...process.env, ...gitIdentity, GIT_CONFIG_GLOBAL: SCRATCH_GIT_CONFIG, GIT_CONFIG_NOSYSTEM: "1" } });
  assert.equal(result.status, 0, `git ${args.join(" ")}: ${result.stderr}`);
  return result.stdout.trim();
}

function tapWith(t, files) {
  const work = mkdtempSync(join(tmpdir(), "ac-update-tap-"));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const seed = join(work, "seed");
  mkdirSync(join(seed, "Casks"), { recursive: true });
  for (const [path, text] of Object.entries(files)) writeFileSync(join(seed, path), text);
  git(work, "init", "-q", "-b", "main", seed);
  git(seed, "add", "-A");
  git(seed, "commit", "-q", "-m", "seed");
  git(work, "clone", "-q", "--bare", seed, join(work, "tap.git"));
  mkdirSync(join(work, "bin"));
  writeFileSync(join(work, "bin/gh"), gh);
  chmodSync(join(work, "bin/gh"), 0o755);
  mkdirSync(join(work, "dist"));
  return work;
}

function run(work, version, { assets = [], args = [], dist = {}, arch = "arm64", script = updateTap, env = {} } = {}) {
  for (const [name, bytes] of Object.entries(dist)) writeFileSync(join(work, "dist", name), bytes);
  const result = spawnSync(script, [version, ...args], {
    encoding: "utf8",
    env: {
      ...process.env,
      ...hermeticGit(work),
      PATH: `${join(work, "bin")}:${process.env.PATH}`,
      RELEASE_DIST: join(work, "dist"),
      ARDIA_ARCH: arch,
      STUB_RELEASE: assets.length ? JSON.stringify({ assets: assets.map(([name, digest]) => ({ name, digest })) }) : "",
      STUB_GH_LOG: join(work, "gh.log"),
      ...env,
    },
  });
  return { ...result, output: result.stdout + result.stderr };
}

const caskOf = (work, path) => git(join(work, "tap.git"), "show", `main:${path}`) + "\n";
const commitsOf = (work) => Number(git(join(work, "tap.git"), "rev-list", "--count", "main"));
const assetsFor = (version, arm, intel) => [
  [`Ardia-${version}.dmg`, `sha256:${arm}`],
  ...(intel ? [[`Ardia-${version}-x86_64.dmg`, `sha256:${intel}`]] : []),
  [`Ardia-${version}.zip`, `sha256:${"9".repeat(64)}`],
];

const nightlyPath = casks.nightly.path;
const armNightly = armCask("nightly", nightly, armSum);
const dualNightly = dualCask("nightly", nightly, armSum, intelSum);
const nextArm = armCask("nightly", nextNightly, newArmSum);
const nextDual = dualCask("nightly", nextNightly, newArmSum, newIntelSum);
const armAssets = assetsFor(nextNightly, newArmSum);
const dualAssets = assetsFor(nextNightly, newArmSum, newIntelSum);
const armDmg = `Ardia-${nextNightly}.dmg`;
const intelDmg = `Ardia-${nextNightly}-x86_64.dmg`;
const multilineArch = dualNightly.replace('  arch intel: "-x86_64"\n', '  arch arm:   "",\n       intel: "-x86_64"\n');

for (const [title, cask, assets, expected, outputs = []] of [
  ["a release with only the Apple Silicon DMG keeps the arm-only cask and moves its version and sha256", armNightly, armAssets, nextArm, [new RegExp(`PASS {2}\\S+ Casks/ardia@nightly\\.rb is ${nextNightly.replaceAll(".", "\\.")} \\(sha256 ${newArmSum}\\)`)]],
  ["a release with Ardia-<version>-x86_64.dmg turns the arm-only cask into the two-architecture one", armNightly, dualAssets, nextDual, [/^\+ {2}arch intel: "-x86_64"$/m, /^- {2}depends_on arch: :arm64$/m, new RegExp(`Intel sha256 ${newIntelSum}\\)$`, "m")]],
  ["a newer dual-architecture release rewrites both digests in the two-architecture cask", dualNightly, dualAssets, nextDual],
  ["a cask hand-written with arch arm: \"\" is rewritten in the brew style form", dualNightly.replace('  arch intel: "-x86_64"', '  arch arm: "", intel: "-x86_64"'), dualAssets, nextDual],
  ["an arch stanza written over several lines is replaced whole by the two-architecture one", multilineArch, dualAssets, nextDual],
  ["an arch stanza written over several lines is removed whole by an arm-only release", multilineArch, armAssets, nextArm],
  ["a release that skipped Intel turns the two-architecture cask back into the arm-only one", dualNightly, armAssets, nextArm],
]) {
  test(`${title}, and a rerun pushes nothing`, (t) => {
    const work = tapWith(t, { [nightlyPath]: cask });
    const result = run(work, nextNightly, { assets });
    assert.equal(result.status, 0, result.output);
    assert.equal(caskOf(work, nightlyPath), expected);
    for (const output of outputs) assert.match(result.stdout, output);
    const again = run(work, nextNightly, { assets });
    assert.equal(again.status, 0, again.output);
    assert.match(again.stdout, /PASS {2}\S+ Casks\/ardia@nightly\.rb is already 0\.2\.51-nightly\.5/);
    assert.equal(caskOf(work, nightlyPath), expected);
    assert.equal(commitsOf(work), 2);
  });
}

for (const [title, options, error] of [
  ["a digest that isn't hex", { assets: assetsFor(nextNightly, "not-a-digest") }, /error: Ardia-0\.2\.51-nightly\.5\.dmg's sha256 on v0\.2\.51-nightly\.5's release isn't 64 hex digits/],
  ["an uppercase Intel digest", { assets: assetsFor(nextNightly, newArmSum, "A".repeat(64)) }, /error: Ardia-0\.2\.51-nightly\.5-x86_64\.dmg's sha256 on v0\.2\.51-nightly\.5's release isn't 64 hex digits/],
  ["a short Intel digest", { assets: assetsFor(nextNightly, newArmSum, "2".repeat(63)) }, /error: Ardia-0\.2\.51-nightly\.5-x86_64\.dmg's sha256 on v0\.2\.51-nightly\.5's release isn't 64 hex digits/],
  ["a release without its Apple Silicon DMG", { assets: [[intelDmg, `sha256:${newIntelSum}`]] }, /error: v0\.2\.51-nightly\.5's release has no Ardia-0\.2\.51-nightly\.5\.dmg yet: publish it first/],
  ["an Apple Silicon DMG GitHub lists without a digest yet", { assets: [[armDmg, null]] }, /error: GitHub lists Ardia-0\.2\.51-nightly\.5\.dmg on v0\.2\.51-nightly\.5 without a sha256 digest yet/],
  ["an Intel DMG GitHub lists without a digest yet", { assets: [[armDmg, `sha256:${newArmSum}`], [intelDmg, null]], arch: "x86_64", dist: { [intelDmg]: "intel" } }, /error: GitHub lists Ardia-0\.2\.51-nightly\.5-x86_64\.dmg on v0\.2\.51-nightly\.5 without a sha256 digest yet/],
  ["an Intel publish whose DMG isn't on the release", { assets: armAssets, arch: "x86_64" }, /error: v0\.2\.51-nightly\.5's release has no Ardia-0\.2\.51-nightly\.5-x86_64\.dmg, which the Intel publish uploads first/],
  ["a local DMG that isn't the published one", { assets: dualAssets, dist: { [intelDmg]: "other" } }, /error: the published Ardia-0\.2\.51-nightly\.5-x86_64\.dmg \(2{64}\) isn't \S+ \([0-9a-f]{64}\)/],
  ["a local DMG that can't be hashed", { assets: armAssets, dist: { [armDmg]: "arm" }, stubs: { sha256sum: unreadable, shasum: unreadable } }, /error: couldn't hash \S+\/dist\/Ardia-0\.2\.51-nightly\.5\.dmg/],
  ["a gh failure other than a missing release", { assets: armAssets, env: { STUB_GH_ERROR: "HTTP 403: API rate limit exceeded" } }, /^(?![^]*publish it first)[^]*error: couldn't read v0\.2\.51-nightly\.5's release on ardia-browser\/ardia: HTTP 403: API rate limit exceeded/],
  ["a version older than the cask's", { cask: dualCask("nightly", "0.2.51-nightly.6", armSum, intelSum), assets: dualAssets }, /error: \S+ Casks\/ardia@nightly\.rb is at 0\.2\.51-nightly\.6, newer than 0\.2\.51-nightly\.5/],
  ["a cask laid out some other way", { cask: armNightly.replace("  depends_on macos: :sonoma\n", "").replace("  depends_on arch: :arm64\n", ""), assets: armAssets }, /error: \S+ Casks\/ardia@nightly\.rb isn't laid out as expected: depends_on arch lines \(got 0, expected 1\)/],
]) {
  test(`${title} stops the update without touching the tap`, (t) => {
    const { cask = armNightly, stubs = {}, ...rest } = options;
    const work = tapWith(t, { [nightlyPath]: cask });
    for (const [tool, text] of Object.entries(stubs)) writeFileSync(join(work, "bin", tool), text, { mode: 0o755 });
    const result = run(work, nextNightly, rest);
    assert.notEqual(result.status, 0, result.output);
    assert.match(result.stderr, error);
    assert.equal(caskOf(work, nightlyPath), cask);
    assert.equal(commitsOf(work), 1);
  });
}

test("options after the DMG url, on its line or the next ones, survive both directions", (t) => {
  const layouts = {
    "same line": (text) => text.replace(/(\/Ardia-#\{version\}(?:#\{arch\})?\.dmg")\n/, '$1, verified: "github.com/ardia-browser/ardia/"\n'),
    "next lines": (text) => text.replace(/(\/Ardia-#\{version\}(?:#\{arch\})?\.dmg")\n/, '$1,\n      verified: "github.com/ardia-browser/ardia/"\n'),
  };
  for (const [layout, withOptions] of Object.entries(layouts)) {
    const work = tapWith(t, { [nightlyPath]: withOptions(armNightly) });
    const dual = run(work, nextNightly, { assets: dualAssets });
    assert.equal(dual.status, 0, `${layout}: ${dual.output}`);
    assert.equal(caskOf(work, nightlyPath), withOptions(nextDual), layout);
    const back = run(work, "0.2.51-nightly.6", { assets: assetsFor("0.2.51-nightly.6", armSum) });
    assert.equal(back.status, 0, `${layout}: ${back.output}`);
    assert.equal(caskOf(work, nightlyPath), withOptions(armCask("nightly", "0.2.51-nightly.6", armSum)), layout);
  }
});

test("a stable release with an Intel DMG writes the two-architecture ardia cask and leaves the nightly one alone", (t) => {
  const work = tapWith(t, { [casks.stable.path]: armCask("stable", "0.2.50", "4".repeat(64)), [nightlyPath]: armNightly });
  const result = run(work, "0.2.51", { assets: assetsFor("0.2.51", newArmSum, newIntelSum) });
  assert.equal(result.status, 0, result.output);
  assert.equal(caskOf(work, casks.stable.path), dualCask("stable", "0.2.51", newArmSum, newIntelSum));
  assert.equal(caskOf(work, nightlyPath), armNightly);
});

test("an Intel DMG built locally but not yet published keeps the cask arm-only outside a dry run", (t) => {
  const work = tapWith(t, { [nightlyPath]: armNightly });
  const result = run(work, nextNightly, { assets: armAssets, dist: { [intelDmg]: "intel" } });
  assert.equal(result.status, 0, result.output);
  assert.match(result.stdout, /note: Ardia-0\.2\.51-nightly\.5-x86_64\.dmg isn't on v0\.2\.51-nightly\.5's release yet/);
  assert.equal(caskOf(work, nightlyPath), nextArm);
});

test("a dry run before publishing shows the two-architecture diff from the local DMGs and pushes nothing", (t) => {
  const work = tapWith(t, { [nightlyPath]: armNightly });
  const result = run(work, nextNightly, { args: ["--dry-run"], dist: { [armDmg]: "arm", [intelDmg]: "intel" } });
  assert.equal(result.status, 0, result.output);
  assert.match(result.stdout, /^\+ {2}arch intel: "-x86_64"$/m);
  assert.match(result.stdout, /^\+ {9}intel: "[0-9a-f]{64}"$/m);
  assert.match(result.stdout, /dry run: \S+ not pushed/);
  assert.equal(caskOf(work, nightlyPath), armNightly);
  assert.equal(commitsOf(work), 1);
});

test("an Intel publish of a version older than the cask's leaves the tap alone instead of failing", (t) => {
  const work = tapWith(t, { [nightlyPath]: nextDual });
  const result = run(work, nightly, { assets: assetsFor(nightly, armSum, intelSum), arch: "x86_64" });
  assert.equal(result.status, 0, result.output);
  assert.match(result.stdout, /note: \S+ Casks\/ardia@nightly\.rb is at 0\.2\.51-nightly\.5, newer than 0\.2\.51-nightly\.4: an Intel publish \(ARDIA_ARCH=x86_64\) leaves it alone/);
  assert.equal(caskOf(work, nightlyPath), nextDual);
  assert.equal(commitsOf(work), 1);
});

test("with RELEASE_DIST set, leftover DMGs in the checkout's dist/ are never compared", (t) => {
  const work = tapWith(t, { [nightlyPath]: armNightly });
  const checkout = join(work, "checkout");
  const scripts = join(checkout, "scripts/release");
  mkdirSync(scripts, { recursive: true });
  mkdirSync(join(checkout, "scripts/lib"), { recursive: true });
  copyFileSync(updateTap, join(scripts, "update-tap.sh"));
  chmodSync(join(scripts, "update-tap.sh"), 0o755);
  copyFileSync(join(root, "scripts/lib/releases.sh"), join(checkout, "scripts/lib/releases.sh"));
  git(work, "init", "-q", checkout);
  for (const [dir, name] of [[nextNightly, armDmg], [`${nextNightly}-x86_64`, intelDmg]]) {
    mkdirSync(join(checkout, "dist", dir), { recursive: true });
    writeFileSync(join(checkout, "dist", dir, name), "stale");
  }
  const leftovers = run(work, nextNightly, { assets: dualAssets, script: join(scripts, "update-tap.sh") });
  assert.equal(leftovers.status, 0, leftovers.output);
  assert.equal(caskOf(work, nightlyPath), nextDual);
});
