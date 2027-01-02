import assert from "node:assert/strict";
import test from "node:test";
import { parseUserAgent } from "./ua.ts";

test("parseUserAgent classifies PlayBook user agents as Tablet instead of Mobile BlackBerry", () => {
  const pb = parseUserAgent("Mozilla/5.0 (PlayBook; U; RIM Tablet OS 2.1.0; en-US) AppleWebKit/536.2+ (KHTML, like Gecko) Version/7.2.1.0 Safari/536.2+");
  assert.equal(pb.$device, "PlayBook");
  assert.equal(pb.$device_type, "Tablet");

  const bb = parseUserAgent("Mozilla/5.0 (BB10; Touch) AppleWebKit/537.10+ (KHTML, like Gecko) Version/10.0.9.2372 Mobile Safari/537.10+");
  assert.equal(bb.$device, "BlackBerry");
  assert.equal(bb.$device_type, "Mobile");
});
