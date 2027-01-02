import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const DASHBOARD_SRC = "apps/dashboard/src";
const REPLIES_FILE = "apps/dashboard/src/server/triage/replies.ts";
const TEST_FILE = /\.test\.tsx?$/;
const PLURAL_ONLY_VERB = /\b(?:don't|do not|aren't|are not|haven't|have not|weren't|were not)\b/i;
const CLAUSE_BREAK = /[.;:!?\n—]/;
const VERB_WORDS = new Set([
  "is",
  "are",
  "isn't",
  "aren't",
  "is not",
  "are not",
  "was",
  "were",
  "wasn't",
  "weren't",
  "was not",
  "were not",
  "does",
  "do",
  "doesn't",
  "don't",
  "does not",
  "do not",
  "has",
  "have",
  "hasn't",
  "haven't",
  "has not",
  "have not",
]);
const ONE_COMPARISON = new Set([
  ts.SyntaxKind.EqualsEqualsEqualsToken,
  ts.SyntaxKind.ExclamationEqualsEqualsToken,
  ts.SyntaxKind.EqualsEqualsToken,
  ts.SyntaxKind.ExclamationEqualsToken,
  ts.SyntaxKind.GreaterThanToken,
  ts.SyntaxKind.LessThanToken,
  ts.SyntaxKind.GreaterThanEqualsToken,
  ts.SyntaxKind.LessThanEqualsToken,
]);

function unwrap(node) {
  let current = node;
  while (
    current &&
    (ts.isParenthesizedExpression(current) ||
      ts.isNonNullExpression(current) ||
      ts.isAsExpression(current) ||
      ts.isSatisfiesExpression?.(current) ||
      ts.isTypeAssertionExpression?.(current))
  ) {
    current = current.expression;
  }
  return current;
}

function stringLiteralText(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function isOneLiteral(node) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isNumericLiteral(inner) && Number(inner.text) === 1);
}

function countTernaryBranches(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isConditionalExpression(expr)) return null;
  const condition = unwrap(expr.condition);
  if (!condition || !ts.isBinaryExpression(condition) || !ONE_COMPARISON.has(condition.operatorToken.kind)) return null;
  if (!isOneLiteral(condition.left) && !isOneLiteral(condition.right)) return null;
  const whenTrue = stringLiteralText(expr.whenTrue);
  const whenFalse = stringLiteralText(expr.whenFalse);
  if (whenTrue === null || whenFalse === null || whenTrue === whenFalse) return null;
  return [whenTrue.trim().toLowerCase(), whenFalse.trim().toLowerCase()];
}

function isVerbAgreementTernary(node) {
  const branches = countTernaryBranches(node);
  return Boolean(branches && VERB_WORDS.has(branches[0]) && VERB_WORDS.has(branches[1]));
}

function isNounCountTernary(node) {
  const branches = countTernaryBranches(node);
  return Boolean(branches && !(VERB_WORDS.has(branches[0]) && VERB_WORDS.has(branches[1])));
}

function pluralVerbMismatches(source, path) {
  const kind = path.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const sf = ts.createSourceFile(`/${path}`, source, ts.ScriptTarget.Latest, true, kind);
  const findings = [];
  const visit = (node) => {
    if (ts.isTemplateExpression(node)) {
      for (let i = 0; i < node.templateSpans.length; i++) {
        if (!isNounCountTernary(node.templateSpans[i].expression)) continue;
        for (let j = i; j < node.templateSpans.length; j++) {
          if (j > i && isVerbAgreementTernary(node.templateSpans[j].expression)) break;
          const tail = node.templateSpans[j].literal.text;
          const cut = tail.search(CLAUSE_BREAK);
          const clause = cut >= 0 ? tail.slice(0, cut) : tail;
          if (PLURAL_ONLY_VERB.test(clause)) {
            const line = sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1;
            findings.push(`${path}:${line}: ${node.getText(sf).replace(/\s+/g, " ")}`);
            break;
          }
          if (cut >= 0) break;
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return findings;
}

test("dashboard template literals that switch singular/plural nouns never hardcode a plural-only verb", () => {
  const sources = files(DASHBOARD_SRC, (path) => /\.tsx?$/.test(path) && !TEST_FILE.test(path));
  assert.ok(sources.length > 50);
  assert.deepEqual(sources.flatMap((path) => pluralVerbMismatches(read(path), path)), []);
});

test("dashboard plural-verb invariant accepts agreeing sentences and rejects hardcoded plural verbs", () => {
  const accepted = [
    'const msg = missing.length === 1 ? `Reply ${missing[0]} doesn\'t exist` : `Replies ${missing.join(", ")} don\'t exist`;',
    'const msg = `${missing.length === 1 ? "Reply" : "Replies"} ${missing.join(", ")} ${missing.length === 1 ? "doesn\'t" : "don\'t"} exist`;',
    'const msg = `${n} ${n === 1 ? "crash" : "crashes"}, ${m} ${m === 1 ? "person" : "people"}`;',
    'const msg = `Reply ${id} doesn\'t exist`;',
    'const msg = `Versions before ${since} don\'t send it`;',
    'const msg = `${n} ${n === 1 ? "item" : "items"}. Others don\'t match`;',
  ];
  for (const sample of accepted) {
    assert.deepEqual(pluralVerbMismatches(sample, "sample.ts"), [], sample);
  }

  const rejected = [
    'const msg = `Repl${missing.length === 1 ? "y" : "ies"} ${missing.join(", ")} don\'t exist`;',
    'const msg = `${n === 1 ? "Reply" : "Replies"} ${ids} aren\'t ready`;',
    'const msg = `${n !== 1 ? "Items" : "Item"} ${ids} haven\'t synced`;',
    'const msg = `${count > 1 ? "Replies" : "Reply"} ${ids} weren\'t found`;',
    'const msg = `Repl${missing.length !== 1 ? "ies" : "y"} ${ids} do not exist`;',
  ];
  for (const sample of rejected) {
    assert.ok(pluralVerbMismatches(sample, "sample.ts").length > 0, sample);
  }

  const replies = read(REPLIES_FILE);
  const target = 'missing.length === 1 ? `Reply ${missing[0]} doesn\'t exist` : `Replies ${missing.join(", ")} don\'t exist`';
  const reverted = '`Repl${missing.length === 1 ? "y" : "ies"} ${missing.join(", ")} don\'t exist`';
  assert.ok(replies.includes(target), `missing fixed expression in ${REPLIES_FILE}`);
  assert.ok(pluralVerbMismatches(replies.replace(target, reverted), REPLIES_FILE).length > 0);
});
