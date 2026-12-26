import { execFileSync } from "node:child_process";
import { appendFileSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const WORKFLOW = "GPUI";
const VERDICT = "GPUI crates";
const DRAFT_RUN = " (draft)";
const ACTIONS_APP_ID = 15368;
export const MAX_AGE_MS = 24 * 60 * 60 * 1000;

const LINT_READS = ["full", "main_lint_crates_csv"];
export const JOBS = {
  planner_tests: { checks: ["GPUI planner tests"], reads: ["planner_tests_full", "run_planner_tests"] },
  lint: { checks: ["GPUI lint (Linux)"], reads: [...LINT_READS, "crates_csv", "run_lint", "run_linux_clippy", "warm_linux_lint_crates_csv"] },
  linux: {
    checks: ["GPUI Linux (x64) build", "GPUI Linux shards"],
    reads: ["full", "linux_crates_csv", "linux_shards", "linux_unify_crates_csv", "linux_visual", "run_linux_os", "run_linux_portable"],
  },
  macos: {
    checks: ["GPUI macOS (native)"],
    reads: ["full", "macos_all_tests", "macos_attached", "macos_crates_csv", "macos_unify_crates_csv", "macos_visual", "run_linux_portable", "run_macos"],
  },
  macos_lint: { checks: ["GPUI lint (macOS)"], reads: ["full", "macos_lint_crates_csv", "main_macos_lint_crates_csv", "run_macos_lint", "warm_macos_lint_crates_csv"] },
  bundle: { checks: ["GPUI macOS bundle"], reads: ["run_macos_bundle"] },
  windows_lint: { checks: ["GPUI lint (Windows)"], reads: [...LINT_READS, "run_windows_lint", "warm_windows_lint_crates_csv", "windows_lint_crates_csv"] },
  windows: {
    checks: ["GPUI Windows (x64)"],
    reads: ["full", "run_windows_tests", "windows_portable_crates_csv", "windows_refresh", "windows_test_crates_csv", "windows_tests", "windows_unify_crates_csv"],
  },
};

export const QUERY = `query($owner: String!, $name: String!, $number: Int!, $sha: GitObjectID!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      headRefOid baseRefName
      timelineItems(last: 1, itemTypes: [BASE_REF_CHANGED_EVENT, AUTOMATIC_BASE_CHANGE_SUCCEEDED_EVENT]) {
        nodes { ... on BaseRefChangedEvent { createdAt } ... on AutomaticBaseChangeSucceededEvent { createdAt } }
      }
    }
    object(oid: $sha) { ... on Commit {
      associatedPullRequests(first: 20) { totalCount nodes { number headRefOid } }
      checkSuites(first: 100, filterBy: { appId: ${ACTIONS_APP_ID} }) { totalCount nodes {
        createdAt
        workflowRun { databaseId runAttempt event workflow { name } }
        checkRuns(first: 40, filterBy: { checkType: LATEST }) { totalCount nodes { name conclusion } }
      } }
    } }
  }
}`;

const whole = (connection) => connection.totalCount <= connection.nodes.length && connection.nodes.every(Boolean);

export function earlierRuns({ repository, sha, number, defaultBranch, runId, now }) {
  const pull = repository.pullRequest;
  const { associatedPullRequests: pulls, checkSuites: suites } = repository.object;
  if (pull.headRefOid !== sha || pull.baseRefName !== defaultBranch || !whole(pulls) || !whole(suites)) return [];
  if (pulls.nodes.some((other) => other.headRefOid === sha && other.number !== number)) return [];
  const since = Math.max(now - MAX_AGE_MS, ...pull.timelineItems.nodes.map((item) => Date.parse(item.createdAt)));
  const runs = suites.nodes
    .filter(({ workflowRun: run }) => run?.workflow.name === WORKFLOW && run.event === "pull_request" && run.databaseId !== runId)
    .filter((suite) => Date.parse(suite.createdAt) > since)
    .map(({ workflowRun: run, checkRuns }) => ({
      id: run.databaseId,
      complete: whole(checkRuns),
      checks: checkRuns.nodes,
      narrow: run.runAttempt !== 1 || checkRuns.nodes.some((check) => check?.name.endsWith(DRAFT_RUN)),
    }))
    .sort((a, b) => b.id - a.id);
  return runs.every((run) => run.complete) ? runs : [];
}

function passed(run, names) {
  return names.every((name) => {
    const checks = run.checks.filter((check) => check.name === name);
    return checks.length > 0 && checks.every((check) => check.conclusion === "SUCCESS");
  });
}

export function reuse({ runs, scope, scopeOf }) {
  const found = {};
  for (const [job, { checks, reads }] of Object.entries(JOBS)) {
    const run = runs.find((earlier) => earlier.checks.some((check) => checks.includes(check.name) && check.conclusion !== "SKIPPED"));
    if (!run || !passed(run, checks)) continue;
    const before = scopeOf(run.narrow);
    if (reads.every((name) => scope[name] !== undefined && scope[name] === before[name])) found[job] = run;
  }
  const outputs = Object.fromEntries(Object.keys(found).map((job) => [`reuse_${job}`, "true"]));
  if (scope.run_macos !== "true") return outputs;
  const { macos, linux } = found;
  const needsLinux = scope.run_linux_portable === "true";
  if (macos && (!needsLinux || linux === macos) && passed(macos, [VERDICT])) return { ...outputs, reports_verified: "true" };
  if (macos) outputs.macos_reports_run = String(macos.id);
  if (needsLinux && linux) outputs.linux_reports_run = String(linux.id);
  return outputs;
}

function planned(flags) {
  const dir = mkdtempSync(join(tmpdir(), "gpui-reuse-"));
  try {
    const output = join(dir, "output");
    execFileSync("python3", ["-I", "scripts/ci/gpui-plan.py", "--base", "HEAD^1", ...flags], { env: { ...process.env, GITHUB_OUTPUT: output }, stdio: ["ignore", "ignore", "inherit"], timeout: 60_000 });
    return Object.fromEntries(readFileSync(output, "utf8").trim().split("\n").map((line) => [line.slice(0, line.indexOf("=")), line.slice(line.indexOf("=") + 1)]));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

export function scopes({ scope, fullCi, plan = planned }) {
  const known = new Map(fullCi ? [] : [[false, scope]]);
  return (narrow) => {
    if (!known.has(narrow)) known.set(narrow, { ...scope, ...(fullCi && { planner_tests_full: "false" }), ...plan(narrow ? [] : ["--land"]) });
    return known.get(narrow);
  };
}

function main(env) {
  const [owner, name] = env.GITHUB_REPOSITORY.split("/");
  const fields = Object.entries({ owner, name, sha: env.HEAD_SHA, query: QUERY }).flatMap(([key, value]) => ["-f", `${key}=${value}`]);
  const { data } = JSON.parse(execFileSync("gh", ["api", "graphql", "-F", `number=${env.PR}`, ...fields], { encoding: "utf8", timeout: 30_000 }));
  const runs = earlierRuns({
    repository: data.repository, sha: env.HEAD_SHA, number: Number(env.PR), defaultBranch: env.DEFAULT_BRANCH, runId: Number(env.GITHUB_RUN_ID), now: Date.now(),
  });
  const scope = JSON.parse(env.SCOPE);
  const outputs = reuse({ runs, scope, scopeOf: scopes({ scope, fullCi: env.FULL_CI === "true" }) });
  const lines = Object.entries(outputs).map(([key, value]) => `${key}=${value}`);
  console.log(lines.length ? `Already passed on ${env.HEAD_SHA}: ${lines.join(" ")}` : `Nothing to reuse on ${env.HEAD_SHA}`);
  if (lines.length) appendFileSync(env.GITHUB_OUTPUT, `${lines.join("\n")}\n`);
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  try {
    main(process.env);
  } catch (error) {
    console.log(`::warning::Could not look up earlier GPUI runs, so every planned job runs: ${String(error.message).split("\n")[0]}`);
  }
}
