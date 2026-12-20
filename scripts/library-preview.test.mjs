import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

const script = readFileSync(new URL("../crates/ardia-app/src/library_preview.js", import.meta.url), "utf8");

function read(host, elements, fetch) {
  return runInNewContext(script + "()", {
    document: { querySelectorAll: () => elements },
    location: new URL("https://" + host),
    URL, AbortSignal, fetch,
  });
}

function link(href) {
  return { href, textContent: "Example", querySelector: () => null, closest: () => null };
}

test("Hacker News opens discussions and keeps comment counts separate from age", async () => {
  const story = {
    id: "123",
    querySelector: selector => ({ textContent: selector === ".sitestr" ? "example.org" : "A story" }),
    nextElementSibling: {
      querySelector: () => ({ textContent: "12 points" }),
      querySelectorAll: () => [{ textContent: "1 hour ago" }, { textContent: "4 comments" }],
    },
  };
  const comment = { querySelector: () => null, get nextElementSibling() { throw new Error("read comment"); } };
  const { rows } = await read("news.ycombinator.com", [story, comment]);
  assert.equal(rows[0].detail, "example.org · 4 comments");
  assert.equal(rows[0].badge, "12 pts");
  assert.equal(rows[0].url, "https://news.ycombinator.com/item?id=123");
});

test("Unsupported sites never request workspace data", async () => {
  let calls = 0;
  assert.equal(await read("www.youtube.com", [], () => calls++), null);
  assert.equal(calls, 0);
});

test("Figma and Notion ignore external links and duplicate files", async () => {
  for (const [host, path] of [["www.figma.com", "/design/abc"], ["www.notion.so", "/Notes-" + "a".repeat(32)]]) {
    const { rows } = await read(host, [link(path), link(path), link("https://example.org" + path)]);
    assert.equal(rows.length, 1);
    assert.equal(rows[0].url, "https://" + host + path);
  }
});

test("Recent files and pages come first, ordered by last visit", async () => {
  const reply = data => ({ ok: true, json: async () => data });
  const files = await read("www.figma.com", [], () => reply({ meta: { recent_files: [
    { key: "old", name: "Older", touched_at: "2025-03-01" },
    { key: "new", name: "Newer", touched_at: "2026-01-01" },
  ] } }));
  assert.equal(files.rows[0].title, "Newer");
  const pages = await read("app.notion.com", [], (path, options) => {
    if (path.endsWith("/loadUserContent")) return reply({ recordMap: { space: { first: {} } } });
    assert.equal(JSON.parse(options.body).spaceId, "first");
    return reply({ pages: [{ id: "a".repeat(32), name: "Calendar", visitedAt: 100 }] });
  });
  assert.equal(pages.rows[0].title, "Calendar");
});

test("Notion uses visible links when multiple workspaces are available", async () => {
  const calls = [];
  const current = "/Current-" + "b".repeat(32);
  const result = await read("www.notion.so", [link(current)], async path => {
    calls.push(path);
    return { ok: true, json: async () => ({ recordMap: {
      space: { other: {}, current: {} }, space_view: { other: { value: { space_id: "other" } } },
    } }) };
  });
  assert.deepEqual(calls, []);
  assert.equal(result.rows[0].url, "https://www.notion.so" + current);
  const hidden = await read("www.notion.so", [], async path => {
    calls.push(path);
    return { ok: true, json: async () => ({ recordMap: { space: { other: {}, current: {} } } }) };
  });
  assert.deepEqual(calls, ["/api/v3/loadUserContent"]);
  assert.equal(hidden.rows.length, 0);
});
