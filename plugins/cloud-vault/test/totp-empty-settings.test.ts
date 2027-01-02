import assert from "node:assert/strict";
import { test } from "node:test";
import { parseTotp } from "../src/totp.ts";

test("otpauth links with empty or valueless settings fall back to defaults", () => {
  const plain = parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP");
  assert.deepEqual(plain, {
    secret: "JBSWY3DPEHPK3PXP",
    algorithm: "SHA-1",
    digits: 6,
    period: 30,
    issuer: "Example",
    account: "me",
  });
  for (const extra of [
    "&algorithm=",
    "&digits=",
    "&period=",
    "&algorithm=&digits=&period=",
    "&algorithm=&digits=&period=&issuer=",
    "&algorithm&digits&period",
    "&algorithm&digits&period&issuer",
  ]) {
    assert.deepEqual(parseTotp(`otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP${extra}`), plain, extra);
  }
  assert.deepEqual(parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&algorithm=SHA256&digits=&period="), {
    ...plain,
    algorithm: "SHA-256",
  });
  assert.deepEqual(parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&algorithm=&digits=8&period=60"), {
    ...plain,
    digits: 8,
    period: 60,
  });
  assert.deepEqual(parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&algorithm=&digits=&period=", true), plain);
});

test("explicit invalid or empty-secret otpauth settings remain rejected", () => {
  assert.throws(() => parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&digits=0"), /6 to 8/);
  assert.throws(() => parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&period=0"), /period/);
  assert.throws(() => parseTotp("otpauth://totp/Example:me?secret=JBSWY3DPEHPK3PXP&algorithm=MD5"), /algorithm/);
  assert.throws(() => parseTotp("otpauth://totp/Example:me?secret="), /no secret/);
  assert.throws(() => parseTotp("otpauth://totp/Example:me?secret=&algorithm=&digits=&period="), /no secret/);
  assert.throws(() => parseTotp("otpauth://totp/Example:me?secret"), /no secret/);
});
