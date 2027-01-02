import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const BROWSING_HISTORY = "crates/browsing/src/history.rs";
const MOBILE_STORE = "crates/mobile-store/src/history.rs";
const MOBILE_OMNIBOX = "crates/mobile/src/omnibox.rs";
const INCREMENTAL = "crates/omnibox/src/suggest/incremental.rs";
const INDEX = "crates/omnibox/src/suggest/index.rs";

function checkBrowsingHistory(source) {
  const code = production(source);
  const count = functionBody(code, "count");
  assert.ok(count, `${BROWSING_HISTORY} must define count`);
  assert.match(count, /!url\.contains\(\s*'#'\s*\)\s*\|\|\s*!route_of\(\s*url\s*\)\.is_empty\(\)/);
  assert.match(count, /self\.plain_url_at\s*=\s*Some\(\s*at\s*\)/);

  const intoRow = functionBody(code, "into_row");
  assert.ok(intoRow, `${BROWSING_HISTORY} must define into_row`);
  assert.match(intoRow, /if\s+self\.plain_url_at\.is_some\(\)\s*\{\s*self\.plain_url\s*\}\s*else\s*\{\s*self\.url\s*\}/);
}

function checkMobileStore(source) {
  const code = production(source);
  assert.match(code, /use\s+omnibox::suggest::\{[^}]*\bdocument_key\b[^}]*\broute_of\b[^}]*\}/);
  assert.match(code, /const\s+SUMMARY_OF_DOCUMENT\s*:\s*&str\s*=\s*"[^"]*\?1 \|\| '\/'[^"]*\?1 \|\| '#'[^"]*\?1 \|\| '\$'[^"]*\?1 \|\| '\/#'[^"]*\?1 \|\| '\/\$'/);
  assert.match(code, /const\s+SUMMARY_OF_ROUTE\s*:\s*&str\s*=\s*"[^"]*\?1 \|\| \?2[^"]*\?1 \|\| '\/' \|\| \?2/);

  const summary = functionBody(code, "summary");
  assert.ok(summary, `${MOBILE_STORE} must define summary`);
  assert.doesNotMatch(summary, /\b(?:document_key|route_of|page_key)\s*\(/);
  assert.match(summary, /\bsummary_by_seek\(/);
  assert.match(summary, /\bsummary_by_scan\(/);

  const bySeek = functionBody(code, "summary_by_seek");
  assert.ok(bySeek, `${MOBILE_STORE} must define summary_by_seek`);
  assert.match(bySeek, /GROUP BY url/);
  assert.doesNotMatch(bySeek, /\b(?:document_key|route_of|page_key)\s*\(/);

  const byScan = functionBody(code, "summary_by_scan");
  assert.ok(byScan, `${MOBILE_STORE} must define summary_by_scan`);
  assert.doesNotMatch(byScan, /\b(?:document_key|route_of|page_key)\s*\(/);
  assert.match(byScan, /\btop_rows\(/);

  const summaryOf = functionBody(code, "summary_of");
  assert.ok(summaryOf, `${MOBILE_STORE} must define summary_of`);
  assert.match(summaryOf, /WHERE url = \?1/);
  assert.doesNotMatch(summaryOf, /\b(?:document_key|route_of|page_key)\s*\(/);

  const pageKeySummary = functionBody(code, "page_key_summary");
  assert.ok(pageKeySummary, `${MOBILE_STORE} must define page_key_summary`);
  assert.doesNotMatch(pageKeySummary, /GROUP BY url/);
  assert.match(pageKeySummary, /\bdocument_key\(\s*url\s*\)/);
  assert.match(pageKeySummary, /\broute_of\(\s*url\s*\)/);
  assert.match(pageKeySummary, /\btally\.count\(/);
  assert.match(pageKeySummary, /\btop_rows\(/);

  const tallyMatching = functionBody(code, "tally_matching");
  assert.ok(tallyMatching, `${MOBILE_STORE} must define tally_matching`);
  assert.match(tallyMatching, /document_key\(\s*row_url\s*\)\s*==\s*doc\s*&&\s*route_of\(\s*row_url\s*\)\s*==\s*route/);
  assert.match(tallyMatching, /\btally\.count\(\s*row_url,/);

  const pageKeySummaryOf = functionBody(code, "page_key_summary_of");
  assert.ok(pageKeySummaryOf, `${MOBILE_STORE} must define page_key_summary_of`);
  assert.doesNotMatch(pageKeySummaryOf, /WHERE url = \?1/);
  assert.match(pageKeySummaryOf, /\bdocument_key\(\s*url\s*\)/);
  assert.match(pageKeySummaryOf, /\broute_of\(\s*url\s*\)/);
  assert.match(pageKeySummaryOf, /\bSUMMARY_OF_DOCUMENT\b/);
  assert.match(pageKeySummaryOf, /\bSUMMARY_OF_ROUTE\b/);
  assert.match(pageKeySummaryOf, /\btally_matching\(/);
}

function checkMobileOmnibox(source) {
  const code = production(source);
  const buildIndex = functionBody(code, "build_index");
  assert.ok(buildIndex, `${MOBILE_OMNIBOX} must define build_index`);
  assert.match(buildIndex, /\bhistory_page_key_summary\(/);
  assert.doesNotMatch(buildIndex, /\bhistory_summary\(/);

  const patched = functionBody(code, "patched");
  assert.ok(patched, `${MOBILE_OMNIBOX} must define patched`);
  assert.match(patched, /\bpage_key\(\s*url\s*\)/);
  assert.match(patched, /\bhistory_page_key_summary_of\(/);
  assert.doesNotMatch(patched, /\bhistory_summary_of\(/);
  assert.match(patched, /\bindex\.update_page\(/);
  assert.doesNotMatch(patched, /\bindex\.update_history\(/);
}

function checkIncremental(source) {
  const code = production(source);
  const candidate = functionBody(code, "history_candidate");
  assert.ok(candidate, `${INCREMENTAL} must define history_candidate`);
  assert.match(candidate, /\bself\.preferred_for_key\(\s*&first\.key\s*\)/);
  assert.match(candidate, /c\.visits\s*=\s*self\.key_visits\(\s*&chosen\.key\s*\)/);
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
  assert.match(build, /!plain_fragment\(\s*&c\.url\s*\)\.is_empty\(\)\s*&&\s*plain_fragment\(\s*h\.url\s*\)\.is_empty\(\)/);
  assert.match(build, /c\.visits\.saturating_add\(\s*h\.visits\s*\)/);
  assert.match(build, /log_visits\(\s*visits\s*\)/);
  assert.match(build, /c\.last_visit\.max\(\s*h\.last_visit\s*\)/);
  assert.match(build, /index\.filters\.set\(\s*at,\s*c,\s*false\s*\)/);
  assert.match(build, /for\s+h\s+in\s+history\s*\{\s*add\(\s*&mut\s+index,\s*h,\s*true\s*\);/);
  assert.match(build, /for\s+h\s+in\s+redirects\s*\{[\s\S]*?add\(\s*&mut\s+index,\s*h,\s*false\s*\);/);
}

function checkMutation([label, check, base, from, to]) {
  const mutated = base.replace(from, to);
  assert.notEqual(mutated, base, `fixture mutation did not apply: ${label}`);
  assert.throws(() => check(mutated), assert.AssertionError, label);
}

const FIXTURE_BROWSING = `impl PageTally {
  pub fn count(&mut self, url: &str, visited_ms: i64, id: i64, title: &str) { if (!url.contains('#') || !route_of(url).is_empty()) && self.plain_url_at.is_none_or(|prev| at > prev) { self.plain_url_at = Some(at); } }
  pub fn into_row(self) -> HistoryRow { let url = if self.plain_url_at.is_some() { self.plain_url } else { self.url }; HistoryRow { url } }
}`;

const FIXTURE_MOBILE_STORE = `use omnibox::suggest::{document_key, route_of};
const SUMMARY_OF_DOCUMENT: &str = "SELECT url FROM visits WHERE url IN (?1, ?1 || '/') OR (url >= ?1 || '#' AND url < ?1 || '$') OR (url >= ?1 || '/#' AND url < ?1 || '/$')";
const SUMMARY_OF_ROUTE: &str = "SELECT url FROM visits WHERE url IN (?1 || ?2, ?1 || '/' || ?2)";
pub fn summary(conn: &Connection, limit: u32) { if limit <= 1 { summary_by_seek(conn, limit) } else { summary_by_scan(conn, limit) } }
fn summary_by_seek(conn: &Connection, limit: u32) { let s = "GROUP BY url"; }
fn summary_by_scan(conn: &Connection, limit: u32) { top_rows(pages, limit) }
pub fn summary_of(conn: &Connection, url: &str) { let s = "WHERE url = ?1"; }
pub fn page_key_summary(conn: &Connection, limit: u32) { let doc = document_key(url); let route = route_of(url); tally.count(url, 0, 0, ""); top_rows(pages, limit) }
fn tally_matching(rows: &mut Rows<'_>, doc: &str, route: &str, tally: &mut PageTally) { if document_key(row_url) == doc && route_of(row_url) == route { tally.count(row_url, 1, 2, ""); } }
pub fn page_key_summary_of(conn: &Connection, url: &str) { let doc = document_key(url); let route = route_of(url); if route.is_empty() { let s = SUMMARY_OF_DOCUMENT; tally_matching(&mut rows, doc, route, &mut tally)?; } else { let s = SUMMARY_OF_ROUTE; tally_matching(&mut rows, doc, route, &mut tally)?; } }`;

const FIXTURE_MOBILE_OMNIBOX = `pub(crate) fn build_index(inner: &Inner) { let history = inner.store.history_page_key_summary(1)?; }
fn patched(inner: &Inner, urls: &[String]) { urls.iter().filter(|url| seen.insert(page_key(url))).map(|url| inner.store.history_page_key_summary_of(url)); index.update_page(url, row, limit) }`;

const FIXTURE_INCREMENTAL = `impl IncrementalIndex {
  pub fn update_page(&mut self, url: &str, row: Option<PageRow<'_>>, limit: usize) -> bool { let target_key = page_key(url); self.by_key.range((target_key, Rank::Start)..); self.finish_update(changed, boundary, limit) }
  fn history_candidate(&self, first: &HistoryEntry) -> Candidate { let chosen = self.preferred_for_key(&first.key).unwrap_or(first); c.visits = self.key_visits(&chosen.key); c.visit_score = log_visits(c.visits); c }
}`;

const FIXTURE_INDEX = `impl SuggestionIndex {
  pub fn build_with_redirects() {
    let mut add = |index: &mut Self, h: PageRow<'a>, merge_visits: bool| {
      if let Some(&at) = index.by_key.get(&key) {
        if merge_visits && c.url.as_ref() != h.url && merged.insert(row.url.clone()) {
          let visits = c.visits.saturating_add(h.visits);
          let last_visit = c.last_visit.max(h.last_visit);
          if !plain_fragment(&c.url).is_empty() && plain_fragment(h.url).is_empty() { upgraded.visit_score = log_visits(visits); }
          index.filters.set(at, c, false);
        }
      }
    };
    for h in history { add(&mut index, h, true); }
    for h in redirects { index.redirect_keys.insert(k); add(&mut index, h, false); }
  }
}`;

test("mobile history keeps summary exact-URL while omnibox aggregates per page key (#19233)", () => {
  checkBrowsingHistory(read(BROWSING_HISTORY));
  checkMobileStore(read(MOBILE_STORE));
  checkMobileOmnibox(read(MOBILE_OMNIBOX));
  checkIncremental(read(INCREMENTAL));
  checkIndex(read(INDEX));
});

test("page key visit invariant rejects exact-url omnibox updates and aggregated summary", () => {
  for (const [check, fixture] of [
    [checkBrowsingHistory, FIXTURE_BROWSING],
    [checkMobileStore, FIXTURE_MOBILE_STORE],
    [checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX],
    [checkIncremental, FIXTURE_INCREMENTAL],
    [checkIndex, FIXTURE_INDEX],
  ]) assert.doesNotThrow(() => check(fixture));
  [
    ["PageTally drops SPA route check", checkBrowsingHistory, FIXTURE_BROWSING, " || !route_of(url).is_empty()", ""],
    ["PageTally ignores plain_url", checkBrowsingHistory, FIXTURE_BROWSING, "if self.plain_url_at.is_some() { self.plain_url } else { self.url }", "self.url"],
    ["summary calls document_key", checkMobileStore, FIXTURE_MOBILE_STORE, "summary_by_scan(conn, limit) }", "summary_by_scan(conn, limit); document_key(u) }"],
    ["summary_by_seek calls page_key", checkMobileStore, FIXTURE_MOBILE_STORE, "let s = \"GROUP BY url\"; }", "let s = \"GROUP BY url\"; page_key(u); }"],
    ["summary_by_scan calls route_of", checkMobileStore, FIXTURE_MOBILE_STORE, "top_rows(pages, limit) }", "route_of(u); top_rows(pages, limit) }"],
    ["summary_of calls document_key", checkMobileStore, FIXTURE_MOBILE_STORE, "let s = \"WHERE url = ?1\"; }", "let s = \"WHERE url = ?1\"; document_key(u); }"],
    ["page_key_summary groups by url", checkMobileStore, FIXTURE_MOBILE_STORE, "tally.count(url, 0, 0, \"\"); top_rows", "tally.count(url, 0, 0, \"\"); let s = \"GROUP BY url\"; top_rows"],
    ["page_key_summary drops route_of", checkMobileStore, FIXTURE_MOBILE_STORE, "let route = route_of(url); tally.count", "tally.count"],
    ["page_key_summary_of filters exact url", checkMobileStore, FIXTURE_MOBILE_STORE, "let s = SUMMARY_OF_DOCUMENT;", "let s = SUMMARY_OF_DOCUMENT; let e = \"WHERE url = ?1\";"],
    ["page_key_summary_of drops route predicate", checkMobileStore, FIXTURE_MOBILE_STORE, "&& route_of(row_url) == route", ""],
    ["build_index calls history_summary", checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX, "history_page_key_summary(1)?;", "history_page_key_summary(1)?; history_summary(1)?;"],
    ["patched calls history_summary_of", checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX, "history_page_key_summary_of(url));", "history_page_key_summary_of(url)); history_summary_of(url);"],
    ["patched calls update_history", checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX, "index.update_page(url, row, limit)", "index.update_page(url, row, limit); index.update_history(url, row, limit)"],
    ["patched drops page_key dedup", checkMobileOmnibox, FIXTURE_MOBILE_OMNIBOX, "page_key(url)", "url"],
    ["history_candidate drops preferred_for_key", checkIncremental, FIXTURE_INCREMENTAL, "let chosen = self.preferred_for_key(&first.key).unwrap_or(first); ", "let chosen = first; "],
    ["history_candidate drops key_visits", checkIncremental, FIXTURE_INCREMENTAL, "c.visits = self.key_visits(&chosen.key);", ""],
    ["update_page drops range", checkIncremental, FIXTURE_INCREMENTAL, "self.by_key.range((target_key, Rank::Start)..);", ""],
    ["build_with_redirects drops distinct url check", checkIndex, FIXTURE_INDEX, "c.url.as_ref() != h.url && ", ""],
    ["build_with_redirects drops plain upgrade", checkIndex, FIXTURE_INDEX, "if !plain_fragment(&c.url).is_empty() && plain_fragment(h.url).is_empty() { upgraded.visit_score = log_visits(visits); }", "let _ = log_visits(visits);"],
    ["build_with_redirects drops filters.set", checkIndex, FIXTURE_INDEX, "index.filters.set(at, c, false);", ""],
    ["build_with_redirects merges redirects", checkIndex, FIXTURE_INDEX, "add(&mut index, h, false);", "add(&mut index, h, true);"],
  ].forEach(checkMutation);
});
