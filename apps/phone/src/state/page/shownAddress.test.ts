import assert from "node:assert/strict";
import { test } from "node:test";
import { pageWords } from "../../lib/sharedWords.ts";
import { barAddress, siteHost, spokenAddress } from "./shownAddress.ts";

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
