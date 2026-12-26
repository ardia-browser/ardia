import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, existsSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

const WORKFLOW = "Windows";
const SCOPE_JOB = "identity";
const RECORD = "Windows job scopes";
const ACTIONS_APP_ID = 15368;
export const MAX_AGE_MS = 24 * 60 * 60 * 1000;

const X64 = ["full", "package_build", "version"];
const ARM64 = ["arm64_build", "full", "version"];
const PARTS = ["2", "3", "4", "5", "7"];
export const JOBS = {
  x64_build: { check: "Windows GPUI (x64 build)", reads: X64 },
  x64: { check: "Windows GPUI (x64)", reads: X64, build: "x64_build", fullOnly: true },
  x64_smoke: { check: "Windows GPUI smoke (x64)", reads: X64, build: "x64_build", fullOnly: true },
  x64_update: { check: "Windows GPUI update (x64)", parts: PARTS, reads: X64, build: "x64_build", fullOnly: true },
  arm64_build: { check: "Windows GPUI (arm64 build)", reads: ARM64 },
  arm64: { check: "Windows GPUI (arm64)", reads: ARM64, build: "arm64_build" },
  arm64_update: { check: "Windows GPUI update (arm64)", parts: PARTS, reads: ARM64, build: "arm64_build", fullOnly: true },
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
      checkSuites(first: 45, filterBy: { appId: ${ACTIONS_APP_ID} }) { totalCount nodes {
        createdAt
        workflowRun { databaseId event workflow { name } }
        checkRuns(first: 40, filterBy: { checkType: LATEST }) { totalCount nodes { name conclusion } }
        ready: checkRuns(first: 1, filterBy: { checkType: LATEST, checkName: "${SCOPE_JOB}" }) { ...Record }
        draft: checkRuns(first: 1, filterBy: { checkType: LATEST, checkName: "${SCOPE_JOB} (draft)" }) { ...Record }
      } }
    } }
  }
}
fragment Record on CheckRunConnection { nodes { annotations(first: 10) { nodes { title message } } } }`;

export function fingerprints(scope) {
  return Object.fromEntries(Object.entries(JOBS).flatMap(([job, { reads }]) => {
    const values = reads.map((name) => scope[name]);
    if (values.some((value) => !value)) return [];
    return [[job, createHash("sha256").update(JSON.stringify(values)).digest("hex").slice(0, 16)]];
  }));
}

export const record = (scope) => `::notice title=${RECORD}::${Object.entries(fingerprints(scope)).map((entry) => entry.join("=")).join(" ")}`;

function recorded(suite) {
  const notes = [...suite.ready.nodes, ...suite.draft.nodes].flatMap((check) => check.annotations.nodes).filter((note) => note.title === RECORD);
  return notes.length === 1 ? Object.fromEntries(notes[0].message.trim().split(" ").map((entry) => entry.split("="))) : {};
}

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
    .map((suite) => ({ id: suite.workflowRun.databaseId, complete: whole(suite.checkRuns), checks: suite.checkRuns.nodes, scopes: recorded(suite) }))
    .sort((a, b) => b.id - a.id);
  return runs.every((run) => run.complete) ? runs : [];
}

const withoutPart = (name) => name.replace(/, part [^)]*\)$/, ")");
export const checksOf = ({ check, parts }) => parts?.map((part) => check.replace(/\)$/, `, part ${part})`)) ?? [check];

function passed(run, job) {
  return checksOf(JOBS[job]).every((name) => {
    const checks = run.checks.filter((check) => check.name === name);
    return checks.length > 0 && checks.every((check) => check.conclusion === "SUCCESS");
  });
}

export function reuse({ runs, scope }) {
  const wanted = fingerprints(scope);
  const green = {};
  for (const [job, { check }] of Object.entries(JOBS)) {
    const run = runs.find((earlier) => earlier.checks.some((one) => withoutPart(one.name) === check && one.conclusion !== "SKIPPED"));
    if (run && passed(run, job) && wanted[job] && run.scopes[job] === wanted[job]) green[job] = run;
  }
  const tested = (job) => Boolean(green[job] && green[JOBS[job].build] && passed(green[job], JOBS[job].build));
  const testsOf = (build) => Object.keys(JOBS).filter((job) => JOBS[job].build === build && (!JOBS[job].fullOnly || scope.full === "true"));
  const reusable = Object.keys(JOBS).filter((job) => (JOBS[job].build ? tested(job) : green[job] && testsOf(job).every(tested)));
  return Object.fromEntries(reusable.map((job) => [`reuse_${job}`, "true"]));
}

function main(env, mode) {
  const scope = { ...JSON.parse(env.SCOPE), version: env.VERSION };
  if (mode === "--record") return console.log(record(scope));
  const [owner, name] = env.GITHUB_REPOSITORY.split("/");
  const fields = Object.entries({ owner, name, sha: env.HEAD_SHA, query: QUERY }).flatMap(([key, value]) => ["-f", `${key}=${value}`]);
  const { data } = JSON.parse(execFileSync("gh", ["api", "graphql", "-F", `number=${env.PR}`, ...fields], { encoding: "utf8", timeout: 30_000 }));
  const runs = earlierRuns({
    repository: data.repository, sha: env.HEAD_SHA, number: Number(env.PR), defaultBranch: env.DEFAULT_BRANCH, runId: Number(env.GITHUB_RUN_ID), now: Date.now(),
  });
  const lines = Object.entries(reuse({ runs, scope })).map(([key, value]) => `${key}=${value}`);
  console.log(lines.length ? `Already passed on ${env.HEAD_SHA}: ${lines.join(" ")}` : `Nothing to reuse on ${env.HEAD_SHA}`);
  if (lines.length) appendFileSync(env.GITHUB_OUTPUT, `${lines.join("\n")}\n`);
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  try {
    main(process.env, process.argv[2]);
  } catch (error) {
    console.log(`::warning::Could not record or look up Windows job scopes, so passed jobs run again: ${String(error.message).split("\n")[0]}`);
  }
}
