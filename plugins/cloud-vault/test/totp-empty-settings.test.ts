import assert from "node:assert/strict";
import { test } from "node:test";
import { parseTotp } from "../src/totp.ts";

test("an otpauth link with empty settings uses the usual ones", () => {
  const plain = parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP");
  for (const extra of ["&algorithm=", "&digits=", "&period=", "&algorithm=&digits=&period=&issuer=", "&algorithm&digits&period"]) {
    assert.deepEqual(parseTotp(`otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP${extra}`), plain, extra);
  }
  assert.throws(() => parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&digits=0"), /6 to 8/);
});
