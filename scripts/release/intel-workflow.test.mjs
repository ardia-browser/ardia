import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import YAML from "yaml";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const workflow = readFileSync(fileURLToPath(new URL("../../.github/workflows/release.yml", import.meta.url)), "utf8");
const job = (name) => {
  const start = workflow.indexOf(`\n  ${name}:\n`);
  assert.ok(start >= 0, `release.yml has no ${name} job`);
  const next = workflow.slice(start + 1).search(/\n  [a-z][a-z0-9-]*:\n/);
  return workflow.slice(start, next < 0 ? undefined : start + 1 + next);
};
const step = (text, name) => {
  const steps = text.split(/\n(?=      - )/);
  const found = steps.find((candidate) => candidate.includes(`name: ${name}\n`));
  assert.ok(found, `no step named ${name}`);
  return found;
};

test("the Intel engine is fetched with the release checkout's bundler from the table the availability check chose, for the port's engine key", () => {
  const build = job("intel-build");
  const check = step(build, "Intel engine");
  assert.match(check, /echo "ARDIACORE_ENGINE_TABLE=\$table" >> "\$GITHUB_ENV"/);
  assert.match(check, /\$GITHUB_WORKSPACE\/packages\/ardiacore\/prebuilt-engines-mac-x64\.tsv/);
  const fetch = step(build, "Fetch the Intel engine");
  assert.match(fetch, /PORT_SHA: \$\{\{ needs\.preflight\.outputs\.port_sha \}\}/);
  assert.match(fetch, /git fetch --no-tags --depth 1 origin "\$PORT_SHA"/);
  assert.match(fetch, /release_key=\$\(engine\/engine-key\.sh --platform macos "\$PORT_SHA"\)\n\s+\[ "\$release_key" = "\$key" \]/);
  assert.match(fetch, /"\$GITHUB_WORKSPACE\/scripts\/build-gpui-macos\.sh" --release --arch x86_64 --engine-commit "\$PORT_SHA" --print-framework/);
  assert.doesNotMatch(fetch, /"\$GPUI_TREE\/scripts\/build-gpui-macos\.sh"/);
});

const { env, jobs } = YAML.parse(workflow);
const runStep = (job, name) => jobs[job].steps.find((step) => step.name === name);

test("both Mac builds always hand off to isolated Developer ID runners before packaging and launch", () => {
  const identity = /MACOS_CERTIFICATE_P12|MACOS_CERTIFICATE_PASSWORD|MACOS_PROVISIONING_PROFILE/;
  assert.doesNotMatch(JSON.stringify(env), identity);
  const holders = Object.keys(jobs).filter((name) => identity.test(JSON.stringify(jobs[name])));
  assert.deepEqual(holders.sort(), ["intel-port-sign", "intel-sign", "port-sign", "sign"]);
  for (const name of holders) {
    const { steps } = jobs[name];
    assert.doesNotMatch(JSON.stringify(steps), /actions\/cache|rustup|cargo build|--phase build|pnpm install|npm ci/);
    for (const step of steps.filter((s) => s.uses?.startsWith("actions/setup-node@"))) {
      assert.equal(step.with["package-manager-cache"], false);
    }
  }
  for (const prefix of ["", "intel-"]) {
    const build = jobs[prefix + "build"];
    const signer = jobs[prefix + "port-sign"];
    assert.doesNotMatch(JSON.stringify(build), /signing\.sh|--phase codesign|SPARKLE_ED_PRIVATE_KEY|NOTARY_KEY_P8/);
    const upload = build.steps.find((s) => s.with?.name?.startsWith("build-$"));
    assert.equal(upload.if, "steps.paths.outcome == 'success'");
    assert.equal(upload.with["compression-level"], 0);
    assert.deepEqual(signer.needs, ["preflight", prefix + "build"]);
    assert.equal(signer.if, prefix ? "${{ needs.intel-build.outputs.engine == 'true' }}" : undefined);
    const download = signer.steps.findIndex((s) => s.uses?.includes("download-artifact") && s.with.name === upload.with.name);
    const validate = signer.steps.findIndex((s) => s.run?.includes("unpack-build.py"));
    const keys = signer.steps.findIndex((s) => s.run === ".github/release/signing.sh codesign");
    const sign = signer.steps.findIndex((s) => s.run?.includes("--phase codesign"));
    assert.ok(download >= 0 && validate > download && keys > validate && sign > keys);
    assert.equal(signer.steps[keys].if, `steps.${signer.steps[validate].id}.outcome == 'success'`);
    assert.doesNotMatch(JSON.stringify(signer), /SPARKLE_ED_PRIVATE_KEY|NOTARY_KEY_P8/);
    const pack = jobs[prefix + "sign"];
    const launch = jobs[prefix ? "intel-launch" : "gpui-smoke"];
    for (const next of [pack, launch]) {
      assert.deepEqual(next.needs, ["preflight", prefix + "port-sign"]);
      assert.equal(next.if, undefined);
    }
    assert.match(JSON.stringify(pack), /check-sparkle\.sh/);
    assert.ok(pack.steps.some((s) => s.run?.includes("check-packages.sh") && s.env.REQUIRE_STAPLE));
  }
});

test("each identity is removed even on failure before any signed artifact upload", () => {
  const imports = Object.values(jobs).filter((job) => job.steps?.some((s) => s.run?.includes(".github/release/signing.sh ")));
  assert.equal(imports.length, 6);
  for (const { steps } of imports) {
    const setup = steps.findIndex((s) => s.run?.includes(".github/release/signing.sh "));
    const cleanup = steps.findIndex((s) => s.run?.includes("security delete-keychain"));
    assert.ok(cleanup > setup);
    assert.equal(steps[cleanup].if, "always()");
    assert.match(steps[cleanup].run, /rm -rf "\$secrets"/);
    assert.ok(!steps.slice(setup, cleanup).some((s) => s.uses?.includes("upload-artifact")));
  }
});

test("publish requires every primary gate or promotion and isolates optional Intel failures", () => {
  const publish = jobs.publish;
  for (const id of ["preflight", "checks", "checks-macos", "sign", "gpui-smoke", "gpui-update-smoke"]) {
    assert.ok(publish.needs.includes(id));
    assert.ok(publish.if.includes("needs." + id + ".result == 'success'"));
  }
  assert.match(publish.if, /\|\| needs.preflight.outputs.promoted == 'true'/);
  assert.doesNotMatch(publish.if, /intel-/);
  assert.equal(jobs["intel-publish"], undefined);
  const primary = runStep("publish", "Publish");
  assert.match(primary.env.INCLUDE_INTEL, /needs.intel-sign.result == 'success' && needs.intel-launch.result == 'success'/);
  assert.match(primary.env.INCLUDE_INTEL, /source_has_intel/);
  assert.match(primary.env.SOURCE_RUN, /source_run_id/);
  assert.ok(primary.run.indexOf("gh run download") < primary.run.indexOf("publish.sh"));
  assert.equal(runStep("publish", "Check Intel release artifacts")["continue-on-error"], true);
  const intel = runStep("publish", "Publish the Intel app");
  assert.equal(intel.if, "steps.intel-check.outcome == 'success'");
  assert.equal(intel["continue-on-error"], true);
  assert.equal(intel.env.ARDIA_ARCH, "x86_64");
  assert.equal(jobs["gpui-smoke"].env.GPUI_SMOKE_SCOPE, "carryover");
  assert.equal(jobs["gpui-update-smoke"].env.GPUI_SMOKE_SCOPE, "updates");
  assert.ok(jobs["gpui-update-smoke"].needs.includes("sign"));
});

test("reusing main checks requires both typecheck and all successful repository shards", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "release-coverage-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const output = join(dir, "output");
  const script = jobs.checks.steps[0].run;
  const names = ["typecheck and tests", ...[1, 2, 3].map((n) => "repository, vouch and stale tests (" + n + "/3)")];
  for (const omit of [...names, "", "outage"]) {
    writeFileSync(output, "");
    const result = spawnSync("bash", ["-c", 'gh() { if [[ "$JOBS" == outage ]]; then return 1; elif [[ "$2" == *checks.yml* ]]; then echo 123; else printf "%s\\n" "$JOBS"; fi; }\n' + script], {
      encoding: "utf8",
      env: { ...process.env, GITHUB_OUTPUT: output, GITHUB_REPOSITORY: "test/test", GITHUB_SHA: "test", JOBS: omit === "outage" ? omit : names.filter((name) => name !== omit).join("\n") },
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(readFileSync(output, "utf8").includes("covered=true"), !omit, omit);
  }
});
