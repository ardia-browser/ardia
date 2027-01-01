import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read } from "../../../scripts/lib/gpui-source.mjs";

const checksSanitize = (source) => {
  const redact = source.match(/fn redact_with\([\s\S]*?\n\}/)?.[0] ?? "";
  const homeAt = redact.indexOf("redact_windows_home_paths(");
  const textAt = redact.indexOf("rules.text");
  const scrubText = source.match(/pub fn scrub_text\([\s\S]*?\n\}/)?.[0] ?? "";
  const preAt = scrubText.indexOf("redact_windows_home_paths(");
  const takeAt = scrubText.indexOf("take_chars(");
  const scrubSym = source.match(/pub\(crate\) fn scrub_symbol\([\s\S]*?\n\}/)?.[0] ?? "";
  const quotedAt = scrubSym.indexOf("QUOTED");
  const pathAt = scrubSym.indexOf("PATH_LIKE");
  return (
    homeAt > 0 &&
    textAt > homeAt &&
    preAt > 0 &&
    takeAt > preAt &&
    quotedAt > 0 &&
    pathAt > quotedAt &&
    /windows_path\s*:/.test(source) &&
    /replace_paths\(&rules\.windows_path/.test(source)
  );
};

const checksCrash = (source) =>
  !/\.rsplit\('\/'\)/.test(source) && /\.rsplit\(\['\/',\s*'\\\\'\]\)/.test(source) && /scrub_text\(/.test(source);

const checksNativeCrash = (source) =>
  /sanitize::scrub_symbol\(/.test(source) && !/path_like,\s*r"\\S\*\/\\S\*"/.test(source);

const checksCliScrub = (source) => {
  const scrub = source.match(/export function scrub\([\s\S]*?\n\}/)?.[0] ?? "";
  const winAt = scrub.indexOf("redactWindowsHomePaths(");
  const homeAt = scrub.indexOf("HOME_PATH");
  return (
    winAt > 0 &&
    homeAt > winAt &&
    /HOME_PATH[\s\S]*?<user>[\s\S]*?\\\[user\\\]/.test(source) &&
    !/new RegExp\(String\.raw/.test(source)
  );
};

test("telemetry and CLI scrubbers redact Windows backslash home paths (#20565)", () => {
  assert.equal(
    checksSanitize(
      "fn redact_with() { let mut text = redact_windows_home_paths(&s); for p in rules.text { replace_paths(&rules.windows_path, &text); }\n}\npub fn scrub_text() { let p = redact_windows_home_paths(&w); take_chars(&p, 1);\n}\npub(crate) fn scrub_symbol() { static QUOTED; static PATH_LIKE;\n}\nwindows_path: compile()",
    ),
    true,
  );
  assert.equal(
    checksSanitize(
      "fn redact_with() { let mut text = redact_windows_home_paths(&s); for p in rules.text { replace_paths(&rules.windows_path, &text); }\n}\npub fn scrub_text() { take_chars(&w, 1); redact_windows_home_paths(&w);\n}\npub(crate) fn scrub_symbol() { static PATH_LIKE; static QUOTED;\n}\nwindows_path: compile()",
    ),
    false,
  );
  assert.equal(checksSanitize("fn redact_with() { for p in rules.text {} }\n"), false);
  assert.equal(checksCrash("fn f(s: &str) { s.rsplit(['/', '\\\\']); scrub_text(s, 200); }"), true);
  assert.equal(checksCrash("fn f(s: &str) { s.rsplit('/'); scrub_text(s, 200); }"), false);
  assert.equal(checksNativeCrash("let cleaned = crate::sanitize::scrub_symbol(symbol);"), true);
  assert.equal(checksNativeCrash('pattern!(path_like, r"\\S*/\\S*");'), false);
  assert.equal(checksCliScrub("const HOME_PATH = /(<user>|\\[user\\])/;\nexport function scrub(s) { s = redactWindowsHomePaths(s); s = s.replace(HOME_PATH, '');\n}"), true);
  assert.equal(checksCliScrub("const HOME_PATH = new RegExp(String.raw`a`);\nexport function scrub(s) { s = s.replace(HOME_PATH, '');\n}"), false);
  assert.ok(checksSanitize(production(read("crates/telemetry/src/sanitize.rs"))), "sanitize.rs must run redact_windows_home_paths before rules.text and clipping, QUOTED before PATH_LIKE, and include windows_path");
  assert.ok(checksCrash(production(read("crates/telemetry/src/crash.rs"))), "crash.rs must split panic paths on both / and \\ and scrub exception text");
  assert.ok(checksNativeCrash(production(read("crates/telemetry/src/native_crash.rs"))), "native_crash.rs must scrub symbols via sanitize::scrub_symbol");
  assert.ok(checksCliScrub(read("plugins/cli/ts/src/scrub.ts")), "scrub.ts must run redactWindowsHomePaths before HOME_PATH without new RegExp(String.raw)");
});
