import assert from "node:assert/strict";
import { test } from "node:test";
import { requirePackage } from "../../../scripts/lib/packages.cjs";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const ts = requirePackage("typescript");
const TWEET_TEXT = "apps/dashboard/src/lib/tweet-text.ts";
const NUMERIC_ONLY_SAMPLES = ["#1", "#2026", "my #1 browser of #2026"];
const VALID_HASHTAG_SAMPLES = ["#browsers", "#2026goals", "#2026_", "#ブラウザ"];

function unwrap(node) {
  let current = node;
  while (
    current &&
    (ts.isParenthesizedExpression(current) ||
      ts.isNonNullExpression(current) ||
      ts.isAsExpression(current) ||
      ts.isTypeAssertionExpression?.(current) ||
      ts.isSatisfiesExpression?.(current) ||
      ts.isExpressionWithTypeArguments(current))
  ) {
    current = current.expression;
  }
  return current;
}

const literalText = (node) => {
  const value = unwrap(node);
  return value && (ts.isStringLiteral(value) || ts.isNoSubstitutionTemplateLiteral(value)) ? value.text : null;
};

function regexFromNode(node) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isRegularExpressionLiteral(expr)) {
    const end = expr.text.lastIndexOf("/");
    if (end <= 0) return null;
    try {
      return new RegExp(expr.text.slice(1, end), expr.text.slice(end + 1));
    } catch {
      return null;
    }
  }
  if (ts.isNewExpression(expr) || ts.isCallExpression(expr)) {
    const callee = unwrap(expr.expression);
    if (ts.isIdentifier(callee) && callee.text === "RegExp") {
      const pattern = literalText(expr.arguments?.[0]);
      if (pattern === null) return null;
      const flags = expr.arguments?.[1] ? literalText(expr.arguments[1]) : "";
      if (flags === null) return null;
      try {
        return new RegExp(pattern, flags);
      } catch {
        return null;
      }
    }
  }
  return null;
}

function eachNode(node, visit) {
  visit(node);
  ts.forEachChild(node, (child) => eachNode(child, visit));
}

function collectRegexDecls(statements) {
  const map = new Map();
  for (const stmt of statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const regex = regexFromNode(decl.initializer);
      if (regex) map.set(decl.name.text, regex);
    }
  }
  return map;
}

function findTweetSegments(sourceFile) {
  for (const stmt of sourceFile.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === "tweetSegments" && stmt.body) {
      return stmt.body;
    }
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || decl.name.text !== "tweetSegments" || !decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init))) return init.body;
    }
  }
  return null;
}

function resolveRegex(node, localRegexes, moduleRegexes) {
  const direct = regexFromNode(node);
  if (direct) return direct;
  const expr = unwrap(node);
  if (expr && ts.isIdentifier(expr)) {
    return localRegexes.get(expr.text) ?? moduleRegexes.get(expr.text) ?? null;
  }
  return null;
}

function hashtagRegexViolations(source) {
  const sourceFile = ts.createSourceFile(TWEET_TEXT, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const body = findTweetSegments(sourceFile);
  if (!body) return ["tweetSegments function not found"];
  const moduleRegexes = collectRegexDecls(sourceFile.statements);
  const localRegexes = new Map();
  const matchAllRegexes = [];
  const execRegexes = [];
  eachNode(body, (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
      const regex = regexFromNode(node.initializer);
      if (regex) localRegexes.set(node.name.text, regex);
    }
  });
  eachNode(body, (node) => {
    if (!ts.isCallExpression(node)) return;
    const callee = unwrap(node.expression);
    if (!callee || !ts.isPropertyAccessExpression(callee)) return;
    if (callee.name.text === "matchAll" && node.arguments.length >= 1) {
      const regex = resolveRegex(node.arguments[0], localRegexes, moduleRegexes);
      if (regex) matchAllRegexes.push(regex);
    } else if (callee.name.text === "exec") {
      const regex = resolveRegex(callee.expression, localRegexes, moduleRegexes);
      if (regex) execRegexes.push(regex);
    }
  });
  const tokenizers = matchAllRegexes.length > 0 ? matchAllRegexes : execRegexes;
  if (tokenizers.length === 0) return ["tweetSegments tokenizer regex not found"];
  const violations = [];
  for (const regex of tokenizers) {
    const flags = regex.flags.includes("g") ? regex.flags : `${regex.flags}g`;
    for (const sample of NUMERIC_ONLY_SAMPLES) {
      const hits = [...sample.matchAll(new RegExp(regex.source, flags))].map((m) => m[0]);
      if (hits.length > 0) {
        violations.push(`tokenizer matched digits-only sample "${sample}": ${JSON.stringify(hits)}`);
      }
    }
    for (const sample of VALID_HASHTAG_SAMPLES) {
      const hits = [...sample.matchAll(new RegExp(regex.source, flags))].map((m) => m[0]);
      if (hits.length !== 1 || hits[0] !== sample) {
        violations.push(`tokenizer failed valid hashtag sample "${sample}": ${JSON.stringify(hits)}`);
      }
    }
  }
  return violations;
}

const fixture = (pattern) =>
  `export function tweetSegments(raw: string) {\n  const token = /(https?:\\/\\/t\\.co\\/\\w+|https?:\\/\\/[^\\s]+)|(@\\w{1,15})|(${pattern})/gu;\n  return [...raw.matchAll(token)];\n}\n`;

const moduleConstFixture = (pattern) =>
  `const TOKEN = /(https?:\\/\\/t\\.co\\/\\w+|https?:\\/\\/[^\\s]+)|(@\\w{1,15})|(${pattern})/gu;\nexport function tweetSegments(raw: string) {\n  return [...raw.matchAll(TOKEN)];\n}\n`;

test("dashboard tweetSegments ignores digits-only hashtags and links letter or underscore hashtags (#20691)", () => {
  assert.deepEqual(hashtagRegexViolations(read(TWEET_TEXT)), []);
});

test("dashboard tweetSegments hashtag invariant catches mutated regexes and missing definitions", () => {
  assert.deepEqual(hashtagRegexViolations(fixture("#(?=\\p{N}*[\\p{L}_])[\\p{L}\\p{N}_]+")), []);

  const oldPattern = hashtagRegexViolations(fixture("#[\\p{L}\\p{N}_]+")).join("\n");
  assert.match(oldPattern, /#1/);
  assert.match(oldPattern, /#2026/);

  const asciiOnly = hashtagRegexViolations(fixture("#[A-Za-z_][A-Za-z0-9_]*")).join("\n");
  assert.match(asciiOnly, /#2026goals/);
  assert.match(asciiOnly, /#2026_/);
  assert.match(asciiOnly, /#ブラウザ/);

  const leadingLetter = hashtagRegexViolations(fixture("#\\p{L}[\\p{L}\\p{N}_]*")).join("\n");
  assert.match(leadingLetter, /#2026goals/);
  assert.match(leadingLetter, /#2026_/);

  assert.deepEqual(hashtagRegexViolations(moduleConstFixture("#(?=\\p{N}*[\\p{L}_])[\\p{L}\\p{N}_]+")), []);
  const moduleOld = hashtagRegexViolations(moduleConstFixture("#[\\p{L}\\p{N}_]+")).join("\n");
  assert.match(moduleOld, /#1/);
  assert.match(moduleOld, /#2026/);

  assert.deepEqual(hashtagRegexViolations("export function other() { return []; }\n"), ["tweetSegments function not found"]);
  assert.deepEqual(hashtagRegexViolations("export function tweetSegments(raw: string) { return [raw]; }\n"), [
    "tweetSegments tokenizer regex not found",
  ]);
});
