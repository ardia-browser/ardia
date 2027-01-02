import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { fromUtf8 } from "../../../plugins/cloud-vault/src/bytes.ts";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { codeOnly } from "../../../scripts/lib/js-code.mjs";

const DECODER = "plugins/cloud-vault/src/bytes.ts";
const DAMAGED = ["f4908080", "f0808080", "e08080", "eda080", "c241", "c222", "e282", "f18080", "80", "ff"];

const shipped = (path) => /\.(?:tsx?|m?js)$/.test(path) && !/^plugins\/(?:cli|[^/]+\/(?:test|tests|scripts|engine))\//.test(path);
const decodesByHand = (source) => /\bfromCodePoint\b|&\s*(?:63|0x3f)\b/i.test(codeOnly(source));
const opensAnyway = (decode) =>
  DAMAGED.filter((hex) => {
    try {
      decode(Uint8Array.from(Buffer.from(hex, "hex")));
      return true;
    } catch {
      return false;
    }
  });

test("only Cloud Vault's checked decoder turns bytes into characters in a plugin", () => {
  const files = execFileSync("git", ["ls-files", "--", "plugins"], { cwd: root, encoding: "utf8" }).split("\n").filter(shipped);
  assert.ok(files.includes(DECODER));
  assert.deepEqual(files.filter((path) => decodesByHand(read(path))), [DECODER], "decode bytes with fromUtf8, which refuses damaged text");
});

test("Cloud Vault refuses damaged UTF-8 instead of opening an item with other characters", () => {
  assert.deepEqual(opensAnyway(fromUtf8), []);
});

test("the damaged UTF-8 check finds hand-written and forgiving decoders", () => {
  assert.ok(decodesByHand("out += String.fromCodePoint(code);"));
  assert.ok(decodesByHand("code = ((first & 31) << 6) | (next & 0x3F);"));
  assert.ok(!decodesByHand("const text = fromUtf8(bytes);"));
  assert.ok(!decodesByHand('const words = "fromCodePoint & 63";'));
  assert.deepEqual(opensAnyway((bytes) => new TextDecoder().decode(bytes)), DAMAGED);
});
