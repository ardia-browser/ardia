import assert from "node:assert/strict";
import { test } from "node:test";

import { BULLET, hostLabel, maskedEdit } from "../src/mask.ts";

const dots = (count: number) => BULLET.repeat(count);

test("maskedEdit preserves trailing characters on middle inserts, replacements, prepends, appends and backspaces", () => {
  assert.equal(maskedEdit("abcdef", `${dots(2)}X${dots(4)}`), "abXcdef");
  assert.equal(maskedEdit("abcdef", `${dots(2)}XY${dots(2)}`), "abXYef");
  assert.equal(maskedEdit("abcdef", `Z${dots(6)}`), "Zabcdef");
  assert.equal(maskedEdit("abcdef", `${dots(6)}Z`), "abcdefZ");
  assert.equal(maskedEdit("abcdef", dots(4)), "abcd");
  assert.equal(maskedEdit("abcdef", ""), "");
  assert.equal(maskedEdit("abcdef", "newpass"), "newpass");
  assert.equal(maskedEdit("ab", `${dots(2)}X${dots(2)}`), "abX");
});

test("hostLabel names an IPv6 site by its whole address, like any other host", () => {
  assert.equal(hostLabel("http://[::1]:3000/login"), "[::1]");
  assert.equal(hostLabel("https://me@[2001:DB8::1]/"), "[2001:db8::1]");
  assert.equal(hostLabel("http://127.0.0.1:3000/login"), "127.0.0.1");
  assert.equal(hostLabel("https://me@Example.com:8443/login"), "example.com");
  assert.equal(hostLabel("ardia://settings"), "");
});
