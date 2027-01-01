import assert from "node:assert/strict";
import { test } from "node:test";
import { workflows } from "../../../scripts/ci/workflows.mjs";

const PLATFORMS = ["_os-macos", "_os-linux", "_os-windows"];
const PICKED = "${{ needs.generalized-tests.outputs.source_sha }}";
const isCheckout = (step) => step.uses?.startsWith("actions/checkout@");
const needs = (job) => [job.needs ?? []].flat();
const GIT = /\bgit((?:\s+(?:(?:-[cC]|--git-dir|--work-tree|--namespace|--config-env)(?:=|\s+)(?:"[^"]*"|'[^']*'|[^\s"'])+|--?[\w-]+(?:=(?:"[^"]*"|'[^']*'|[^\s"'])+)?))*)\s+([a-z][\w-]*)/g;
const FOLDER = /\s(?:-C|--git-dir|--work-tree)(?:=|\s+)((?:"[^"]*"|'[^']*'|[^\s"'])+)/g;
const MOVES = new Set(["checkout", "switch", "reset", "restore", "pull", "merge", "rebase"]);
const TEMP_REF = /\bRUNNER_TEMP\b|\brunner\.temp\b/i;
const WORKTREE_VALUE_OPT = /^(?:-[bB]|--reason)$/;
const gitCommands = (run) =>
  [...run.matchAll(GIT)].map(({ 0: full, 1: options, 2: name, index }) => ({ name, index, end: index + full.length, folders: [...options.matchAll(FOLDER)].map((match) => match[1]) }));
const movesCheckout = (run) =>
  gitCommands(run).some(({ name, folders }) => MOVES.has(name) && !(folders.length === 1 && folders[0] === '"$RUNNER_TEMP/metadata"'));

const isWorkspaceDir = (dir) => {
  if (dir == null) return true;
  const trimmed = String(dir).trim();
  return (
    trimmed === "" ||
    trimmed === "." ||
    trimmed === "./" ||
    /^\$\{\{\s*github\.workspace\s*\}\}$/i.test(trimmed) ||
    trimmed === "$GITHUB_WORKSPACE" ||
    trimmed === "${GITHUB_WORKSPACE}"
  );
};

function worktreeAddPaths(step, text) {
  const paths = [];
  for (const { name, index, end } of gitCommands(text)) {
    if (name !== "worktree") continue;
    const tail = text.slice(end).match(/^\s+add\b((?:"[^"]*"|'[^']*'|[^\n;|&)])*)/);
    if (!tail) continue;
    const tokens = [...tail[1].matchAll(/"([^"]*)"|'([^']*)'|(\S+)/g)].map((match) => match[1] ?? match[2] ?? match[3]);
    let endOpts = false;
    for (let i = 0; i < tokens.length; i++) {
      const token = tokens[i];
      if (!endOpts && token === "--") { endOpts = true; continue; }
      if (!endOpts && token.startsWith("-")) {
        if (WORKTREE_VALUE_OPT.test(token)) i++;
        continue;
      }
      const ref = token.match(/^\$(?:\{(\w+)\}|(\w+))$/);
      let resolved = [token];
      if (ref) {
        const varName = ref[1] ?? ref[2];
        const assigns = [...text.slice(0, index).matchAll(new RegExp(`\\b${varName}=(?:"([^"]*)"|'([^']*)'|([^\\s;|&)]+))`, "g"))].map((match) => match[1] ?? match[2] ?? match[3]);
        if (assigns.length) resolved = assigns;
        else if (step.env?.[varName] != null) resolved = [String(step.env[varName])];
      }
      for (const raw of resolved) {
        const cleaned = raw.replace(/\/+$/, "") || raw;
        if (cleaned.includes("/") || cleaned.startsWith("$")) paths.push(cleaned);
      }
      break;
    }
  }
  return paths;
}

function reusesEarlierWorktree(step, text, rawWd, worktreePaths) {
  return (
    !isWorkspaceDir(rawWd) ||
    Boolean(step.uses?.startsWith("./")) ||
    /\b(?:cd|pushd|eval)\b/.test(text) ||
    /\b(?:ba|da|z|k|a)?sh\b[^\n]*\s-[A-Za-z]*c[A-Za-z]*\b/.test(text) ||
    /\benv\b[^\n]*(?:\s-C|\s--chdir\b)/.test(text) ||
    gitCommands(text).some(({ name, folders }) => name === "worktree" || folders.length > 0) ||
    TEMP_REF.test(text) ||
    worktreePaths.some((dir) => text.includes(dir)) ||
    Object.values(step.env ?? {}).some((value) => {
      const str = String(value ?? "");
      return TEMP_REF.test(str) || worktreePaths.some((dir) => str.includes(dir));
    })
  );
}

function runsOnlyReleaseScripts(run, sawWorktree, workspaceAnchored) {
  const added = gitCommands(run).find(({ name }) => name === "worktree");
  if (!added && !sawWorktree) return true;
  const limit = added ? run.slice(0, added.index) : run;
  const before = workspaceAnchored ? limit.split(/\b(?:cd|pushd)\b/)[0] : "";
  const anchored = [...before.matchAll(/^(\w+)="\$PWD\/scripts\/[\w/-]+\.mjs"$/gm)];
  const names = anchored.map((match) => match[1]).filter((name) => run.split(`${name}=`).length === 2);
  const rest = anchored.reduce((text, [line]) => text.replace(line, ""), run);
  return !rest.includes("scripts/") && [...run.matchAll(/\bnode\s+(\S+)/g)].every(([, script]) => names.some((name) => script === `"$${name}"`));
}

function problems({ release, ...platforms }) {
  const found = [];
  const check = (ok, message) => ok || found.push(message);
  for (const [name, { on, jobs }] of Object.entries(platforms)) {
    check(on.workflow_call.inputs.ref?.default === "", `${name} takes an optional ref`);
    for (const [id, { steps }] of Object.entries(jobs))
      for (const step of steps.filter(isCheckout)) check(step.with?.ref === "${{ inputs.ref }}", `${name}/${id} checks out inputs.ref`);
  }
  const { "generalized-tests": picks, "windows-signpath": signpath, ...jobs } = release.jobs;
  check(signpath.if.includes("inputs.commit == ''"), "SignPath, which builds main, refuses commit");
  check(picks.outputs.source_sha === "${{ steps.source.outputs.source_sha }}", "generalized-tests outputs the picked commit");
  const at = (match) => picks.steps.findIndex(match);
  const [checkout, source, moved] = [at(isCheckout), at(({ id }) => id === "source"), at(({ run }) => run?.startsWith("git checkout --force --detach"))];
  check(checkout === 0 && source > checkout && moved === source + 1, "generalized-tests picks the commit, then checks it out");
  check(picks.steps[moved]?.run === 'git checkout --force --detach "$SOURCE_SHA"' && picks.steps[moved]?.env.SOURCE_SHA === "${{ steps.source.outputs.source_sha }}", "generalized-tests checks out the picked commit");
  check(picks.steps.find(({ id }) => id === "plan")?.env.SOURCE_SHA === "${{ steps.source.outputs.source_sha }}", "generalized-tests looks up the picked commit's CI");
  picks.steps.forEach((step, index) => {
    const repository = step.uses?.startsWith("./") || /\bscripts\//.test(step.run ?? "");
    check(!repository || index === source || index > moved, `generalized-tests runs ${step.name ?? step.uses} on the picked commit`);
    check(!isCheckout(step) || index === checkout, "generalized-tests checks out once");
  });
  const defaultWd = jobs.publish.defaults?.run?.["working-directory"] ?? release.defaults?.run?.["working-directory"];
  const worktreePaths = [];
  let sawWorktree = false;
  for (const step of jobs.publish.steps) {
    const label = step.name ?? step.id ?? step.uses ?? "(unnamed)";
    const text = (step.run ?? "").replaceAll("\\\n", " ");
    const rawWd = step["working-directory"] ?? defaultWd;
    const stepAddsWorktree = gitCommands(text).some(({ name }) => name === "worktree");
    check(!movesCheckout(text), `publish stays on the picked commit in ${label}`);
    check(runsOnlyReleaseScripts(text, sawWorktree, isWorkspaceDir(rawWd)), `publish runs only the picked commit's scripts in ${label}`);
    if (stepAddsWorktree) check(!/\b(?:GITHUB_ENV|GITHUB_OUTPUT)\b/.test(text), `publish never exports a main worktree path in ${label}`);
    if (sawWorktree) check(!reusesEarlierWorktree(step, text, rawWd, worktreePaths), `publish never reuses an earlier main worktree in ${label}`);
    if (stepAddsWorktree) {
      sawWorktree = true;
      worktreePaths.push(...worktreeAddPaths(step, text));
    }
  }
  for (const [id, job] of Object.entries(jobs)) {
    const refs = job.uses ? [job.with?.ref] : job.steps.filter(isCheckout).map((step) => step.with?.ref);
    for (const ref of refs) check(ref === PICKED, `release/${id} builds the picked commit`);
    check(!refs.length || needs(job).includes("generalized-tests"), `release/${id} can read the picked commit`);
  }
  for (const [name, workflow] of Object.entries({ release, ...platforms }))
    check(!/github\.sha|GITHUB_SHA/i.test(JSON.stringify(workflow)), `${name} never reads the dispatched commit`);
  return found;
}

const real = () => structuredClone(Object.fromEntries(["release", ...PLATFORMS].map((name) => [name, workflows[name]])));

test("every release job builds, signs, tests and tags the commit generalized-tests picked, not main's newest one", () => {
  assert.deepEqual(problems(real()), []);
});

test("the release commit check catches each way back to the dispatched commit", () => {
  const broken = (change) => {
    const files = real();
    change(files);
    return problems(files);
  };
  for (const name of PLATFORMS)
    for (const [id, { steps }] of Object.entries(workflows[name].jobs))
      steps.forEach((step, index) => {
        if (isCheckout(step)) assert.deepEqual(broken((files) => delete files[name].jobs[id].steps[index].with.ref), [`${name}/${id} checks out inputs.ref`]);
      });
  for (const id of ["macos", "linux", "windows"]) assert.deepEqual(broken(({ release }) => delete release.jobs[id].with.ref), [`release/${id} builds the picked commit`]);
  assert.deepEqual(broken(({ release }) => delete release.jobs.publish.steps.find(isCheckout).with.ref), ["release/publish builds the picked commit"]);
  assert.deepEqual(broken(({ release }) => (release.jobs.publish.needs = ["macos"])), ["release/publish can read the picked commit"]);
  assert.deepEqual(broken(({ release }) => (release.jobs.publish.env.TAG_SHA = "${{ github.sha }}")), ["release never reads the dispatched commit"]);
  const plan = (release) => release.jobs["generalized-tests"].steps.find(({ id }) => id === "plan");
  for (const other of ["${{ github.workflow_sha }}", "${{ inputs.commit }}", undefined])
    assert.deepEqual(broken(({ release }) => (plan(release).env.SOURCE_SHA = other)), ["generalized-tests looks up the picked commit's CI"]);
  const site = "Update Nix pins and site downloads";
  const siteStep = (from, to) =>
    broken(({ release }) => {
      const step = release.jobs.publish.steps.find(({ name }) => name === site);
      assert.ok(step.run.includes(from), from);
      step.run = step.run.replace(from, () => to);
    });
  const fetched = "git fetch origin main\n";
  for (const command of [
    "git checkout --force --detach FETCH_HEAD",
    "git -c core.hooksPath=/dev/null checkout --force --detach FETCH_HEAD",
    'git -c "core.hooksPath=/dev/null" -c user.name="a b" switch --detach FETCH_HEAD',
    "git -c core.hooksPath=/dev/null \\\n  checkout FETCH_HEAD",
    "git --no-pager checkout FETCH_HEAD",
    'git -C "$GITHUB_WORKSPACE" checkout FETCH_HEAD',
    'git -C "$RUNNER_TEMP/metadata" -C "$GITHUB_WORKSPACE" checkout FETCH_HEAD',
    'git -C "$RUNNER_TEMP/metadata" --work-tree="$PWD" checkout FETCH_HEAD',
    "git -c core.hooksPath=/dev/null pull origin main",
  ])
    assert.deepEqual(siteStep(fetched, `${fetched}${command}\n`), [`publish stays on the picked commit in ${site}`], command);
  const call = 'node "$validated"';
  for (const [from, to] of [
    [call, "node scripts/release/site-version.mjs"],
    [call, "node ./scripts/release/site-version.mjs"],
    [call, 'node "$site/scripts/release/site-version.mjs"'],
    [call, 'node "$PWD/scripts/release/site-version.mjs"'],
    [call, 'node "$other"'],
    [call, `node --import ./hook.mjs "$validated"`],
    [call, `bash scripts/release/feed.sh && ${call}`],
    ['validated="$PWD/', 'validated="$site/'],
    ['validated="$PWD/', 'cd "$RUNNER_TEMP/site"\nvalidated="$PWD/'],
    ['validated="$PWD/', 'pushd "$RUNNER_TEMP/site"\nvalidated="$PWD/'],
    [fetched, `${fetched}validated="$site/version.mjs"\n`],
  ])
    assert.deepEqual(siteStep(from, to), [`publish runs only the picked commit's scripts in ${site}`], to);
  assert.ok(broken(({ release }) => release.jobs["generalized-tests"].steps.splice(3, 1)).length > 0, "no switch to the picked commit");
  assert.ok(broken(({ release }) => release.jobs["generalized-tests"].steps.splice(1, 0, { uses: "./.github/actions/checks" })).length > 0, "checks before the switch");
});

test("the release commit check conservatively rejects worktree exports and post-worktree reuse", () => {
  const nix = "Update Nix pins and site downloads";
  const broken = (change) => {
    const files = real();
    change(files);
    return problems(files);
  };
  const after = (...steps) => ({ release }) => {
    const list = release.jobs.publish.steps;
    list.splice(list.findIndex(({ name }) => name === nix) + 1, 0, ...steps);
  };
  const replaceNix = (from, to) => ({ release }) => {
    const step = release.jobs.publish.steps.find(({ name }) => name === nix);
    assert.ok(step.run.includes(from), from);
    step.run = step.run.replace(from, () => to);
  };
  const scriptsMsg = (name) => `publish runs only the picked commit's scripts in ${name}`;
  const exportMsg = `publish never exports a main worktree path in ${nix}`;
  const reuseMsg = (name) => `publish never reuses an earlier main worktree in ${name}`;

  for (const [step, expected] of [
    [{ name: "Refresh site metadata", run: 'cd "$RUNNER_TEMP/site"\nnode scripts/release/site-version.mjs "$VERSION"' }, [scriptsMsg("Refresh site metadata"), reuseMsg("Refresh site metadata")]],
    [{ name: "Quoted-cd", run: 'cd "$RUNNER_TEMP/site" && ls' }, [reuseMsg("Quoted-cd")]],
    [{ name: "Unquoted-cd", run: "cd $RUNNER_TEMP/site && ls" }, [reuseMsg("Unquoted-cd")]],
    [{ name: "Braced-expr", run: "cd ${{ runner.temp }}/site && ls" }, [reuseMsg("Braced-expr")]],
    [{ name: "Quote-split", run: 'root="$RUNNER_TEMP/si"\ncd "$root"te && ls' }, [reuseMsg("Quote-split")]],
    [{ name: "Git-C", run: 'git -C "$RUNNER_TEMP/site" status' }, [reuseMsg("Git-C")]],
    [{ name: "Node-site", run: 'node "$RUNNER_TEMP/site/scripts/release/extra.mjs"' }, [scriptsMsg("Node-site"), reuseMsg("Node-site")]],
    [{ name: "Wd-site", "working-directory": "${{ runner.temp }}/site", run: "ls" }, [reuseMsg("Wd-site")]],
    [{ name: "Wd-node", "working-directory": "${{ runner.temp }}/site", run: 'node scripts/release/site-version.mjs "$VERSION"' }, [scriptsMsg("Wd-node"), reuseMsg("Wd-node")]],
    [{ name: "Local-action", uses: "./local-action" }, [reuseMsg("Local-action")]],
    [{ name: "Env-chdir", run: 'env -C "$RUNNER_TEMP/site" ls' }, [reuseMsg("Env-chdir")]],
    [{ name: "Env-bash-c", run: `env ROOT="$RUNNER_TEMP" bash -c 'cd "$ROOT/site" && ls'` }, [reuseMsg("Env-bash-c")]],
    [{ name: "Heredoc-cd", run: "cat <<'EOF'\nSITE=\"$RUNNER_TEMP/safe\"\nEOF\ncd \"$SITE\" && ls" }, [reuseMsg("Heredoc-cd")]],
    [{ name: "Env-temp", env: { SITE_DIR: "${{ runner.temp }}/site" }, run: 'echo "$SITE_DIR"' }, [reuseMsg("Env-temp")]],
    [{ name: "Worktree-list", run: "git worktree list --porcelain" }, [reuseMsg("Worktree-list")]],
    [{ name: "Eval", run: "eval 'echo hi'" }, [reuseMsg("Eval")]],
    [{ name: "Unanchored-node", run: 'node scripts/release/site-version.mjs "$VERSION"' }, [scriptsMsg("Unanchored-node")]],
  ])
    assert.deepEqual(broken(after(step)), expected, step.name);

  for (const [label, snippet] of [
    ["env", 'echo "SITE=$site" >> "$GITHUB_ENV"\n'],
    ["grouped-env", '{ echo "SITE=$site"; } >> "$GITHUB_ENV"\n'],
    ["printf-env", 'printf \'SITE=%s\\n\' "$site" >> "$GITHUB_ENV"\n'],
    ["output", 'echo "site=$site" >> "$GITHUB_OUTPUT"\n'],
  ])
    assert.deepEqual(broken(replaceNix("gh workflow run", `${snippet}gh workflow run`)), [exportMsg], label);

  assert.deepEqual(
    broken((files) => {
      replaceNix('site="$RUNNER_TEMP/site"', "site=$(mktemp -d)")(files);
      replaceNix('git worktree add --detach "$site" FETCH_HEAD', '(git worktree add --detach "$site" FETCH_HEAD)')(files);
      replaceNix("gh workflow run", 'echo "SITE=$site" >> "$GITHUB_ENV"\ngh workflow run')(files);
    }),
    [exportMsg],
  );

  for (const [label, from, to, step] of [
    ["var-tmp", 'site="$RUNNER_TEMP/site"', 'site="/tmp/site"', { name: "Tmp-read", run: "cat /tmp/site/data.json" }],
    ["inline-tmp", 'git worktree add --detach "$site" FETCH_HEAD', "git worktree add --detach /tmp/site FETCH_HEAD", { name: "Tmp-env", env: { DIR: "/tmp/site" }, run: "ls" }],
  ])
    assert.deepEqual(
      broken((files) => {
        replaceNix(from, to)(files);
        after(step)(files);
      }),
      [reuseMsg(step.name)],
      label,
    );

  for (const step of [
    { name: "Notify", run: 'echo "done"' },
    { name: "Deploy", run: "gh workflow run deploy.yml --ref main -f service=site" },
  ])
    assert.deepEqual(broken(after(step)), [], step.name);

  for (const [wd, expected] of [
    [".", []],
    ["./", []],
    ["${{ github.workspace }}", []],
    ["site", [scriptsMsg(nix)]],
  ])
    assert.deepEqual(
      broken(({ release }) => {
        release.jobs.publish.defaults = { run: { "working-directory": wd } };
      }),
      expected,
      wd,
    );
});
