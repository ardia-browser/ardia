import "../lib/scratch-git.mjs";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { globToRegExp, readRootTestGlobs } from "./select-root-tests.mjs";
import { workflows } from "./workflows.mjs";

const root = fileURLToPath(new URL("../..", import.meta.url));
const { gate, checks, "root-tests": rootTests } = workflows.ci.jobs;
const VOUCHED = "steps.vouch.outputs.run == 'true'";
const isCheckout = ({ uses }) => uses?.startsWith("actions/checkout@");
const fetchesHistory = ({ run }) => run?.startsWith("scripts/ci/fetch-history.sh");
const DEEP = { gate: [gate, gate.steps.findLastIndex(isCheckout)], checks: [checks, 0], "root-tests": [rootTests, 0] };

test("no CI job fetches every branch, and the jobs that read history fetch main right after checking out one ref", () => {
  for (const [id, { steps = [] }] of Object.entries(workflows.ci.jobs)) {
    for (const step of steps.filter(isCheckout)) assert.notEqual(Number(step.with?.["fetch-depth"] ?? 1), 0, `${id} fetches every branch and tag`);
  }
  for (const [id, [{ steps }, at]] of Object.entries(DEEP)) {
    const { with: options, if: condition } = steps[at];
    assert.deepEqual([options["fetch-depth"], options["fetch-tags"], options.ref, options["persist-credentials"]], [id === "gate" ? 2 : 2147483647, false, undefined, false], id);
    assert.ok(fetchesHistory(steps[at + 1]), `${id} has no history for the steps after its checkout`);
    assert.equal(steps[at + 1].if, condition, id);
    assert.equal(steps.filter(fetchesHistory).length, 1, id);
    assert.equal(steps[at + 1].run.includes("--tags"), id !== "gate", `${id}: engine pins and the plugin history are checked against tags`);
  }
});

test("the gate asks the default branch's vouch.cjs before it checks out or runs anything of the pull request", () => {
  const [trusted, vouch, ...rest] = gate.steps;
  assert.deepEqual(trusted.with, {
    ref: "${{ github.event.repository.default_branch }}", "persist-credentials": false, filter: "blob:none", "sparse-checkout": ".github",
  });
  assert.equal(vouch.id, "vouch");
  assert.ok(rest.length >= 6);
  for (const step of rest) assert.ok(step.if === VOUCHED || step.if.startsWith(`${VOUCHED} && `), step.name ?? step.uses);
});

test("the gate's sparse checkout holds every file its scripts read", () => {
  const options = gate.steps[DEEP.gate[1]].with;
  assert.equal(options["sparse-checkout-cone-mode"], false);
  const list = (args, input) => execFileSync("git", args, { cwd: root, input, encoding: "utf8", maxBuffer: 1 << 26 }).split("\0").filter(Boolean);
  const box = mkdtempSync(join(tmpdir(), "gate-rules-"));
  try {
    writeFileSync(join(box, "rules"), options["sparse-checkout"]);
    const tracked = list(["ls-files", "-z"]);
    const kept = new Set(list(["sparse-checkout", "check-rules", "-z", "--no-cone", "--rules-file", join(box, "rules")], `${tracked.join("\0")}\0`));
    const globs = readRootTestGlobs(join(root, "package.json")).map(globToRegExp);
    const read = tracked.filter((file) => globs.some((glob) => glob.test(file))
      || /^(?:scripts|tools\/checks|\.github|spec\/desktop-stubs)\//.test(file)
      || ["package.json", "spec/feature-matrix.json", "engine/desktop-unsupported-ops.json"].includes(file));
    assert.ok(read.length > 1000 && read.includes("tools/checks/lint-pipefail-readers.mjs"));
    assert.deepEqual(read.filter((file) => !kept.has(file)), []);
    assert.ok(kept.size < tracked.length / 4, "the gate reads only a part of the repository");
  } finally {
    rmSync(box, { recursive: true, force: true });
  }
});

function scratch(t) {
  const box = mkdtempSync(join(tmpdir(), "fetch-history-"));
  t.after(() => rmSync(box, { recursive: true, force: true }));
  const origin = join(box, "origin");
  mkdirSync(origin);
  const env = { ...process.env, FETCH_HISTORY_PAUSE: "0" };
  for (const name of Object.keys(env)) if (name.startsWith("GITHUB_")) delete env[name];
  const git = (cwd, ...args) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false", ...args], { cwd, env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  const commit = (path, text = path) => {
    mkdirSync(dirname(join(origin, path)), { recursive: true });
    writeFileSync(join(origin, path), text);
    git(origin, "add", "-A");
    git(origin, "commit", "-qm", path);
    return git(origin, "rev-parse", "HEAD");
  };
  git(origin, "init", "-q", "-b", "main");
  git(origin, "config", "uploadpack.allowFilter", "true");
  git(origin, "config", "uploadpack.allowAnySHA1InWant", "true");
  const main = Array.from({ length: 4 }, (_, n) => commit(`crates/main/${n}`));
  for (const name of ["agent-check/one", "agent-check/two", "media/three"]) {
    git(origin, "switch", "-qc", name, main[0]);
    commit(`other/${name}`);
  }
  git(origin, "tag", "engine-off-main");
  git(origin, "switch", "-q", "main");

  const merge = (head, into = "main") => {
    git(origin, "checkout", "-q", "--detach", into);
    git(origin, "merge", "-q", "--no-ff", "--no-edit", head);
    const sha = git(origin, "rev-parse", "HEAD");
    git(origin, "update-ref", "refs/pull/7/merge", sha);
    git(origin, "switch", "-q", "main");
    return sha;
  };
  const narrow = (id, sha, { base = "", event = {}, expected = 0 } = {}) => {
    const [{ steps }, at] = DEEP[id];
    const clone = mkdtempSync(join(box, "clone-"));
    const { filter, "fetch-depth": depth } = steps[at].with;
    git(clone, "init", "-q");
    git(clone, "remote", "add", "origin", pathToFileURL(origin).href);
    git(clone, "fetch", "-q", "--no-tags", `--depth=${depth}`, ...(filter ? [`--filter=${filter}`] : []), "origin", `+${sha}:refs/remotes/pull/7/merge`);
    git(clone, "checkout", "-q", "--detach", sha);
    const { status, stdout, stderr } = spawnSync("bash", ["-ec", steps[at + 1].run.replace("scripts/ci/fetch-history.sh", '"$FETCH_HISTORY"')], {
      cwd: clone, encoding: "utf8",
      env: { ...env, FETCH_HISTORY: join(root, "scripts/ci/fetch-history.sh"), GITHUB_BASE_REF: base, PR_BASE: event.pull_request?.base.sha ?? "", PR_HEAD: event.pull_request?.head.sha ?? "" },
    });
    assert.equal(status, expected, stderr);
    return { clone, stdout, refs: git(clone, "for-each-ref", "--format=%(refname)").split("\n").sort() };
  };
  const full = () => {
    const clone = mkdtempSync(join(box, "full-"));
    git(clone, "init", "-q");
    git(clone, "remote", "add", "origin", pathToFileURL(origin).href);
    git(clone, "fetch", "-q", "origin", "+refs/heads/*:refs/remotes/origin/*", "+refs/tags/*:refs/tags/*", "+refs/pull/*:refs/remotes/pull/*");
    return clone;
  };
  return { box, origin, env, git, commit, main, merge, narrow, full };
}

const planner = `import { changedFiles } from ${JSON.stringify(new URL("./plan.mjs", import.meta.url).href)};
console.log(JSON.stringify(changedFiles(JSON.parse(process.argv[1]))));`;
const planned = (env, cwd, event) => JSON.parse(execFileSync(process.execPath, ["--input-type=module", "-e", planner, JSON.stringify(event)], { cwd, env: { ...env, GIT_NO_LAZY_FETCH: "1" }, encoding: "utf8" }));
const pull = (base, head) => ({ pull_request: { base: { sha: base }, head: { sha: head }, labels: [] } });

test("a pull request of one commit plans the same files as a full fetch, without any other branch", (t) => {
  const { env, git, commit, main, merge, narrow, full, origin } = scratch(t);
  git(origin, "switch", "-qc", "topic");
  const head = commit("apps/site/a");
  const sha = merge(head);
  const event = pull(main[3], head);
  const { clone, refs } = narrow("gate", sha, { event });
  assert.deepEqual(refs, ["refs/remotes/origin/main", "refs/remotes/pull/7/merge"]);
  assert.deepEqual(planned(env, clone, event), ["apps/site/a"]);
  assert.deepEqual(planned(env, full(), event), ["apps/site/a"]);
});

test("a fork's pull request of several commits behind main is compared from where it left main", (t) => {
  const { env, git, commit, main, merge, narrow, full, origin } = scratch(t);
  git(origin, "switch", "-qc", "fork", main[1]);
  commit("apps/site/a");
  commit("shared", "same on both");
  const head = commit("apps/site/b");
  git(origin, "switch", "-q", "main");
  const later = Array.from({ length: 6 }, (_, n) => commit(`crates/later/${n}`));
  commit("shared", "same on both");
  const sha = merge(head);
  git(origin, "update-ref", "refs/pull/7/head", head);
  git(origin, "branch", "-qD", "fork");
  for (const base of [main[3], later[2], git(origin, "rev-parse", "main")]) {
    const event = pull(base, head);
    for (const id of Object.keys(DEEP)) {
      const { clone } = narrow(id, sha, { event });
      assert.equal(git(clone, "merge-base", base, head), main[1], id);
      assert.equal(git(clone, "rev-parse", "HEAD^2"), head);
      assert.deepEqual(planned(env, clone, event), ["apps/site/a", "apps/site/b", "shared"], `${id}: the merge commit alone would leave shared out`);
      assert.equal(git(clone, "diff", "--name-only", "HEAD^1", "HEAD"), "apps/site/a\napps/site/b");
    }
    assert.deepEqual(planned(env, full(), event), ["apps/site/a", "apps/site/b", "shared"]);
  }
});

test("a pull request whose event names commits its merge commit doesn't hold still gets them", (t) => {
  const { env, git, commit, main, merge, narrow, origin } = scratch(t);
  git(origin, "switch", "-qc", "topic");
  const merged = commit("apps/site/a");
  const sha = merge(merged);
  git(origin, "switch", "-q", "topic");
  const head = commit("apps/site/b");
  git(origin, "switch", "-q", "main");
  const base = commit("crates/newer");
  const event = pull(base, head);
  const { clone } = narrow("gate", sha, { event });
  assert.deepEqual(planned(env, clone, event), ["apps/site/a", "apps/site/b"]);
  assert.equal(git(clone, "merge-base", base, head), main[3]);
  const gone = narrow("gate", sha, { event: pull("f".repeat(40), head) });
  assert.match(gone.stdout, /::warning::origin does not serve f{40}/);
});

test("a stacked pull request gets its own base branch, and one whose base is gone still gets main", (t) => {
  const { env, git, commit, merge, narrow, origin } = scratch(t);
  git(origin, "switch", "-qc", "stack/one");
  const base = commit("apps/docs/one");
  git(origin, "switch", "-qc", "stack/two");
  const head = commit("apps/site/two");
  const sha = merge(head, base);
  const event = pull(base, head);
  const { clone, refs } = narrow("checks", sha, { base: "stack/one", event });
  assert.deepEqual(refs, ["refs/remotes/origin/main", "refs/remotes/origin/stack/one", "refs/remotes/pull/7/merge", "refs/tags/engine-off-main"]);
  assert.deepEqual(planned(env, clone, event), ["apps/site/two"]);
  git(origin, "branch", "-qD", "stack/one");
  const gone = narrow("gate", sha, { base: "stack/one", event });
  assert.match(gone.stdout, /::notice::The base branch stack\/one is gone/);
  assert.deepEqual(planned(env, gone.clone, event), ["apps/site/two"]);
});

test("checks and root tests get a complete history, main and every tag, with the files of every commit", (t) => {
  const { env, git, commit, main, merge, narrow, origin } = scratch(t);
  git(origin, "switch", "-qc", "topic");
  const sha = merge(commit("apps/site/a"));
  for (const id of ["checks", "root-tests"]) {
    const { clone, refs } = narrow(id, sha);
    assert.deepEqual(refs, ["refs/remotes/origin/main", "refs/remotes/pull/7/merge", "refs/tags/engine-off-main"], id);
    assert.equal(git(clone, "rev-parse", "--is-shallow-repository"), "false");
    assert.notEqual(spawnSync("git", ["config", "remote.origin.promisor"], { cwd: clone, env }).status, 0, "tests read many old files, which a partial clone fetches one by one");
    const local = (...args) => spawnSync("git", args, { cwd: clone, env: { ...env, GIT_NO_LAZY_FETCH: "1" }, encoding: "utf8" }).status;
    assert.equal(local("merge-base", "--is-ancestor", main[0], "HEAD"), 0);
    assert.equal(local("rev-parse", "--verify", "refs/tags/engine-off-main^{commit}"), 0);
    for (const file of ["HEAD:apps/site/a", "HEAD^1:crates/main/3", `${main[0]}:crates/main/0`, "engine-off-main:other/media/three"]) assert.equal(local("show", file), 0, `${id} ${file}`);
  }
});

test("a push to main is planned from its last green commit however far back, and in full without one", (t) => {
  const { box, env, git, commit, narrow, origin } = scratch(t);
  const commits = Array.from({ length: 31 }, (_, n) => commit(n === 0 ? "apps/ios/old" : n === 27 ? "apps/docs/mid" : `apps/site/${n}`));
  const side = git(origin, "rev-parse", "agent-check/one");
  const head = commits.at(-1);
  const { clone, refs } = narrow("gate", head);
  assert.equal(git(clone, "config", "remote.origin.partialclonefilter"), "blob:none");
  assert.deepEqual(refs, ["refs/remotes/origin/main", "refs/remotes/pull/7/merge"]);
  const [event, output, bin] = ["event", "output", "bin"].map((name) => join(box, name));
  mkdirSync(bin);
  writeFileSync(event, JSON.stringify({ after: head }));
  writeFileSync(join(bin, "gh"), '#!/bin/sh\necho "$GREEN"\n', { mode: 0o755 });
  const run = (green) => {
    writeFileSync(output, "");
    execFileSync(process.execPath, [join(root, "scripts/ci/plan.mjs")], {
      cwd: clone, stdio: "pipe",
      env: { ...env, PATH: `${bin}:${env.PATH}`, GREEN: green, GIT_NO_LAZY_FETCH: "1", GITHUB_EVENT_NAME: "push", GITHUB_EVENT_PATH: event, GITHUB_OUTPUT: output, GITHUB_SHA: head, GITHUB_REPOSITORY: "test/repo" },
    });
    return Object.fromEntries(execFileSync("cat", [output], { encoding: "utf8" }).trim().split("\n").map((line) => line.split("=")));
  };
  for (const [behind, ios] of [[1, "false"], [5, "false"], [30, "false"], [31, "true"]]) {
    const green = git(origin, "rev-parse", `main~${behind}`);
    const result = run(green);
    assert.deepEqual([result.base_sha, result.web, result.ios, result.rust], [green, "true", ios, "false"], `${behind} behind`);
  }
  for (const green of ["", "f".repeat(40), side]) {
    const result = run(green);
    assert.deepEqual([result.base_sha, result.ios, result.rust, result.windows], ["", "true", "true", "true"], green || "no green run");
  }
});

test("a fetch that fails is tried again, and one that keeps failing fails the step", (t) => {
  const { box, env, git, main, narrow, origin } = scratch(t);
  const { clone } = narrow("gate", main[3]);
  const bin = join(box, "flaky");
  mkdirSync(bin);
  const real = execFileSync("sh", ["-c", "command -v git"], { encoding: "utf8" }).trim();
  writeFileSync(join(bin, "git"), `#!/bin/sh\nif [ "$1" = fetch ]; then echo x >>"$TRIES"; [ "$(wc -l <"$TRIES")" -gt "$FAILS" ] || exit 128; fi\nexec "${real}" "$@"\n`, { mode: 0o755 });
  const attempt = (fails) => {
    const tries = join(box, `tries-${fails}`);
    const { status } = spawnSync(join(root, "scripts/ci/fetch-history.sh"), { cwd: clone, env: { ...env, PATH: `${bin}:${env.PATH}`, TRIES: tries, FAILS: String(fails) } });
    return [status === 0, execFileSync("cat", [tries], { encoding: "utf8" }).trim().split("\n").length];
  };
  assert.deepEqual(attempt(2), [true, 3]);
  assert.deepEqual(attempt(9), [false, 3]);
  assert.equal(git(origin, "rev-parse", "main"), main[3]);
});
