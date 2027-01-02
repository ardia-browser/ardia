import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read } from "../../../scripts/lib/gpui-source.mjs";

const RAW_FS_CALL = /\b(?:std::)?fs::(?:read_to_string|read|write)\s*\(|\b(?:std::fs::)?File::(?:open|create)\s*\(/g;

function rawMarkerIo(code) {
  return [...maskLiterals(code).matchAll(RAW_FS_CALL)].map(([call]) => call.trim());
}

function readerIssues(code) {
  const issues = [];
  const readWithRemove = functionBody(code, "read_with_remove") ?? "";
  if (!/\bLinks::Refuse\b/.test(readWithRemove)) issues.push("read_with_remove must pass Links::Refuse");
  if (!/\bMAX_EXIT_MARKER_BYTES\b/.test(readWithRemove)) issues.push("read_with_remove must bound reads with MAX_EXIT_MARKER_BYTES");
  const readOpened = functionBody(code, "read_opened") ?? "";
  if (!/\bis_link_error\s*\(/.test(readOpened)) issues.push("read_opened must classify link errors with is_link_error");
  if (!/!meta\.is_file\(\)\s*\|\|\s*meta\.len\(\)\s*>\s*limit/.test(readOpened)) issues.push("read_opened must reject non-regular or oversized files");
  const readStream = functionBody(code, "read_stream") ?? "";
  if (!/\.take\(\s*limit\.saturating_add\(1\)\s*\)/.test(readStream)) issues.push("read_stream must cap reads with take(limit.saturating_add(1))");
  const readWith = functionBody(code, "read_with") ?? "";
  if (!/\bbytes\.filter\(\|_\| removed\)\?/.test(readWith)) issues.push("read_with must carry bytes only after remove succeeds");
  return issues;
}

function writerIssues(code) {
  const issues = [];
  const createStaged = functionBody(code, "create_staged") ?? "";
  if (!/\bnew_private_file\s*\(/.test(createStaged)) issues.push("create_staged must create private files with new_private_file");
  const writeWith = functionBody(code, "write_with") ?? "";
  if (!/\bmarker\.len\(\)\s*>\s*MAX_EXIT_MARKER_BYTES\b/.test(writeWith)) issues.push("write_with must reject markers larger than MAX_EXIT_MARKER_BYTES");
  if ((writeWith.match(/\brollback_staged\s*\(/g) ?? []).length < 2) issues.push("write_with must roll back staged files on write and publish failures");
  const writeFile = functionBody(code, "write_file") ?? "";
  if (!/\bdurable::rename\s*\(/.test(writeFile)) issues.push("write_file must publish via durable::rename");
  return issues;
}

function parserIssues(code) {
  const issues = [];
  const encode = functionBody(code, "exit_marker") ?? "";
  if (!/\bMAX_EXIT_MARKER_BYTES\b/.test(encode)) issues.push("exit_marker must enforce MAX_EXIT_MARKER_BYTES");
  if (!/\bchar::is_whitespace\b/.test(encode)) issues.push("exit_marker must reject whitespace in epochs");
  const decode = functionBody(code, "read_exit_marker") ?? "";
  if (!/\bMAX_EXIT_MARKER_BYTES\b/.test(decode)) issues.push("read_exit_marker must enforce MAX_EXIT_MARKER_BYTES");
  if (!/\bchar::is_whitespace\b/.test(decode)) issues.push("read_exit_marker must reject Unicode whitespace in epochs");
  if (/parts\.next\(\)\?\s*==\s*"1"/.test(decode) || !/match\s+parts\.next\(\)\?\s*\{\s*"0"\s*=>\s*false,\s*"1"\s*=>\s*true,\s*_\s*=>\s*return\s+None,?\s*\}/.test(decode)) {
    issues.push("read_exit_marker must strictly accept only 0 or 1");
  }
  if (!/\bparts\.next\(\)\.is_some\(\)/.test(decode)) issues.push("read_exit_marker must reject trailing tokens");
  return issues;
}

function wiringIssues(code) {
  const issues = [];
  const launched = functionBody(code, "launched") ?? "";
  if (!/\bmarker::read_file\s*\(/.test(launched)) issues.push("launched must read through marker::read_file");
  const quitting = functionBody(code, "quitting") ?? "";
  if (!/\bmarker::write_file\s*\(/.test(quitting)) issues.push("quitting must write through marker::write_file");
  return issues;
}

test("profile-exit marker uses bounded symlink-refusing I/O and strict parsing (#20261)", () => {
  const expectCode = production(read("crates/profile/src/expect.rs"));
  const markerCode = production(read("crates/profile/src/expect/marker.rs"));
  const frustrationCode = production(read("crates/profile/src/expect/frustration.rs"));
  const stuckNoteCode = production(read("crates/profile/src/stuck_note.rs"));

  assert.deepEqual(rawMarkerIo(expectCode), []);
  assert.deepEqual(rawMarkerIo(markerCode), []);
  assert.deepEqual(rawMarkerIo(stuckNoteCode), []);
  assert.deepEqual(wiringIssues(expectCode), []);
  assert.deepEqual(readerIssues(markerCode), []);
  assert.deepEqual(writerIssues(markerCode), []);
  assert.deepEqual(parserIssues(frustrationCode), []);
});

test("the profile-exit marker invariant rejects unsafe I/O and lax parsing", () => {
  assert.ok(rawMarkerIo("std::fs::read_to_string(&path)").length > 0);
  assert.ok(rawMarkerIo("fs::write(path, marker)").length > 0);
  assert.ok(rawMarkerIo("File::open(path)").length > 0);
  assert.deepEqual(rawMarkerIo('let note = "std::fs::write(path, marker)";'), []);

  const goodReader = `
fn read_with_remove(path: &Path, now_ms: u64, remove: fn(&Path) -> io::Result<()>) {
    read_opened(open_file(path, Links::Refuse), MAX_EXIT_MARKER_BYTES as u64);
}
fn read_opened(opened: Opened, limit: u64) {
    if is_link_error(&problem) { return Rejected; }
    if !meta.is_file() || meta.len() > limit { return Rejected; }
}
fn read_stream(reader: impl Read, capacity: usize, limit: u64) {
    reader.take(limit.saturating_add(1)).read_to_end(&mut bytes);
}
fn read_with() {
    let bytes = bytes.filter(|_| removed)?;
}`;
  assert.deepEqual(readerIssues(goodReader), []);
  assert.ok(readerIssues(goodReader.replace("Links::Refuse", "Links::Follow")).length > 0);
  assert.ok(readerIssues(goodReader.replace("!meta.is_file() || ", "")).length > 0);
  assert.ok(readerIssues(goodReader.replace(".take(limit.saturating_add(1))", "")).length > 0);

  const goodWriter = `
fn create_staged() {
    new_private_file(&staged);
}
fn write_with() {
    if marker.len() > MAX_EXIT_MARKER_BYTES { return Err(e); }
    rollback_staged(staged, cause, remove);
    rollback_staged(staged, cause, remove);
}
fn write_file() {
    durable::rename(file, staged, target);
}`;
  assert.deepEqual(writerIssues(goodWriter), []);
  assert.ok(writerIssues(goodWriter.replace("new_private_file", "File::create")).length > 0);
  assert.ok(writerIssues(goodWriter.replace("durable::rename", "std::fs::rename")).length > 0);
  assert.ok(writerIssues(goodWriter.replace("if marker.len() > MAX_EXIT_MARKER_BYTES", "if false")).length > 0);

  const goodParser = `
fn exit_marker(quit_ms: u64, stuck: bool, epoch: &str) {
    if epoch.len() > MAX_EXIT_MARKER_BYTES || epoch.contains(char::is_whitespace) { return None; }
}
fn read_exit_marker(marker: &str, now_ms: u64) {
    if marker.len() > MAX_EXIT_MARKER_BYTES { return None; }
    let stuck = match parts.next()? { "0" => false, "1" => true, _ => return None };
    if parts.next().is_some() || epoch.contains(char::is_whitespace) { return None; }
}`;
  assert.deepEqual(parserIssues(goodParser), []);
  assert.ok(parserIssues(goodParser.replace('match parts.next()? { "0" => false, "1" => true, _ => return None }', 'parts.next()? == "1"')).length > 0);
  assert.ok(parserIssues(goodParser.replace("parts.next().is_some() || ", "")).length > 0);
  assert.ok(parserIssues(goodParser.replaceAll("MAX_EXIT_MARKER_BYTES", "usize::MAX")).length > 0);

  const goodWiring = `
fn launched() { marker::read_file(&path, now_ms); }
fn quitting() { marker::write_file(path, &marker); }`;
  assert.deepEqual(wiringIssues(goodWiring), []);
  assert.ok(wiringIssues(goodWiring.replace("marker::read_file", "std::fs::read_to_string")).length > 0);
  assert.ok(wiringIssues(goodWiring.replace("marker::write_file", "std::fs::write")).length > 0);
});
