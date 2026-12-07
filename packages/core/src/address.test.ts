import assert from "node:assert/strict";
import { test } from "node:test";
import { addressEditText, addressRuns, addressSite, pageAddress, type AddressRun, type AddressView } from "./address.ts";

const drawn = (url: string, view: AddressView, engines: string[] = []) => addressRuns(pageAddress(url, engines), view).map((run: AddressRun) => (run.strong ? `[${run.text}]` : run.text)).join("");

test("pageAddress splits a web address into scheme, host, port and the rest", () => {
  assert.deepEqual(pageAddress("https://www.macrumors.com/2026/12/04/story/?ref=x#top"), {
    kind: "site",
    scheme: "https",
    secure: true,
    host: "www.macrumors.com",
    port: "",
    rest: "/2026/12/04/story/?ref=x#top",
    searchTerms: null,
  });
  assert.deepEqual(pageAddress("http://user:pw@LocalHost:08080/"), { kind: "site", scheme: "http", secure: false, host: "localhost", port: "8080", rest: "", searchTerms: null });
  assert.deepEqual(pageAddress("https://example.com:443"), { kind: "site", scheme: "https", secure: true, host: "example.com", port: "", rest: "", searchTerms: null });
  assert.equal(drawn("http://[::1]:3000/x", "full"), "http://[[::1]]:3000/x");
  assert.equal(addressSite(pageAddress("https://xn--bcher-kva.de/")), "bücher.de");
});

test("the site keeps every subdomain and drops only www", () => {
  assert.equal(addressSite(pageAddress("https://news.bbc.co.uk/sport")), "news.bbc.co.uk");
  assert.equal(addressSite(pageAddress("https://www.news.bbc.co.uk/")), "news.bbc.co.uk");
  assert.equal(addressSite(pageAddress("https://wwwhat.example/")), "wwwhat.example");
});

test("pageAddress names app pages and addresses without a host", () => {
  assert.deepEqual(pageAddress("ardia://settings"), { kind: "app", origin: "ardia://settings", rest: "" });
  assert.equal(addressSite(pageAddress("about:blank")), "about:blank");
  assert.equal(addressSite(pageAddress("file:///Users/me/a.html")), "");
  assert.equal(addressSite(pageAddress("")), "");
});

test("each view draws the host strong and what surrounds it faded", () => {
  const story = "https://www.macrumors.com/2026/story";
  assert.equal(drawn(story, "full"), "https://[www.macrumors.com]/2026/story");
  assert.equal(drawn(story, "trail"), "[macrumors.com]/2026/story");
  assert.equal(drawn(story, "site"), "[macrumors.com]");
  assert.equal(drawn("https://example.com/", "full"), "https://[example.com]");
  assert.equal(drawn("http://localhost:5173/app", "trail"), "[localhost]:5173/app");
  assert.equal(drawn("http://localhost:5173/app", "site"), "[localhost]");
  assert.equal(drawn("about:blank", "trail"), "[about:blank]");
  assert.equal(drawn("file:///x", "full"), "");
});

test("a search results page shows what was searched, except in the full view", () => {
  const search = "https://www.google.com/search?q=rice+cooker";
  assert.equal(drawn(search, "site"), "[rice cooker]");
  assert.equal(drawn(search, "trail"), "[rice cooker]");
  assert.equal(drawn(search, "full"), "https://[www.google.com]/search?q=rice+cooker");
  assert.equal(drawn("https://search.example.org/find?term=rice", "site", ["https://search.example.org/find?term=%s"]), "[rice]");
  assert.equal(drawn("https://www.google.com/maps/place", "site"), "[google.com]");
});

test("addressEditText opens the editor on what was searched, or else the address", () => {
  const search = "https://www.google.com/search?q=rice";
  assert.equal(addressEditText(search, pageAddress(search)), "rice");
  assert.equal(addressEditText("https://a.com/b", pageAddress("https://a.com/b")), "https://a.com/b");
});
