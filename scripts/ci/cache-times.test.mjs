import "../lib/scratch-git.mjs";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  statSync,
  symlinkSync,
  utimesSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const REPO = fileURLToPath(new URL("../..", import.meta.url));
const SCRIPT = join(REPO, "scripts/ci/cache-times.py");
const BUILD_RS = join(REPO, "crates/engine/build.rs");
const CHROMIUM_DIR = "engine/chromium/src/chrome/browser/ardia";
const CORE_DIR = "engine/core/src/ardia/core";
const TABS_CC = `${CHROMIUM_DIR}/ac_tabs.cc`;
const NESTED_CC = `${CHROMIUM_DIR}/tests/nested/x.cc`;
const EXT_MM = `${CORE_DIR}/ardiacore_tab_extensions.mm`;
const RENDERER_MM = `${CORE_DIR}/renderer/r.mm`;
const HEADER = `${CORE_DIR}/public/ArdiaCore.h`;
const BASE = 1_700_000_000;
const BUMP = BASE + 500;

function parseRustStringArray(source, name) {
  const match = source.match(new RegExp(`const ${name}: \\[&str; \\d+\\] = \\[([^\\]]+)\\];`));
  assert.ok(match, `missing ${name} in crates/engine/build.rs`);
  return [...match[1].matchAll(/"([^"]*)"/g)].map((item) => item[1]);
}

function pyJson(code, cwd = REPO) {
  return JSON.parse(execFileSync("python3", ["-I", "-c", code], { cwd, encoding: "utf8" }));
}

function runCacheTimes(cwd, ...args) {
  return execFileSync("python3", ["-I", SCRIPT, ...args], { cwd, encoding: "utf8" });
}

function writeRepoFile(root, rel, content) {
  const full = join(root, rel);
  mkdirSync(dirname(full), { recursive: true });
  writeFileSync(full, content);
}

function git(cwd, ...args) {
  return execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: "t",
      GIT_AUTHOR_EMAIL: "t@t",
      GIT_COMMITTER_NAME: "t",
      GIT_COMMITTER_EMAIL: "t@t",
    },
  }).trim();
}

function initFixtureRepo() {
  const root = mkdtempSync(join(tmpdir(), "cache-times-services-"));
  const repo = join(root, "repo");
  mkdirSync(repo, { recursive: true });
  writeRepoFile(repo, "Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["crates/engine", "crates/other"]\n');
  writeRepoFile(repo, "crates/engine/Cargo.toml", '[package]\nname = "engine"\nversion = "0.1.0"\nedition = "2021"\n');
  writeRepoFile(repo, "crates/engine/src/lib.rs", "pub fn engine() -> u32 { 1 }\n");
  writeRepoFile(repo, "crates/other/Cargo.toml", '[package]\nname = "other"\nversion = "0.1.0"\nedition = "2021"\n');
  writeRepoFile(repo, "crates/other/src/lib.rs", "pub fn other() -> u32 { 1 }\n");
  writeRepoFile(repo, TABS_CC, "AC_ENGINE_CALL(ac_tabs_list)\nint tabs() { return 1; }\n");
  writeRepoFile(repo, NESTED_CC, "int nested() { return 1; }\n");
  writeRepoFile(repo, EXT_MM, "int ext() { return 1; }\n");
  writeRepoFile(repo, RENDERER_MM, "AC_ENGINE_CALL(ac_renderer)\nint r() { return 1; }\n");
  writeRepoFile(repo, HEADER, "int header_v1();\n");
  git(repo, "init", "-q");
  git(repo, "add", "-A");
  git(repo, "commit", "-qm", "base");
  return { root, repo };
}

function stampAll(repo, seconds) {
  const tracked = git(repo, "ls-files").split("\n").filter(Boolean);
  const dirs = new Set();
  for (const rel of tracked) {
    utimesSync(join(repo, rel), seconds, seconds);
    let current = dirname(rel);
    while (current && current !== ".") {
      dirs.add(current);
      current = dirname(current);
    }
  }
  for (const rel of [...dirs].sort((a, b) => b.length - a.length)) {
    utimesSync(join(repo, rel), seconds, seconds);
  }
}

function mtimeSec(repo, rel) {
  return Math.floor(statSync(join(repo, rel)).mtimeMs / 1000);
}

test("cache-times.py matches crates/engine/build.rs service registry contract", () => {
  const buildRs = readFileSync(BUILD_RS, "utf8");
  const buildMacros = parseRustStringArray(buildRs, "SERVICE_MACROS");
  const buildSources = parseRustStringArray(buildRs, "SERVICE_SOURCES");
  assert.match(buildRs, /ext == "cc" \|\| ext == "mm"/);
  const exported = pyJson(
    `import importlib.util, json; spec = importlib.util.spec_from_file_location("ct", ${JSON.stringify(SCRIPT)}); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); print(json.dumps({"macros": list(m.SERVICE_MACROS), "sources": list(m.SERVICE_SOURCES), "extensions": list(m.SERVICE_EXTENSIONS), "engine_dir": m.ENGINE_PACKAGE_DIR}))`,
  );
  assert.deepEqual(exported.macros, buildMacros);
  assert.deepEqual(exported.sources, buildSources);
  assert.deepEqual(exported.extensions, [".cc", ".mm"]);
  assert.equal(exported.engine_dir, "crates/engine");
});

test("cache-times.py restores non-service engine edits and invalidates service or header changes", (t) => {
  const { root, repo } = initFixtureRepo();
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const baseSha = git(repo, "rev-parse", "HEAD");
  const baseReceipt = join(root, "base.json");
  stampAll(repo, BASE);
  runCacheTimes(repo, "record", baseSha, baseReceipt);
  const recorded = JSON.parse(readFileSync(baseReceipt, "utf8"));
  assert.ok(recorded[CHROMIUM_DIR][0].startsWith("engine-services-dir:v1:"));
  assert.ok(recorded[`${CHROMIUM_DIR}/tests`][0].startsWith("engine-services-dir:v1:"));
  assert.ok(recorded[`${CHROMIUM_DIR}/tests/nested`][0].startsWith("engine-services-dir:v1:"));
  assert.ok(recorded[CORE_DIR][0].startsWith("engine-services-dir:v1:"));
  assert.ok(recorded[`${CORE_DIR}/renderer`][0].startsWith("engine-services-dir:v1:"));
  assert.ok(recorded[`${CORE_DIR}/public`][0].startsWith("engine-services-dir:v1:"));
  assert.ok(recorded[TABS_CC][0].startsWith("engine-services-file:v1:"));
  assert.ok(recorded[NESTED_CC][0].startsWith("engine-services-file:v1:"));
  assert.ok(recorded[EXT_MM][0].startsWith("engine-services-file:v1:"));
  assert.ok(recorded[RENDERER_MM][0].startsWith("engine-services-file:v1:"));
  assert.ok(recorded[HEADER][0].startsWith("100644 blob "));
  assert.ok(recorded["crates/engine/src/lib.rs"][0].startsWith("100644 blob "));

  const commitAndRestore = (mutate, receipt = baseReceipt) => {
    mutate();
    git(repo, "add", "-A");
    git(repo, "commit", "-qm", "change");
    stampAll(repo, BUMP);
    const sha = git(repo, "rev-parse", "HEAD");
    runCacheTimes(repo, "restore", sha, receipt);
    return sha;
  };

  const resetToBase = () => {
    git(repo, "reset", "--hard", baseSha);
    git(repo, "clean", "-fdq");
  };

  commitAndRestore(() => {
    writeRepoFile(repo, EXT_MM, "int ext() { return 2; }\n");
  });
  assert.equal(mtimeSec(repo, EXT_MM), BASE);
  assert.equal(mtimeSec(repo, CORE_DIR), BASE);

  resetToBase();
  commitAndRestore(() => {
    writeRepoFile(repo, TABS_CC, "AC_ENGINE_CALL(  ac_tabs_list)\r\nint tabs() { return 2; }\r\n");
  });
  assert.equal(mtimeSec(repo, TABS_CC), BASE);
  assert.equal(mtimeSec(repo, CHROMIUM_DIR), BASE);

  resetToBase();
  commitAndRestore(() => {
    writeRepoFile(repo, NESTED_CC, "int nested() { return 2; }\n");
    writeRepoFile(repo, RENDERER_MM, "AC_ENGINE_CALL(ac_renderer)\nint r() { return 2; }\n");
  });
  for (const rel of [
    NESTED_CC,
    `${CHROMIUM_DIR}/tests/nested`,
    `${CHROMIUM_DIR}/tests`,
    CHROMIUM_DIR,
    RENDERER_MM,
    `${CORE_DIR}/renderer`,
    CORE_DIR,
  ]) {
    assert.equal(mtimeSec(repo, rel), BASE, rel);
  }

  resetToBase();
  const crFile = `${CORE_DIR}/cr_line.cc`;
  writeRepoFile(repo, crFile, "// note\rAC_ENGINE_CALL(ac_cr_hidden)\n");
  git(repo, "add", "-A");
  git(repo, "commit", "-qm", "bare-cr");
  const crSha = git(repo, "rev-parse", "HEAD");
  const crReceipt = join(root, "cr.json");
  stampAll(repo, BASE);
  runCacheTimes(repo, "record", crSha, crReceipt);
  const crData = JSON.parse(readFileSync(crReceipt, "utf8"));
  assert.equal(crData[crFile][0], recorded[EXT_MM][0]);
  assert.equal(crData[CORE_DIR][0], recorded[CORE_DIR][0]);
  commitAndRestore(() => {
    writeRepoFile(repo, crFile, "// note\nAC_ENGINE_CALL(ac_cr_hidden)\n");
  }, crReceipt);
  assert.equal(mtimeSec(repo, crFile), BUMP);
  assert.equal(mtimeSec(repo, CORE_DIR), BUMP);

  resetToBase();
  commitAndRestore(() => {
    writeRepoFile(repo, `${CORE_DIR}/helper.cc`, "int helper() { return 3; }\n");
  });
  assert.equal(mtimeSec(repo, CORE_DIR), BASE);
  assert.equal(mtimeSec(repo, `${CORE_DIR}/helper.cc`), BUMP);

  resetToBase();
  commitAndRestore(() => {
    writeRepoFile(repo, HEADER, "int header_v2();\n");
  });
  assert.equal(mtimeSec(repo, HEADER), BUMP);
  assert.equal(mtimeSec(repo, CORE_DIR), BASE);

  resetToBase();
  commitAndRestore(() => {
    writeRepoFile(repo, EXT_MM, "AC_PROFILE_CALL(ac_new_profile)\nint ext() { return 2; }\n");
  });
  assert.equal(mtimeSec(repo, EXT_MM), BUMP);
  assert.equal(mtimeSec(repo, CORE_DIR), BUMP);

  resetToBase();
  commitAndRestore(() => {
    writeRepoFile(repo, `${CORE_DIR}/sub/new_service.cc`, "AC_ARGS_CALL(ac_nested_args)\n");
  });
  assert.equal(mtimeSec(repo, CORE_DIR), BUMP);

  resetToBase();
  commitAndRestore(() => {
    writeRepoFile(repo, TABS_CC, "int tabs() { return 1; }\n");
  });
  assert.equal(mtimeSec(repo, TABS_CC), BUMP);
  assert.equal(mtimeSec(repo, CHROMIUM_DIR), BUMP);

  resetToBase();
  const nonUtf8Sha = commitAndRestore(() => {
    writeRepoFile(repo, `${CORE_DIR}/bad.cc`, Buffer.from([0xff, 0xfe, ...Buffer.from("\nAC_ENGINE_CALL(ac_after_bad)\n")]));
  });
  assert.equal(mtimeSec(repo, CORE_DIR), BASE);
  const nonUtf8Receipt = join(root, "non-utf8.json");
  runCacheTimes(repo, "record", nonUtf8Sha, nonUtf8Receipt);
  const nonUtf8Data = JSON.parse(readFileSync(nonUtf8Receipt, "utf8"));
  assert.equal(nonUtf8Data[CORE_DIR][0], recorded[CORE_DIR][0]);
  assert.equal(nonUtf8Data[`${CORE_DIR}/bad.cc`][0], recorded[EXT_MM][0]);

  resetToBase();
  const legacyReceipt = join(root, "legacy.json");
  const rawTree = `040000 tree ${git(repo, "rev-parse", `HEAD:${CORE_DIR}`)}`;
  const rawBlob = `100644 blob ${git(repo, "rev-parse", `HEAD:${EXT_MM}`)}`;
  writeFileSync(
    legacyReceipt,
    JSON.stringify({
      ...recorded,
      [CORE_DIR]: [rawTree, BASE * 1_000_000_000],
      [EXT_MM]: [rawBlob, BASE * 1_000_000_000],
    }),
  );
  stampAll(repo, BUMP);
  runCacheTimes(repo, "restore", baseSha, legacyReceipt);
  assert.equal(mtimeSec(repo, CORE_DIR), BASE);
  assert.equal(mtimeSec(repo, EXT_MM), BASE);
  commitAndRestore(() => {
    writeRepoFile(repo, EXT_MM, "int ext() { return 99; }\n");
  }, legacyReceipt);
  assert.equal(mtimeSec(repo, CORE_DIR), BUMP);
  assert.equal(mtimeSec(repo, EXT_MM), BUMP);

  resetToBase();
  writeRepoFile(repo, "crates/engine/target-file.cc", "AC_ENGINE_CALL(ac_outside)\n");
  symlinkSync("../../../../../crates/engine/target-file.cc", join(repo, `${CORE_DIR}/linked.cc`));
  git(repo, "add", "-A");
  git(repo, "commit", "-qm", "symlink");
  const symlinkSha = git(repo, "rev-parse", "HEAD");
  const symlinkReceipt = join(root, "symlink.json");
  runCacheTimes(repo, "record", symlinkSha, symlinkReceipt);
  const symlinkData = JSON.parse(readFileSync(symlinkReceipt, "utf8"));
  assert.ok(symlinkData[CORE_DIR][0].startsWith("040000 tree "));
  assert.ok(symlinkData[EXT_MM][0].startsWith("100644 blob "));

  resetToBase();
  const scopedReceipt = join(root, "scoped.json");
  runCacheTimes(repo, "record", baseSha, scopedReceipt, "--crates", "other");
  const scopedData = JSON.parse(readFileSync(scopedReceipt, "utf8"));
  assert.ok(scopedData["crates/other/src/lib.rs"]);
  assert.equal(scopedData["crates/engine/src/lib.rs"], undefined);
  assert.equal(scopedData[CORE_DIR], undefined);
  assert.equal(scopedData[CHROMIUM_DIR], undefined);
  assert.equal(scopedData[EXT_MM], undefined);
  assert.equal(scopedData[TABS_CC], undefined);

  const agreement = pyJson(
    `import importlib.util, json
spec = importlib.util.spec_from_file_location("ct", ${JSON.stringify(SCRIPT)})
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
digest = ${JSON.stringify(recorded[CORE_DIR][0])}
legacy = ${JSON.stringify(rawTree)}
print(json.dumps({
    "mixed": m.agreed_times([{${JSON.stringify(CORE_DIR)}: [digest, 100]}, {${JSON.stringify(CORE_DIR)}: [legacy, 200]}]),
    "same": m.agreed_times([{${JSON.stringify(CORE_DIR)}: [digest, 100]}, {${JSON.stringify(CORE_DIR)}: [digest, 200]}]),
}))`,
  );
  assert.deepEqual(agreement.mixed, {});
  assert.deepEqual(agreement.same, { [CORE_DIR]: [recorded[CORE_DIR][0], 200] });
});
