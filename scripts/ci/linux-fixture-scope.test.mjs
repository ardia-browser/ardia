import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { REPO, scope, suiteFiles, triggerGlobs } from "./linux-fixture-scope.mjs";

const fake = new Map([
  ["engine/ardiacore-linux/tests/test_keys.py", "(REPO / 'crates/ardia-ui/src/keybindings.rs').read_text()"],
  ["engine/ardiacore-linux/tests/test_live.py", "state_live = REPO / 'crates/ardia-state/src/live'"],
  ["engine/ardiacore-linux/tests/test_blocker.py", "run(['node', '--test', TESTS / 'blocker_bridge.test.mjs'])"],
  ["engine/ardiacore-linux/tests/blocker_bridge.test.mjs", 'readFileSync(new URL("../../../crates/ardia-app/src/content_blocker/scripts.rs", import.meta.url))'],
  ["engine/ardiacore-linux/tests/orphan.mjs", 'readFileSync("crates/ardia-app/src/orphan.rs")'],
]);

const fakeGlobs = ["crates/ardia-ui/src/keybindings.rs", "crates/ardia-state/src/live/**", "crates/ardia-app/src/content_blocker/scripts.rs", "crates/ardia-app/src/orphan.rs", "engine/patches/**", "packages/*/package.json"];

test("a change whose only fixture inputs are crate sources runs just the fixture modules that read them", () => {
  assert.deepEqual(scope(["crates/ardia-ui/src/keybindings.rs", "crates/ardia-ui/src/unread.rs", "spec/notes.md", "third_party/gpui/gpui/src/app.rs"], fake, fakeGlobs), ["engine/ardiacore-linux/tests/test_keys.py"], "paths that don't start the workflow can't change a fixture");
  assert.deepEqual(scope(["crates/ardia-state/src/live/new_file.rs"], fake, fakeGlobs), ["engine/ardiacore-linux/tests/test_live.py"]);
  assert.deepEqual(scope(["crates/ardia-app/src/content_blocker/scripts.rs"], fake, fakeGlobs), ["engine/ardiacore-linux/tests/test_blocker.py"], "a helper's reader is the module that runs it");
});

test("any other fixture input runs every Linux engine fixture", () => {
  assert.equal(scope([], fake, fakeGlobs), null, "an unknown diff runs everything");
  assert.equal(scope(["crates/ardia-ui/src/keybindings.rs", "engine/patches/series"], fake, fakeGlobs), null);
  assert.equal(scope(["crates/ardia-ui/src/keybindings.rs", "packages/sync/package.json"], fake, fakeGlobs), null);
  assert.equal(scope(["crates/ardia-app/src/orphan.rs"], fake, fakeGlobs), null, "a helper no module runs can't be scoped");
  assert.equal(scope(["spec/notes.md"], fake, fakeGlobs), null, "nothing to pick falls back to everything");
});

test("real pull requests: macOS and UI crate changes run a few modules, engine, table, script and workflow changes run all", () => {
  const files = suiteFiles();
  const globs = triggerGlobs();
  assert.deepEqual(scope(["crates/ardia-engine/src/macos/bridge.mm", "crates/ardia-app/src/download.rs", ".agents/guides/gpui.md", "spec/control-socket.md"], files, globs), ["engine/ardiacore-linux/tests/test_cast.py"]);
  assert.deepEqual(
    scope(["crates/ardia-ui/src/sidebar/tab_switcher.rs", "crates/ardia-ui/src/window/browser_window.rs", "crates/ardia-ui/src/sidebar/mod.rs"], files, globs),
    ["engine/ardiacore-linux/tests/test_page_keys.py", "engine/ardiacore-linux/tests/test_switcher_keys.py"],
  );
  assert.deepEqual(scope(["crates/ardia-ui/src/window/browser_window.rs", "third_party/gpui/gpui/src/window.rs", "third_party/gpui/gpui_windows/src/directx_atlas.rs"], files, globs), ["engine/ardiacore-linux/tests/test_page_keys.py"]);
  assert.deepEqual(scope(["crates/ardia-app/src/content_blocker/scripts.rs"], files, globs), ["engine/ardiacore-linux/tests/test_site_controls.py"]);
  for (const path of [
    "engine/chromium/src/chrome/browser/ardia/pip/ac_pip_linux.cc",
    "engine/ardiacore-linux/src/ardia/linux/ac_linux_contract.h",
    "packages/ardiacore/prebuilt-engines-linux.tsv",
    "packages/ardiacore/prebuilt-engines-linux-arm64.tsv",
    "scripts/engine/linux-fixtures.sh",
    "scripts/ci/linux-fixture-scope.mjs",
    ".github/workflows/linux-engine-fixtures.yml",
  ]) {
    assert.equal(scope(["crates/ardia-engine/src/macos/bridge.mm", path], files, globs), null, `${path} runs every fixture`);
  }
});

function runner(t) {
  const root = mkdtempSync(join(tmpdir(), "linux-fixtures-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "scripts/engine"), { recursive: true });
  copyFileSync(join(REPO, "scripts/engine/linux-fixtures.sh"), join(root, "scripts/engine/linux-fixtures.sh"));
  const put = (path, text) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  };
  put("engine/ardiacore-linux/tests/helper.py", "VALUE = 1\n");
  put("engine/ardiacore-linux/tests/test_ok.py", "import unittest\nimport helper\nclass T(unittest.TestCase):\n    def test_it(self):\n        self.assertEqual(helper.VALUE, 1)\n");
  put("engine/patches/build/tests/test_fails.py", "import unittest\nclass T(unittest.TestCase):\n    def test_it(self):\n        self.fail('boom')\n");
  put("engine/ardiacore-linux/tests/ok.test.mjs", "import test from 'node:test';\ntest('ok', () => {});\n");
  for (const name of ["a", "b", "c"]) {
    put(`engine/ardiacore-linux/tests/test_alone_${name}.py`, "import os, pathlib, time, unittest\nLOCK = pathlib.Path(__file__).parent / 'running'\nclass T(unittest.TestCase):\n    def test_alone(self):\n        os.close(os.open(LOCK, os.O_CREAT | os.O_EXCL))\n        time.sleep(0.4)\n        LOCK.unlink()\n");
  }
  return (...args) => spawnSync("bash", [join(root, "scripts/engine/linux-fixtures.sh"), "--jobs", "2", "--logs", join(root, "logs"), ...args], { encoding: "utf8" });
}

test("linux-fixtures.sh --only runs just the listed modules, from the directory each suite runs in, and fails on any failure", (t) => {
  const run = runner(t);
  const ok = run("--only", "engine/ardiacore-linux/tests/test_ok.py,engine/ardiacore-linux/tests/ok.test.mjs");
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  assert.match(ok.stdout, /the 2 Linux engine fixture modules this change reaches passed/);
  const failed = run("--only", "engine/ardiacore-linux/tests/test_ok.py,engine/patches/build/tests/test_fails.py");
  assert.equal(failed.status, 1, failed.stdout + failed.stderr);
  assert.match(failed.stdout, /^failed: engine-patches-build-tests-test_fails\.py$/m);
  assert.equal(run("--only", "engine/ardiacore-linux/tests/missing.py").status, 64);
});

test("linux-fixtures.sh --only never runs more modules at once than --jobs allows", (t) => {
  const run = runner(t);
  const alone = ["a", "b", "c"].map((name) => `engine/ardiacore-linux/tests/test_alone_${name}.py`).join(",");
  const serial = run("--jobs", "1", "--only", alone);
  assert.equal(serial.status, 0, serial.stdout + serial.stderr);
  assert.match(serial.stdout, /the 3 Linux engine fixture modules this change reaches passed/);
  const together = run("--jobs", "3", "--only", alone);
  assert.equal(together.status, 1, "the probe modules do collide when three run at once, so the serial pass above proves the limit");
});

test("linux-fixtures.sh full mode runs chromium-ardia-tests modules in parallel across the unified pool", (t) => {
  const root = mkdtempSync(join(tmpdir(), "linux-fixtures-full-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "scripts/engine"), { recursive: true });
  copyFileSync(join(REPO, "scripts/engine/linux-fixtures.sh"), join(root, "scripts/engine/linux-fixtures.sh"));
  const put = (path, text) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  };
  for (const name of ["a", "b"]) {
    put(
      `engine/chromium/src/chrome/browser/ardia/tests/test_${name}.py`,
      "import pathlib, time, unittest\n"
      + `MINE = pathlib.Path(__file__).parent / 'started_${name}'\n`
      + `OTHER = pathlib.Path(__file__).parent / 'started_${name === "a" ? "b" : "a"}'\n`
      + "class T(unittest.TestCase):\n"
      + "    def test_parallel(self):\n"
      + "        MINE.write_text('1')\n"
      + "        deadline = time.monotonic() + 3.0\n"
      + "        while not OTHER.exists() and time.monotonic() < deadline:\n"
      + "            time.sleep(0.02)\n"
      + "        self.assertTrue(OTHER.exists())\n",
    );
  }
  const result = spawnSync("bash", [join(root, "scripts/engine/linux-fixtures.sh"), "--jobs", "2", "--logs", join(root, "logs")], { encoding: "utf8" });
  assert.equal(result.status, 0, result.stdout + result.stderr);
  assert.match(result.stdout, /all Linux engine fixtures passed \(shard 1 of 1\)/);
});
