import assert from "node:assert/strict";
import { test } from "node:test";
import { searchTerms } from "./searchTerms.ts";

test("searchTerms reads what was searched from a known search engine's results page", () => {
  assert.equal(searchTerms("https://www.google.com/search?q=rice+cooker&hl=en"), "rice cooker");
  assert.equal(searchTerms("https://duckduckgo.com/?t=h_&q=%E2%9C%93%20done"), "✓ done");
  assert.equal(searchTerms("https://search.yahoo.com/search?p=otters"), "otters");
  assert.equal(searchTerms("https://www.baidu.com/s?wd=%E7%8C%AB"), "猫");
  assert.equal(searchTerms("https://search.brave.com/search?q=otters&source=web"), "otters");
  assert.equal(searchTerms("https://www.startpage.com/sp/search?query=otters"), "otters");
  assert.equal(searchTerms("https://yandex.com/search/?text=otters"), "otters");
  assert.equal(searchTerms("https://html.duckduckgo.com/html/?q=otters"), "otters");
});

test("searchTerms recognizes a configured engine by its template's host and query key", () => {
  const custom = ["https://search.example.org/find?lang=en&term=%s"];
  assert.equal(searchTerms("https://search.example.org/find?term=rice", custom), "rice");
  assert.equal(searchTerms("https://www.search.example.org/find?term=rice&lang=en", custom), "rice");
  assert.equal(searchTerms("https://search.example.org/find?term=rice"), null);
  assert.equal(searchTerms("https://other.example.org/find?term=rice", custom), null);
  assert.equal(searchTerms("https://search.example.org/issues?term=rice", custom), null);
  assert.equal(searchTerms("https://search.example.org/find?term=rice", ["not a template", "https://search.example.org/%s"]), null);
});

test("searchTerms answers null for pages that aren't results", () => {
  assert.equal(searchTerms("https://www.google.com/maps"), null);
  assert.equal(searchTerms("https://www.google.com/search?q=+"), null);
  assert.equal(searchTerms("https://example.com/?q=rice"), null);
  assert.equal(searchTerms("ftp://www.google.com/?q=rice"), null);
  assert.equal(searchTerms("https://www.google.com/url?q=https://example.com/"), null);
  assert.equal(searchTerms("https://www.google.com/maps?q=Paris"), null);
  assert.equal(searchTerms("https://translate.google.com/?text=hi"), null);
  assert.equal(searchTerms("https://www.google.com/?q=rice"), null);
  assert.equal(searchTerms(""), null);
});

test("searchTerms keeps malformed escapes as written", () => {
  assert.equal(searchTerms("https://www.google.com/search?q=%E0%A4%A"), "%E0%A4%A");
});
