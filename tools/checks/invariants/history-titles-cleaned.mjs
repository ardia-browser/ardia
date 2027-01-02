import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const [HISTORY, LIBRARY, PUMP, BROWSING] = [
  "crates/state/src/history.rs",
  "crates/state/src/actions/library.rs",
  "crates/app/src/events_pump.rs",
  "crates/browsing/src/history.rs",
];
const cleanCall = (code) =>
  /\buse\s+(?:(?:crate|state)::)?omnibox::safety::(?:clean_title\b|\{[^}]*\bclean_title\b[^}]*\})/.test(code)
    ? /\bclean_title\s*\(/
    : /\b(?:(?:crate|state)::)?omnibox::safety::clean_title\s*\(/;

function checkBefore(code, fnName, callRe, targetRe, file) {
  const body = functionBody(code, fnName);
  assert.ok(body, `${file} must define ${fnName}`);
  const clean = callRe.exec(body);
  assert.ok(clean, `${fnName} must sanitize title with omnibox::safety::clean_title`);
  const target = targetRe.exec(body);
  assert.ok(target, `${fnName} must keep expected target site`);
  assert.ok(clean.index < target.index, `${fnName} must clean title before ${targetRe}`);
}

function checkStateHistory(source) {
  const code = production(source);
  const callRe = cleanCall(code);
  assert.match(code, /deserialize_with\s*=\s*"clean_history_title"/, "HistoryEntry.title must use clean_history_title");
  assert.match(functionBody(code, "clean_history_title") ?? "", callRe, "clean_history_title must call clean_title");
  for (const [fn, before] of [
    ["from_entries", /\.entries\.insert\(/],
    ["upsert", /\.entries\.insert\(/],
    ["record_visits", /entry\.title\s*=/],
    ["set_title", /get_mut_if\(/],
    ["update_visit_metadata", /get_mut_if\(/],
  ]) checkBefore(code, fn, callRe, before, HISTORY);
}

function checkLibraryUpdateVisit(source) {
  const code = production(source);
  checkBefore(code, "update_visit", cleanCall(code), /\blet\s+differs\s*=/, LIBRARY);
}

function checkRecordVisit(source) {
  const code = production(source);
  const callRe = cleanCall(code);
  checkBefore(code, "record_visit", new RegExp(`\\blet\\s+title\\s*=\\s*${callRe.source}`), /recorded\.title\s*!=/, PUMP);
  assert.match(functionBody(code, "record_visit") ?? "", new RegExp(`entry\\.title\\s*!=\\s*${callRe.source}`));
}

function checkBrowsingStoredTitle(source) {
  const code = production(source);
  const body = functionBody(code, "stored_title");
  assert.ok(body, `${BROWSING} must define stored_title`);
  assert.match(body, cleanCall(code), "stored_title must call omnibox::safety::clean_title");
  assert.doesNotMatch(body, /\bclamp_text\(/, "stored_title must not fall back to bare clamp_text");
}

function checkMutation([label, check, base, from, to]) {
  const mutated = base.replace(from, to);
  assert.notEqual(mutated, base, `fixture mutation did not apply: ${label}`);
  assert.throws(() => check(mutated), assert.AssertionError, label);
}

const FIXTURE_HISTORY = `use crate::omnibox::safety::clean_title;
fn clean_history_title() { json::lenient().map(|t| clean_title(&t)) }
struct HistoryEntry { #[serde(default, deserialize_with = "clean_history_title")] pub title: String }
impl History {
  pub fn from_entries(entries: Vec<HistoryEntry>) { for mut entry in entries { entry.title = clean_title(&entry.title); self.entries.insert(entry); } }
  pub fn upsert(&mut self, mut entry: HistoryEntry) { entry.title = clean_title(&entry.title); self.entries.insert(entry); }
  fn record_visits(&mut self, title: &str) { let title = clean_title(title); entry.title = title; }
  pub fn set_title(&mut self, url: &str, title: &str) { let title = clean_title(title); self.entries.get_mut_if(url, |e| e.title != title); }
  pub fn update_visit_metadata(&mut self, url: &str, title: &str) { let title = clean_title(title); self.entries.get_mut_if(url, |e| e.title != title); }
}`;
const FIXTURE_LIBRARY = `use crate::omnibox::safety::clean_title;\nimpl Tx { fn update_visit(&mut self) { let title = clean_title(&title); let differs = entry.title != title; } }`;
const FIXTURE_PUMP = `use state::omnibox::safety::clean_title;\nimpl App { fn record_visit(&self) { let title = clean_title(title); let d = entry.title != clean_title(&entry.title); let c = recorded.title != title; } }`;
const FIXTURE_BROWSING = `use omnibox::safety::clean_title;\npub fn stored_title(title: &str) -> String { clean_title(stored_text(title)) }`;

test("history titles are cleaned with omnibox::safety::clean_title across write and load paths (#20740)", () => {
  checkStateHistory(read(HISTORY));
  checkLibraryUpdateVisit(read(LIBRARY));
  checkRecordVisit(read(PUMP));
  checkBrowsingStoredTitle(read(BROWSING));
});

test("history title invariant catches missing, late, unimported, wrong-helper, and renamed mutations", () => {
  for (const [check, fixture] of [
    [checkStateHistory, FIXTURE_HISTORY], [checkLibraryUpdateVisit, FIXTURE_LIBRARY],
    [checkRecordVisit, FIXTURE_PUMP], [checkBrowsingStoredTitle, FIXTURE_BROWSING],
  ]) assert.doesNotThrow(() => check(fixture));
  [
    ["from_entries missing clean", checkStateHistory, FIXTURE_HISTORY, "entry.title = clean_title(&entry.title); ", ""],
    ["set_title missing clean", checkStateHistory, FIXTURE_HISTORY, "let title = clean_title(title); self.entries.get_mut_if", "self.entries.get_mut_if"],
    ["history missing import", checkStateHistory, FIXTURE_HISTORY, "use crate::omnibox::safety::clean_title;\n", ""],
    ["deser missing clean", checkStateHistory, FIXTURE_HISTORY, "json::lenient().map(|t| clean_title(&t))", "json::lenient()"],
    ["deser renamed", checkStateHistory, FIXTURE_HISTORY, "clean_history_title", "lenient_title"],
    ["upsert renamed", checkStateHistory, FIXTURE_HISTORY, "fn upsert(", "fn insert("],
    ["update_visit missing clean", checkLibraryUpdateVisit, FIXTURE_LIBRARY, "let title = clean_title(&title); ", ""],
    ["update_visit late clean", checkLibraryUpdateVisit, FIXTURE_LIBRARY, "let title = clean_title(&title); let differs = entry.title != title;", "let differs = entry.title != title; let title = clean_title(&title);"],
    ["record_visit missing dirty check", checkRecordVisit, FIXTURE_PUMP, "let d = entry.title != clean_title(&entry.title); ", ""],
    ["record_visit missing clean", checkRecordVisit, FIXTURE_PUMP, "let title = clean_title(title); ", ""],
    ["stored_title uses clamp_text", checkBrowsingStoredTitle, FIXTURE_BROWSING, "clean_title(stored_text(title))", "clamp_text(stored_text(title), 1024)"],
  ].forEach(checkMutation);
});
