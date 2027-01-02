import assert from "node:assert/strict";
import { test } from "node:test";
import { parseTotp } from "../src/totp.ts";

test("parseTotp preserves literal '+' in path labels while still decoding '+' as space in query parameters", () => {
  const cfg = parseTotp("otpauth://totp/Google+:alice+work@example.com?secret=JBSWY3DPEHPK3PXP&issuer=My+Org");
  assert.equal(cfg.account, "alice+work@example.com");
  assert.equal(cfg.issuer, "My Org");

  const labelIssuer = parseTotp("otpauth://totp/C++%20Club:bob+dev@example.com?secret=JBSWY3DPEHPK3PXP");
  assert.equal(labelIssuer.issuer, "C++ Club");
  assert.equal(labelIssuer.account, "bob+dev@example.com");
});
