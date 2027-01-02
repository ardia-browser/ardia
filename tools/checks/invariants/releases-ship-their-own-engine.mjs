import assert from "node:assert/strict";
import { test } from "node:test";
import { workflows } from "../../../scripts/ci/workflows.mjs";

const PLATFORM = /^\.\/\.github\/workflows\/(_os-\w+)\.yml$/;
const PICKS = /^(?:set -euo pipefail\n)?scripts\/release\/release-source\.sh "\$GITHUB_OUTPUT"\n?$/;
const OLDER_ENGINE = /\bnearest\b|ARDIACORE_ALLOW_PUBLIC_MISMATCH/;
const CI_ONLY = /^inputs\.mode == 'ci'(?: && (?!.*\|\|).*)?$/;

const textOf = (run = "", ...envs) => [run, ...envs.flatMap((env) => Object.entries(env ?? {}).map((entry) => entry.join("=")))].join("\n");
const picksCommit = (job) =>
  job && !job["continue-on-error"] && job.steps?.some((step) => step.id === "source" && PICKS.test(step.run ?? "") && !step.if && !step["continue-on-error"]);

function problems(files) {
  const found = [];
  const called = new Set();
  for (const [id, job] of Object.entries(files.release.jobs)) {
    const platform = PLATFORM.exec(job.uses ?? "")?.[1];
    if (!platform) continue;
    called.add(platform);
    const checked = [job.needs ?? []].flat().some((need) => picksCommit(files.release.jobs[need]) && job.with?.ref === `\${{ needs.${need}.outputs.source_sha }}`);
    if (!checked) found.push(`release/${id} builds a commit release-source.sh didn't check`);
  }
  for (const platform of called)
    for (const [id, job] of Object.entries(files[platform].jobs))
      for (const step of job.steps ?? [])
        if (OLDER_ENGINE.test(textOf(step.run, files[platform].env, job.env, step.env)) && !CI_ONLY.test(job.if ?? "") && !CI_ONLY.test(step.if ?? "")) found.push(`${platform}/${id} can release an older engine`);
  return found;
}

const broken = (change) => {
  const files = structuredClone(workflows);
  change(files);
  return problems(files);
};

test("every build that signs or ships an app uses the engine its own source is keyed for", () => {
  assert.deepEqual(problems(workflows), []);
});

test("the release engine check catches a build that skips the key check or takes an older engine", () => {
  for (const id of ["macos", "linux", "windows", "windows-signpath"]) {
    const expected = [`release/${id} builds a commit release-source.sh didn't check`];
    assert.deepEqual(broken(({ release }) => delete release.jobs[id].needs), expected);
    assert.deepEqual(broken(({ release }) => delete release.jobs[id].with.ref), expected);
  }
  for (const change of [(step) => (step.run = "true"), (step) => (step.run = `# ${step.run}`), (step) => (step.run = `if false; then\n${step.run}\nfi`), (step) => (step.run += " || true"), (step) => (step.if = "false"), (step) => (step["continue-on-error"] = true)])
    assert.deepEqual(
      broken(({ release }) => change(release.jobs["signpath-source"].steps.find(({ id }) => id === "source"))),
      ["release/windows-signpath builds a commit release-source.sh didn't check"],
    );
  const linux = (change) => broken((files) => files["_os-linux"].jobs.package.steps.push(change));
  const older = ["_os-linux/package can release an older engine"];
  for (const run of ["engine/scripts/fetch-engine.sh --arch linux-x86_64 --nearest", 'scripts/platform/linux/release.sh "$VERSION" --engine nearest', 'scripts/platform/linux/release.sh "$VERSION" --engine "nearest"', "scripts/platform/linux/release.sh --engine  'nearest'", "scripts/platform/linux/release.sh --engine \\\n  nearest"]) {
    assert.deepEqual(linux({ run }), older);
    assert.deepEqual(linux({ run, if: "inputs.mode == 'ci' || inputs.mode == 'release'" }), older);
    assert.deepEqual(linux({ run, if: "inputs.mode == 'ci' && matrix.cpu == 'x64'" }), []);
  }
  const mac = ["_os-macos/build can release an older engine"];
  const env = { ARDIACORE_ALLOW_PUBLIC_MISMATCH: "1" };
  assert.deepEqual(broken((files) => files["_os-macos"].jobs.build.steps.push({ run: "true", env })), mac);
  assert.ok(broken((files) => Object.assign((files["_os-macos"].jobs.build.env ??= {}), env)).includes(mac[0]));
  assert.ok(broken((files) => Object.assign((files["_os-macos"].env ??= {}), env)).includes(mac[0]));
});
