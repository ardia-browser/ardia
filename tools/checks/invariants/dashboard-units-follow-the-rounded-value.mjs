import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const SMALLEST_UNIT_LIMIT = 60;
const AT_LEAST = new Set([ts.SyntaxKind.GreaterThanEqualsToken, ts.SyntaxKind.GreaterThanToken]);
const BELOW = new Set([ts.SyntaxKind.LessThanToken, ts.SyntaxKind.LessThanEqualsToken]);

const isRemainder = (node) => ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.PercentToken;

function isRound(node) {
  if (!ts.isCallExpression(node)) return false;
  if (node.expression.getText() === "Math.round") return true;
  return ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "toFixed" && Number(node.arguments[0]?.getText() ?? 0) === 0;
}

function declarationOf(identifier) {
  for (let scope = identifier.parent; scope; scope = scope.parent) {
    const variables = (scope.statements ?? []).flatMap((statement) => (ts.isVariableStatement(statement) ? [...statement.declarationList.declarations] : []));
    const declared = [...(scope.parameters ?? []), ...variables].find((declaration) => declaration.name.getText() === identifier.text);
    if (declared) return declared;
  }
}

const initializerOf = (identifier) => declarationOf(identifier)?.initializer;
const isConstant = (identifier) => Boolean(declarationOf(identifier)?.parent.flags & ts.NodeFlags.Const) && !Number.isNaN(limitOf(identifier));

function walk(node, enter, seen = new Set()) {
  if (enter(node) === false) return;
  const initializer = ts.isIdentifier(node) ? initializerOf(node) : undefined;
  if (initializer && !seen.has(initializer)) walk(initializer, enter, seen.add(initializer));
  ts.forEachChild(node, (child) => {
    if (!(ts.isPropertyAccessExpression(node) && child === node.name)) walk(child, enter, seen);
  });
}

const isCallee = (node) => ts.isCallExpression(node.parent) && node.parent.expression === node;

function resolveReceiver(expr) {
  if (!ts.isIdentifier(expr)) return expr.getText();
  const init = initializerOf(expr);
  return init && ts.isIdentifier(init) ? resolveReceiver(init) : expr.text;
}

function fieldOf(node) {
  if (isCallee(node)) return null;
  if (ts.isPropertyAccessExpression(node)) return `${resolveReceiver(node.expression)}.${node.name.text}`;
  return ts.isElementAccessExpression(node) && ts.isLiteralExpression(node.argumentExpression) ? `${resolveReceiver(node.expression)}.${node.argumentExpression.text}` : null;
}

function valuesIn(node) {
  const values = new Set();
  walk(node, (part) => {
    const field = fieldOf(part);
    if (field !== null) values.add(field);
    else if (ts.isIdentifier(part) && !isCallee(part) && !(part.text in globalThis) && !isConstant(part)) values.add(part.text);
    return field === null;
  });
  return values;
}

function shownRounds(node) {
  const rounds = [];
  walk(node, (part) => !isRound(part) || (rounds.push(part), false));
  return rounds;
}

function roundsRemainder(node) {
  let found = false;
  if (isRound(node)) walk(node, (part) => void (found ||= isRemainder(part)));
  return found;
}

function limitOf(node) {
  if (ts.isNumericLiteral(node)) return Number(node.text);
  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.AsteriskToken) return limitOf(node.left) * limitOf(node.right);
  const initializer = ts.isIdentifier(node) ? initializerOf(node) : undefined;
  return initializer ? limitOf(initializer) : NaN;
}

function statementsAfter(node) {
  const { parent } = node;
  if (ts.isIfStatement(parent)) return statementsAfter(parent);
  if (!parent.statements) return [];
  const rest = parent.statements.slice(parent.statements.indexOf(node) + 1);
  return ts.isBlock(parent) && (ts.isIfStatement(parent.parent) || ts.isBlock(parent.parent)) ? [...rest, ...statementsAfter(parent)] : rest;
}

function branchesOf(node) {
  if (ts.isConditionalExpression(node)) return { condition: node.condition, yes: [node.whenTrue], no: [node.whenFalse] };
  if (!ts.isIfStatement(node)) return null;
  const after = statementsAfter(node);
  return { condition: node.expression, yes: [node.thenStatement, ...after], no: node.elseStatement ? [node.elseStatement, ...after] : after };
}

function tiersOf(node) {
  const branches = branchesOf(node);
  if (!branches || !ts.isBinaryExpression(branches.condition)) return null;
  const { condition, yes, no } = branches;
  const { left, operatorToken, right } = condition;
  if (AT_LEAST.has(operatorToken.kind)) return { condition, left, right, larger: yes, smaller: no };
  if (BELOW.has(operatorToken.kind)) return { condition, left, right, larger: no, smaller: yes };
  return null;
}

const overlap = (left, right) => [...left].some((value) => right.has(value));

function textsNearLimit([node, ...rest], compared, seen = new Set()) {
  if (!node || seen.has(node)) return [];
  seen.add(node);
  const follow = (nodes) => textsNearLimit(nodes, compared, seen);
  if (ts.isThrowStatement(node)) return [];
  if (ts.isReturnStatement(node)) return node.expression ? follow([node.expression]) : [];
  if (ts.isBlock(node)) return follow([...node.statements, ...rest]);
  if (ts.isVariableStatement(node) || ts.isFunctionDeclaration(node)) return follow(rest);
  if (ts.isParenthesizedExpression(node)) return follow([node.expression]);
  const tiers = tiersOf(node);
  if (tiers && Number.isFinite(limitOf(tiers.right)) && overlap(valuesIn(tiers.left), compared)) return follow(tiers.larger);
  const branches = branchesOf(node);
  return branches ? [...follow(branches.yes), ...follow(branches.no)] : [node, ...follow(rest)];
}

function unitsChosenBeforeRounding(source, path = "sample.tsx") {
  const found = [];
  const visit = (node) => {
    if (roundsRemainder(node)) found.push(node.getText());
    const tiers = tiersOf(node);
    if (tiers && limitOf(tiers.right) >= SMALLEST_UNIT_LIMIT) {
      const values = valuesIn(tiers.left);
      const compared = new Set(shownRounds(tiers.left).map((round) => round.getText()));
      const early = textsNearLimit(tiers.smaller, values).some((text) => {
        const related = shownRounds(text).filter((round) => overlap(valuesIn(round), values));
        return related.length > 0 && !related.some((round) => compared.has(round.getText()));
      });
      if (early) found.push(tiers.condition.getText());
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
  assert.deepEqual(found, {}, "compare the rounded value with the unit's limit, or 999.6 is shown as 1000 ms, and round before taking a remainder, or 7199 s is shown as 1 h 60 min");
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

test("the unit check follows if statements, derived values, named limits and nested tiers", () => {
  const rejected = {
    "const f = (n) => (Math.abs(n) >= 1000 ? compact(n) : whole(Math.round(n * 10) / 10));": ["Math.abs(n) >= 1000"],
    "const f = (n) => (n / 1024 >= 1024 ? `${n / 1_048_576} MB` : `${Math.round(n / 1024)} KB`);": ["n / 1024 >= 1024"],
    "const f = (n) => (Math.round(n) >= 1_048_576 ? `${n / 1_048_576} MB` : `${Math.round(n / 1024)} KB`);": ["Math.round(n) >= 1_048_576"],
    "const f = (n) => (n >= 1000 ? `${n / 1000} s` : `${n.toFixed(0)} ms`);": ["n >= 1000"],
    "const KB = 1024; const f = (n) => (n >= KB * KB ? `${n / KB / KB} MB` : `${Math.round(n / KB)} KB`);": ["n >= KB * KB"],
    "function f(n) { if (n >= 1000) return `${n / 1000} s`; return `${Math.round(n)} ms`; }": ["n >= 1000"],
    "function f(n) { if (n < 1000) { return `${Math.round(n)} ms`; } return `${n / 1000} s`; }": ["n < 1000"],
    "function f(n) { const m = n / 60_000; if (n >= 3_600_000) return `${m / 60} h`; else return `${Math.round(m)} min`; }": ["n >= 3_600_000"],
    "const f = (n, precision) => (n >= 1000 ? `${n / 1000} s` : precision >= 1 ? `${n.toFixed(1)} ms` : `${Math.round(n)} ms`);": ["n >= 1000"],
    "const f = (n, t) => (n >= 1000 ? `${n / 1000} s` : n >= t ? `${n.toFixed(1)} ms` : `${Math.round(n)} ms`);": ["n >= 1000"],
    "const f = (n, exact) => (n >= 1000 ? `${n / 1000} s` : exact ? `${n} ms` : `${Math.round(n)} ms`);": ["n >= 1000"],
    "const f = (n) => { const r = Math.round(n); return r >= 1_048_576 ? `${n / 1_048_576} MB` : `${Math.round(r / 1024)} KB`; };": ["r >= 1_048_576"],
    "function f(n) { if (n >= 1000) return `${n / 1000} s`; n = Math.max(0, n); return `${Math.round(n)} ms`; }": ["n >= 1000"],
    "function f(n, log) { if (n >= 1000) return `${n / 1000} s`; if (log) { log(n); } return `${Math.round(n)} ms`; }": ["n >= 1000"],
    "function f(n, ok) { if (ok) { if (n >= 1000) return `${n / 1000} s`; } return `${Math.round(n)} ms`; }": ["n >= 1000"],
    "function f(n) { let text; if (n >= 1000) text = `${n / 1000} s`; else text = `${Math.round(n)} ms`; return text; }": ["n >= 1000"],
    "const f = (v) => (v.ms >= 1000 ? `${v.ms / 1000} s` : `${Math.round(v.ms)} ms`);": ["v.ms >= 1000"],
    "const f = (v) => (v.ms! >= 1000 ? `${v.ms / 1000} s` : `${v?.ms.toFixed(0)} ms`);": ["v.ms! >= 1000"],
    "const f = (q) => (q[0] >= 1000 ? `${q[0] / 1000} s` : `${Math.round(q[0])} ms`);": ["q[0] >= 1000"],
    "const f = (a) => (num(a) >= 1000 ? `${num(a) / 1000} s` : `${Math.round(num(a))} ms`);": ["num(a) >= 1000"],
    'const f = (v) => (v.ms >= 1000 ? `${v.ms / 1000} s` : `${Math.round(v["ms"])} ms`);': ["v.ms >= 1000"],
    "const f = (v) => { const a = v; return v.ms >= 1000 ? `${v.ms / 1000} s` : `${Math.round(a.ms)} ms`; };": ["v.ms >= 1000"],
    "const f = (v, w) => v.ms >= 1000 ? `${v.ms / 1000} s` : w.ms >= 10 ? `${v.ms} ms` : `${Math.round(v.ms)} ms`;": ["v.ms >= 1000"],
    "const f = (v) => { const a = v; return a.ms >= 1000 ? `${a.ms / 1000} s` : `${Math.round(v.ms)} ms`; };": ["a.ms >= 1000"],
    "const f = (n = 0) => (n >= 1000 ? `${n / 1000} s` : `${Math.round(n)} ms`);": ["n >= 1000"],
    "function f(v) { let n = 0; n = v; return n >= 1000 ? `${n / 1000} s` : `${Math.round(n)} ms`; }": ["n >= 1000"],
    "function f(s) { const rest = s % 3600; return `${Math.floor(s / 3600)} h ${Math.round(rest / 60)} min`; }": ["Math.round(rest / 60)"],
    "const f = (s) => `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min`;": ["Math.round((s % 3600) / 60)"],
  };
  for (const [source, conditions] of Object.entries(rejected)) assert.deepEqual(unitsChosenBeforeRounding(source), conditions, source);
  const accepted = [
    "const f = (n) => (Math.round(n / 1024) >= 1024 ? `${n / 1_048_576} MB` : Math.round(n) >= 1024 ? `${Math.round(n / 1024)} KB` : `${Math.round(n)} B`);",
    "function f(n) { const r = Math.round(n); if (r < 1000) return `${r} ms`; return `${n / 1000} s`; }",
    "function f(s) { const m = Math.round(s / 60); return `${Math.floor(m / 60)} h ${m % 60} min`; }",
    "function f(n) { if (n >= 1000) return `${n / 1000} s`; return `${n} ms`; log(Math.round(n)); }",
    "function f(n) { if (n >= 1000) { return `${n / 1000} s`; } throw new Error(`${n}`); return `${Math.round(n)} ms`; }",
    "const f = (v) => (v.ms >= 1000 ? `${v.ms / 1000} s` : `${v.ms} ms (${Math.round(v.count)} events)`);",
    'const f = (v) => (v.ms >= 1000 ? `${v.ms / 1000} s` : `${v.ms} ms of ${Math.round(v["m s"])}`);',
    "const f = (q) => (q[0] >= 1000 ? `${q[0] / 1000} s` : `${q[0]} ms, then ${Math.round(q[1])}`);",
    "const f = (a, b) => (num(a) >= 1000 ? `${num(a) / 1000} s` : `${num(a)} ms (${Math.round(num(b))} events)`);",
    "const KB = 1024; const f = (n, m) => (n / KB >= 1024 ? `${n / KB / KB} MB` : `${n / KB} KB of ${Math.round(m / KB)}`);",
    "const f = (n, other) => (n >= 1000 ? `${n / 1000} s` : `${Math.round(other)} ms`);",
  ];
  for (const source of accepted) assert.deepEqual(unitsChosenBeforeRounding(source), [], source);
});
