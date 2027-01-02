import assert from "node:assert/strict";
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { testFolder } from "../lib/test-folder.mjs";

const SCRIPT_PATH = fileURLToPath(new URL("./core-smoke.sh", import.meta.url));
const bash = { skip: process.platform === "win32" && "drives bash scripts" };
const REAL_PYTHON = process.platform === "win32" ? "" : spawnSync("/bin/bash", ["--norc", "-c", "command -v python3"], { encoding: "utf8" }).stdout.trim();

function writeStub(dir, name, code) {
  const path = join(dir, name);
  writeFileSync(path, `#!${REAL_PYTHON}\n${code}\n`);
  chmodSync(path, 0o755);
  return path;
}

function setupHarness(failTarget = "") {
  const dir = testFolder("core-smoke-");
  const bin = join(dir, "bin");
  const state = join(dir, "state");
  const target = join(dir, "target");
  mkdirSync(bin, { recursive: true });
  mkdirSync(state, { recursive: true });
  mkdirSync(join(target, "release"), { recursive: true });

  writeStub(bin, "cargo", `
import os, pathlib, sys
state = pathlib.Path(os.environ["HARNESS_STATE"])
(state / "cargo-args").write_text(" ".join(sys.argv[1:]))
(state / "cargo-done").write_text("1")
`);

  const barrierBody = `
import os, pathlib, sys, time
state = pathlib.Path(os.environ["HARNESS_STATE"])
assert (state / "cargo-done").is_file(), "cargo build must finish before parallel jobs"
assert os.environ.get("ARDIA_IMPORT_FFI_PREBUILT") == "1", "ARDIA_IMPORT_FFI_PREBUILT must be 1"
name = sys.argv[0].rsplit("/", 1)[-1]
if name == "python3":
    label = pathlib.Path(sys.argv[2]).name
elif "-o" in sys.argv:
    out = sys.argv[sys.argv.index("-o") + 1]
    label = pathlib.Path(out).name
    pathlib.Path(out).write_text("#!/bin/sh\\necho 'ran " + label + "'\\n")
    os.chmod(out, 0o755)
else:
    sys.exit(0)
marker = state / f"started-{label}"
marker.write_text("1")
deadline = time.monotonic() + 5.0
while time.monotonic() < deadline:
    started = list(state.glob("started-*"))
    if len(started) >= 7:
        break
    time.sleep(0.01)
count = len(list(state.glob("started-*")))
(state / f"overlap-{label}").write_text(str(count))
print(f"job={label} overlap={count}")
if os.environ.get("HARNESS_FAIL") == label:
    print(f"boom={label}", file=sys.stderr)
    sys.exit(7)
`;

  writeStub(bin, "python3", barrierBody);
  writeStub(bin, "cc", barrierBody);
  writeStub(bin, "c++", barrierBody);

  return { dir, bin, state, target, failTarget };
}

test("core-smoke runs all seven post-build checks concurrently after cargo build and exports prebuilt flag", bash, () => {
  const { bin, state, target } = setupHarness();
  const res = spawnSync("/bin/bash", ["--norc", SCRIPT_PATH], {
    env: {
      PATH: `${bin}:${process.env.PATH}`,
      CARGO_TARGET_DIR: target,
      RUNNER_TEMP: state,
      HARNESS_STATE: state,
      HARNESS_FAIL: "",
    },
    encoding: "utf8",
  });
  assert.equal(res.status, 0, res.stdout + res.stderr);
  assert.equal(readFileSync(join(state, "cargo-args"), "utf8"), "build --locked --release -p engine-ffi -p import-ffi");
  const expected = [
    "test_import_netscape.py",
    "test_import_bookmarks.py",
    "test_linux_sync.py",
    "smoke-c",
    "import_smoke-c",
    "smoke-cpp",
    "import_smoke-cpp",
  ];
  for (const label of expected) {
    assert.equal(readFileSync(join(state, `overlap-${label}`), "utf8"), "7", `${label} did not overlap all 7 jobs`);
    assert.match(res.stdout, new RegExp(`job=${label} overlap=7`));
  }
  for (const binary of ["smoke-c", "import_smoke-c", "smoke-cpp", "import_smoke-cpp"]) {
    assert.match(res.stdout, new RegExp(`ran ${binary}`));
  }
});

test("core-smoke waits for every job, prints failing output, and exits non-zero", bash, () => {
  const { bin, state, target } = setupHarness("test_linux_sync.py");
  const res = spawnSync("/bin/bash", ["--norc", SCRIPT_PATH], {
    env: {
      PATH: `${bin}:${process.env.PATH}`,
      CARGO_TARGET_DIR: target,
      RUNNER_TEMP: state,
      HARNESS_STATE: state,
      HARNESS_FAIL: "test_linux_sync.py",
    },
    encoding: "utf8",
  });
  assert.equal(res.status, 7, res.stdout + res.stderr);
  assert.match(res.stdout, /boom=test_linux_sync\.py/);
  assert.match(res.stdout, /job=test_import_netscape\.py overlap=7/);
  assert.match(res.stdout, /ran import_smoke-cpp/);
});

test("core-smoke keeps column-0 import crosscheck lines and sets prebuilt flag after cargo build", () => {
  const source = readFileSync(SCRIPT_PATH, "utf8");
  const buildIdx = source.indexOf("cargo build --locked --release -p engine-ffi -p import-ffi");
  const flagIdx = source.indexOf("export ARDIA_IMPORT_FFI_PREBUILT=1");
  assert.ok(buildIdx >= 0 && flagIdx > buildIdx);
  const lines = source.split("\n");
  assert.ok(lines.some((line) => /^ARDIA_REQUIRE_IMPORT_CROSSCHECK=rust,linux python3 -I crates\/import-core\/tests\/import-netscape\/test_import_netscape\.py -v\b/.test(line)));
  assert.ok(lines.some((line) => /^ARDIA_REQUIRE_IMPORT_CROSSCHECK=rust python3 -I crates\/import-core\/tests\/import-bookmarks\/test_import_bookmarks\.py -v\b/.test(line)));
  assert.ok(lines.some((line) => /^ARDIA_REQUIRE_LINUX_CROSSCHECK=1 python3 -I crates\/import-core\/tests\/linux-sync\/test_linux_sync\.py -v\b/.test(line)));
});

test("import crosscheck parallel loops isolate worker timeouts per subTest", bash, () => {
  const pyScript = `
import importlib.util, json, subprocess, sys, unittest

mod_path, kind = sys.argv[1], sys.argv[2]
spec = importlib.util.spec_from_file_location("mod", mod_path)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)

orig_cases = mod.cases
try:
    if kind == "bookmarks":
        mod.cases = lambda: [
            {"name": "case-timeout", "files": {"Bookmarks": {"text": "timeout"}}, "expect": {"ok": []}},
            {"name": "case-mismatch", "files": {"Bookmarks": {"text": "mismatch"}}, "expect": {"ok": []}},
        ]
    else:
        mod.cases = lambda: [
            {"name": "case-timeout", "file": {"text": "timeout"}, "expect": {"ok": []}},
            {"name": "case-mismatch", "file": {"text": "mismatch"}, "expect": {"ok": []}},
        ]

    class FakeVector(mod.CrossCheck, unittest.TestCase):
        platform = "rust"
        def _run_case(self, payload):
            text = payload.get("Bookmarks", {}).get("text") if kind == "bookmarks" else payload.get("text")
            if text == "timeout":
                raise subprocess.TimeoutExpired(["fake"], 600)
            return (0, b'{"error": "mismatch"}', b"")

    vec_res = unittest.TestResult()
    FakeVector("test_every_vector_matches_this_platforms_recorded_answer").run(vec_res)
    assert len(vec_res.errors) == 1, vec_res.errors
    assert "case-timeout" in str(vec_res.errors[0][0]), vec_res.errors[0][0]
    assert "TimeoutExpired" in vec_res.errors[0][1], vec_res.errors[0][1]
    assert len(vec_res.failures) == 1, vec_res.failures
    assert "case-mismatch" in str(vec_res.failures[0][0]), vec_res.failures[0][0]
finally:
    mod.cases = orig_cases

class FakeHostile(mod.HostileInputsThroughTheCAbi):
    def _run_hostile(self, entry):
        if entry["id"] == "hostile-timeout":
            raise subprocess.TimeoutExpired(["fake"], 120)
        if entry["id"] == "hostile-mismatch":
            out = b'{"ok": {"type": "folder", "title": "wrong", "children": []}}'
            return ("a", 0, out) if kind == "bookmarks" else (0, out)
        out = json.dumps(mod.hostile_tree("a")).encode()
        return ("a", 0, out) if kind == "bookmarks" else (0, out)

tc = FakeHostile("test_every_hostile_value_reaches_the_tree_verbatim_or_not_at_all")
if kind == "bookmarks":
    tc.values = [
        {"id": "hostile-timeout", "json": '"a"'},
        {"id": "hostile-mismatch", "json": '"a"'},
        *[{"id": f"hostile-ok-{i}", "json": '"a"'} for i in range(79)],
    ]
else:
    tc.values = [
        {"id": "hostile-timeout", "text": "a"},
        {"id": "hostile-mismatch", "text": "a"},
        *[{"id": f"hostile-ok-{i}", "text": "a"} for i in range(79)],
    ]
hostile_res = unittest.TestResult()
tc.run(hostile_res)
assert len(hostile_res.errors) == 1, hostile_res.errors
assert "hostile-timeout" in str(hostile_res.errors[0][0]), hostile_res.errors[0][0]
assert "TimeoutExpired" in hostile_res.errors[0][1], hostile_res.errors[0][1]
assert len(hostile_res.failures) == 1, hostile_res.failures
assert "hostile-mismatch" in str(hostile_res.failures[0][0]), hostile_res.failures[0][0]
`;

  const modules = [
    [fileURLToPath(new URL("../../crates/import-core/tests/import-bookmarks/test_import_bookmarks.py", import.meta.url)), "bookmarks"],
    [fileURLToPath(new URL("../../crates/import-core/tests/import-netscape/test_import_netscape.py", import.meta.url)), "netscape"],
  ];

  for (const [modulePath, kind] of modules) {
    const res = spawnSync(REAL_PYTHON, ["-I", "-c", pyScript, modulePath, kind], { encoding: "utf8" });
    assert.equal(res.status, 0, `${kind}: ${res.stdout}${res.stderr}`);
  }
});
