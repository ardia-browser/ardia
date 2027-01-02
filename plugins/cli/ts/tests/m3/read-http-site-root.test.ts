import { afterEach, describe, expect, test } from "bun:test";
import "../libc-loaded.ts";
import { run } from "../../src/browse/read/fetch.ts";

const realFetch = globalThis.fetch;

afterEach(() => {
  globalThis.fetch = realFetch;
});

async function read(url: string): Promise<{ asked: string[]; data: Record<string, unknown> }> {
  const asked: string[] = [];
  globalThis.fetch = (async (input: string | URL | Request) => {
    const target = new URL(input instanceof Request ? input.url : String(input));
    asked.push(target.href);
    if (target.hostname !== "example.com") return new Response("# Someone else's text", { headers: { "content-type": "text/markdown" } });
    if (target.pathname.endsWith(".md")) return new Response(`# Markdown at ${target.pathname}`, { headers: { "content-type": "text/markdown" } });
    return new Response("<html><body><h1>The page</h1></body></html>", { headers: { "content-type": "text/html" } });
  }) as unknown as typeof fetch;
  const result = await run(url, {}, {});
  return { asked, data: result.data as Record<string, unknown> };
}

describe("read --http looks for a page's Markdown on the same site", () => {
  for (const [url, markdown] of [
    ["https://example.com/", "https://example.com/index.md"],
    ["https://example.com", "https://example.com/index.md"],
    ["https://example.com//", "https://example.com/index.md"],
    ["https://example.com:8443/", "https://example.com:8443/index.md"],
    ["https://example.com/?q=1", "https://example.com/index.md?q=1"],
    ["https://example.com/docs/", "https://example.com/docs.md"],
    ["https://example.com/docs/guide", "https://example.com/docs/guide.md"],
    ["https://example.com/docs/guide?v=2", "https://example.com/docs/guide.md?v=2"],
  ] as const) {
    test(url, async () => {
      const { asked, data } = await read(url);
      expect(asked.map((each) => new URL(each).hostname)).toEqual(["example.com", "example.com"]);
      expect(asked[1]).toBe(markdown);
      expect(data["finalUrl"]).toBe(markdown);
      expect(data["content"]).toBe(`# Markdown at ${new URL(markdown).pathname}`);
      expect(data["source"]).toBe("md-suffix");
    });
  }
});
