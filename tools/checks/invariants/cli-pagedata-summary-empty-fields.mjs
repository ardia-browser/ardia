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
const NON_EMPTY_METHODS = new Set(["map", "join"]);
const MUTATING_METHODS = new Set(["splice", "pop", "shift"]);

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

function classifyExpr(node, kind, resolve) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isIdentifier(expr)) return classifyExpr(resolve(expr)?.initializer, kind, resolve);
  if (ts.isArrayLiteralExpression(expr) && expr.elements.length === 1 && ts.isSpreadElement(expr.elements[0])) {
    const spread = expr.elements[0].expression;
    if (kind === "keys" && isKeysCall(spread)) return "array";
    return classifyExpr(spread, kind, resolve) === "array" ? "array" : null;
  }
  if (isArrayFromCall(expr)) {
    const arg = expr.arguments[0];
    if (kind === "keys" && isKeysCall(arg)) return "array";
    return classifyExpr(arg, kind, resolve) === "array" ? "array" : null;
  }
  if (!ts.isCallExpression(expr)) return null;
  if (kind === "fields" && ts.isIdentifier(expr.expression) && expr.expression.text === "itemFields") return "array";
  if (!ts.isPropertyAccessExpression(expr.expression)) return null;
  const receiverKind = classifyExpr(expr.expression.expression, kind, resolve);
  const method = expr.expression.name.text;
  if (receiverKind === "array" && ARRAY_METHODS.has(method)) return "array";
  if (receiverKind === "array" && method === "join") return "preview";
  if (receiverKind === "preview" && method === "trim" && expr.arguments.length === 0) return "preview";
  return null;
}

function isWritten(id) {
  for (let cur = id; cur.parent; cur = cur.parent) {
    const { parent } = cur;
    if (ts.isBinaryExpression(parent)) {
      const op = parent.operatorToken.kind;
      return parent.left === cur && op >= ts.SyntaxKind.FirstAssignment && op <= ts.SyntaxKind.LastAssignment;
    }
    if (ts.isForOfStatement(parent) || ts.isForInStatement(parent)) return parent.initializer === cur;
    if (ts.isPrefixUnaryExpression(parent) || ts.isPostfixUnaryExpression(parent)) {
      return parent.operator === ts.SyntaxKind.PlusPlusToken || parent.operator === ts.SyntaxKind.MinusMinusToken;
    }
    const isPattern = unwrap(parent) !== parent ||
      ts.isArrayLiteralExpression(parent) ||
      ts.isObjectLiteralExpression(parent) ||
      ts.isSpreadElement(parent) ||
      ts.isSpreadAssignment(parent) ||
      (ts.isShorthandPropertyAssignment(parent) && parent.name === cur) ||
      (ts.isPropertyAssignment(parent) && parent.initializer === cur);
    if (!isPattern) return false;
  }
  return false;
}

function parse(source) {
  const sf = ts.createSourceFile("pagedata.ts", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const checker = ts.createProgram(["pagedata.ts"], { noLib: true, noResolve: true, types: [] }, {
    getSourceFile: (name) => (name === "pagedata.ts" ? sf : undefined),
    fileExists: (name) => name === "pagedata.ts",
    readFile: () => undefined,
    writeFile: () => {},
    getDefaultLibFileName: () => "lib.d.ts",
    getCurrentDirectory: () => "",
    getCanonicalFileName: (name) => name,
    useCaseSensitiveFileNames: () => true,
    getNewLine: () => "\n",
  }).getTypeChecker();
  const symbolOf = (id) =>
    ts.isShorthandPropertyAssignment(id.parent) ? checker.getShorthandAssignmentValueSymbol(id.parent) : checker.getSymbolAtLocation(id);
  const written = new Set();
  const walk = (node) => {
    if (ts.isIdentifier(node) && isWritten(node)) written.add(symbolOf(node));
    if (ts.isBinaryExpression(node)) {
      const op = node.operatorToken.kind;
      if (op >= ts.SyntaxKind.FirstAssignment && op <= ts.SyntaxKind.LastAssignment) {
        const target = unwrap(node.left);
        if (ts.isPropertyAccessExpression(target) || ts.isElementAccessExpression(target)) {
          const obj = unwrap(target.expression);
          if (ts.isIdentifier(obj)) written.add(symbolOf(obj));
        }
      }
    }
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) && MUTATING_METHODS.has(node.expression.name.text)) {
      const obj = unwrap(node.expression.expression);
      if (ts.isIdentifier(obj)) written.add(symbolOf(obj));
    }
    ts.forEachChild(node, walk);
  };
  walk(sf);
  let prevSize = 0;
  while (prevSize !== written.size) {
    prevSize = written.size;
    for (const sym of [...written]) {
      if (!sym?.declarations) continue;
      for (const decl of sym.declarations) {
        if (!ts.isVariableDeclaration(decl) || !decl.initializer) continue;
        const init = unwrap(decl.initializer);
        if (ts.isIdentifier(init)) written.add(symbolOf(init));
      }
    }
  }
  const resolve = (id) => {
    const symbol = symbolOf(id);
    if (symbol?.declarations?.length !== 1 || written.has(symbol)) return null;
    const [decl] = symbol.declarations;
    if (!ts.isVariableDeclaration(decl) || !decl.initializer) return null;
    if (numVal(decl.initializer) !== null) return decl;
    if (decl.parent.parent.parent === sf || id.pos < decl.end) return null;
    const alias = unwrap(decl.initializer);
    return (ts.isIdentifier(alias) && resolve(alias)) || decl;
  };
  return { sf, resolve };
}

function bindsFields(node, resolve) {
  if (ts.isVariableDeclaration(node) && classifyExpr(node.initializer, "fields", resolve)) return true;
  return Boolean(ts.forEachChild(node, (child) => bindsFields(child, resolve)));
}

function isPositiveLimit(node, resolve) {
  const inner = unwrap(node);
  return numVal(ts.isIdentifier(inner) ? resolve(inner)?.initializer : inner) > 0;
}

function addSources(node, sources, resolve) {
  const expr = unwrap(node);
  if (!expr) return;
  if (ts.isIdentifier(expr)) {
    const decl = resolve(expr);
    if (!decl) return;
    sources.add(decl);
    addSources(decl.initializer, sources, resolve);
    return;
  }
  if (ts.isArrayLiteralExpression(expr) && expr.elements.length === 1 && ts.isSpreadElement(expr.elements[0])) {
    addSources(expr.elements[0].expression, sources, resolve);
    return;
  }
  if (isArrayFromCall(expr)) {
    addSources(expr.arguments[0], sources, resolve);
    return;
  }
  if (!ts.isCallExpression(expr) || !ts.isPropertyAccessExpression(expr.expression)) return;
  const method = expr.expression.name.text;
  const [start, end] = expr.arguments;
  const keepsFirst = method === "slice" && (!start || numVal(start) === 0) && (!end || isPositiveLimit(end, resolve));
  if (keepsFirst || NON_EMPTY_METHODS.has(method)) addSources(expr.expression.expression, sources, resolve);
}

function printedAfter(label) {
  let cur = label;
  while (cur.parent) {
    const { parent } = cur;
    if (ts.isTemplateExpression(parent)) return parent.templateSpans[0].expression;
    if (ts.isTemplateSpan(parent)) {
      const spans = parent.parent.templateSpans;
      const next = spans[spans.indexOf(parent) + 1];
      if (next) return next.expression;
      cur = parent.parent;
    } else if (ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.PlusToken && parent.left === cur) {
      return parent.right;
    } else if (ts.isBinaryExpression(parent) || ts.isConditionalExpression(parent) || ts.isParenthesizedExpression(parent)) {
      cur = parent;
    } else {
      return null;
    }
  }
  return null;
}

function printedList(label, kind, resolve) {
  const sources = new Set();
  addSources(printedAfter(label), sources, resolve);
  return { typeOf: (id) => (sources.has(resolve(id)) ? classifyExpr(id, kind, resolve) : null) };
}

function isPreviewVar(node, list) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && list.typeOf(inner) === "preview");
}

function isLen(node, list) {
  const inner = unwrap(node);
  if (!inner) return false;
  const isLength = ts.isPropertyAccessExpression(inner)
    ? inner.name.text === "length"
    : ts.isElementAccessExpression(inner) && strVal(inner.argumentExpression) === "length";
  if (!isLength) return false;
  const receiver = unwrap(inner.expression);
  return ts.isIdentifier(receiver) && list.typeOf(receiver) !== null;
}

function isNonEmptyTruthy(node, list) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (isPreviewVar(inner, list) || isLen(inner, list)) return true;
  return ts.isCallExpression(inner) && ts.isIdentifier(inner.expression) && inner.expression.text === "Boolean" && inner.arguments.length === 1 && isNonEmptyTruthy(inner.arguments[0], list);
}

function guardsEmpty(node, list) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return isNonEmptyTruthy(expr.operand, list) || guardsNonEmpty(expr.operand, list);
  }
  if (!ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.BarBarToken) return guardsEmpty(expr.left, list) && guardsEmpty(expr.right, list);
  if (op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken) {
    return (isLen(expr.left, list) && numVal(expr.right) === 0) ||
      (numVal(expr.left) === 0 && isLen(expr.right, list)) ||
      (isPreviewVar(expr.left, list) && strVal(expr.right) === "") ||
      (strVal(expr.left) === "" && isPreviewVar(expr.right, list));
  }
  if (op === ts.SyntaxKind.LessThanEqualsToken) return isLen(expr.left, list) && numVal(expr.right) === 0;
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return numVal(expr.left) === 0 && isLen(expr.right, list);
  if (op === ts.SyntaxKind.LessThanToken) return isLen(expr.left, list) && numVal(expr.right) === 1;
  if (op === ts.SyntaxKind.GreaterThanToken) return numVal(expr.left) === 1 && isLen(expr.right, list);
  return false;
}

function guardsNonEmpty(node, list) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (isNonEmptyTruthy(expr, list)) return true;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) return guardsEmpty(expr.operand, list);
  if (!ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.AmpersandAmpersandToken) return guardsNonEmpty(expr.left, list) || guardsNonEmpty(expr.right, list);
  if (op === ts.SyntaxKind.GreaterThanToken) return isLen(expr.left, list) && numVal(expr.right) === 0;
  if (op === ts.SyntaxKind.LessThanToken) return numVal(expr.left) === 0 && isLen(expr.right, list);
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return isLen(expr.left, list) && numVal(expr.right) === 1;
  if (op === ts.SyntaxKind.LessThanEqualsToken) return numVal(expr.left) === 1 && isLen(expr.right, list);
  if (op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken) {
    return (isLen(expr.left, list) && numVal(expr.right) === 0) ||
      (numVal(expr.left) === 0 && isLen(expr.right, list)) ||
      (isPreviewVar(expr.left, list) && strVal(expr.right) === "") ||
      (strVal(expr.left) === "" && isPreviewVar(expr.right, list));
  }
  return false;
}

function isReturnStmt(stmt) {
  if (!stmt) return false;
  if (ts.isReturnStatement(stmt)) return true;
  return ts.isBlock(stmt) && stmt.statements.length > 0 && ts.isReturnStatement(stmt.statements.at(-1));
}

function pagedataSummaryProblems(source) {
  const { sf, resolve } = parse(source);
  const fn = sf.statements.find((stmt) => ts.isFunctionDeclaration(stmt) && stmt.name?.text === "summary");
  if (!fn?.body) return ["missing summary() in pagedata.ts"];
  const problems = [];
  let withCount = 0;
  let keysCount = 0;
  const extend = (active, expr, check) => [...active, [expr, check]];
  const guarded = (label, active, kind) => {
    const list = printedList(label, kind, resolve);
    return active.some(([expr, check]) => check(expr, list));
  };
  const walk = (node, active) => {
    if (!node) return;
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node)) {
      if (WITH_RE.test(node.text)) {
        withCount += 1;
        if (!guarded(node, active, "fields")) problems.push('unconditional " with " in summary() when field names can be empty');
      }
      if (KEYS_RE.test(node.text)) {
        keysCount += 1;
        if (!guarded(node, active, "keys")) problems.push('unconditional ": keys " in summary() when object keys can be empty');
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
  walk(fn.body, []);
  if (!bindsFields(fn.body, resolve)) problems.push("missing itemFields() binding in summary()");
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
  assert.deepEqual(pagedataSummaryProblems("export function other() {}"), ["missing summary() in pagedata.ts"]);
  assert.deepEqual(
    pagedataSummaryProblems(wrap('if (value instanceof Map) { const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`; }')),
    ["missing itemFields() binding in summary()", 'missing " with " formatting in summary()'],
  );
});

test("a guard only counts when it checks the list printed after the label (#20845)", () => {
  const keysOk = 'const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`;';
  const fieldsOk = 'const fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;';
  const check = (keys, fields, top = "") => pagedataSummaryProblems(`${top}\nexport function summary(block) {\nif (value instanceof Map) { ${keys} }\n${fields}\n}\n`);
  const fieldsProblem = ['unconditional " with " in summary() when field names can be empty'];
  const keysProblem = ['unconditional ": keys " in summary() when object keys can be empty'];

  for (const fields of [
    'const fields = itemFields(items); if (itemFields(items).length) head += ` with ${fields.join(", ")}`;',
    'const fields = itemFields(items); if (itemFields(items)["length"]) head += ` with ${fields.join(", ")}`;',
    'const fields = itemFields(items); if (!itemFields(items).length) return head; head += ` with ${fields.join(", ")}`;',
    'const raw = itemFields(items); const fields = raw.filter(Boolean); if (raw.length) head += ` with ${fields.join(", ")}`;',
    'const raw = itemFields(items); const fields = raw.filter(Boolean); head += `${raw.length ? " with " : ""}${fields.join(", ")}`; head += raw.join(", ");',
    'const raw = itemFields(items); const rawList = raw.join(", "); const list = raw.filter(Boolean).join(", "); if (rawList) head += " with " + list;',
    'const fields = itemFields(items); if (fields.length) head += ` with ${fields.filter(Boolean).join(", ")}`;',
    'const fields = itemFields(items); if (fields.length) head += ` with ${fields.slice(8).join(", ")}`;',
    'const fields = itemFields(items); if (fields.length) head += ` with ${fields.slice(0, -1).join(", ")}`;',
    'const limit = 0; const fields = itemFields(items); const shown = fields.slice(0, limit); if (fields.length) head += ` with ${shown.join(", ")}`;',
    'let limit = 8; limit = 0; const fields = itemFields(items); if (fields.length) head += ` with ${fields.slice(0, limit).join(", ")}`;',
    'const fields = itemFields(items); if (fields.length) head += ` with ${fields.slice(0, block.limit).join(", ")}`;',
    'const raw = itemFields(items); const fields = raw.filter(Boolean); if (raw.length) head += " with " + fields.toString(); log(raw.join(", "));',
    'const raw = itemFields(items); const fields = raw.filter(Boolean); if (raw.length) log(` with ${fields.toString()}`, raw.join(", "));',
    'const raw = itemFields(items); const fields = raw.filter(Boolean); if (raw.length) head += ` with ${String(fields)}`; head += raw.join(", ");',
    'const fields = itemFields(items); { const shown = fields.filter(Boolean); if (fields.length) head += ` with ${shown.join(", ")}`; } { const shown = fields.slice(0, 8); head += shown.join(", "); }',
    'const shown = itemFields(items); if (shown.length) { const shown = itemFields(items).filter(Boolean); head += ` with ${shown.join(", ")}`; }',
    'const fields = itemFields(items); if (fields.length) rows.forEach((fields) => { head += ` with ${fields.join(", ")}`; });',
    'const fields = itemFields(items); if (fields.length) { const [fields] = rows; head += ` with ${fields.join(", ")}`; }',
    'const fields = itemFields(items); if (fields.length) for (const fields of rows) head += ` with ${fields.join(", ")}`;',
    'let fields = itemFields(items); if (fields.length) { [fields] = [fields.filter(Boolean)]; head += ` with ${fields.join(", ")}`; }',
    'let fields = itemFields(items); if (fields.length) for (fields of rows) head += ` with ${fields.join(", ")}`;',
    'let limit = 1; limit--; const fields = itemFields(items); if (fields.length) head += ` with ${fields.slice(0, limit).join(", ")}`;',
    'const raw = itemFields(items); var fields = raw; var fields = raw.filter(Boolean); if (raw.length) head += ` with ${fields.join(", ")}`;',
    'const raw = itemFields(items); var fields = raw; var [fields] = [raw.filter(Boolean)]; if (raw.length) head += ` with ${fields.join(", ")}`;',
    'let fields = itemFields(items); if (fields.length) { ({ fields } = other); head += ` with ${fields.join(", ")}`; }',
    'let fields = itemFields(items); if (fields.length) { ({ list: fields = [] } = other); head += ` with ${fields.join(", ")}`; }',
    'const fields = itemFields(items); { const shown = fields.slice(0, 8); if (shown) head += ` with ${shown.join(", ")}`; } { const shown = fields.join(", "); log(shown); }',
    'const raw = itemFields(items); let shown = raw; shown = shown.filter(Boolean); if (raw.length) head += ` with ${shown.join(", ")}`;',
    'const list = itemFields(items).join(", "); const shown = list.trim(); if (list) head += ` with ${shown}`;',
  ]) assert.deepEqual(check(keysOk, fields), fieldsProblem, fields);

  for (const keys of [
    'const keys = [...value.keys()]; if (Array.from(value.keys()).length) head += `: keys ${keys.join(", ")}`;',
    'const keys = [...value.keys()]; if ([...value.keys()].length > 0) head += `: keys ${keys.join(", ")}`;',
    'const raw = [...value.keys()]; var keys = raw; var keys = raw.filter(Boolean); if (raw.length) head += `: keys ${keys.join(", ")}`;',
    'const raw = [...value.keys()]; const keys = raw.filter(Boolean); if (raw.length) head += `: keys ${keys.join(", ")}`;',
  ]) assert.deepEqual(check(keys, fieldsOk), keysProblem, keys);

  for (const fields of [
    'const fields = itemFields(items); const shown = fields.slice(0, 8); if (fields.length) head += ` with ${shown.join(", ")}`;',
    'const fields = itemFields(items); const list = [...fields].map(String).join(", "); if (fields["length"]) head += ` with ${list}`;',
    'const list = itemFields(items).join(", ").trim(); if (list) head += ` with ${list}`;',
    'const list = itemFields(items).join(", "); if (list.length) head += " with " + list;',
    'const fields = itemFields(items); const shown = fields; if (shown.length) head += " with " + fields.join(", ");',
    'const fields = itemFields(items); const shown = fields; if (fields.length) head += " with " + shown.join(", ");',
    'const fields = itemFields(items); { const shown = fields.slice(0, 8); if (shown.length) head += ` with ${shown.join(", ")}`; } { const shown = fields.filter(Boolean); log(shown); }',
    'let fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;',
    'let fields = itemFields(items); options.fields = []; options[fields] = 1; if (fields.length) head += ` with ${fields.join(", ")}`;',
    'let fields = itemFields(items); rows.forEach((row) => { let fields = row; fields = []; log(fields); }); if (fields.length) head += ` with ${fields.join(", ")}`;',
    'var fields = itemFields(items); let shown = fields.slice(0, 8); if (fields.length) head += ` with ${shown.join(", ")}`;',
    'const limit = 8; const fields = itemFields(items); if (fields.length) head += ` with ${fields.slice(0, limit).join(", ")}`;',
    'const fields = itemFields(items); head += (fields.length ? " with " : "") + fields.join(", ") + " …";',
    'const fields = itemFields(items); if (fields.length) head = head + " with " + fields.join(", ");',
    'const raw = itemFields(items); const fields = raw.filter(Boolean); if (raw.length && fields.length) head += ` with ${Array.from(fields).join(", ")}`;',
  ]) assert.deepEqual(check(keysOk, fields), [], fields);

  for (const keys of [
    'const list = [...value.keys()].join(", "); if (list.length) head += `: keys ${list}`;',
    'const list = [...value.keys()].join(", "); if (list.length > 0) head += ": keys " + list;',
    'let keys = [...value.keys()]; options.keys = []; if (keys.length) head += `: keys ${keys.join(", ")}`;',
    'let keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`;',
    'const keys = [...value.keys()]; const shown = keys; if (shown.length) head += `: keys ${keys.join(", ")}`;',
  ]) assert.deepEqual(check(keys, fieldsOk), [], keys);

  const aliased = 'const fields = raw; if (fields.length) head += ` with ${fields.join(", ")}`;';
  assert.deepEqual(check(keysOk, aliased, "const raw = itemFields(items);"), [...fieldsProblem, "missing itemFields() binding in summary()"]);
  const limited = 'const fields = itemFields(items); if (fields.length) head += ` with ${fields.slice(0, LIMIT).join(", ")}`;';
  assert.deepEqual(check(keysOk, limited, "const LIMIT = 8;"), []);
  assert.deepEqual(check(keysOk, limited, "const LIMIT = 0;"), fieldsProblem);
  for (const cycle of ["var cache = cache;", "var cache = cache.slice();", "var a = b; var b = a;", "var a = [...b]; var b = a.map(String);"]) {
    assert.deepEqual(check(keysOk, `${cycle} ${fieldsOk}`), [], cycle);
  }
});

test("in-place mutation of a guarded list invalidates the guard (#21168)", () => {
  const keysOk = 'const keys = [...value.keys()]; if (keys.length) head += `: keys ${keys.join(", ")}`;';
  const fieldsOk = 'const fields = itemFields(items); if (fields.length) head += ` with ${fields.join(", ")}`;';
  const check = (keys, fields, top = "") => pagedataSummaryProblems(`${top}\nexport function summary(block) {\nif (value instanceof Map) { ${keys} }\n${fields}\n}\n`);
  const fieldsProblem = ['unconditional " with " in summary() when field names can be empty'];
  const keysProblem = ['unconditional ": keys " in summary() when object keys can be empty'];

  for (const fields of [
    'const fields = itemFields(items); if (fields.length) { fields.length = 0; head += ` with ${fields.join(", ")}`; }',
    'const fields = itemFields(items); if (fields.length) { fields[0] = "x"; head += ` with ${fields.join(", ")}`; }',
    'const fields = itemFields(items); if (fields.length) { fields.splice(0, 1); head += ` with ${fields.join(", ")}`; }',
    'const fields = itemFields(items); if (fields.length) { fields.pop(); head += ` with ${fields.join(", ")}`; }',
    'const fields = itemFields(items); if (fields.length) { fields.shift(); head += ` with ${fields.join(", ")}`; }',
    'const fields = itemFields(items); const f2 = fields; if (fields.length) { f2.pop(); head += ` with ${fields.join(", ")}`; }',
  ]) assert.deepEqual(check(keysOk, fields), fieldsProblem, fields);

  for (const keys of [
    'const keys = [...value.keys()]; if (keys.length) { keys.length = 0; head += `: keys ${keys.join(", ")}`; }',
    'const keys = [...value.keys()]; const k2 = keys; if (keys.length) { k2.splice(0); head += `: keys ${keys.join(", ")}`; }',
  ]) assert.deepEqual(check(keys, fieldsOk), keysProblem, keys);

  for (const fields of [
    'let fields = itemFields(items); options.fields = []; if (fields.length) head += ` with ${fields.join(", ")}`;',
    'let fields = itemFields(items); options[fields] = 1; if (fields.length) head += ` with ${fields.join(", ")}`;',
  ]) assert.deepEqual(check(keysOk, fields), [], fields);

  for (const keys of [
    'let keys = [...value.keys()]; options.keys = []; if (keys.length) head += `: keys ${keys.join(", ")}`;',
    'let keys = [...value.keys()]; options[keys] = 1; if (keys.length) head += `: keys ${keys.join(", ")}`;',
  ]) assert.deepEqual(check(keys, fieldsOk), [], keys);
});
