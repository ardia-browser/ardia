import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";

test("Safari Share preprocessing caps page strings before passing them to the extension", () => {
  const source = readFileSync(new URL("../ios/Share/SharePage.js", import.meta.url), "utf8");
  const document = { title: "x".repeat(1024 * 1024), URL: "https://example.com/" + "x".repeat(8192) };
  const processor = runInNewContext(source + "\nExtensionPreprocessingJS", { document });
  let result;
  processor.run({ completionFunction: (value) => { result = value; } });
  assert.equal(result?.title.length, 2048);
  assert.equal(result?.url.length, 8192);
  assert.ok(result.url.startsWith("https://example.com/"));
});
