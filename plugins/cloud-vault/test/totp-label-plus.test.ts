import assert from "node:assert/strict";
import { test } from "node:test";
import { parseTotp } from "../src/totp.ts";

const SECRET = "secret=JBSWY3DPEHPK3PXP";
const named = (link: string) => {
  const { issuer, account } = parseTotp(link);
  return { issuer, account };
};

test("a plus in an otpauth label stays a plus", () => {
  for (const [label, issuer, account] of [
    ["Google+:alice+work@example.com", "Google+", "alice+work@example.com"],
    ["Google%2B:alice%2Bwork%40example.com", "Google+", "alice+work@example.com"],
    ["C++%20Club:bob+dev@example.com", "C++ Club", "bob+dev@example.com"],
    ["Example%3Aalice+work", "Example", "alice+work"],
    ["Example:%20alice+work", "Example", "alice+work"],
    ["alice+work@example.com", undefined, "alice+work@example.com"],
    ["Example:100%+me", "Example", "100%+me"],
  ] as const) {
    assert.deepEqual(named(`otpauth://totp/${label}?${SECRET}`), { issuer, account }, label);
  }
});

test("a plus in an otpauth query is a space and %2B is a plus", () => {
  for (const [query, issuer] of [
    ["issuer=My+Org", "My Org"],
    ["issuer=My%20Org", "My Org"],
    ["issuer=Google%2B", "Google+"],
    ["issuer=C%2B%2B+Club", "C++ Club"],
    ["issuer=100%+Club", "100% Club"],
  ] as const) {
    assert.deepEqual(named(`otpauth://totp/Google+:alice+work?${SECRET}&${query}`), { issuer, account: "alice+work" }, query);
  }
  assert.equal(parseTotp("otpauth://totp/Example:me?secret=JBSW+Y3DP+EHPK+3PXP").secret, "JBSWY3DPEHPK3PXP");
});
