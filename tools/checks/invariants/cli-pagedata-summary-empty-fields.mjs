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

const ARRAY_METHODS = new Set(["slice", "filter", "map"]);

function isKeysCall(node) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isCallExpression(inner) &&
      ts.isPropertyAccessExpression(inner.expression) &&
      inner.expression.name.text === "keys" &&
      inner.arguments.length === 0,
  );
}

function isArrayFromCall(node) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isCallExpression(inner) &&
      ts.isPropertyAccessExpression(inner.expression) &&
      ts.isIdentifier(inner.expression.expression) &&
      inner.expression.expression.text === "Array" &&
      inner.expression.name.text === "from" &&
      inner.arguments.length >= 1,
  );
}

function classifyExpr(node, bucket, kind) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isIdentifier(expr)) {
    if (bucket.arrays.has(expr.text)) return "array";
    if (bucket.previews.has(expr.text)) return "preview";
    return null;
  }
  if (ts.isArrayLiteralExpression(expr) && expr.elements.length === 1 && ts.isSpreadElement(expr.elements[0])) {
    const spread = expr.elements[0].expression;
    if (kind === "keys" && isKeysCall(spread)) return "array";
    return classifyExpr(spread, bucket, kind) === "array" ? "array" : null;
  }
  if (isArrayFromCall(expr)) {
    const arg = expr.arguments[0];
    if (kind === "keys" && isKeysCall(arg)) return "array";
    return classifyExpr(arg, bucket, kind) === "array" ? "array" : null;
  }
  if (!ts.isCallExpression(expr)) return null;
  if (kind === "fields" && ts.isIdentifier(expr.expression) && expr.expression.text === "itemFields") return "array";
  if (!ts.isPropertyAccessExpression(expr.expression)) return null;
  const receiverKind = classifyExpr(expr.expression.expression, bucket, kind);
  const method = expr.expression.name.text;
  if (receiverKind === "array" && ARRAY_METHODS.has(method)) return "array";
  if (receiverKind === "array" && method === "join") return "preview";
  if (receiverKind === "preview" && method === "trim" && expr.arguments.length === 0) return "preview";
  return null;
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
  const fieldVars = { arrays: new Set(), previews: new Set() };
  const keyVars = { arrays: new Set(), previews: new Set() };
  let changed = true;
  while (changed) {
    changed = false;
    for (const [name, init] of decls) {
      for (const [bucket, kind] of [[fieldVars, "fields"], [keyVars, "keys"]]) {
        const result = classifyExpr(init, bucket, kind);
        if (result === "array" && !bucket.arrays.has(name)) {
          bucket.arrays.add(name);
          changed = true;
        } else if (result === "preview" && !bucket.previews.has(name)) {
          bucket.previews.add(name);
          changed = true;
        }
      }
    }
  }
  return { fieldVars, keyVars };
}

function isPreviewVar(node, bucket) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && bucket.previews.has(inner.text));
}

function isLen(node, bucket, kind) {
  const inner = unwrap(node);
  if (!inner) return false;
  const base = ts.isPropertyAccessExpression(inner) && inner.name.text === "length" ? unwrap(inner.expression)
    : ts.isElementAccessExpression(inner) && strVal(inner.argumentExpression) === "length" ? unwrap(inner.expression)
    : null;
  return Boolean(base && ts.isIdentifier(base) && bucket.arrays.has(base.text));
}

function isNonEmptyTruthy(node, bucket, kind) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (isPreviewVar(inner, bucket) || isLen(inner, bucket, kind)) return true;
  return ts.isCallExpression(inner) && ts.isIdentifier(inner.expression) && inner.expression.text === "Boolean" && inner.arguments.length === 1 && isNonEmptyTruthy(inner.arguments[0], bucket, kind);
}

function guardsEmpty(node, bucket, kind) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return isNonEmptyTruthy(expr.operand, bucket, kind) || guardsNonEmpty(expr.operand, bucket, kind);
  }
  if (!ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.BarBarToken) return guardsEmpty(expr.left, bucket, kind) && guardsEmpty(expr.right, bucket, kind);
  if (op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken) {
    return (isLen(expr.left, bucket, kind) && numVal(expr.right) === 0) ||
      (numVal(expr.left) === 0 && isLen(expr.right, bucket, kind)) ||
      (isPreviewVar(expr.left, bucket) && strVal(expr.right) === "") ||
      (strVal(expr.left) === "" && isPreviewVar(expr.right, bucket));
  }
  if (op === ts.SyntaxKind.LessThanEqualsToken) return isLen(expr.left, bucket, kind) && numVal(expr.right) === 0;
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return numVal(expr.left) === 0 && isLen(expr.right, bucket, kind);
  if (op === ts.SyntaxKind.LessThanToken) return isLen(expr.left, bucket, kind) && numVal(expr.right) === 1;
  if (op === ts.SyntaxKind.GreaterThanToken) return numVal(expr.left) === 1 && isLen(expr.right, bucket, kind);
  return false;
}

function guardsNonEmpty(node, bucket, kind) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (isNonEmptyTruthy(expr, bucket, kind)) return true;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) return guardsEmpty(expr.operand, bucket, kind);
  if (!ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.AmpersandAmpersandToken) return guardsNonEmpty(expr.left, bucket, kind) || guardsNonEmpty(expr.right, bucket, kind);
  if (op === ts.SyntaxKind.GreaterThanToken) return isLen(expr.left, bucket, kind) && numVal(expr.right) === 0;
  if (op === ts.SyntaxKind.LessThanToken) return numVal(expr.left) === 0 && isLen(expr.right, bucket, kind);
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return isLen(expr.left, bucket, kind) && numVal(expr.right) === 1;
  if (op === ts.SyntaxKind.LessThanEqualsToken) return numVal(expr.left) === 1 && isLen(expr.right, bucket, kind);
  if (op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken) {
    return (isLen(expr.left, bucket, kind) && numVal(expr.right) === 0) ||
      (numVal(expr.left) === 0 && isLen(expr.right, bucket, kind)) ||
      (isPreviewVar(expr.left, bucket) && strVal(expr.right) === "") ||
      (strVal(expr.left) === "" && isPreviewVar(expr.right, bucket));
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
    field: active.field || check(expr, fieldVars, "fields"),
    key: active.key || check(expr, keyVars, "keys"),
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
  if (fieldVars.arrays.size === 0 && fieldVars.previews.size === 0) problems.push("missing itemFields() binding in summary()");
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
    wrap('if (value instanceof Map) { const keyPreview = [...value.keys()].slice(0, 12).join(", "); if (keyPreview) head += `: keys ${keyPreview}`; } const fields = itemFields(items); const preview = fields.slice(0, 8).join(", "); if (Boolean(preview)) head += ` with ${preview}`;'),
    wrap('if (value instanceof Map) { const keys = Array.from(value.keys()); if (keys.length) head += `: keys ${keys.join(", ")}`; } const shown = itemFields(items).slice(0, 8); if (shown.length) head += ` with ${shown.join(", ")}`;'),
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
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += `${fields ? " with " : ""}${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (fields) head += ` with ${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;')),
    ['unconditional ": keys " in summary() when object keys can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (Boolean(fields)) head += ` with ${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (Boolean(keys)) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;')),
    ['unconditional ": keys " in summary() when object keys can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); const shown = fields.slice(0, 8); if (shown) head += ` with ${shown.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); head += !fields ? "" : ` with ${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); const empty = fields.length === 0; const fieldList = empty ? ` with ${fields.join(", ")}` : ""; head += fieldList;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; const noKeys = keys.length === 0; if (noKeys) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;')),
    ['unconditional ": keys " in summary() when object keys can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (itemFields(items).length) head += ` with ${fields.join(", ")}`;')),
    ['unconditional " with " in summary() when field names can be empty'],
  );
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (Array.from(value.keys()).length) head += `: keys ${keys.join(", ")}`; } const fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;')),
    ['unconditional ": keys " in summary() when object keys can be empty'],
  );
  assert.deepEqual(pagedataSummaryProblems("export function other() {}"), ["missing summary() in pagedata.ts"]);
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; }')),
    ["missing itemFields() binding in summary()", 'missing " with " formatting in summary()'],
  );
});
