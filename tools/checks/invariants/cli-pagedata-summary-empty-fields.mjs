import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const PAGEDATA = "plugins/cli/ts/src/browse/read/pagedata.ts";
const WITH_RE = /(?:^|\s)with\s*$/;
const KEYS_RE = /:\s*keys\s*$/;

function unwrap(node) {
  let cur = node;
  while (
    cur &&
    (ts.isParenthesizedExpression(cur) ||
      ts.isNonNullExpression(cur) ||
      ts.isAsExpression(cur) ||
      ts.isSatisfiesExpression?.(cur) ||
      ts.isTypeAssertionExpression?.(cur))
  ) {
    cur = cur.expression;
  }
  return cur;
}

function numVal(node) {
  const inner = unwrap(node);
  return inner && ts.isNumericLiteral(inner) ? Number(inner.text) : null;
}

function strVal(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function contains(node, pred) {
  let found = false;
  const visit = (cur) => {
    if (found || !cur) return;
    if (pred(cur)) {
      found = true;
      return;
    }
    ts.forEachChild(cur, visit);
  };
  visit(node);
  return found;
}

function hasText(node, re) {
  return contains(node, (cur) =>
    (ts.isStringLiteral(cur) ||
      ts.isNoSubstitutionTemplateLiteral(cur) ||
      ts.isTemplateHead(cur) ||
      ts.isTemplateMiddle(cur) ||
      ts.isTemplateTail(cur)) &&
    re.test(cur.text),
  );
}

function collectBindings(fn) {
  const decls = [];
  const walk = (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
      decls.push([node.name.text, node.initializer]);
    }
    ts.forEachChild(node, walk);
  };
  walk(fn.body);
  const fieldVars = new Set();
  const keyVars = new Set();
  for (const [name, init] of decls) {
    if (contains(init, (n) => ts.isCallExpression(n) && ts.isIdentifier(n.expression) && n.expression.text === "itemFields")) {
      fieldVars.add(name);
    }
    if (contains(init, (n) => ts.isCallExpression(n) && ts.isPropertyAccessExpression(n.expression) && n.expression.name.text === "keys")) {
      keyVars.add(name);
    }
  }
  let changed = true;
  while (changed) {
    changed = false;
    for (const [name, init] of decls) {
      if (!fieldVars.has(name) && !hasText(init, WITH_RE) && contains(init, (n) => ts.isIdentifier(n) && fieldVars.has(n.text))) {
        fieldVars.add(name);
        changed = true;
      }
      if (!keyVars.has(name) && !hasText(init, KEYS_RE) && contains(init, (n) => ts.isIdentifier(n) && keyVars.has(n.text))) {
        keyVars.add(name);
        changed = true;
      }
    }
  }
  return { fieldVars, keyVars };
}

function isVar(node, vars) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && vars.has(inner.text));
}

function isLen(node, vars) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isPropertyAccessExpression(inner)) return inner.name.text === "length" && isVar(inner.expression, vars);
  if (ts.isElementAccessExpression(inner)) return strVal(inner.argumentExpression) === "length" && isVar(inner.expression, vars);
  return false;
}

function isTruthyVar(node, vars) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (isVar(inner, vars) || isLen(inner, vars)) return true;
  return ts.isCallExpression(inner) && ts.isIdentifier(inner.expression) && inner.expression.text === "Boolean" && inner.arguments.length === 1 && isTruthyVar(inner.arguments[0], vars);
}

function guardsEmpty(node, vars) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return isTruthyVar(expr.operand, vars) || guardsNonEmpty(expr.operand, vars);
  }
  if (!ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.BarBarToken) return guardsEmpty(expr.left, vars) && guardsEmpty(expr.right, vars);
  if (op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken) {
    return (isLen(expr.left, vars) && numVal(expr.right) === 0) ||
      (numVal(expr.left) === 0 && isLen(expr.right, vars)) ||
      (isVar(expr.left, vars) && strVal(expr.right) === "") ||
      (strVal(expr.left) === "" && isVar(expr.right, vars));
  }
  if (op === ts.SyntaxKind.LessThanEqualsToken) return isLen(expr.left, vars) && numVal(expr.right) === 0;
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return numVal(expr.left) === 0 && isLen(expr.right, vars);
  if (op === ts.SyntaxKind.LessThanToken) return isLen(expr.left, vars) && numVal(expr.right) === 1;
  if (op === ts.SyntaxKind.GreaterThanToken) return numVal(expr.left) === 1 && isLen(expr.right, vars);
  return false;
}

function guardsNonEmpty(node, vars) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (isTruthyVar(expr, vars)) return true;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) return guardsEmpty(expr.operand, vars);
  if (!ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.AmpersandAmpersandToken) return guardsNonEmpty(expr.left, vars) || guardsNonEmpty(expr.right, vars);
  if (op === ts.SyntaxKind.GreaterThanToken) return isLen(expr.left, vars) && numVal(expr.right) === 0;
  if (op === ts.SyntaxKind.LessThanToken) return numVal(expr.left) === 0 && isLen(expr.right, vars);
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return isLen(expr.left, vars) && numVal(expr.right) === 1;
  if (op === ts.SyntaxKind.LessThanEqualsToken) return numVal(expr.left) === 1 && isLen(expr.right, vars);
  if (op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken) {
    return (isLen(expr.left, vars) && numVal(expr.right) === 0) ||
      (numVal(expr.left) === 0 && isLen(expr.right, vars)) ||
      (isVar(expr.left, vars) && strVal(expr.right) === "") ||
      (strVal(expr.left) === "" && isVar(expr.right, vars));
  }
  return false;
}

function isReturnStmt(stmt) {
  if (!stmt) return false;
  if (ts.isReturnStatement(stmt)) return true;
  return ts.isBlock(stmt) && stmt.statements.length > 0 && ts.isReturnStatement(stmt.statements.at(-1));
}

function pagedataSummaryProblems(source) {
  const sf = ts.createSourceFile("pagedata.ts", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const fn = sf.statements.find((stmt) => ts.isFunctionDeclaration(stmt) && stmt.name?.text === "summary");
  if (!fn?.body) return ["missing summary() in pagedata.ts"];
  const { fieldVars, keyVars } = collectBindings(fn);
  const problems = [];
  let withCount = 0;
  let keysCount = 0;
  const extend = (active, expr, check) => ({
    field: active.field || check(expr, fieldVars),
    key: active.key || check(expr, keyVars),
  });
  const walk = (node, active) => {
    if (!node) return;
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node)) {
      if (WITH_RE.test(node.text)) {
        withCount += 1;
        if (!active.field) problems.push('unconditional " with " in summary() when field names can be empty');
      }
      if (KEYS_RE.test(node.text)) {
        keysCount += 1;
        if (!active.key) problems.push('unconditional ": keys " in summary() when object keys can be empty');
      }
      return;
    }
    if (ts.isConditionalExpression(node)) {
      walk(node.condition, active);
      walk(node.whenTrue, extend(active, node.condition, guardsNonEmpty));
      walk(node.whenFalse, extend(active, node.condition, guardsEmpty));
      return;
    }
    if (ts.isIfStatement(node)) {
      walk(node.expression, active);
      walk(node.thenStatement, extend(active, node.expression, guardsNonEmpty));
      if (node.elseStatement) walk(node.elseStatement, extend(active, node.expression, guardsEmpty));
      return;
    }
    if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
      walk(node.left, active);
      walk(node.right, extend(active, node.left, guardsNonEmpty));
      return;
    }
    if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
      walk(node.left, active);
      walk(node.right, extend(active, node.left, guardsEmpty));
      return;
    }
    if (ts.isBlock(node)) {
      let cur = active;
      for (const stmt of node.statements) {
        walk(stmt, cur);
        if (ts.isIfStatement(stmt) && !stmt.elseStatement && isReturnStmt(stmt.thenStatement)) {
          cur = extend(cur, stmt.expression, guardsEmpty);
        }
      }
      return;
    }
    ts.forEachChild(node, (child) => walk(child, active));
  };
  walk(fn.body, { field: false, key: false });
  if (fieldVars.size === 0) problems.push("missing itemFields() binding in summary()");
  if (withCount === 0) problems.push('missing " with " formatting in summary()');
  if (keysCount === 0) problems.push('missing ": keys " formatting in summary()');
  return problems;
}

test("read --data summary only emits field and key lists when non-empty (#20802)", () => {
  assert.deepEqual(pagedataSummaryProblems(read(PAGEDATA)), []);
});

test("the pagedata summary invariant accepts guarded equivalents and rejects empty-list bugs", () => {
  const wrap = (body) => `export function summary(block) {\n${body}\n}\n`;
  const okCases = [
    wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); const fieldList = fields.length ? ` with ${fields.join(", ")}` : ""; head += fieldList;'),
    wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length > 0) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += `${fields.length ? " with " : ""}${fields.join(", ")}`;'),
    wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length !== 0) head += ": keys " + keys.join(", "); } const fields = itemFields(items); if (fields.length > 0) head += " with " + fields.join(", ");'),
    wrap('if (value instanceof Map) { const keys = [...value.keys()]; head += !keys.length ? "" : `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += !fields.length ? "" : ` with ${fields.join(", ")}`;'),
    wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (!keys.length) return head; head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (!fields.length) return head; head += ` with ${fields.join(", ")}`;'),
    wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (Boolean(keys.length)) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); const preview = fields.slice(0, 8).join(", "); if (preview !== "") head += ` with ${preview}`;'),
  ];
  for (const src of okCases) assert.deepEqual(pagedataSummaryProblems(src), [], src);

  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += `\\n    main list: ${items.length} items with ${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += " items with " + fields.join(", ");')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += `${items.length ? " with " : ""}${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += `${fields.length === 0 ? " with " : ""}${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;')),
    ['unconditional ": keys " in summary() when object keys can be empty'],
  );
  assert.deepEqual(pagedataSummaryProblems("export function other() {}"), ["missing summary() in pagedata.ts"]);
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; }')),
    ["missing itemFields() binding in summary()", 'missing " with " formatting in summary()'],
  );
});
