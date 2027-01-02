import assert from "node:assert/strict";
import test from "node:test";
import { parseImage, slices } from "./macho.mjs";

test("slices and parseImage reject truncated Mach-O headers with format Errors instead of RangeError", () => {
  assert.throws(
    () => slices(Buffer.from([0xca, 0xfe, 0xba, 0xbe, 0x00, 0x00, 0x00, 0x01])),
    (err) => err instanceof Error && !(err instanceof RangeError) && /Mach-O/.test(err.message),
  );
  assert.throws(
    () => parseImage(Buffer.from([0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0])),
    (err) => err instanceof Error && !(err instanceof RangeError) && /Mach-O/.test(err.message),
  );
});
