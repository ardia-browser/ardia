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
      if (text[j] === ch) return j + 1;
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

function skipWs(text, i, limit) {
  while (i < limit && /\s/.test(text[i])) i += 1;
  return i;
}

function unwrapOuterParens(expr) {
  let s = expr.trim();
  while (s.startsWith("(") && matchingDelim(s, 0, "(", ")") === s.length - 1) {
    s = s.slice(1, -1).trim();
  }
  return s;
}

function splitTopLevel(expr, op) {
  const parts = [];
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  let start = 0;
  for (let i = 0; i < expr.length; i += 1) {
    const ch = expr[i];
    if (ch === "(") paren += 1;
    else if (ch === ")") paren = Math.max(0, paren - 1);
    else if (ch === "[") bracket += 1;
    else if (ch === "]") bracket = Math.max(0, bracket - 1);
    else if (ch === "{") brace += 1;
    else if (ch === "}") brace = Math.max(0, brace - 1);
    else if (paren === 0 && bracket === 0 && brace === 0 && expr.startsWith(op, i)) {
      parts.push(expr.slice(start, i));
      i += op.length - 1;
      start = i + 1;
    }
  }
  parts.push(expr.slice(start));
  return parts;
}

function isNullAtom(expr, param) {
  const s = unwrapOuterParens(expr);
  return (
    new RegExp(`^!\\s*${param}$`).test(s) ||
    new RegExp(`^${param}\\s*==\\s*nullptr$`).test(s) ||
    new RegExp(`^nullptr\\s*==\\s*${param}$`).test(s)
  );
}

function isNonNullAtom(expr, param) {
  const s = unwrapOuterParens(expr);
  return (
    new RegExp(`^${param}$`).test(s) ||
    new RegExp(`^${param}\\s*!=\\s*nullptr$`).test(s) ||
    new RegExp(`^nullptr\\s*!=\\s*${param}$`).test(s)
  );
}

function conditionImpliesTrueWhenNull(cond, param) {
  const s = unwrapOuterParens(cond);
  if (isNullAtom(s, param)) return true;
  const parts = splitTopLevel(s, "||");
  return parts.length > 1 && parts.some((part) => conditionImpliesTrueWhenNull(part, param));
}

function conditionRequiresNonNull(cond, param) {
  const s = unwrapOuterParens(cond);
  if (isNonNullAtom(s, param)) return true;
  const orParts = splitTopLevel(s, "||");
  if (orParts.length > 1) return orParts.every((part) => conditionRequiresNonNull(part, param));
  const andParts = splitTopLevel(s, "&&");
  return andParts.length > 1 && andParts.some((part) => conditionRequiresNonNull(part, param));
}

function parseStatementSpan(text, pos, limit) {
  const start = skipWs(text, pos, limit);
  if (start >= limit) return null;
  if (text[start] === "{") {
    const close = matchingDelim(text, start, "{", "}");
    const end = close >= 0 && close < limit ? close + 1 : limit;
    return { kind: "block", start, end };
  }
  const rest = text.slice(start, limit);
  const ifMatch = /^if\b(?:\s+constexpr\b)?\s*\(/.exec(rest);
  if (ifMatch) {
    const openParen = start + ifMatch[0].length - 1;
    const closeParen = matchingDelim(text, openParen, "(", ")");
    if (closeParen < 0 || closeParen >= limit) return { kind: "simple", start, end: limit };
    const thenStmt = parseStatementSpan(text, closeParen + 1, limit);
    if (!thenStmt) return { kind: "if", start, end: closeParen + 1, condStart: openParen + 1, condEnd: closeParen, thenStmt: null, elseStmt: null };
    let end = thenStmt.end;
    let elseStmt = null;
    const afterThen = skipWs(text, thenStmt.end, limit);
    if (/^else\b/.test(text.slice(afterThen, limit))) {
      elseStmt = parseStatementSpan(text, afterThen + 4, limit);
      if (elseStmt) end = elseStmt.end;
    }
    return { kind: "if", start, end, condStart: openParen + 1, condEnd: closeParen, thenStmt, elseStmt };
  }
  const ctrlMatch = /^(?:for|while|switch)\b\s*\(/.exec(rest);
  if (ctrlMatch) {
    const openParen = start + ctrlMatch[0].length - 1;
    const closeParen = matchingDelim(text, openParen, "(", ")");
    if (closeParen >= 0 && closeParen < limit) {
      const inner = parseStatementSpan(text, closeParen + 1, limit);
      return { kind: "other", start, end: inner ? inner.end : closeParen + 1, inner };
    }
  }
  const doMatch = /^do\b/.exec(rest);
  if (doMatch) {
    const inner = parseStatementSpan(text, start + 2, limit);
    if (inner) {
      let end = inner.end;
      const after = skipWs(text, end, limit);
      const whileMatch = /^while\b\s*\(/.exec(text.slice(after, limit));
      if (whileMatch) {
        const closeParen = matchingDelim(text, after + whileMatch[0].length - 1, "(", ")");
        if (closeParen >= 0 && closeParen < limit) {
          end = skipWs(text, closeParen + 1, limit);
          if (end < limit && text[end] === ";") end += 1;
        }
      }
      return { kind: "other", start, end: Math.max(end, start + 1), inner };
    }
  }
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  for (let i = start; i < limit; i += 1) {
    const ch = text[i];
    if (ch === "(") paren += 1;
    else if (ch === ")") paren = Math.max(0, paren - 1);
    else if (ch === "[") bracket += 1;
    else if (ch === "]") bracket = Math.max(0, bracket - 1);
    else if (ch === "{") brace += 1;
    else if (ch === "}") {
      if (brace === 0) return { kind: "simple", start, end: i + 1 };
      brace -= 1;
    } else if (ch === ";" && paren === 0 && bracket === 0 && brace === 0) {
      return { kind: "simple", start, end: i + 1 };
    }
  }
  return { kind: "simple", start, end: limit };
}

function parseBlockStatements(text, openBrace, closeBrace) {
  const stmts = [];
  let pos = openBrace + 1;
  while (pos < closeBrace) {
    const stmt = parseStatementSpan(text, pos, closeBrace);
    if (!stmt || stmt.end <= pos) break;
    stmts.push(stmt);
    pos = stmt.end;
  }
  return stmts;
}

function statementAlwaysReturns(text, stmt) {
  if (!stmt) return false;
  if (stmt.kind === "simple") return /^return\b/.test(text.slice(stmt.start, stmt.end).trim());
  if (stmt.kind === "block") {
    return parseBlockStatements(text, stmt.start, stmt.end - 1).some(
      (child) => child.kind === "simple" && /^return\b/.test(text.slice(child.start, child.end).trim()),
    );
  }
  return false;
}

function extractShortCircuitLhs(body, opIndex, stopAtOr) {
  let paren = 0;
  let bracket = 0;
  let start = 0;
  for (let i = opIndex - 1; i >= 0; i -= 1) {
    const ch = body[i];
    if (ch === ")") paren += 1;
    else if (ch === "]") bracket += 1;
    else if (ch === "(") {
      if (paren === 0) {
        start = i + 1;
        break;
      }
      paren -= 1;
    } else if (ch === "[") {
      if (bracket === 0) {
        start = i + 1;
        break;
      }
      bracket -= 1;
    } else if (paren === 0 && bracket === 0) {
      if (ch === ";" || ch === "{" || ch === "}" || ch === "," || ch === "?" || ch === ":") {
        start = i + 1;
        break;
      }
      if (stopAtOr && ch === "|" && body[i - 1] === "|") {
        start = i + 1;
        break;
      }
      if (ch === "=") {
        const prev = body[i - 1];
        const next = body[i + 1];
        if (prev !== "=" && prev !== "!" && prev !== "<" && prev !== ">" && next !== "=") {
          start = i + 1;
          break;
        }
      }
    }
  }
  return body.slice(start, opIndex).trim().replace(/^return\s+/, "");
}

function hasShortCircuitGuard(body, derefIndex, param) {
  let paren = 0;
  let bracket = 0;
  let ternaryColon = 0;
  let blocked = false;
  for (let i = derefIndex - 1; i >= 0; i -= 1) {
    const ch = body[i];
    if (ch === ")") paren += 1;
    else if (ch === "]") bracket += 1;
    else if (ch === "(") {
      if (paren > 0) paren -= 1;
      else blocked = false;
    } else if (ch === "[") {
      if (bracket > 0) bracket -= 1;
      else blocked = false;
    } else if (paren === 0 && bracket === 0) {
      if (ch === ";" || ch === "{" || ch === "}") return false;
      if (ch === ",") {
        blocked = true;
      } else if (ch === "|" && body[i - 1] === "|") {
        blocked = true;
        i -= 1;
      } else if (ch === ":" && body[i - 1] !== ":" && body[i + 1] !== ":") {
        ternaryColon += 1;
      } else if (ch === "?") {
        if (ternaryColon > 0) {
          ternaryColon -= 1;
        } else if (!blocked) {
          if (conditionRequiresNonNull(extractShortCircuitLhs(body, i, false), param)) return true;
        }
      } else if (ch === "&" && body[i - 1] === "&") {
        if (!blocked && ternaryColon === 0) {
          if (conditionRequiresNonNull(extractShortCircuitLhs(body, i - 1, true), param)) return true;
        }
        i -= 1;
      }
    }
  }
  return false;
}

function isGuardedInStatement(body, stmt, derefIndex, param, inheritedGuard) {
  if (inheritedGuard) return true;
  if (stmt.kind === "block") {
    return isGuardedInStatements(body, parseBlockStatements(body, stmt.start, stmt.end - 1), derefIndex, param, false);
  }
  if (stmt.kind === "if") {
    const cond = body.slice(stmt.condStart, stmt.condEnd);
    if (stmt.thenStmt && derefIndex >= stmt.thenStmt.start && derefIndex < stmt.thenStmt.end) {
      return isGuardedInStatement(body, stmt.thenStmt, derefIndex, param, conditionRequiresNonNull(cond, param));
    }
    if (stmt.elseStmt && derefIndex >= stmt.elseStmt.start && derefIndex < stmt.elseStmt.end) {
      return isGuardedInStatement(body, stmt.elseStmt, derefIndex, param, conditionImpliesTrueWhenNull(cond, param));
    }
    return hasShortCircuitGuard(body, derefIndex, param);
  }
  if (stmt.kind === "other" && stmt.inner && derefIndex >= stmt.inner.start && derefIndex < stmt.inner.end) {
    return isGuardedInStatement(body, stmt.inner, derefIndex, param, false);
  }
  return hasShortCircuitGuard(body, derefIndex, param);
}

function isGuardedInStatements(body, stmts, derefIndex, param, inheritedGuard) {
  let guarded = inheritedGuard;
  for (const stmt of stmts) {
    if (derefIndex < stmt.start) return guarded;
    if (derefIndex < stmt.end) return isGuardedInStatement(body, stmt, derefIndex, param, guarded);
    if (stmt.kind === "if") {
      const cond = body.slice(stmt.condStart, stmt.condEnd);
      if (conditionImpliesTrueWhenNull(cond, param) && statementAlwaysReturns(body, stmt.thenStmt)) {
        guarded = true;
      }
    }
  }
  return guarded;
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
    const stmts = parseBlockStatements(body, 0, body.length - 1);
    for (const param of tracked) {
      const deref = new RegExp(`\\b${param}\\s*->`, "g");
      for (let hit = deref.exec(body); hit; hit = deref.exec(body)) {
        if (!isGuardedInStatements(body, stmts, hit.index, param, false)) {
          violations.push(`${label}: dereferences ${param}-> without a prior null check`);
        }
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
  assert.match(normalize(helperHunks[0].added), /if \(!old_response_headers \|\| !new_response_headers\)/);
  assert.match(normalize(helperHunks[1].added), /if \(!original_response_headers\) \{ return; \}/);
  assert.match(normalize(helperHunks[1].all), /override_response_headers->get\(\) == nullptr/);
  assert.match(normalize(helperHunks[2].added), /if \(!original_response_headers\) \{ return; \}/);
  assert.match(normalize(helperHunks[2].all), /DCHECK\(matched_dnr_actions\);/);

  const testHunks = patchFiles.get(UNITTEST_PATH) ?? [];
  const testAdded = testHunks.flatMap((hunk) => hunk.added).join("\n");
  for (const name of [
    "HeaderlessChallengeSkipsHeaderDelta",
    "HeaderlessChallengeSkipsHeaderRules",
    "HeaderlessChallengeSkipsHeaderMerge",
    "HeaderlessChallengeSkipsCookieMerge",
  ]) {
    assert.match(testAdded, new RegExp(`TEST\\(ExtensionWebRequestHelpersTest,\\s*${name}\\)`));
  }
});

test("findUnguardedResponseHeaderDerefs rejects bypasses and accepts guarded accesses (#20229)", () => {
  const rejected = [
    ["unguarded-old.cc", "old_response_headers", "void Delta(const net::HttpResponseHeaders* old_response_headers, int* out) { if (!out) { return; } old_response_headers->EnumerateHeaderLines(); }"],
    ["unguarded-original.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers) { original_response_headers->raw_headers(); }"],
    ["non-returning-null-branch.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (!original_response_headers) { RecordMissingHeaders(); } original_response_headers->raw_headers(); }"],
    ["inverted-early-return.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (original_response_headers != nullptr) { return; } original_response_headers->raw_headers(); }"],
    ["and-early-return.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool flag) { if (!original_response_headers && flag) { return; } original_response_headers->raw_headers(); }"],
    ["nested-return-in-null-branch.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool flag) { if (!original_response_headers) { if (flag) { return; } } original_response_headers->raw_headers(); }"],
    ["nested-early-return.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool flag) { if (flag) { if (!original_response_headers) { return; } } original_response_headers->raw_headers(); }"],
    ["second-deref-unguarded.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (original_response_headers) { original_response_headers->a(); } original_response_headers->b(); }"],
    ["or-nonnull-check.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool fallback) { if (original_response_headers || fallback) { original_response_headers->a(); } }"],
    ["or-and-precedence-left.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool fallback, bool flag) { if (fallback || flag && original_response_headers) { original_response_headers->raw_headers(); } }"],
    ["or-and-precedence-right.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool fallback, bool flag) { if (original_response_headers && flag || fallback) { original_response_headers->raw_headers(); } }"],
    ["or-short-circuit.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (original_response_headers || original_response_headers->a()) {} }"],
    ["ternary-false-branch.cc", "original_response_headers", 'std::string Raw(const net::HttpResponseHeaders* original_response_headers) { return original_response_headers ? "" : original_response_headers->raw_headers(); }'],
    ["comma-after-and.cc", "original_response_headers", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool flag) { Consume(original_response_headers && flag, original_response_headers->raw_headers()); }"],
  ];
  for (const [label, param, source] of rejected) {
    assert.deepEqual(
      findUnguardedResponseHeaderDerefs(source, label),
      [`${label}: dereferences ${param}-> without a prior null check`],
      label,
    );
  }

  const accepted = [
    ["guarded-old.cc", "void Delta(const net::HttpResponseHeaders* old_response_headers, int* out) { if (!old_response_headers || !out) { return result; } old_response_headers->EnumerateHeaderLines(); }"],
    ["guarded-original.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (!original_response_headers) { return; } original_response_headers->raw_headers(); }"],
    ["enclosing-if.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (original_response_headers) { original_response_headers->a(); } }"],
    ["enclosing-and-if.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool flag) { if (flag && original_response_headers != nullptr) { original_response_headers->a(); } }"],
    ["paren-or-and-if.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool fallback, bool flag) { if ((fallback || flag) && original_response_headers) { original_response_headers->raw_headers(); } }"],
    ["else-of-null.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (!original_response_headers) { Log(); } else { original_response_headers->a(); } }"],
    ["else-of-or-null.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers, bool flag) { if (!original_response_headers || !flag) { Log(); } else { original_response_headers->a(); } }"],
    ["short-circuit-and.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers) { if (original_response_headers && original_response_headers->a()) {} }"],
    ["guarded-ternary.cc", "std::string Raw(const net::HttpResponseHeaders* original_response_headers) { return original_response_headers ? original_response_headers->raw_headers() : std::string(); }"],
    ["block-local-early-return.cc", "void Merge(const net::HttpResponseHeaders* original_response_headers, void* override_headers) { if (override_headers == nullptr) { if (!original_response_headers) { return; } original_response_headers->raw_headers(); } }"],
  ];
  for (const [label, source] of accepted) {
    assert.deepEqual(findUnguardedResponseHeaderDerefs(source, label), [], label);
  }
});

test("no engine source dereferences old_response_headers or original_response_headers without a null check (#20229)", () => {
  const files = [];
  for (const rel of ENGINE_SOURCE_ROOTS) {
    collectSources(join(root, rel), files);
  }
  const violations = [];
  for (const file of files) {
    violations.push(...findUnguardedResponseHeaderDerefs(readFileSync(file, "utf8"), file.slice(root.length + 1)));
  }
  assert.deepEqual(violations, []);
});
