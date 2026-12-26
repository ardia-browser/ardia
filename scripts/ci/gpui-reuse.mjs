import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

const WORKFLOW = "GPUI";
const VERDICT = "GPUI crates";
const SCOPE_JOB = "GPUI test scope";
const RECORD = "GPUI job scopes";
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

export const queryFor = (scopeJob) => `query($owner: String!, $name: String!, $number: Int!, $sha: GitObjectID!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      headRefOid baseRefName
      timelineItems(last: 1, itemTypes: [BASE_REF_CHANGED_EVENT, AUTOMATIC_BASE_CHANGE_SUCCEEDED_EVENT]) {
        nodes { ... on BaseRefChangedEvent { createdAt } ... on AutomaticBaseChangeSucceededEvent { createdAt } }
      }
    }
    object(oid: $sha) { ... on Commit {
      associatedPullRequests(first: 20) { totalCount nodes { number headRefOid } }
      checkSuites(first: 45, filterBy: { appId: ${ACTIONS_APP_ID} }) { totalCount nodes {
        createdAt
        workflowRun { databaseId event workflow { name } }
        checkRuns(first: 40, filterBy: { checkType: LATEST }) { totalCount nodes { name conclusion } }
        ready: checkRuns(first: 1, filterBy: { checkType: LATEST, checkName: "${scopeJob}" }) { ...Record }
        draft: checkRuns(first: 1, filterBy: { checkType: LATEST, checkName: "${scopeJob} (draft)" }) { ...Record }
      } }
    } }
  }
}
fragment Record on CheckRunConnection { nodes { annotations(first: 10) { nodes { title message } } } }`;
export const QUERY = queryFor(SCOPE_JOB);

export function fingerprints(scope) {
  return Object.fromEntries(Object.entries(JOBS).flatMap(([job, { reads }]) => {
    const values = reads.map((name) => scope[name]);
    if (values.includes(undefined)) return [];
    return [[job, createHash("sha256").update(JSON.stringify(values)).digest("hex").slice(0, 16)]];
  }));
}

export const record = (scope) => `::notice title=${RECORD}::${Object.entries(fingerprints(scope)).map((entry) => entry.join("=")).join(" ")}`;

function recorded(suite, title) {
  const notes = [...suite.ready.nodes, ...suite.draft.nodes].flatMap((check) => check.annotations.nodes).filter((note) => note.title === title);
  return notes.length === 1 ? Object.fromEntries(notes[0].message.trim().split(" ").map((entry) => entry.split("="))) : {};
}

const whole = (connection) => connection.totalCount <= connection.nodes.length && connection.nodes.every(Boolean);

export function earlierRuns({ repository, sha, number, defaultBranch, runId, now, workflow = WORKFLOW, title = RECORD }) {
  const pull = repository.pullRequest;
  const { associatedPullRequests: pulls, checkSuites: suites } = repository.object;
  if (pull.headRefOid !== sha || pull.baseRefName !== defaultBranch || !whole(pulls) || !whole(suites)) return [];
  if (pulls.nodes.some((other) => other.headRefOid === sha && other.number !== number)) return [];
  const since = Math.max(now - MAX_AGE_MS, ...pull.timelineItems.nodes.map((item) => Date.parse(item.createdAt)));
  const runs = suites.nodes
    .filter(({ workflowRun: run }) => run?.workflow.name === workflow && run.event === "pull_request" && run.databaseId !== runId)
    .filter((suite) => Date.parse(suite.createdAt) > since)
    .map((suite) => ({ id: suite.workflowRun.databaseId, complete: whole(suite.checkRuns), checks: suite.checkRuns.nodes, scopes: recorded(suite, title) }))
    .sort((a, b) => b.id - a.id);
  return runs.every((run) => run.complete) ? runs : [];
}

export function passed(run, names) {
  return names.every((name) => {
    const checks = run.checks.filter((check) => check.name === name);
    return checks.length > 0 && checks.every((check) => check.conclusion === "SUCCESS");
  });
}

export function reuse({ runs, scope }) {
  const found = {};
  const wanted = fingerprints(scope);
  for (const [job, { checks }] of Object.entries(JOBS)) {
    const run = runs.find((earlier) => earlier.checks.some((check) => checks.includes(check.name) && check.conclusion !== "SKIPPED"));
    if (run && passed(run, checks) && wanted[job] && run.scopes[job] === wanted[job]) found[job] = run;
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

export function lookUp(env, { workflow = WORKFLOW, scopeJob = SCOPE_JOB, title = RECORD } = {}) {
  const [owner, name] = env.GITHUB_REPOSITORY.split("/");
  const fields = Object.entries({ owner, name, sha: env.HEAD_SHA, query: queryFor(scopeJob) }).flatMap(([key, value]) => ["-f", `${key}=${value}`]);
  const { data } = JSON.parse(execFileSync("gh", ["api", "graphql", "-F", `number=${env.PR}`, ...fields], { encoding: "utf8", timeout: 30_000 }));
  return earlierRuns({
    workflow, title, repository: data.repository, sha: env.HEAD_SHA, number: Number(env.PR), defaultBranch: env.DEFAULT_BRANCH, runId: Number(env.GITHUB_RUN_ID), now: Date.now(),
  });
}

function main(env, mode) {
  const scope = JSON.parse(env.SCOPE);
  if (mode === "--record") return console.log(record(scope));
  const outputs = reuse({ runs: lookUp(env), scope });
  const lines = Object.entries(outputs).map(([key, value]) => `${key}=${value}`);
  console.log(lines.length ? `Already passed on ${env.HEAD_SHA}: ${lines.join(" ")}` : `Nothing to reuse on ${env.HEAD_SHA}`);
  if (lines.length) appendFileSync(env.GITHUB_OUTPUT, `${lines.join("\n")}\n`);
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  try {
    main(process.env, process.argv[2]);
  } catch (error) {
    console.log(`::warning::Could not record or look up GPUI job scopes, so passed jobs run again: ${String(error.message).split("\n")[0]}`);
  }
}
