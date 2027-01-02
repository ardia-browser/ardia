import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const MOBILE_STORE = "crates/mobile-store/src/history.rs";
const MOBILE_OMNIBOX = "crates/mobile/src/omnibox.rs";
const INCREMENTAL = "crates/omnibox/src/suggest/incremental.rs";
const INDEX = "crates/omnibox/src/suggest/index.rs";

function checkMobileStore(source) {
  const code = production(source);
  assert.match(code, /use\s+omnibox::suggest::\{[^}]*\bdocument_key\b[^}]*\broute_of\b[^}]*\}/);
  assert.match(code, /const\s+SUMMARY_OF_DOCUMENT\s*:\s*&str\s*=\s*"[^"]*\?1 \|\| '\/'[^"]*\?1 \|\| '#'[^"]*\?1 \|\| '\$'[^"]*\?1 \|\| '\/#'[^"]*\?1 \|\| '\/\$'/);
  assert.match(code, /const\s+SUMMARY_OF_ROUTE\s*:\s*&str\s*=\s*"[^"]*\?1 \|\| \?2[^"]*\?1 \|\| '\/' \|\| \?2/);

  const summary = functionBody(code, "summary");
  assert.ok(summary, `${MOBILE_STORE} must define summary`);
  assert.doesNotMatch(summary, /GROUP BY url/);
  assert.match(summary, /\bdocument_key\(\s*url\s*\)/);
  assert.match(summary, /\broute_of\(\s*url\s*\)/);
  assert.match(summary, /\btally\.count\(/);
  assert.match(summary, /\bPageTally::into_row\b/);

  const tallyMatching = functionBody(code, "tally_matching");
  assert.ok(tallyMatching, `${MOBILE_STORE} must define tally_matching`);
  assert.match(tallyMatching, /document_key\(\s*row_url\s*\)\s*==\s*doc\s*&&\s*route_of\(\s*row_url\s*\)\s*==\s*route/);
  assert.match(tallyMatching, /\btally\.count\(\s*row_url,/);

  const summaryOf = functionBody(code, "summary_of");
  assert.ok(summaryOf, `${MOBILE_STORE} must define summary_of`);
  assert.doesNotMatch(summaryOf, /WHERE url = \?1/);
  assert.match(summaryOf, /\bdocument_key\(\s*url\s*\)/);
  assert.match(summaryOf, /\broute_of\(\s*url\s*\)/);
  assert.match(summaryOf, /\bSUMMARY_OF_DOCUMENT\b/);
  assert.match(summaryOf, /\bSUMMARY_OF_ROUTE\b/);
  assert.match(summaryOf, /\btally_matching\(/);
}

function checkMobileOmnibox(source) {
  const code = production(source);
  const patched = functionBody(code, "patched");
  assert.ok(patched, `${MOBILE_OMNIBOX} must define patched`);
  assert.match(patched, /\bpage_key\(\s*url\s*\)/);
  assert.match(patched, /\bindex\.update_page\(/);
  assert.doesNotMatch(patched, /\bindex\.update_history\(/);
}

function checkIncremental(source) {
  const code = production(source);
  const candidate = functionBody(code, "history_candidate");
  assert.ok(candidate, `${INCREMENTAL} must define history_candidate`);
  assert.match(candidate, /c\.visits\s*=\s*self\.key_visits\(\s*&entry\.key\s*\)/);
  assert.match(candidate, /c\.visit_score\s*=\s*log_visits\(\s*c\.visits\s*\)/);

  const updatePage = functionBody(code, "update_page");
  assert.ok(updatePage, `${INCREMENTAL} must define update_page`);
  assert.match(updatePage, /\bpage_key\(\s*url\s*\)/);
  assert.match(updatePage, /\bself\s*\.\s*by_key\s*\.\s*range\(/);
  assert.match(updatePage, /\bself\.finish_update\(/);
}

function checkIndex(source) {
  const code = production(source);
  const build = functionBody(code, "build_with_redirects");
  assert.ok(build, `${INDEX} must define build_with_redirects`);
  assert.match(build, /if\s+let\s+Some\(\s*&at\s*\)\s*=\s*index\.by_key\.get\(\s*&key\s*\)/);
  assert.match(build, /\bmerge_visits\b/);
  assert.match(build, /c\.url\.as_ref\(\)\s*!=\s*h\.url/);
  assert.match(build, /c\.visits\s*=\s*c\.visits\.saturating_add\(\s*h\.visits\s*\)/);
  assert.match(build, /c\.visit_score\s*=\s*log_visits\(\s*c\.visits\s*\)/);
  assert.match(build, /c\.last_visit\s*=\s*c\.last_visit\.max\(\s*h\.last_visit\s*\)/);
  assert.match(build, /index\.filters\.set\(\s*at,\s*c,\s*false\s*\)/);
  assert.match(build, /for\s+h\s+in\s+history\s*\{\s*add\(\s*&mut\s+index,\s*h,\s*true\s*\);/);
  assert.match(build, /for\s+h\s+in\s+redirects\s*\{[\s\S]*?add\(\s*&mut\s+index,\s*h,\s*false\s*\);/);
}

function checkMutation([label, check, base, from, to]) {
  const mutated = base.replace(from, to);
  assert.notEqual(mutated, base, `fixture mutation did not apply: ${label}`);
  assert.throws(() => check(mutated), assert.AssertionError, label);
}

const FIXTURE_MOBILE_STORE = `use omnibox::suggest::{document_key, route_of};
const SUMMARY_OF_DOCUMENT: &str = "SELECT url FROM visits WHERE url IN (?1, ?1 || '/') OR (url >= ?1 || '#' AND url < ?1 || '$') OR (url >= ?1 || '/#' AND url < ?1 || '/$')";
const SUMMARY_OF_ROUTE: &str = "SELECT url FROM visits WHERE url IN (?1 || ?2, ?1 || '/' || ?2)";
pub fn summary(conn: &Connection, limit: u32) { let doc = document_key(url); let route = route_of(url); tally.count(url, 0, 0, ""); pages.into_values().map(PageTally::into_row).collect() }
fn tally_matching(rows: &mut Rows<'_>, doc: &str, route: &str, tally: &mut PageTally) { if document_key(row_url) == doc && route_of(row_url) == route { tally.count(row_url, 1, 2, ""); } }
pub fn summary_of(conn: &Connection, url: &str) { let doc = document_key(url); let route = route_of(url); if route.is_empty() { let s = SUMMARY_OF_DOCUMENT; tally_matching(&mut rows, doc, route, &mut tally)?; } else { let s = SUMMARY_OF_ROUTE; tally_matching(&mut rows, doc, route, &mut tally)?; } }`;

const FIXTURE_MOBILE_OMNIBOX = `fn patched(inner: &Inner, urls: &[String]) { urls.iter().filter(|url| seen.insert(page_key(url))); index.update_page(url, row, limit) }`;

const FIXTURE_INCREMENTAL = `impl IncrementalIndex {
  pub fn update_page(&mut self, url: &str, row: Option<PageRow<'_>>, limit: usize) -> bool { let target_key = page_key(url); self.by_key.range((target_key, Rank::Start)..); self.finish_update(changed, boundary, limit) }
  fn history_candidate(&self, entry: &HistoryEntry) -> Candidate { c.visits = self.key_visits(&entry.key); c.visit_score = log_visits(c.visits); c }
}`;

const FIXTURE_INDEX = `impl SuggestionIndex {
  pub fn build_with_redirects() {
    let mut add = |index: &mut Self, h: PageRow<'a>, merge_visits: bool| {
      if let Some(&at) = index.by_key.get(&key) {
        if merge_visits && c.url.as_ref() != h.url && merged.insert(h.url) {
          c.visits = c.visits.saturating_add(h.visits);
          c.visit_score = log_visits(c.visits);
          c.last_visit = c.last_visit.max(h.last_visit);
          index.filters.set(at, c, false);
        }
      }
    };
    for h in history { add(&mut index, h, true); }
    for h in redirects { index.redirect_keys.insert(k); add(&mut index, h, false); }
  }
}`;

test("mobile history and omnibox aggregate visits per page key (#19233)", () => {
  checkMobileStore(read(MOBILE_STORE));
  checkMobileOmnibox(read(MOBILE_OMNIBOX));
  checkIncremental(read(INCREMENTAL));
  checkIndex(read(INDEX));
});

test("page key visit invariant rejects exact-url grouping and unmerged updates", () => {
  for (const [check, fixture] of [
    [checkMobileStore, FIXTURE_MOBILE_STORE],
    [checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX],
    [checkIncremental, FIXTURE_INCREMENTAL],
    [checkIndex, FIXTURE_INDEX],
  ]) assert.doesNotThrow(() => check(fixture));
  [
    ["summary groups by url", checkMobileStore, FIXTURE_MOBILE_STORE, "tally.count(url, 0, 0, \"\");", "GROUP BY url;"],
    ["summary drops route_of", checkMobileStore, FIXTURE_MOBILE_STORE, "let route = route_of(url); tally.count", "tally.count"],
    ["summary_of filters exact url", checkMobileStore, FIXTURE_MOBILE_STORE, "SUMMARY_OF_DOCUMENT", "WHERE url = ?1"],
    ["summary_of drops route predicate", checkMobileStore, FIXTURE_MOBILE_STORE, "&& route_of(row_url) == route", ""],
    ["patched uses update_history", checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX, "index.update_page(", "index.update_history("],
    ["patched drops page_key dedup", checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX, "page_key(url)", "url"],
    ["history_candidate drops key_visits", checkIncremental, FIXTURE_INCREMENTAL, "c.visits = self.key_visits(&entry.key);", ""],
    ["update_page drops range", checkIncremental, FIXTURE_INCREMENTAL, "self.by_key.range((target_key, Rank::Start)..);", ""],
    ["build_with_redirects drops distinct url check", checkIndex, FIXTURE_INDEX, "c.url.as_ref() != h.url && ", ""],
    ["build_with_redirects drops filters.set", checkIndex, FIXTURE_INDEX, "index.filters.set(at, c, false);", ""],
    ["build_with_redirects merges redirects", checkIndex, FIXTURE_INDEX, "add(&mut index, h, false);", "add(&mut index, h, true);"],
  ].forEach(checkMutation);
});
