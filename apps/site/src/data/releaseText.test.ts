import assert from "node:assert/strict";
import { test } from "node:test";
import { plainText } from "./releaseText.ts";

test("release text replaces invalid decimal and hexadecimal character references", () => {
  assert.equal(plainText("Before &#1114112; and &#x110000; after"), "Before � and � after");
  assert.equal(plainText("&#0; &#xD800; &#57343;"), "� � �");
  assert.equal(plainText(`&#${"9".repeat(400)};`), "�");
});

test("release text preserves valid Unicode and decodes each reference once", () => {
  assert.equal(plainText("<strong>&#128640;</strong> &amp; &#X000041;"), "🚀 & A");
  assert.equal(plainText("&#xD7FF;&#57344;&#x10FFFF;"), "\uD7FF\uE000\u{10FFFF}");
  assert.equal(plainText("&#x26;#65;"), "&#65;");
  assert.equal(plainText("&unknown; &constructor;"), "&unknown; &constructor;");
});
