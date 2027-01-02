import { appendFileSync, existsSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { fingerprint, lookUp, newest, notice, orRunEverything, passed } from "./check-reuse.mjs";

export const WORKFLOWS = {
  kani: {
    workflow: "Formal verification",
    workflowPath: ".github/workflows/verify-formal.yml",
    scopeJob: "which proofs run",
    title: "Kani job scopes",
    groups: ({ matrix }) => matrix.map((job) => ({ key: job.name, covers: job, checks: [`Kani (${job.name})`], entries: [job] })),
  },
};

export const record = (kind, scope) => notice(WORKFLOWS[kind].title, WORKFLOWS[kind].groups(scope).map(({ key, covers }) => [key, fingerprint(scope.merge, covers)]), "none");

export function remaining(kind, { runs, scope }) {
  return WORKFLOWS[kind].groups(scope).flatMap(({ key, covers, checks, entries }) => {
    const run = newest(runs, (name) => checks.includes(name));
    return run && passed(run, checks) && run.scopes[key] === fingerprint(scope.merge, covers) ? [] : entries;
  });
}

function main(env, kind, mode) {
  const scope = { matrix: JSON.parse(env.MATRIX), only: env.ONLY ?? "", merge: env.GITHUB_SHA };
  if (mode === "--record") return console.log(record(kind, scope));
  if (!scope.matrix.length) return;
  const matrix = remaining(kind, { runs: lookUp(env, WORKFLOWS[kind]), scope });
  console.log(`${scope.matrix.length - matrix.length} of ${scope.matrix.length} jobs already passed on merge commit ${scope.merge}`);
  if (matrix.length < scope.matrix.length) appendFileSync(env.GITHUB_OUTPUT, `matrix=${JSON.stringify(matrix)}\n`);
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  orRunEverything("job scopes", () => main(process.env, process.argv[2], process.argv[3]));
}
