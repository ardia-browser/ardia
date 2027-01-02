import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, readCode, sync } from "../../../scripts/lib/gpui-source.mjs";

const squash = (code) => (code ?? "").replace(/\s+/g, "");

const DRIVE_FLUSH = new RegExp([
  String.raw`^\{?letdone=unsafe\{libc::fcntl\(file\.as_raw_fd\(\),libc::F_FULLFSYNC\)\};`,
  String.raw`ifdone!=-1\{returnOk\(\(\)\);\}`,
  String.raw`letproblem=io::Error::last_os_error\(\);`,
  String.raw`letrefused=problem\.raw_os_error\(\)\.is_some_and\(full_flush_may_fall_back\);`,
  String.raw`if!refused\|\|file\.metadata\(\)\?\.is_dir\(\)\{returnErr\(problem\);\}`,
  String.raw`plain_fsync\(file\)\}?$`,
].join(""));

function flushIssues(source) {
  const code = maskLiterals(production(source));
  const issues = [];
  const full = squash(functionBody(code, "full_fsync"));
  if (!/^\{?ifcfg!\(test\)\{returnplain_fsync\(file\);?\}drive_fsync\(file\)\}?$/.test(full))
    issues.push("full_fsync must use drive_fsync in every build except this crate's unit tests");
  const drive = squash(functionBody(code, "drive_fsync"));
  if (!DRIVE_FLUSH.test(drive))
    issues.push("drive_fsync must ask for F_FULLFSYNC and use plain_fsync only for a file on a volume that refused it");
  return issues;
}

test("Sync on a Mac flushes to the drive everywhere but in its own unit tests", () => {
  const source = readCode(`${sync}/store/durable/macos.rs`);
  assert.deepEqual(flushIssues(source), []);
  for (const [from, to] of [
    ["cfg!(test)", "cfg!(debug_assertions)"],
    ["cfg!(test)", "cfg!(any(test, feature = \"test-hooks\"))"],
    ["cfg!(test)", "true"],
    ["    drive_fsync(file)\n", "    plain_fsync(file)\n"],
    ["libc::F_FULLFSYNC", "libc::F_BARRIERFSYNC"],
    ["problem.raw_os_error().is_some_and(full_flush_may_fall_back)", "true"],
    ["if done != -1", "if done == -1"],
    ["!refused || file.metadata()?.is_dir()", "!refused"],
  ]) {
    assert.ok(source.includes(from), from);
    assert.notDeepEqual(flushIssues(source.replace(from, to)), [], `${from} -> ${to}`);
  }
});
