import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const { parse } = requirePackage("yaml");

const REQUIRED_SMOKE_RUNTIME_PACKAGES = [
  "xvfb", "xauth", "x11-utils",
  "libvulkan1", "mesa-vulkan-drivers", "libegl1", "libgl1", "libgl1-mesa-dri",
  "bubblewrap", "gnome-keyring", "dbus-x11", "desktop-file-utils", "gdb",
  "libx11-6", "libx11-xcb1", "libxcb1", "libxcb-xinput0", "libxcb-xkb1",
  "libxcomposite1", "libxcursor1", "libxdamage1", "libxext6", "libxfixes3",
  "libxi6", "libxinerama1", "libxrandr2", "libxtst6", "libxkbcommon0", "libxkbcommon-x11-0",
  "libwayland-client0", "libwayland-cursor0", "libwayland-egl1",
  "libfontconfig1", "libfreetype6", "libnss3", "libnspr4",
  "libatk1.0-0t64", "libatk-bridge2.0-0t64", "libatspi2.0-0t64", "libcups2t64", "libdbus-1-3",
  "libgbm1", "libdrm2", "libexpat1", "libcairo2", "libpango-1.0-0", "libudev1",
  "libasound2t64", "libglib2.0-0t64", "libgtk-3-0t64", "libsecret-1-0",
];

const CI_ONLY_TOOLS = new Set(["strace", "gcc"]);

function* shellCommands(script) {
  let words = [];
  let word = "";
  let quote = "";
  for (let i = 0; i <= script.length; i++) {
    const ch = script[i] ?? "\n";
    if (ch === "\\" && quote !== "'") {
      const next = script[++i];
      if (next === undefined) return;
      if (next !== "\n") word += next;
    } else if (quote) {
      if (ch === quote) quote = "";
      else word += ch;
    } else if (ch === "'" || ch === '"') {
      quote = ch;
    } else if (ch === "#" && !word) {
      while (i < script.length && script[i] !== "\n") i++;
      i--;
    } else if (/[\s;&|]/.test(ch)) {
      if (word) words.push(word);
      word = "";
      if (!/[\n;&|]/.test(ch)) continue;
      if (words.length) yield words;
      words = [];
    } else {
      word += ch;
    }
  }
}

function aptPackages(script) {
  const packages = new Set();
  for (const words of shellCommands(script)) {
    while (/^[A-Z_][A-Z0-9_]*=/.test(words[0])) words.shift();
    const [command, ...args] = words;
    if (command !== "scripts/platform/linux/apt-install.sh" || args[0] === "--installed") continue;
    for (const arg of args) if (!arg.startsWith("-")) packages.add(arg);
  }
  return packages;
}

const MODE_CPU_PAIRS = ["ci", "release"].flatMap((mode) => ["x64", "arm64"].map((cpu) => [mode, cpu]));

function scopeOf(condition) {
  if (condition === undefined) return new Set(MODE_CPU_PAIRS);
  const text = String(condition).trim();
  let rest = (text.match(/^\$\{\{([\s\S]*)\}\}$/)?.[1] ?? text).trim();
  function take(pattern) {
    const match = rest.match(pattern);
    if (match) rest = rest.slice(match[0].length).trimStart();
    return match;
  }
  function atom() {
    if (take(/^\(/)) {
      const group = or();
      return take(/^\)/) ? group : null;
    }
    const mode = take(/^inputs\.mode\s*==\s*'(ci|release)'/);
    if (mode) return new Set(MODE_CPU_PAIRS.filter(([value]) => value === mode[1]));
    const cpu = take(/^matrix\.cpu\s*==\s*'(x64|arm64)'/);
    if (cpu) return new Set(MODE_CPU_PAIRS.filter(([, value]) => value === cpu[1]));
    return null;
  }
  function and() {
    let left = atom();
    while (left && take(/^&&/)) {
      const right = atom();
      if (!right) return null;
      left = left.intersection(right);
    }
    return left;
  }
  function or() {
    let left = and();
    while (left && take(/^\|\|/)) {
      const right = and();
      if (!right) return null;
      left = left.union(right);
    }
    return left;
  }
  const scope = or();
  return !rest && scope?.size ? scope : null;
}

function cpusFor(scope, mode) {
  return new Set([...scope].filter(([name]) => name === mode).map(([, cpu]) => cpu));
}

function smokeRuntimeProblems(workflowText) {
  const steps = parse(workflowText).jobs.test.steps;
  const problems = [];
  const ciEntries = [];
  const releaseEntries = [];
  const installers = [];
  for (const { name, if: condition, run = "" } of steps) {
    const smokeAt = run.search(/(?:scripts\/ci\/desktop\.sh\s+linux-smoke|scripts\/platform\/linux\/smoke\.mjs)\b/);
    const packages = aptPackages(run);
    if (smokeAt < 0 && !packages.size) continue;
    const scope = scopeOf(condition);
    if (!scope) {
      problems.push(`${name}: unsupported or empty condition: ${condition}`);
      continue;
    }
    if (smokeAt >= 0) {
      const installed = aptPackages(run.slice(0, smokeAt));
      for (const installer of installers) {
        if (!scope.isSubsetOf(installer.scope)) continue;
        for (const pkg of installer.packages) installed.add(pkg);
      }
      const missing = REQUIRED_SMOKE_RUNTIME_PACKAGES.filter((pkg) => !installed.has(pkg));
      if (missing.length) problems.push(`${name} (${condition || "always"}): missing ${missing.join(", ")}`);
      const ciCpus = cpusFor(scope, "ci");
      const releaseCpus = cpusFor(scope, "release");
      if (ciCpus.size) ciEntries.push({ name, installed, cpus: ciCpus });
      if (releaseCpus.size) releaseEntries.push({ name, installed, cpus: releaseCpus });
    }
    if (packages.size) installers.push({ scope, packages });
  }
  if (!ciEntries.length) problems.push("missing ci linux-smoke step");
  if (!releaseEntries.length) problems.push("missing release linux-smoke step");
  for (const ci of ciEntries) {
    for (const rel of releaseEntries) {
      if (ci.cpus.isDisjointFrom(rel.cpus)) continue;
      const drift = [...ci.installed].filter((pkg) => !CI_ONLY_TOOLS.has(pkg) && !rel.installed.has(pkg)).sort();
      if (drift.length) problems.push(`release linux-smoke (${rel.name}) is missing runtime packages installed for ci (${ci.name}): ${drift.join(", ")}`);
    }
  }
  return problems;
}

test("every Linux smoke mode (ci and release, x64 and arm64) installs display and GPU runtime packages first (#19940)", () => {
  assert.deepEqual(smokeRuntimeProblems(read(".github/workflows/_os-linux.yml")), []);
});

test("Linux smoke installs respect grouping and operator precedence", () => {
  const covers = (installer, consumer) => scopeOf(consumer).isSubsetOf(scopeOf(installer));
  const release = "inputs.mode == 'release'";
  assert.equal(covers("${{ inputs.mode == 'release' }}", release), true);
  assert.equal(covers("inputs.mode == 'ci'", release), false);
  const arm = "matrix.cpu == 'arm64'";
  const both = `${release} && (matrix.cpu == 'x64' || ${arm})`;
  assert.equal(covers(both, `inputs.mode == 'ci' && ${arm}`), false);
  assert.equal(covers(both, release), true);
  assert.equal(covers(`${release} || inputs.mode == 'ci' && ${arm}`, release), true);
});

test("only real apt installs count toward Linux smoke packages", () => {
  const apt = "scripts/platform/linux/apt-install.sh";
  for (const script of [
    `${apt} --installed xvfb || true`,
    `${apt} "--installed" xvfb`,
    `${apt} \\\n  --installed xvfb || true`,
    `${apt} xvfb \\`,
    `echo "ignored; ${apt} xvfb ;"`,
    `echo 'ignored; ${apt} xvfb ;'`,
    `echo ignored\\; ${apt} xvfb`,
    `# ignored; ${apt} xvfb`,
  ]) assert.deepEqual([...aptPackages(script)], [], script);
  assert.deepEqual([...aptPackages(`${apt} --installed xvfb || ${apt} xauth`)], ["xauth"]);
  assert.deepEqual([...aptPackages(`echo "a;b"; ENV=1 ${apt} xvfb # test`)], ["xvfb"]);
});

test("the Linux smoke runtime check catches release-only omissions, cpu-narrow installs, echoed installs, wrong order, and drift", () => {
  const allRuntime = REQUIRED_SMOKE_RUNTIME_PACKAGES.join(" ");
  const makeWorkflow = ({ releaseInstall = `      - name: Install runtime\n        if: inputs.mode == 'release'\n        run: scripts/platform/linux/apt-install.sh ${allRuntime}\n`, ciPackages = `strace gcc ${allRuntime}`, releaseRun = "          scripts/ci/desktop.sh linux-smoke --package app.AppImage", extraSteps = "" } = {}) =>
    [
      "jobs:",
      "  test:",
      "    steps:",
      extraSteps.trimEnd(),
      "      - name: CI smoke",
      "        if: inputs.mode == 'ci' && matrix.cpu == 'x64'",
      "        run: |-",
      `          scripts/platform/linux/apt-install.sh ${ciPackages}`,
      "          scripts/ci/desktop.sh linux-smoke --app app",
      releaseInstall.trimEnd(),
      "      - name: Release smoke",
      "        if: inputs.mode == 'release'",
      "        run: |-",
      releaseRun,
      "",
    ].filter(Boolean).join("\n");

  const workflow = makeWorkflow();
  const release = "if: inputs.mode == 'release'";
  assert.deepEqual(smokeRuntimeProblems(workflow.replace(release, `if: "inputs.mode == 'release'"`)), []);
  assert.match(smokeRuntimeProblems(workflow.replace("if: inputs.mode == 'ci' && matrix.cpu == 'x64'", "if: success()")).join("\n"), /CI smoke.*unsupported/);
  const install = `scripts/platform/linux/apt-install.sh ${allRuntime}`;
  assert.match(smokeRuntimeProblems(workflow.replace(install, `scripts/platform/linux/apt-install.sh --installed ${allRuntime} || true`)).join("\n"), /Release smoke.*missing xvfb/);
  for (const condition of ["success()", "inputs.mode == 'release' || unknown", "(inputs.mode == 'release'", "${{ inputs.mode == 'release'", "inputs.mode == 'ci' && inputs.mode == 'release'"]) {
    const invalid = workflow.replace(release, `if: ${condition}`);
    assert.match(smokeRuntimeProblems(invalid).join("\n"), /Install runtime.*unsupported/, condition);
  }
  assert.deepEqual(smokeRuntimeProblems(workflow), []);
  assert.deepEqual(
    smokeRuntimeProblems(makeWorkflow({
      releaseInstall: `      - name: Install runtime\n        if: \${{ inputs.mode == 'release' }}\n        run: scripts/platform/linux/apt-install.sh ${allRuntime}\n`,
    })),
    [],
  );
  assert.match(smokeRuntimeProblems(makeWorkflow({ releaseInstall: "" })).join("\n"), /Release smoke.*missing xvfb.*mesa-vulkan-drivers/);
  assert.match(
    smokeRuntimeProblems(makeWorkflow({
      releaseInstall: `      - name: Install runtime\n        if: inputs.mode == 'release'\n        run: echo scripts/platform/linux/apt-install.sh ${allRuntime}\n`,
    })).join("\n"),
    /Release smoke.*missing xvfb/,
  );
  assert.match(
    smokeRuntimeProblems(makeWorkflow({
      releaseInstall: `      - name: Install runtime\n        if: inputs.mode == 'release' && matrix.cpu == 'x64'\n        run: scripts/platform/linux/apt-install.sh ${allRuntime}\n`,
    })).join("\n"),
    /Release smoke.*missing xvfb/,
  );
  assert.match(
    smokeRuntimeProblems(makeWorkflow({
      releaseInstall: "",
      releaseRun: `          scripts/ci/desktop.sh linux-smoke --package app.AppImage\n          scripts/platform/linux/apt-install.sh ${allRuntime}`,
    })).join("\n"),
    /Release smoke.*missing xvfb/,
  );
  assert.match(
    smokeRuntimeProblems(makeWorkflow({
      releaseInstall: `      - name: Install runtime\n        if: inputs.mode == 'release'\n        run: scripts/platform/linux/apt-install.sh ${REQUIRED_SMOKE_RUNTIME_PACKAGES.filter((p) => p !== "mesa-vulkan-drivers" && p !== "libxtst6").join(" ")}\n`,
    })).join("\n"),
    /missing mesa-vulkan-drivers, libxtst6/,
  );
  assert.match(
    smokeRuntimeProblems(makeWorkflow({ ciPackages: `strace gcc libextra-runtime0 ${allRuntime}` })).join("\n"),
    /missing runtime packages installed for ci \(CI smoke\): libextra-runtime0/,
  );
  assert.match(
    smokeRuntimeProblems(makeWorkflow({
      extraSteps: [
        "      - name: CI arm64 smoke",
        "        if: inputs.mode == 'ci' && matrix.cpu == 'arm64'",
        "        run: |-",
        `          scripts/platform/linux/apt-install.sh strace gcc libextra-runtime0 ${allRuntime}`,
        "          scripts/ci/desktop.sh linux-smoke --app app",
      ].join("\n"),
    })).join("\n"),
    /missing runtime packages installed for ci \(CI arm64 smoke\): libextra-runtime0/,
  );
  assert.match(
    smokeRuntimeProblems([
      "jobs:",
      "  test:",
      "    steps:",
      "      - name: Release-only runtime",
      "        if: inputs.mode == 'release'",
      `        run: scripts/platform/linux/apt-install.sh ${allRuntime}`,
      "      - name: CI smoke",
      "        if: inputs.mode == 'ci' && matrix.cpu == 'x64'",
      "        run: |-",
      "          scripts/ci/desktop.sh linux-smoke --app app",
      "      - name: Release smoke",
      "        if: inputs.mode == 'release'",
      "        run: |-",
      "          scripts/ci/desktop.sh linux-smoke --package app.AppImage",
      "",
    ].join("\n")).join("\n"),
    /CI smoke.*missing xvfb/,
  );
});
