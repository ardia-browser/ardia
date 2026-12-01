import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const land = join(here, "land");
const appTokenScript = join(here, "gh-app-token");
const scratch = mkdtempSync(join(tmpdir(), "land-test-"));
test.after(() => rmSync(scratch, { recursive: true, force: true }));

const NOW = Date.parse("2026-11-30T20:00:00Z") / 1000;
let counter = 0;

function entry(overrides = {}) {
  return { number: 7, title: "Fix it", head: "a".repeat(40), base: "main", gate: "success", gateReasons: [], threads: 0, mergeable: "MERGEABLE", autoMerge: true, stalled: [], ...overrides };
}

function setup({ prs = [entry()], generatedAt = "2026-11-30T19:58:00Z", gh = 'echo "{}"' } = {}) {
  counter += 1;
  const dir = join(scratch, String(counter));
  spawnSync("mkdir", ["-p", join(dir, "bin")]);
  const board = join(dir, "board.json");
  writeFileSync(board, JSON.stringify({ version: 1, generatedAt, defaultBranch: "main", prs }));
  const fake = join(dir, "bin", "gh");
  writeFileSync(fake, `#!/bin/bash\necho "$@" >> "${join(dir, "gh.log")}"\n${gh}\n`);
  chmodSync(fake, 0o755);
  return { dir, board, env: { ...process.env, PATH: `${join(dir, "bin")}:${process.env.PATH}`, LAND_BOARD_FILE: board, LAND_NOW: String(NOW), LAND_FETCH_EVERY: "0.05" } };
}

function run(args, env) {
  const result = spawnSync(land, args, { env, encoding: "utf8", timeout: 20000 });
  return { status: result.status, out: result.stdout + result.stderr };
}

test("land turns on squash auto-merge with one call and prints the board's view", () => {
  const { dir, env } = setup();
  const result = run(["7"], env);
  assert.equal(result.status, 0, result.out);
  assert.match(spawnSync("cat", [join(dir, "gh.log")], { encoding: "utf8" }).stdout, /^pr merge 7 -R ardia-browser\/ardia --auto --squash$/m);
  assert.match(result.out, /gate success {2}auto-merge on/);
});

test("a repository without auto-merge says so instead of failing", () => {
  const { env } = setup({ gh: 'echo "GraphQL: Auto merge is not allowed for this repository (enablePullRequestAutoMerge)" >&2; exit 1' });
  const result = run(["7"], env);
  assert.match(result.out, /doesn't allow auto-merge yet/);
});

test("status reads only the board and names what needs the agent", () => {
  const { dir, env } = setup({ prs: [entry({ gate: "failure", gateReasons: ["Failed: GPUI / GPUI crates"], threads: 2, mergeable: "CONFLICTING" })] });
  const result = run(["--status", "7"], env);
  assert.equal(result.status, 3);
  assert.match(result.out, /gate: Failed: GPUI \/ GPUI crates/);
  assert.match(result.out, /needs you: conflicts with main/);
  assert.match(result.out, /needs you: 2 unresolved review thread/);
  assert.equal(spawnSync("test", ["-e", join(dir, "gh.log")]).status, 1, "status never calls gh");
});

test("a stale board is refused rather than trusted", () => {
  const { env } = setup({ generatedAt: "2026-11-30T19:00:00Z" });
  const result = run(["--status", "7"], env);
  assert.equal(result.status, 2);
  assert.match(result.out, /60 min old/);
});

test("watch returns at once when the PR needs the agent", () => {
  const { env } = setup({ prs: [entry({ base: "stack/a" })] });
  const result = run(["--watch", "7", "--deadline", "5"], env);
  assert.equal(result.status, 3);
  assert.match(result.out, /based on stack\/a, not main/);
});

test("watch ends when the PR leaves the board merged, asking GitHub once", () => {
  const { dir, env } = setup({ prs: [], gh: 'echo \'{"state":"MERGED","mergeCommit":{"oid":"bbbbbbbbbbbb"}}\'' });
  const result = run(["--watch", "7", "--deadline", "5"], env);
  assert.equal(result.status, 0, result.out);
  assert.match(result.out, /#7 landed \(bbbbbbbbb\)/);
  assert.equal(spawnSync("wc", ["-l", join(dir, "gh.log")], { encoding: "utf8" }).stdout.trim().split(/\s+/)[0], "1");
});

test("watch reports a PR closed without landing", () => {
  const { env } = setup({ prs: [], gh: 'echo \'{"state":"CLOSED","mergeCommit":null}\'' });
  assert.equal(run(["--watch", "7", "--deadline", "5"], env).status, 4);
});

test("watch waits for the head it was given and stops at its deadline", () => {
  const { env } = setup({ prs: [entry({ gate: "pending", gateReasons: ["Running: Mac / build"] })] });
  const started = Date.now();
  const result = run(["--watch", "7", "--head", "cccc", "--deadline", "0.3"], env);
  assert.equal(result.status, 124);
  assert.match(result.out, /waiting for cccc/);
  assert.ok(Date.now() - started < 5000);
});

test("a pending gate alone doesn't need the agent", () => {
  const { env } = setup({ prs: [entry({ gate: "pending", gateReasons: ["Running: Mac / build"], stalled: ["Still waiting: Running: Mac / build"] })] });
  assert.equal(run(["--status", "7"], env).status, 0);
});

test("the board view lists what's stuck and what's green without auto-merge", () => {
  const { env } = setup({ prs: [entry({ number: 1 }), entry({ number: 2, autoMerge: false }), entry({ number: 3, threads: 1 })] });
  const result = run(["--board", "--json"], env);
  assert.equal(result.status, 0);
  assert.deepEqual(JSON.parse(result.out).map((item) => item.number), [2, 3]);
});

test("help prints the header", () => {
  const result = run(["--help"], process.env);
  assert.equal(result.status, 0);
  assert.match(result.out, /Land a pull request/);
});

test("gh-app-token exits 2 with a pointer when the App isn't set up", () => {
  const result = spawnSync(appTokenScript, [], { env: { ...process.env, LAND_APP_ID_FILE: join(scratch, "none"), LAND_TOKEN_CACHE: join(scratch, "tc") }, encoding: "utf8" });
  assert.equal(result.status, 2);
  assert.match(result.stderr, /#5613/);
});

test("gh-app-token serves a cached token until close to its expiry", () => {
  const cache = join(scratch, "cached");
  spawnSync("mkdir", ["-p", cache]);
  writeFileSync(join(cache, "token"), `${Math.floor(Date.now() / 1000) + 3000}\nghs_cached\n`);
  const result = spawnSync(appTokenScript, [], { env: { ...process.env, LAND_APP_ID_FILE: join(scratch, "none"), LAND_TOKEN_CACHE: cache }, encoding: "utf8" });
  assert.equal(result.stdout, "ghs_cached\n");
  writeFileSync(join(cache, "token"), `${Math.floor(Date.now() / 1000) + 60}\nghs_old\n`);
  assert.equal(spawnSync(appTokenScript, [], { env: { ...process.env, LAND_APP_ID_FILE: join(scratch, "none"), LAND_TOKEN_CACHE: cache } }).status, 2);
});

test("the board comes from a git fetch into one shared cache, refetched only after a minute", () => {
  const dir = join(scratch, "remote");
  const git = (cwd, ...args) => spawnSync("git", args, { cwd, encoding: "utf8" });
  spawnSync("mkdir", ["-p", join(dir, "seed")]);
  git(dir, "init", "-q", "--bare", "origin.git");
  const seed = join(dir, "seed");
  git(seed, "init", "-q", "-b", "pr-board");
  const write = (generatedAt) => {
    writeFileSync(join(seed, "board.json"), JSON.stringify({ version: 1, generatedAt, defaultBranch: "main", prs: [entry({ title: generatedAt })] }));
    git(seed, "add", ".");
    git(seed, "-c", "user.email=t@example.com", "-c", "user.name=t", "commit", "-q", "-m", "board");
    git(seed, "push", "-q", "-f", join(dir, "origin.git"), "pr-board");
  };
  write("2026-11-30T19:58:00Z");
  const env = { ...process.env, LAND_BOARD_REMOTE: join(dir, "origin.git"), LAND_BOARD_CACHE: join(dir, "cache"), LAND_NOW: String(NOW), LAND_FETCH_EVERY: "60" };
  delete env.LAND_BOARD_FILE;
  assert.match(run(["--status", "7"], env).out, /#7 2026-11-30T19:58:00Z/);
  write("2026-11-30T19:59:00Z");
  assert.match(run(["--status", "7"], env).out, /19:58:00Z/, "a second read within a minute reuses the cache");
  assert.match(run(["--status", "7"], { ...env, LAND_FETCH_EVERY: "0" }).out, /19:59:00Z/);
  assert.equal(run(["--status", "7"], { ...env, LAND_BOARD_REMOTE: join(dir, "missing.git"), LAND_BOARD_CACHE: join(dir, "cache2") }).status, 2);
});
