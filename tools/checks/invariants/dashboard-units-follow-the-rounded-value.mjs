import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const KNOWN = {
  "apps/dashboard/src/components/people-ui.tsx": ["b >= 1_048_576"],
  "apps/dashboard/src/lib/format.ts": ["ms >= 1000"],
  "apps/dashboard/src/routes/_app/index.tsx": ["n >= 1024"],
  "apps/dashboard/src/routes/_app/people/$id.tsx": ["ms < 3_600_000"],
  "apps/dashboard/src/routes/_app/performance.tsx": ["n >= 1024", "n >= 1024"],
  "apps/dashboard/src/routes/_app/regressions.tsx": ["n >= 1024", "n >= 1_048_576"],
  "apps/dashboard/src/routes/_app/replays/index.tsx": ["b >= 1_048_576"],
  "apps/dashboard/src/server/people-timeline.ts": ["n >= 1000"],
  "apps/dashboard/src/server/sections/attention-signals.ts": ["n >= 1000"],
};
const SMALLEST_UNIT_LIMIT = 60;
const AT_LEAST = new Set([ts.SyntaxKind.GreaterThanEqualsToken, ts.SyntaxKind.GreaterThanToken]);
const BELOW = new Set([ts.SyntaxKind.LessThanToken, ts.SyntaxKind.LessThanEqualsToken]);

const isRound = (node) => ts.isCallExpression(node) && node.expression.getText() === "Math.round";

function some(node, matches) {
  return matches(node) || Boolean(ts.forEachChild(node, (child) => some(child, matches)));
}

function initializerOf(identifier) {
  for (let scope = identifier.parent; scope; scope = scope.parent) {
    const variables = (scope.statements ?? []).flatMap((statement) => (ts.isVariableStatement(statement) ? [...statement.declarationList.declarations] : []));
    const declared = [...(scope.parameters ?? []), ...variables].find((declaration) => declaration.name.getText() === identifier.text);
    if (declared) return declared.initializer;
  }
}

function showsRounded(node, name, seen = new Set()) {
  return some(node, (child) => {
    if (isRound(child)) return some(child, (part) => ts.isIdentifier(part) && part.text === name);
    const initializer = ts.isIdentifier(child) ? initializerOf(child) : undefined;
    if (!initializer || seen.has(initializer)) return false;
    return showsRounded(initializer, name, seen.add(initializer));
  });
}

function unitsChosenBeforeRounding(source, path = "sample.tsx") {
  const found = [];
  const visit = (node) => {
    if (ts.isConditionalExpression(node) && ts.isBinaryExpression(node.condition)) {
      const { left, operatorToken, right } = node.condition;
      const smaller = AT_LEAST.has(operatorToken.kind) ? node.whenFalse : BELOW.has(operatorToken.kind) ? node.whenTrue : null;
      if (smaller && ts.isIdentifier(left) && ts.isNumericLiteral(right) && Number(right.text) >= SMALLEST_UNIT_LIMIT) {
        if (showsRounded(smaller, left.text)) found.push(node.condition.getText());
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX));
  return found;
}

test("the dashboard picks a value's unit after rounding it", () => {
  const found = {};
  for (const path of files("apps/dashboard/src", (name) => /\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name))) {
    const conditions = unitsChosenBeforeRounding(read(path), path);
    if (conditions.length) found[path] = conditions;
  }
  assert.deepEqual(found, KNOWN, "compare the rounded value with the unit's limit, or 999.6 is shown as 1000 ms; drop a fixed formatter from KNOWN");
});

test("the unit check tells a raw comparison from a rounded one", () => {
  assert.deepEqual(unitsChosenBeforeRounding("const f = (n) => (n >= 1000 ? `${n / 1000} s` : `${Math.round(n)} ms`);"), ["n >= 1000"]);
  assert.deepEqual(unitsChosenBeforeRounding("const f = (n) => (n < 3_600_000 ? `${Math.round(n / 60_000)} min` : `${n / 3_600_000} h`);"), ["n < 3_600_000"]);
  assert.deepEqual(unitsChosenBeforeRounding("const f = (n) => { const r = Math.round(n); return n >= 1000 ? `${n / 1000} s` : `${r} ms`; };"), ["n >= 1000"]);
  assert.deepEqual(unitsChosenBeforeRounding("const f = (n, r = Math.round(n)) => (n >= 1000 ? `${n / 1000} s` : `${r} ms`);"), ["n >= 1000"]);
  assert.deepEqual(unitsChosenBeforeRounding("const f = (n) => (Math.round(n) >= 1000 ? `${n / 1000} s` : `${Math.round(n)} ms`);"), []);
  assert.deepEqual(unitsChosenBeforeRounding("const f = (n, r = Math.round(n)) => (r >= 1000 ? `${n / 1000} s` : `${r} ms`);"), []);
  assert.deepEqual(unitsChosenBeforeRounding("const f = (n) => (n >= 100 ? Math.round(n) : n.toFixed(1));"), []);
});
