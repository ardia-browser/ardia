import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { extname, join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";

const PATCH_NAME = "chromium-web-request-auth-headers.patch";
const HELPERS_PATH = "extensions/browser/api/web_request/web_request_api_helpers.cc";
const UNITTEST_PATH = "chrome/browser/extensions/api/web_request/web_request_api_unittest.cc";
const ENGINE_SOURCE_ROOTS = [
  "engine/chromium/src",
  "engine/core/src",
  "engine/desktop/src",
  "engine/linux/src",
  "engine/windows/src",
];
const SOURCE_EXTENSIONS = new Set([".cc", ".mm", ".h"]);
const RESPONSE_HEADER_PARAMS = ["original_response_headers", "old_response_headers"];

function collectSources(dir, out) {
  let entries;
  try {
    entries = readdirSync(dir);
  } catch {
    return;
  }
  for (const name of entries) {
    if (name === "tests") continue;
    const full = join(dir, name);
    const stat = statSync(full);
    if (stat.isDirectory()) {
      collectSources(full, out);
    } else if (SOURCE_EXTENSIONS.has(extname(name))) {
      out.push(full);
    }
  }
}

function skipCommentOrString(text, i) {
  const ch = text[i];
  const next = text[i + 1];
  if (ch === "/" && next === "/") {
    let j = i + 2;
    while (j < text.length && text[j] !== "\n") j += 1;
    return j;
  }
  if (ch === "/" && next === "*") {
    let j = i + 2;
    while (j < text.length && !(text[j] === "*" && text[j + 1] === "/")) j += 1;
    return Math.min(text.length, j + 2);
  }
  if (ch === '"' || ch === "'") {
    let j = i + 1;
    while (j < text.length) {
      if (text[j] === "\\") {
        j += 2;
        continue;
      }
      if (text[j] === ch) {
        return j + 1;
      }
      j += 1;
    }
    return text.length;
  }
  return i;
}

function stripCommentsAndStrings(text) {
  let out = "";
  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    const next = text[i + 1];
    if ((ch === "/" && next === "/") || (ch === "/" && next === "*") || ch === '"' || ch === "'") {
      const end = skipCommentOrString(text, i);
      out += text.slice(i, end).replace(/[^\n]/g, " ");
      i = end;
      continue;
    }
    out += ch;
    i += 1;
  }
  return out;
}

function matchingDelim(text, openIndex, openChar, closeChar) {
  let depth = 0;
  for (let i = openIndex; i < text.length; i += 1) {
    if (text[i] === openChar) depth += 1;
    else if (text[i] === closeChar) {
      depth -= 1;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function hasGuardBefore(body, derefIndex, param) {
  const prefix = body.slice(0, derefIndex);
  const patterns = [
    new RegExp(`!\\s*${param}\\b`),
    new RegExp(`\\b${param}\\s*==\\s*nullptr\\b`),
    new RegExp(`\\bnullptr\\s*==\\s*${param}\\b`),
    new RegExp(`\\b${param}\\s*!=\\s*nullptr\\b`),
    new RegExp(`\\bnullptr\\s*!=\\s*${param}\\b`),
    new RegExp(`\\bif\\s*\\(\\s*${param}\\s*(?:\\)|&&)`),
    new RegExp(`\\b${param}\\s*(?:&&|\\?)`),
  ];
  return patterns.some((re) => re.test(prefix));
}

function findUnguardedResponseHeaderDerefs(source, label) {
  const cleaned = stripCommentsAndStrings(source);
  const violations = [];
  const fnPattern = /[A-Za-z_][A-Za-z0-9_:<>\s*&]*\b[A-Za-z_][A-Za-z0-9_]*\s*\(/g;
  while (true) {
    const match = fnPattern.exec(cleaned);
    if (!match) break;
    const openParen = cleaned.indexOf("(", match.index);
    const closeParen = matchingDelim(cleaned, openParen, "(", ")");
    if (closeParen < 0) break;
    const params = cleaned.slice(openParen + 1, closeParen);
    const tracked = RESPONSE_HEADER_PARAMS.filter((param) =>
      new RegExp(`\\bHttpResponseHeaders\\s*\\*\\s*${param}\\b`).test(params),
    );
    if (tracked.length === 0) continue;
    let cursor = closeParen + 1;
    while (cursor < cleaned.length && /\s/.test(cleaned[cursor])) cursor += 1;
    const constMatch = /^(?:const|noexcept|override|final)\b/.exec(cleaned.slice(cursor));
    if (constMatch) {
      cursor += constMatch[0].length;
      while (cursor < cleaned.length && /\s/.test(cleaned[cursor])) cursor += 1;
    }
    if (cleaned[cursor] !== "{") continue;
    const closeBrace = matchingDelim(cleaned, cursor, "{", "}");
    if (closeBrace < 0) break;
    const body = cleaned.slice(cursor, closeBrace + 1);
    for (const param of tracked) {
      const deref = new RegExp(`\\b${param}\\s*->`, "g");
      const hit = deref.exec(body);
      if (hit && !hasGuardBefore(body, hit.index, param)) {
        violations.push(`${label}: dereferences ${param}-> without a prior null check`);
      }
    }
    fnPattern.lastIndex = closeBrace + 1;
  }
  return violations;
}

function parsePatchFiles(text) {
  const files = new Map();
  let current = null;
  let hunk = null;
  for (const line of text.split("\n")) {
    if (line.startsWith("+++ b/")) {
      current = [];
      hunk = null;
      files.set(line.slice(6), current);
    } else if (line.startsWith("@@ ") && current) {
      hunk = { header: line, added: [], all: [] };
      current.push(hunk);
    } else if (hunk) {
      hunk.all.push(line);
      if (line.startsWith("+") && !line.startsWith("+++ ")) {
        hunk.added.push(line.slice(1));
      }
    }
  }
  return files;
}

function normalize(lines) {
  return lines.join("\n").replace(/\s+/g, " ").trim();
}

test("webRequest auth header patch guards all three response-header helpers (#20229)", () => {
  assert.match(read("engine/patches/series"), new RegExp(`^chromium ${PATCH_NAME}$`, "m"));
  assert.ok(read("engine/windows/accepted-patches.txt").split("\n").includes(PATCH_NAME));

  const patchFiles = parsePatchFiles(read(`engine/patches/${PATCH_NAME}`));
  const helperHunks = patchFiles.get(HELPERS_PATH) ?? [];
  assert.equal(helperHunks.length, 3);
  assert.match(
    normalize(helperHunks[0].added),
    /if \(!old_response_headers \|\| !new_response_headers\)/,
  );
  assert.match(
    normalize(helperHunks[1].added),
    /if \(!original_response_headers\) \{ return; \}/,
  );
  assert.match(
    normalize(helperHunks[1].all),
    /override_response_headers->get\(\) == nullptr/,
  );
  assert.match(
    normalize(helperHunks[2].added),
    /if \(!original_response_headers\) \{ return; \}/,
  );
  assert.match(
    normalize(helperHunks[2].all),
    /DCHECK\(matched_dnr_actions\);/,
  );

  const testHunks = patchFiles.get(UNITTEST_PATH) ?? [];
  const testAdded = testHunks.flatMap((hunk) => hunk.added).join("\n");
  for (const name of [
    "HeaderlessChallengeSkipsHeaderDelta",
    "HeaderlessChallengeSkipsHeaderRules",
    "HeaderlessChallengeSkipsHeaderMerge",
    "HeaderlessChallengeSkipsCookieMerge",
  ]) {
    assert.match(
      testAdded,
      new RegExp(`TEST\\(ExtensionWebRequestHelpersTest,\\s*${name}\\)`),
    );
  }
});

test("findUnguardedResponseHeaderDerefs flags missing null checks and allows guarded ones (#20229)", () => {
  assert.deepEqual(
    findUnguardedResponseHeaderDerefs(
      "void Delta(const net::HttpResponseHeaders* old_response_headers, int* out) { if (!out) { return; } old_response_headers->EnumerateHeaderLines(); }",
      "unguarded-old.cc",
    ),
    ["unguarded-old.cc: dereferences old_response_headers-> without a prior null check"],
  );
  assert.deepEqual(
    findUnguardedResponseHeaderDerefs(
      "void Merge(const net::HttpResponseHeaders* original_response_headers) { original_response_headers->raw_headers(); }",
      "unguarded-original.cc",
    ),
    ["unguarded-original.cc: dereferences original_response_headers-> without a prior null check"],
  );
  assert.deepEqual(
    findUnguardedResponseHeaderDerefs(
      "void Delta(const net::HttpResponseHeaders* old_response_headers, int* out) { if (!old_response_headers || !out) { return; } old_response_headers->EnumerateHeaderLines(); }",
      "guarded-old.cc",
    ),
    [],
  );
  assert.deepEqual(
    findUnguardedResponseHeaderDerefs(
      "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (!original_response_headers) { return; } original_response_headers->raw_headers(); }",
      "guarded-original.cc",
    ),
    [],
  );
  assert.deepEqual(
    findUnguardedResponseHeaderDerefs(
      "std::string Raw(const net::HttpResponseHeaders* original_response_headers) { return original_response_headers ? original_response_headers->raw_headers() : std::string(); }",
      "guarded-ternary.cc",
    ),
    [],
  );
});

test("no engine source dereferences old_response_headers or original_response_headers without a null check (#20229)", () => {
  const files = [];
  for (const rel of ENGINE_SOURCE_ROOTS) {
    collectSources(join(root, rel), files);
  }
  const violations = [];
  for (const file of files) {
    violations.push(
      ...findUnguardedResponseHeaderDerefs(
        readFileSync(file, "utf8"),
        file.slice(root.length + 1),
      ),
    );
  }
  assert.deepEqual(violations, []);
});
