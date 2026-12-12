import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const scripts = join(dirname(fileURLToPath(import.meta.url)), "../../.claude/skills/release/scripts");
const helper = join(scripts, "create-release.sh");
const publish = join(scripts, "publish.sh");
const repo = "ardia-browser/ardia";
const tag = "v0.2.50-nightly.1";
const assets = ["/dist/Ardia-0.2.50-nightly.1.dmg", "/dist/appcast.xml"];
const flags = ["--prerelease", "--latest=false", "--verify-tag"];

const fakeGh = [
  "#!/usr/bin/env bash",
  "printf '%s\\n' \"$*\" >> \"$GH_LOG\"",
  "if [ \"$1 $2\" = \"release view\" ]; then",
  "  case \"$GH_STATE\" in",
  "    present|draft) printf '%s\\n' \"$GH_RELEASE_JSON\"; exit 0 ;;",
  "    missing) echo \"release not found\" >&2; exit 1 ;;",
  "    *) echo \"HTTP 502\" >&2; exit 1 ;;",
  "  esac",
  "fi",
  "exit 0",
].join("\n");

function runHelper(state, existingAssets = []) {
  const work = mkdtempSync(join(tmpdir(), "create-release-test-"));
  const bin = join(work, "bin");
  mkdirSync(bin);
  writeFileSync(join(bin, "gh"), fakeGh);
  chmodSync(join(bin, "gh"), 0o755);
  const log = join(work, "gh.log");
  const result = spawnSync("bash", [helper, repo, tag, ...assets, "--", ...flags], {
    encoding: "utf8",
    env: {
      ...process.env,
      PATH: `${bin}:${process.env.PATH}`,
      GH_LOG: log,
      GH_STATE: state,
      GH_RELEASE_JSON: JSON.stringify({
        isDraft: state === "draft",
        assets: existingAssets.map((name) => ({ name })),
      }),
    },
  });
  const calls = existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : [];
  return { result, calls, creates: calls.filter((call) => call.startsWith("release create")) };
}

test("a release that doesn't exist yet is created once, with its assets and flags", () => {
  const { result, creates } = runHelper("missing");
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(creates, [`release create ${tag} -R ${repo} ${flags.join(" ")} ${assets.join(" ")}`]);
});

test("a rerun finds the release an earlier run created and doesn't create it again", () => {
  const { result, creates } = runHelper("present", ["Ardia-0.2.50-nightly.1.dmg", "appcast.xml"]);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /PASS {2}v0\.2\.50-nightly\.1 exists with its 2 assets/);
  assert.deepEqual(creates, []);
});

test("a draft release stops the rerun before appcast can be uploaded", () => {
  const { result, creates } = runHelper("draft", ["Ardia-0.2.50-nightly.1.dmg", "appcast.xml"]);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /exists as a draft release; publish or delete it on GitHub before rerunning/);
  assert.deepEqual(creates, []);
});

test("a rerun stops when the existing release is missing one of its assets, without creating anything", () => {
  const { result, creates } = runHelper("present", ["Ardia-0.2.50-nightly.1.dmg"]);
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /exists but has no appcast\.xml/);
  assert.deepEqual(creates, []);
});

test("a failed lookup of the release stops before anything is created", () => {
  const { result, creates } = runHelper("error");
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /couldn't read v0\.2\.50-nightly\.1 from ardia-browser\/ardia: HTTP 502/);
  assert.deepEqual(creates, []);
});

test("publish.sh creates the release through create-release.sh, so a rerun never repeats the create call", () => {
  const text = readFileSync(publish, "utf8");
  assert.match(text, /run "\$here\/create-release\.sh" "\$REPO" "v\$version" "\$\{assets\[@\]\}" -- /);
  assert.doesNotMatch(text, /gh release create "v\$version"/);
});
