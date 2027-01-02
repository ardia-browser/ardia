import assert from "node:assert/strict";
import { test } from "node:test";
import { safeNext } from "./safe-next.ts";

const ORIGIN = "http://localhost";
const landsOn = (path: string) => new URL(path, `${ORIGIN}/sign-in`);

test("safeNext keeps same-origin paths with their query and fragment", () => {
  for (const [value, expected] of [
    ["/settings?tab=general#top", "/settings?tab=general#top"],
    ["http://localhost/overview", "/overview"],
    ["people?range=30d", "/people?range=30d"],
    ["/a//b", "/a//b"],
    ["/search?next=//evil.example", "/search?next=//evil.example"],
    ["/#//evil.example", "/#//evil.example"],
  ] as const) {
    assert.equal(safeNext(value), expected, value);
  }
});

test("safeNext sends anything that leaves the site, or could once it is parsed again, to the start page", () => {
  for (const value of [
    "//evil.example/phish",
    "///evil.example/phish",
    "http://localhost//evil.example/phish",
    "http:\\\\localhost\\\\evil.example/phish",
    "/\\evil.example/phish",
    "\\\\evil.example/phish",
    "/.//evil.example/phish",
    "/..//evil.example/phish",
    "/.\\/evil.example/phish",
    "/%2e//evil.example/phish",
    "/a/..//evil.example/phish",
    "/\t/evil.example/phish",
    "/\n/evil.example/phish",
    "\u0000//evil.example/phish",
    "https://evil.example/phish",
    "http://localhost@evil.example/phish",
    "http://localhost.evil.example/phish",
    "http://localhost:8080/phish",
    "https://localhost/phish",
    "blob:http://localhost/phish",
    "javascript:alert(1)",
    "data:text/html,phish",
    "http://[",
    "",
    null,
    undefined,
    ["/settings"],
  ]) {
    assert.equal(safeNext(value), "/", JSON.stringify(value));
  }
});

test("safeNext leaves encoded and look-alike slashes as part of a path on this site", () => {
  for (const value of ["/%2F/evil.example", "/%2f%2fevil.example", "/%5Cevil.example", "/%09/evil.example", "/\uFF0F/evil.example", "/\u2215/evil.example", "/ /evil.example"]) {
    const path = safeNext(value);
    assert.match(path, /^\/[^/\\]/, value);
    assert.equal(landsOn(path).origin, ORIGIN, value);
  }
});

test("every mix of slashes, dots, control characters and hosts stays on this site, and a second pass changes nothing", () => {
  const pieces = ["/", "\\", ".", "..", "%2e", "%2F", "%5C", "\t", "\n", "\uFF0F", "localhost", "evil.example", "http:", "blob:", "@", "?", "#"];
  const grow = (values: string[]) => values.flatMap((value) => pieces.map((piece) => value + piece));
  const short = grow(grow(grow([""])));
  const starts = ["", "/", "//", "/.//", "http://localhost/", "http://localhost//"];
  const ends = ["", "/evil.example", "//evil.example", "//localhost//evil.example"];
  for (const start of starts) {
    for (const middle of short) {
      for (const end of ends) {
        const value = start + middle + end;
        const path = safeNext(value);
        assert.match(path, /^\/(?![/\\])/, JSON.stringify(value));
        assert.equal(landsOn(path).origin, ORIGIN, JSON.stringify(value));
        assert.equal(safeNext(path), path, JSON.stringify(value));
      }
    }
  }
});
