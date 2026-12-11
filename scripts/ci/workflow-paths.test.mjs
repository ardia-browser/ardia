import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, posix, relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { citations, DOC } from "./parity-tests.mjs";
import { LOCK, parseLock } from "./promises.mjs";

const REPO = fileURLToPath(new URL("../../", import.meta.url));
const workflow = (name) => readFileSync(join(REPO, ".github/workflows", name), "utf8").replace(/\r\n/g, "\n");

test("GPUI release smoke records failed extraction and returns its failure status", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "gpui-ux-setup-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const step = workflow("release.yml").match(/- name: GPUI UI, navigation and idle invariants\n +run: \|\n((?:          [^\n]*\n)+)/)?.[1];
  assert.ok(step, "the release workflow has a GPUI UX step");
  const setup = [
    'mktemp() { command mktemp -d "$RUNNER_TEMP/fixture.XXXXXX"; }',
    'ditto() { printf "%s\\n" "fixture extraction failed" >&2; return 42; }',
    'node() { printf "%s\\n" "unexpected harness invocation"; }',
  ].join("\n");
  const run = spawnSync("bash", ["-c", `${setup}\n${step}`], {
    encoding: "utf8", env: { ...process.env, RUNNER_TEMP: dir, VERSION: "test" },
  });
  assert.equal(run.error, undefined);
  assert.equal(run.status, 42, run.stdout + run.stderr);
  assert.equal(readFileSync(join(dir, "gpui-ux.log"), "utf8"), "fixture extraction failed\n");
  assert.deepEqual(readdirSync(dir), ["gpui-ux.log"]);
});

function listAfter(lines, start) {
  const indent = lines[start + 1].match(/^ */)[0];
  const items = [];
  for (let at = start + 1; at < lines.length && lines[at].startsWith(`${indent}- `); at++) {
    items.push(JSON.parse(lines[at].slice(indent.length + 2)));
  }
  return items;
}

function triggerPaths(text, event) {
  const lines = text.split("\n");
  const eventAt = lines.indexOf(`  ${event}:`);
  assert.ok(eventAt >= 0, `the workflow runs on ${event}`);
  const pathsAt = lines.findIndex((line, at) => at > eventAt && /^    paths:/.test(line));
  assert.ok(pathsAt > eventAt, `${event} has a paths filter`);
  return listAfter(lines, pathsAt);
}

function changeFilters(text) {
  const lines = text.split("\n");
  const blockAt = lines.findIndex((line) => /^ +filters: \|$/.test(line));
  assert.ok(blockAt >= 0, "the changes job has a paths-filter block");
  const nameIndent = lines[blockAt + 1].match(/^ */)[0];
  const filters = {};
  for (let at = blockAt + 1; at < lines.length && lines[at].startsWith(nameIndent); at++) {
    const name = lines[at].slice(nameIndent.length).match(/^([a-z_-]+):$/);
    if (name) filters[name[1]] = listAfter(lines, at);
  }
  return filters;
}

const covers = (outer, inner) => outer === inner || (outer.endsWith("/**") && inner.startsWith(outer.slice(0, -2)));

const globPattern = (glob) =>
  new RegExp(`^${glob.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*\*\//g, "\u0001").replace(/\*\*/g, "\0").replace(/\*/g, "[^/]*").replace(/\0/g, ".*").replace(/\u0001/g, "(?:.*/)?")}$`);

function matched(globs, path) {
  let included = false;
  for (const glob of globs) {
    if (glob.startsWith("!") ? globPattern(glob.slice(1)).test(path) : globPattern(glob).test(path)) included = !glob.startsWith("!");
  }
  return included;
}

function assertTriggersMatchFilters(triggers, filters, own) {
  const globs = Object.values(filters).flat();
  for (const glob of globs) {
    assert.ok(triggers.some((trigger) => covers(trigger, glob)), `a change to ${glob} starts the workflow`);
  }
  for (const trigger of triggers.filter((trigger) => trigger !== own)) {
    assert.ok(globs.some((glob) => covers(trigger, glob)), `${trigger} starts the workflow for a job that reads it`);
  }
  assert.equal(new Set(triggers).size, triggers.length, "no trigger path is listed twice");
}

function filesUnder(dir, pick) {
  if (!existsSync(join(REPO, dir))) return [];
  return readdirSync(join(REPO, dir), { withFileTypes: true }).flatMap((entry) => {
    const path = posix.join(dir, entry.name);
    if (entry.isDirectory()) return entry.name === "node_modules" || entry.name === "__pycache__" ? [] : filesUnder(path, pick);
    return pick(entry.name) ? [path] : [];
  });
}

const REPO_PATH = /['"`](?:\.\.\/)*((?:apps|packages|engine|docs|infra|\.claude)\/[A-Za-z0-9_.@/-]+)['"`]/g;

function repoPathsNamedIn(files, root = REPO) {
  const named = new Set();
  for (const file of files) {
    for (const [, path] of readFileSync(join(root, file), "utf8").matchAll(REPO_PATH)) {
      const clean = path.replace(/\/+$/, "");
      if (clean.split("/").includes("node_modules")) continue;
      if (existsSync(join(root, clean))) named.add(statSync(join(root, clean)).isDirectory() ? `${clean}/` : clean);
    }
  }
  return [...named].sort();
}

function assertRepoJobStartsOnNamedPaths(repo, files, root = REPO) {
  for (const path of repoPathsNamedIn(files, root)) {
    const probe = path.endsWith("/") ? `${path}any` : path;
    assert.ok(matched(repo, probe), `a change to ${path}, which a root test names, runs the repository job`);
  }
}

test("Checks starts on the paths its jobs read, the same on pull requests and on main", () => {
  const text = workflow("checks.yml");
  const filters = changeFilters(text);
  assert.deepEqual(Object.keys(filters).sort(), ["code", "phone", "pin", "repo"]);
  assertTriggersMatchFilters(triggerPaths(text, "pull_request"), filters, ".github/workflows/checks.yml");
  assert.match(text, /^  push:\n    branches: \[main\]\n    paths: \*inputs$/m);
});

test("every Checks job runs when its filter matches, when the filter can't tell and when the changes job fails", () => {
  const text = workflow("checks.yml");
  for (const name of ["code", "repo", "phone", "pin"]) {
    const fallback = `      ${name}: \${{ steps.filter.outcome != 'success' || steps.filter.outputs.${name} == 'true' }}`;
    assert.ok(text.includes(fallback), `${name} falls back to running`);
  }
  const jobs = text.split(/\n  (?=[a-z0-9-]+:\n)/).slice(1);
  const letThrough = "\\(needs\\.gate\\.result == 'skipped' \\|\\| \\(needs\\.gate\\.result == 'success' && needs\\.gate\\.outputs\\.run == 'true'\\)\\)";
  const changes = jobs.find((job) => job.startsWith("changes:\n"));
  assert.match(changes, new RegExp(`\\n    needs: gate\\n    if: \\$\\{\\{ !cancelled\\(\\) && ${letThrough} \\}\\}\\n`), "the changes job waits for the fork vouch gate");
  const downstream = jobs.filter((job) => /\n    needs: \[gate, changes\]\n/.test(job));
  assert.equal(downstream.length, 3, "three jobs wait on the vouch gate and the changes job");
  for (const job of downstream) {
    const name = job.match(/^[a-z0-9-]+/)[0];
    assert.match(
      job,
      new RegExp(`\\n    if: \\$\\{\\{ !cancelled\\(\\) && ${letThrough} && \\(needs\\.changes\\.result != 'success' \\|\\| needs\\.changes\\.outputs\\.(code|repo|phone) == 'true'\\) \\}\\}\\n`),
      `${name} runs when the changes job failed or timed out, but never past a vouch gate that held it back`,
    );
    assert.match(
      job,
      /\n    concurrency:\n      group: checks-(code|repo|phone)-\$\{\{ github\.ref \}\}\n      cancel-in-progress: true\n/,
      `${name} cancels only superseded runs of the same job on main`,
    );
  }
  assert.match(text, /\nconcurrency:\n  group: checks-\$\{\{ github\.event_name == 'pull_request' && github\.ref \|\| github\.run_id \}\}\n  cancel-in-progress: true\n/);
  assert.match(text, /- id: filter\n        if: github\.event_name != 'pull_request' \|\| github\.event\.pull_request\.changed_files < 3000\n        continue-on-error: true\n/);
});

test("Checks runs every phone test script: the typecheck and the node tests", () => {
  const scripts = JSON.parse(readFileSync(join(REPO, "apps/phone/package.json"), "utf8")).scripts;
  assert.match(scripts.test, /^node --no-warnings --test /, "the phone's test script is its node tests");
  const text = workflow("checks.yml");
  const job = (name) => text.split(/\n  (?=[a-z0-9-]+:\n)/).find((block) => block.startsWith(`${name}:\n`));
  assert.match(job("phone"), /\n        run: pnpm run typecheck\n/);
  assert.match(job("phone"), /\n        run: pnpm test\n/);
});

test("Linux engine fixtures start on every repository file its fixture suites read", () => {
  const suites = ["engine/ardiacore-linux/tests", "engine/patches/build/tests", "engine/chromium/src/chrome/browser/ardia/tests", "scripts/linux"];
  const files = suites.flatMap((dir) => filesUnder(dir, (name) => /\.(?:py|mjs|sh)$/.test(name)));
  const triggers = triggerPaths(workflow("linux-engine-fixtures.yml"), "pull_request");
  const named = repoPathsNamedIn(files);
  assert.ok(named.length > 20, "the suites still name the files they read");
  for (const path of named) {
    const probe = path.endsWith("/") ? `${path}any` : path;
    assert.ok(matched(triggers, probe), `a change to ${path} starts linux-engine-fixtures.yml`);
  }
  assert.match(workflow("linux-engine-fixtures.yml"), /^  push:\n    branches: \[main\]\n    paths: \*linux$/m);
});

test("linux.yml skips a change made only of macOS sources, and still starts on code every platform compiles", () => {
  const triggers = triggerPaths(workflow("linux.yml"), "pull_request");
  for (const path of ["crates/ardia-engine/src/macos/probe.mm", "crates/ardia-app/swift/translate/Probe.swift", "crates/ardia-app/src/probe_macos.rs", "crates/ardia-app/tests/macos_integration/probe.rs", "third_party/gpui/gpui_macos/src/probe.rs"]) {
    assert.ok(!matched(triggers, path), `${path} is macOS-only, so it doesn't start linux.yml`);
  }
  for (const path of ["crates/ardia-app/src/webkit/probe.rs", "crates/ardia-app/src/probe.rs", "third_party/gpui/gpui_linux/src/probe.rs", "scripts/ci/free-disk.sh"]) {
    assert.ok(matched(triggers, path), `${path} builds into the Linux app, so it starts linux.yml`);
  }
  assert.match(workflow("linux.yml"), /^  push:\n    branches: \[main\]\n    paths: \*linux$/m);
});

test("gpui.yml skips its Blacksmith macOS jobs on a draft unless it's labelled full-ci or land, and runs them once it's ready", () => {
  const text = workflow("gpui.yml");
  assert.match(text, /^  pull_request:\n    types: \[opened, synchronize, reopened, ready_for_review\]$/m);
  for (const name of ["GPUI macOS \\(native\\)", "GPUI macOS bundle"]) {
    assert.match(text, new RegExp(`name: ${name}\\n    needs: plan\\n    if: \\$\\{\\{ [^\\n]*needs\\.plan\\.outputs\\.macos == 'true' \\}\\}\\n    runs-on: blacksmith-6vcpu-macos-27\\n`));
  }
  assert.match(text, /case "\$labels" in \*'"full-ci"'\* \| \*'"land"'\*\) ;; \*\) macos=false ;; esac/);
  assert.match(text, /if \[ "\$NEED_MACOS" = true \]; then\n {12}\[ "\$MACOS_RESULT" = success \]/, "GPUI crates still requires macOS whenever the plan runs it");
});

test("gpui.yml runs a main push only on its pull request paths, every release tag in full, and cancels a superseded main run", () => {
  const text = workflow("gpui.yml");
  assert.match(text, /^  pull_request:\n    types: [^\n]*\n    paths: &gpui$/m);
  assert.match(text, /^  push:\n    branches: \[main\]\n    tags: \["v\*"\]\n    paths: \*gpui$/m, "GitHub doesn't apply path filters to tag pushes, so a release tag runs everything");
  assert.match(text, /^  group: gpui-\$\{\{ github\.ref_type == 'tag' && github\.run_id \|\| github\.ref \}\}\n  cancel-in-progress: true$/m);
  const triggers = triggerPaths(text, "pull_request");
  for (const path of ["crates/ardia-app/src/probe.rs", "third_party/gpui/gpui/src/probe.rs", "Cargo.lock", ".github/workflows/gpui.yml"]) assert.ok(matched(triggers, path), `${path} starts gpui.yml`);
  for (const path of ["version.env", "apps/site/src/content/release-notes/0.0.0-nightly.1.md", "apps/phone/src/lib/probe.ts"]) assert.ok(!matched(triggers, path), `${path} leaves gpui.yml alone, and release preflight carries the run over`);
  for (const script of ["scripts/build-gpui-macos.sh", "scripts/gpui-checks.sh"]) {
    const sourced = [...readFileSync(join(REPO, script), "utf8").matchAll(/^\. "\$repo\/(scripts\/lib\/[\w.-]+)"$/gm)].map(([, path]) => path);
    assert.ok(sourced.length, `${script} still sources shared helpers`);
    for (const path of sourced) assert.ok(matched(triggers, path), `${script} sources ${path}, so a change to it starts gpui.yml`);
  }
  assert.match(workflow("release.yml"), /awk '\/\^    paths: &gpui\$\//, "release preflight reads the same path list to carry a run over");
});

test("the repository job starts on every test test:root runs and every repository file those tests name", () => {
  const script = JSON.parse(readFileSync(join(REPO, "package.json"), "utf8")).scripts["test:root"];
  const tokens = script.trim().split(/\s+/);
  const globs = tokens.slice(tokens.indexOf("--test") + 1).filter((token) => !token.startsWith("-")).map((token) => token.replace(/^"|"$/g, ""));
  const repo = changeFilters(workflow("checks.yml")).repo;
  const runs = globs.flatMap((glob) => {
    const fixed = glob.split("/").findIndex((part) => part.includes("*"));
    const dir = fixed < 0 ? posix.dirname(glob) : glob.split("/").slice(0, fixed).join("/");
    return filesUnder(dir, () => true).filter((path) => globPattern(glob).test(path));
  });
  assert.ok(runs.length > 10, "test:root still finds its tests");
  for (const path of runs) assert.ok(matched(repo, path), `a change to ${path} runs the repository job`);
  assertRepoJobStartsOnNamedPaths(repo, runs);
});

test("the repository job isn't asked to start on a folder an install adds under a path a root test names", () => {
  const root = mkdtempSync(join(tmpdir(), "workflow-paths-"));
  try {
    mkdirSync(join(root, "apps/site/node_modules/real"), { recursive: true });
    writeFileSync(join(root, "apps/site/build.mjs"), "");
    writeFileSync(join(root, "named.test.mjs"), 'const files = ["apps/site/node_modules", "apps/site/node_modules/real", "apps/site/build.mjs"];\n');
    const repo = changeFilters(workflow("checks.yml")).repo;
    assertRepoJobStartsOnNamedPaths(repo, ["named.test.mjs"], root);
    assert.deepEqual(repoPathsNamedIn(["named.test.mjs"], root), ["apps/site/build.mjs"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the repository job starts on the parity doc, the promises lock and every test either one cites", () => {
  const repo = changeFilters(workflow("checks.yml")).repo;
  const locked = parseLock(readFileSync(join(REPO, LOCK), "utf8")).map((promise) => promise.file);
  const cited = citations(readFileSync(join(REPO, DOC), "utf8")).found.map((citation) => citation.file);
  assert.ok(locked.length > 0 && cited.length > 0, "the lock and the doc still name their tests");
  for (const path of [DOC, LOCK, ...locked, ...cited]) assert.ok(matched(repo, path), `a change to ${path} runs the repository job`);
});

test("the conventions check runs on every pull request and push to main, with no paths filter and no install", () => {
  const text = workflow("conventions.yml");
  assert.match(text, /^on:\n  pull_request:\n  push:\n    branches: \[main\]\n\n/m, "no paths filter, so a file in a new folder is checked too");
  assert.match(text, /\n        run: node apps\/browser\/src\/conventions\.test\.mjs\n/);
  assert.doesNotMatch(text, /pnpm install|npm ci|paths:/);
});

test("the weekly expiry run lists skips past their date in its summary, without an install", () => {
  const text = workflow("expiring-skips.yml");
  assert.match(text, /^  schedule:\n    - cron: "[^"]+"\n  workflow_dispatch:\n/m);
  assert.match(text, /\n        run: node apps\/browser\/src\/conventions\.test\.mjs --expired --summary "\$GITHUB_STEP_SUMMARY"\n/);
  assert.doesNotMatch(text, /pnpm install|npm ci/);
});

test("Deploy starts on main only for the paths one of its services deploys from", () => {
  const text = workflow("deploy.yml");
  assertTriggersMatchFilters(triggerPaths(text, "push"), changeFilters(text), ".github/workflows/deploy.yml");
});

test("the path globs these tests use read like GitHub's", () => {
  assert.ok(matched(["packages/*/src/**", "!packages/phone/**"], "packages/core/src/a.ts"));
  assert.ok(!matched(["packages/*/src/**", "!packages/phone/**"], "packages/phone/src/a.ts"));
  assert.ok(!matched(["packages/*/package.json"], "packages/core/src/package.json"));
  assert.ok(matched(["**/*.test.*"], "example.test.mjs"));
  assert.ok(matched(["**/*.test.*"], "apps/browser/src/a/b.test.mjs"));
  assert.ok(!matched(["**/*.test.*"], "apps/browser/src/a/b.mjs"));
  const repo = changeFilters(workflow("checks.yml")).repo;
  for (const path of ["apps/phone/android/app/src/test/java/com/ardia/browser/android/ShareSheetTest.kt", "apps/phone/test/release/a.test.sh", "engine/x/tests/test_a.py", "packages/sync/tests/ATests.swift"]) assert.ok(matched(repo, path), `a change to ${path} runs the repository job`);
  assert.equal(relative(REPO, dirname(fileURLToPath(import.meta.url))), "scripts/ci");
});

test("Rust workflow scopes update helper files deeply and honors the fork vouch gate", () => {
  const text = workflow("rust.yml");
  const filters = changeFilters(text);
  assert.ok(matched(filters.update_helper, "packages/core-rs/crates/ardia-update-verify/src/main.rs"));
  assert.ok(matched(filters.update_helper, "packages/core-rs/crates/ardia-update-core/src/lib.rs"));
  for (const job of ["core-linux", "core-macos", "core-windows", "linux-update-helper"]) {
    const section = text.match(new RegExp(`^  ${job}:\\n(?:    .*\\n)+`, "m"))?.[0];
    assert.ok(section, `${job} exists in rust.yml`);
    assert.match(section, /needs\.changes\.result == 'success'/, `${job} stays gated when changes is skipped by the vouch gate`);
  }
});
