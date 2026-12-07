import assert from "node:assert/strict";
import { test } from "node:test";
import { pageWords } from "../../lib/sharedWords.ts";
import { barAddress, menuAddressRuns, siteHost, spokenAddress } from "./shownAddress.ts";

const tab = (url: string, title = "", isPrivate = false) => ({ id: "t1", url, title, isPrivate, faviconUrl: null });

test("the bar names the site with every subdomain, and keeps the path for Show Full URL", () => {
  const shown = barAddress(tab("https://www.news.bbc.co.uk/sport/football?x=1", "Football"));
  assert.equal(shown.label, "news.bbc.co.uk");
  assert.equal(shown.trail, "/sport/football?x=1");
  assert.equal(shown.insecure, false);
});

test("on a search results page the bar shows what was searched, with no trail", () => {
  const shown = barAddress(tab("https://www.google.com/search?q=rice+cooker&hl=en", "rice cooker - Google Search"));
  assert.equal(shown.label, "rice cooker");
  assert.equal(shown.trail, "");
  assert.equal(spokenAddress(shown), "rice cooker");
});

test("a plain http page is marked not secure and says so aloud", () => {
  const shown = barAddress(tab("http://localhost:5173/app", "", true));
  assert.equal(shown.label, "localhost");
  assert.equal(shown.trail, ":5173/app");
  assert.equal(spokenAddress(shown), "Incognito, Not Secure, localhost");
});

test("an address without a host falls back to the title, then to Untitled", () => {
  assert.equal(barAddress(tab("file:///Users/me/a.html", "a.html")).label, "a.html");
  assert.equal(barAddress(tab("", "")).label, pageWords.untitledTab);
  assert.equal(barAddress(tab("ardia://settings", "Settings")).label, "ardia://settings");
  assert.equal(spokenAddress(null), "");
});

test("siteHost names only addresses that have a site or an app page", () => {
  assert.equal(siteHost("https://www.example.com:8443/x"), "example.com");
  assert.equal(siteHost("ardia://history"), "ardia://history");
  assert.equal(siteHost("about:blank"), null);
  assert.equal(siteHost("file:///x"), null);
});

test("the page menu shows the whole web address, search pages included, with its security", () => {
  const text = (url: string) => menuAddressRuns(url)?.runs.map((run) => (run.strong ? `[${run.text}]` : run.text)).join("");
  assert.equal(text("https://www.macrumors.com/2026/story"), "https://[www.macrumors.com]/2026/story");
  assert.equal(text("https://www.google.com/search?q=rice"), "https://[www.google.com]/search?q=rice");
  assert.equal(menuAddressRuns("http://example.com/")?.secure, false);
  assert.equal(menuAddressRuns("ftp://example.com/"), null);
  assert.equal(menuAddressRuns("ardia://settings"), null);
  assert.equal(menuAddressRuns(null), null);
});

test("on a search page the menu leads with what was searched and names the engine's site beneath", () => {
  assert.deepEqual(menuAddressRuns("https://www.google.com/search?q=rice+cooker&hl=en")?.searched, { terms: "rice cooker", site: "google.com", pageUrl: "https://www.google.com/search?q=rice+cooker&hl=en" });
  assert.equal(menuAddressRuns("https://www.macrumors.com/2026/story")?.searched, null);
  assert.equal(menuAddressRuns("https://www.google.com/search?q=rice", true)?.searched?.pageUrl, null);
});
