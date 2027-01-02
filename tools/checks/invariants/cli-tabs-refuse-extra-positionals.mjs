import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const TABS_FILE = "plugins/cli/ts/src/browse/commands/tabs.ts";
const EXPECTED_HANDLERS = ["cmdDialog", "cmdFrame", "cmdTab", "cmdWindow"];
const TWO_ARG_TAB_ACTIONS = ["close", "focus", "new"];
const DIALOG_ACTIONS = ["accept", "dismiss", "status"];
const WORK_CALLS = new Set(["closeTab", "cloneTab", "connect", "focusTabCmd", "newTab", "openingTab", "page"]);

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

function strVal(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function numVal(node) {
  const inner = unwrap(node);
  return inner && ts.isNumericLiteral(inner) ? Number(inner.text) : null;
}

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
}

function isProp(node, obj, prop) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isPropertyAccessExpression(inner) && isIdent(inner.expression, obj) && inner.name.text === prop);
}

function isElement(node, arr, index) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isElementAccessExpression(inner) && isIdent(inner.expression, arr) && numVal(inner.argumentExpression) === index);
}

function disjuncts(node, out = []) {
  const expr = unwrap(node);
  if (!expr) return out;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
    disjuncts(expr.left, out);
    disjuncts(expr.right, out);
  } else {
    out.push(expr);
  }
  return out;
}

function conjuncts(node, out = []) {
  const expr = unwrap(node);
  if (!expr) return out;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
    conjuncts(expr.left, out);
    conjuncts(expr.right, out);
  } else {
    out.push(expr);
  }
  return out;
}

function sameSet(found, expected) {
  const sorted = [...found].sort();
  return sorted.length === expected.length && sorted.every((item, idx) => item === expected[idx]);
}

function stringArray(node) {
  const inner = unwrap(node);
  if (!inner || !ts.isArrayLiteralExpression(inner)) return null;
  const items = [];
  for (const elem of inner.elements) {
    const text = strVal(elem);
    if (text === null) return null;
    items.push(text);
  }
  return items;
}

function isEqStr(node, identName, value) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op !== ts.SyntaxKind.EqualsEqualsEqualsToken && op !== ts.SyntaxKind.EqualsEqualsToken) return false;
  return (isIdent(expr.left, identName) && strVal(expr.right) === value) || (isIdent(expr.right, identName) && strVal(expr.left) === value);
}

function isNeqStr(node, matcher, value) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op !== ts.SyntaxKind.ExclamationEqualsEqualsToken && op !== ts.SyntaxKind.ExclamationEqualsToken) return false;
  return (matcher(expr.left) && strVal(expr.right) === value) || (matcher(expr.right) && strVal(expr.left) === value);
}

function isExactIncludes(node, identName, expected) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr) || expr.arguments.length !== 1 || !isIdent(expr.arguments[0], identName)) return false;
  const callee = unwrap(expr.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "includes") return false;
  const list = stringArray(callee.expression);
  return list !== null && sameSet(list, expected);
}

function matchesActionSet(node, identName, expected) {
  if (isExactIncludes(node, identName, expected)) return true;
  const parts = disjuncts(node);
  if (parts.length !== expected.length) return false;
  const seen = new Set();
  for (const part of parts) {
    const hit = expected.find((name) => isEqStr(part, identName, name));
    if (!hit) return false;
    seen.add(hit);
  }
  return seen.size === expected.length;
}

function rejectsUnknownActions(node, identName, expected) {
  const expr = unwrap(node);
  if (expr && ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    if (isExactIncludes(expr.operand, identName, expected)) return true;
  }
  const parts = conjuncts(node);
  if (parts.length !== expected.length) return false;
  const seen = new Set();
  for (const part of parts) {
    const hit = expected.find((name) => isNeqStr(part, (c) => isIdent(c, identName), name));
    if (!hit) return false;
    seen.add(hit);
  }
  return seen.size === expected.length;
}

function lengthCmp(node, arrayName) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return null;
  const flip = {
    [ts.SyntaxKind.GreaterThanToken]: "<",
    [ts.SyntaxKind.GreaterThanEqualsToken]: "<=",
    [ts.SyntaxKind.LessThanToken]: ">",
    [ts.SyntaxKind.LessThanEqualsToken]: ">=",
    [ts.SyntaxKind.EqualsEqualsEqualsToken]: "===",
    [ts.SyntaxKind.EqualsEqualsToken]: "===",
    [ts.SyntaxKind.ExclamationEqualsEqualsToken]: "!==",
    [ts.SyntaxKind.ExclamationEqualsToken]: "!==",
  };
  const direct = {
    [ts.SyntaxKind.GreaterThanToken]: ">",
    [ts.SyntaxKind.GreaterThanEqualsToken]: ">=",
    [ts.SyntaxKind.LessThanToken]: "<",
    [ts.SyntaxKind.LessThanEqualsToken]: "<=",
    [ts.SyntaxKind.EqualsEqualsEqualsToken]: "===",
    [ts.SyntaxKind.EqualsEqualsToken]: "===",
    [ts.SyntaxKind.ExclamationEqualsEqualsToken]: "!==",
    [ts.SyntaxKind.ExclamationEqualsToken]: "!==",
  };
  if (isProp(expr.left, arrayName, "length")) {
    const op = direct[expr.operatorToken.kind];
    return op ? { op, rhs: unwrap(expr.right) } : null;
  }
  if (isProp(expr.right, arrayName, "length")) {
    const op = flip[expr.operatorToken.kind];
    return op ? { op, rhs: unwrap(expr.left) } : null;
  }
  return null;
}

function isUpperBound(node, arrayName, limit) {
  const cmp = lengthCmp(node, arrayName);
  if (!cmp) return false;
  const val = numVal(cmp.rhs);
  return (cmp.op === ">" && val === limit) || (cmp.op === ">=" && val === limit + 1);
}

function isLowerBound(node, arrayName, min) {
  const cmp = lengthCmp(node, arrayName);
  if (!cmp) return false;
  const val = numVal(cmp.rhs);
  if (min === 1) return (cmp.op === "===" && val === 0) || (cmp.op === "<" && val === 1) || (cmp.op === "<=" && val === 0);
  return (cmp.op === "<" && val === min) || (cmp.op === "<=" && val === min - 1);
}

function isExactLength(node, arrayName, count) {
  const cmp = lengthCmp(node, arrayName);
  return Boolean(cmp && cmp.op === "!==" && numVal(cmp.rhs) === count);
}

function singleStmt(node) {
  if (!node) return null;
  if (ts.isBlock(node)) return node.statements.length === 1 ? node.statements[0] : null;
  return node;
}

function throwsUsage(node) {
  const stmt = singleStmt(node);
  if (!stmt || !ts.isThrowStatement(stmt)) return false;
  const expr = unwrap(stmt.expression);
  return Boolean(expr && ts.isNewExpression(expr) && isIdent(expr.expression, "Usage"));
}

function isNeedCall(stmt, arrayName, count) {
  const single = singleStmt(stmt);
  if (!single || !ts.isExpressionStatement(single)) return false;
  const call = unwrap(single.expression);
  return Boolean(call && ts.isCallExpression(call) && isIdent(call.expression, "need") && call.arguments.length >= 2 && isIdent(call.arguments[0], arrayName) && numVal(call.arguments[1]) === count);
}

function findFn(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name) return stmt;
  }
  return null;
}

function findRegistered(sf) {
  const registered = [];
  for (const stmt of sf.statements) {
    if (!ts.isExpressionStatement(stmt)) continue;
    const call = unwrap(stmt.expression);
    if (!call || !ts.isCallExpression(call) || !isIdent(call.expression, "register") || call.arguments.length !== 2) continue;
    const handler = unwrap(call.arguments[1]);
    if (handler && ts.isIdentifier(handler)) registered.push(handler.text);
  }
  return registered.sort();
}

function findParsePositional(fn) {
  for (const stmt of fn.body.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isArrayBindingPattern(decl.name) || decl.name.elements.length < 2 || !decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (!init || !ts.isCallExpression(init) || !isIdent(init.expression, "parse")) continue;
      const elem = decl.name.elements[1];
      if (ts.isBindingElement(elem) && ts.isIdentifier(elem.name)) return { name: elem.name.text, end: stmt.getEnd() };
    }
  }
  return null;
}

function firstWorkPos(sf, body) {
  let first = Number.POSITIVE_INFINITY;
  const note = (node) => {
    const start = node.getStart(sf);
    if (start < first) first = start;
  };
  const visit = (node) => {
    if (ts.isAwaitExpression(node)) note(node);
    if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      if (callee && ts.isIdentifier(callee) && WORK_CALLS.has(callee.text)) note(node);
      if (callee && ts.isPropertyAccessExpression(callee) && WORK_CALLS.has(callee.name.text)) note(node);
    }
    ts.forEachChild(node, visit);
  };
  visit(body);
  return first;
}

function preWorkStmts(sf, fn) {
  const pos = findParsePositional(fn);
  if (!pos) return { arrayName: null, stmts: [], workAt: 0 };
  const workAt = firstWorkPos(sf, fn.body);
  const stmts = fn.body.statements.filter((stmt) => stmt.getStart(sf) >= pos.end && stmt.getEnd() <= workAt);
  return { arrayName: pos.name, stmts, workAt };
}

function checkCmdTab(sf, problems) {
  const fn = findFn(sf, "cmdTab");
  if (!fn?.body) {
    problems.push("missing cmdTab handler");
    return;
  }
  const { arrayName, stmts } = preWorkStmts(sf, fn);
  if (!arrayName) {
    problems.push("cmdTab must bind positional args from parse()");
    return;
  }
  const hasCap = stmts.some((stmt) => {
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !throwsUsage(stmt.thenStatement)) return false;
    return disjuncts(stmt.expression).some((part) => {
      const cmp = lengthCmp(part, arrayName);
      if (!cmp || cmp.op !== ">") return false;
      const cond = unwrap(cmp.rhs);
      if (!cond || !ts.isConditionalExpression(cond)) return false;
      return matchesActionSet(cond.condition, "action", TWO_ARG_TAB_ACTIONS) && numVal(cond.whenTrue) === 2 && numVal(cond.whenFalse) === 1;
    });
  });
  if (!hasCap) problems.push("cmdTab must reject extra positional words before work (2 for new/close/focus, 1 otherwise)");
}

function checkCmdWindow(sf, problems) {
  const fn = findFn(sf, "cmdWindow");
  if (!fn?.body) {
    problems.push("missing cmdWindow handler");
    return;
  }
  const { arrayName, stmts } = preWorkStmts(sf, fn);
  if (!arrayName) {
    problems.push("cmdWindow must bind positional args from parse()");
    return;
  }
  let hasLower = false;
  let hasUpper = false;
  let hasAction = false;
  for (const stmt of stmts) {
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !throwsUsage(stmt.thenStatement)) continue;
    for (const part of disjuncts(stmt.expression)) {
      if (isLowerBound(part, arrayName, 1)) hasLower = true;
      if (isUpperBound(part, arrayName, 2)) hasUpper = true;
      if (isNeqStr(part, (c) => isElement(c, arrayName, 0), "new")) hasAction = true;
    }
  }
  if (!hasLower || !hasUpper || !hasAction) {
    problems.push("cmdWindow must reject missing action, unknown action, and more than 2 positional words before work");
  }
}

function checkCmdFrame(sf, problems) {
  const fn = findFn(sf, "cmdFrame");
  if (!fn?.body) {
    problems.push("missing cmdFrame handler");
    return;
  }
  const { arrayName, stmts } = preWorkStmts(sf, fn);
  if (!arrayName) {
    problems.push("cmdFrame must bind positional args from parse()");
    return;
  }
  let hasLower = false;
  let hasUpper = false;
  for (const stmt of stmts) {
    if (isNeedCall(stmt, arrayName, 1)) hasLower = true;
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !throwsUsage(stmt.thenStatement)) continue;
    for (const part of disjuncts(stmt.expression)) {
      if (isExactLength(part, arrayName, 1)) {
        hasLower = true;
        hasUpper = true;
      }
      if (isLowerBound(part, arrayName, 1)) hasLower = true;
      if (isUpperBound(part, arrayName, 1)) hasUpper = true;
    }
  }
  if (!hasLower || !hasUpper) {
    problems.push("cmdFrame must require exactly 1 positional word before work");
  }
}

function isNonAcceptGate(node) {
  if (isNeqStr(node, (c) => isIdent(c, "action"), "accept")) return true;
  return matchesActionSet(node, "action", ["dismiss", "status"]);
}

function checkCmdDialog(sf, problems) {
  const fn = findFn(sf, "cmdDialog");
  if (!fn?.body) {
    problems.push("missing cmdDialog handler");
    return;
  }
  const { arrayName, stmts } = preWorkStmts(sf, fn);
  if (!arrayName) {
    problems.push("cmdDialog must bind positional args from parse()");
    return;
  }
  let hasActionGuard = false;
  let hasGatedUpper = false;
  let hasUnconditionalUpper = false;
  for (const stmt of stmts) {
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !throwsUsage(stmt.thenStatement)) continue;
    for (const part of disjuncts(stmt.expression)) {
      if (rejectsUnknownActions(part, "action", DIALOG_ACTIONS)) hasActionGuard = true;
      if (isUpperBound(part, arrayName, 1) || isExactLength(part, arrayName, 1)) hasUnconditionalUpper = true;
      const ands = conjuncts(part);
      if (ands.length >= 2 && ands.some((c) => isUpperBound(c, arrayName, 1)) && ands.some(isNonAcceptGate)) {
        hasGatedUpper = true;
      }
    }
  }
  if (!hasActionGuard) problems.push("cmdDialog must reject unknown actions before work");
  if (!hasGatedUpper) problems.push("cmdDialog must reject extra words for status and dismiss before work");
  if (hasUnconditionalUpper) problems.push("cmdDialog must still allow multiple words for accept");
}

function checkTabsExtraPositionals(source) {
  const sf = ts.createSourceFile(`/${TABS_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const registered = findRegistered(sf);
  if (!sameSet(registered, EXPECTED_HANDLERS)) {
    problems.push(`tabs.ts registered handlers must be ${EXPECTED_HANDLERS.join(", ")}, got ${registered.join(", ")}`);
  }
  checkCmdTab(sf, problems);
  checkCmdWindow(sf, problems);
  checkCmdFrame(sf, problems);
  checkCmdDialog(sf, problems);
  return problems;
}

test("browse tabs.ts handlers refuse extra positional words before acting (#20782)", () => {
  assert.deepEqual(checkTabsExtraPositionals(read(TABS_FILE)), []);
});

test("tabs.ts extra-word invariant accepts equivalent forms and rejects weakened mutations", () => {
  const source = read(TABS_FILE);

  const equivalent = source
    .replace(
      '  if (args.length !== 1) throw new Usage("Usage: ardia browse frame <selector|@ref|name|url|main>");',
      '  need(args, 1, "frame <selector|@ref|name|url|main>");\n  if (args.length > 1) throw new Usage("Usage: ardia browse frame <selector|@ref|name|url|main>");',
    )
    .replace(
      '  if ((action !== "status" && action !== "accept" && action !== "dismiss") || (action !== "accept" && args.length > 1)) {\n    throw new Usage("Usage: ardia browse dialog accept [text] | dismiss | status");\n  }',
      '  if (action !== "status" && action !== "accept" && action !== "dismiss") throw new Usage("Usage: ardia browse dialog accept [text] | dismiss | status");\n  if ((action === "status" || action === "dismiss") && args.length > 1) throw new Usage("Usage: ardia browse dialog accept [text] | dismiss | status");',
    );
  assert.notEqual(equivalent, source);
  assert.deepEqual(checkTabsExtraPositionals(equivalent), []);

  const tabGuard =
    '  if (args.length > (["new", "close", "focus"].includes(action) ? 2 : 1)) {\n    throw new Usage("Usage: ardia browse tab [list] | new [url] | clone [--tab <tab>] | active | focus [tab] | close [tab] | <tab>");\n  }';
  const tabConnect = "  const state = ctx.state;\n  await state.connect();";
  const frameGuard = '  if (args.length !== 1) throw new Usage("Usage: ardia browse frame <selector|@ref|name|url|main>");';
  const framePage = "  const state = ctx.state;\n  let page = await state.page();";
  const dialogGuard =
    '  if ((action !== "status" && action !== "accept" && action !== "dismiss") || (action !== "accept" && args.length > 1)) {\n    throw new Usage("Usage: ardia browse dialog accept [text] | dismiss | status");\n  }';
  const dialogPage = "  const page = await ctx.state.page(null, true);";

  const mutations = [
    ["removed cmdTab guard", `${tabGuard}\n`, ""],
    ["cmdTab guard after connect", `${tabGuard}\n${tabConnect}`, `${tabConnect}\n${tabGuard}`],
    ["cmdTab allows clone positional", '["new", "close", "focus"]', '["new", "close", "focus", "clone"]'],
    ["cmdTab false branch widened to 2", "? 2 : 1", "? 2 : 2"],
    ["cmdTab true branch widened to 3", "? 2 : 1", "? 3 : 1"],
    ["cmdWindow missing upper bound", 'if (args.length === 0 || args.length > 2 || args[0] !== "new")', 'if (args.length === 0 || args[0] !== "new")'],
    ["cmdWindow upper bound widened", "args.length > 2", "args.length > 3"],
    ["cmdFrame reverted to need only", frameGuard, '  need(args, 1, "frame <selector|@ref|name|url|main>");'],
    ["cmdFrame guard after page", `${frameGuard}\n${framePage}`, `${framePage}\n${frameGuard}`],
    ["cmdDialog missing extra-word guard", dialogGuard, '  if (action !== "status" && action !== "accept" && action !== "dismiss") throw new Usage("Usage: ardia browse dialog accept [text] | dismiss | status");'],
    ["cmdDialog unconditional length guard", dialogGuard, '  if (action !== "status" && action !== "accept" && action !== "dismiss" || args.length > 1) throw new Usage("Usage: ardia browse dialog accept [text] | dismiss | status");'],
    ["cmdDialog guard after page", `${dialogGuard}\n${dialogPage}`, `${dialogPage}\n${dialogGuard}`],
    ["extra registered command", 'register("dialog", cmdDialog);', 'register("dialog", cmdDialog);\nregister("extra", cmdExtra);'],
  ];

  for (const [label, target, replacement] of mutations) {
    assert.ok(source.includes(target), `missing target for ${label}: ${target}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source, label);
    assert.ok(checkTabsExtraPositionals(mutated).length > 0, `expected failure for ${label}`);
  }
});
