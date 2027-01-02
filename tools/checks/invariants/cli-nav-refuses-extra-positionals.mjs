import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const NAV_FILE = "plugins/cli/ts/src/browse/commands/nav.ts";
const EXPECTED_HANDLERS = ["cmdHistory", "cmdPushstate", "cmdReload"];
const WORK_CALLS = new Set(["arriving", "call", "page", "refreshFrames", "refuseOnBorrowed", "revive", "send", "stepHistory"]);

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

function numVal(node) {
  const inner = unwrap(node);
  return inner && ts.isNumericLiteral(inner) ? Number(inner.text) : null;
}

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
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

function sameSet(found, expected) {
  const sorted = [...found].sort();
  return sorted.length === expected.length && sorted.every((item, idx) => item === expected[idx]);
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

function argvParamName(fn) {
  const param = fn.parameters[1];
  if (!param || !ts.isIdentifier(param.name)) return null;
  return param.name.text.startsWith("_") ? null : param.name.text;
}

function isParseOfArgv(node, argvName) {
  const expr = unwrap(node);
  return Boolean(
    expr &&
      ts.isCallExpression(expr) &&
      isIdent(expr.expression, "parse") &&
      expr.arguments.length >= 1 &&
      isIdent(expr.arguments[0], argvName),
  );
}

function isInlineParsePositionals(node, argvName) {
  const expr = unwrap(node);
  return Boolean(
    expr &&
      ts.isElementAccessExpression(expr) &&
      isParseOfArgv(expr.expression, argvName) &&
      numVal(expr.argumentExpression) === 1,
  );
}

function findBoundPositionals(sf, fn, argvName, workAt) {
  for (const stmt of fn.body.statements) {
    if (stmt.getEnd() > workAt || !ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!decl.initializer) continue;
      if (ts.isArrayBindingPattern(decl.name) && decl.name.elements.length >= 2 && isParseOfArgv(decl.initializer, argvName)) {
        const elem = decl.name.elements[1];
        if (ts.isBindingElement(elem) && ts.isIdentifier(elem.name) && !elem.name.text.startsWith("_")) {
          return { name: elem.name.text, end: stmt.getEnd() };
        }
      }
      if (ts.isIdentifier(decl.name) && !decl.name.text.startsWith("_") && isInlineParsePositionals(decl.initializer, argvName)) {
        return { name: decl.name.text, end: stmt.getEnd() };
      }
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

function isPosLength(node, isPos) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isPropertyAccessExpression(inner) && isPos(inner.expression) && inner.name.text === "length");
}

function lengthCmp(node, isPos) {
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
  if (isPosLength(expr.left, isPos)) {
    const op = direct[expr.operatorToken.kind];
    return op ? { op, rhs: unwrap(expr.right) } : null;
  }
  if (isPosLength(expr.right, isPos)) {
    const op = flip[expr.operatorToken.kind];
    return op ? { op, rhs: unwrap(expr.left) } : null;
  }
  return null;
}

function isUpperBound(node, isPos, limit) {
  const cmp = lengthCmp(node, isPos);
  if (!cmp) return false;
  const val = numVal(cmp.rhs);
  return (cmp.op === ">" && val === limit) || (cmp.op === ">=" && val === limit + 1) || (limit === 0 && cmp.op === "!==" && val === 0);
}

function isLowerBound(node, isPos, min) {
  const cmp = lengthCmp(node, isPos);
  if (!cmp) return false;
  const val = numVal(cmp.rhs);
  if (min === 1) return (cmp.op === "===" && val === 0) || (cmp.op === "<" && val === 1) || (cmp.op === "<=" && val === 0);
  return (cmp.op === "<" && val === min) || (cmp.op === "<=" && val === min - 1);
}

function isExactLength(node, isPos, count) {
  const cmp = lengthCmp(node, isPos);
  return Boolean(cmp && cmp.op === "!==" && numVal(cmp.rhs) === count);
}

function isNeedCall(stmt, isPos, count) {
  const single = singleStmt(stmt);
  if (!single || !ts.isExpressionStatement(single)) return false;
  const call = unwrap(single.expression);
  return Boolean(
    call &&
      ts.isCallExpression(call) &&
      isIdent(call.expression, "need") &&
      call.arguments.length >= 2 &&
      isPos(call.arguments[0]) &&
      numVal(call.arguments[1]) === count,
  );
}

function handlerPositionalContext(sf, fn) {
  const argvName = argvParamName(fn);
  if (!argvName) return null;
  const workAt = firstWorkPos(sf, fn.body);
  const bound = findBoundPositionals(sf, fn, argvName, workAt);
  const preWork = fn.body.statements.filter((stmt) => stmt.getEnd() <= workAt);
  const matcherFor = (stmt) => (node) =>
    isInlineParsePositionals(node, argvName) || (bound !== null && stmt.getStart(sf) >= bound.end && isIdent(node, bound.name));
  return { argvName, preWork, matcherFor };
}

function checkZeroArgHandler(sf, fnName, problems) {
  const fn = findFn(sf, fnName);
  if (!fn?.body) {
    problems.push(`missing ${fnName} handler`);
    return;
  }
  const info = handlerPositionalContext(sf, fn);
  if (!info) {
    problems.push(`${fnName} must accept and inspect its argv parameter before work`);
    return;
  }
  const hasGuard = info.preWork.some((stmt) => {
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !throwsUsage(stmt.thenStatement)) return false;
    const isPos = info.matcherFor(stmt);
    return disjuncts(stmt.expression).some((part) => isUpperBound(part, isPos, 0));
  });
  if (!hasGuard) {
    problems.push(`${fnName} must reject extra positional words from parse(${info.argvName}) with Usage before work`);
  }
}

function checkExactOneArgHandler(sf, fnName, problems) {
  const fn = findFn(sf, fnName);
  if (!fn?.body) {
    problems.push(`missing ${fnName} handler`);
    return;
  }
  const info = handlerPositionalContext(sf, fn);
  if (!info) {
    problems.push(`${fnName} must accept and inspect its argv parameter before work`);
    return;
  }
  let hasLower = false;
  let hasUpper = false;
  for (const stmt of info.preWork) {
    const isPos = info.matcherFor(stmt);
    if (isNeedCall(stmt, isPos, 1)) hasLower = true;
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !throwsUsage(stmt.thenStatement)) continue;
    for (const part of disjuncts(stmt.expression)) {
      if (isExactLength(part, isPos, 1)) {
        hasLower = true;
        hasUpper = true;
      }
      if (isLowerBound(part, isPos, 1)) hasLower = true;
      if (isUpperBound(part, isPos, 1)) hasUpper = true;
    }
  }
  if (!hasLower || !hasUpper) {
    problems.push(`${fnName} must require exactly 1 positional word from parse(${info.argvName}) with Usage before work`);
  }
}

function checkNavExtraPositionals(source) {
  const sf = ts.createSourceFile(`/${NAV_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const registered = findRegistered(sf);
  if (!sameSet(registered, EXPECTED_HANDLERS)) {
    problems.push(`nav.ts registered handlers must be ${EXPECTED_HANDLERS.join(", ")}, got ${registered.join(", ")}`);
  }
  checkZeroArgHandler(sf, "cmdHistory", problems);
  checkZeroArgHandler(sf, "cmdReload", problems);
  checkExactOneArgHandler(sf, "cmdPushstate", problems);
  return problems;
}

test("browse nav.ts handlers refuse extra positional words before acting (#20769)", () => {
  assert.deepEqual(checkNavExtraPositionals(read(NAV_FILE)), []);
});

test("nav.ts extra-word invariant accepts equivalent forms and rejects weakened mutations", () => {
  const source = read(NAV_FILE);
  const historyGuard = "  if (parse(argv)[1].length > 0) throw new Usage(`${ctx.command} goes one step, so it takes nothing after it`);";
  const reloadGuard = '  if (parse(argv)[1].length > 0) throw new Usage("Usage: ardia browse reload");';
  const pushstateGuard = '  if (args.length !== 1) throw new Usage("Usage: ardia browse pushstate <url>");';
  const pageLine = "  const page = await ctx.state.page();";

  const equivalent = source
    .replace(
      historyGuard,
      "  const [, args] = parse(argv);\n  if (args.length !== 0) throw new Usage(`${ctx.command} goes one step, so it takes nothing after it`);",
    )
    .replace(
      reloadGuard,
      '  const [, args] = parse(argv);\n  if (args.length >= 1) throw new Usage("Usage: ardia browse reload");',
    )
    .replace(
      pushstateGuard,
      '  need(args, 1, "pushstate <url>");\n  if (args.length > 1) throw new Usage("Usage: ardia browse pushstate <url>");',
    );
  assert.notEqual(equivalent, source);
  assert.deepEqual(checkNavExtraPositionals(equivalent), []);

  const mutations = [
    [
      "removed cmdHistory guard",
      `export async function cmdHistory(ctx: Ctx, argv: string[]): Promise<Result> {\n${historyGuard}\n`,
      "export async function cmdHistory(ctx: Ctx, _argv: string[]): Promise<Result> {\n",
    ],
    ["cmdHistory guard after page", `${historyGuard}\n${pageLine}`, `${pageLine}\n${historyGuard}`],
    ["cmdHistory upper bound widened", historyGuard, historyGuard.replace("> 0", "> 1")],
    [
      "cmdHistory gated with &&",
      historyGuard,
      historyGuard.replace("if (parse(argv)[1].length > 0)", 'if (ctx.command === "back" && parse(argv)[1].length > 0)'),
    ],
    ["cmdHistory parses empty array", historyGuard, historyGuard.replace("parse(argv)", "parse([])")],
    [
      "removed cmdReload guard",
      `export async function cmdReload(ctx: Ctx, argv: string[]): Promise<Result> {\n${reloadGuard}\n`,
      "export async function cmdReload(ctx: Ctx, _argv: string[]): Promise<Result> {\n",
    ],
    ["cmdReload guard after page", `${reloadGuard}\n${pageLine}`, `${pageLine}\n${reloadGuard}`],
    ["cmdReload upper bound widened", reloadGuard, reloadGuard.replace("> 0", "> 1")],
    ["cmdPushstate reverted to need only", pushstateGuard, '  need(args, 1, "pushstate <url>");'],
    ["cmdPushstate missing lower bound", pushstateGuard, pushstateGuard.replace("args.length !== 1", "args.length > 1")],
    [
      "cmdPushstate widened upper bound",
      pushstateGuard,
      pushstateGuard.replace("args.length !== 1", "args.length === 0 || args.length > 2"),
    ],
    ["cmdPushstate guard after page", `${pushstateGuard}\n${pageLine}`, `${pageLine}\n${pushstateGuard}`],
    [
      "extra registered command",
      'register("pushstate", cmdPushstate);',
      'register("pushstate", cmdPushstate);\nregister("extra", cmdExtra);',
    ],
  ];

  for (const [label, target, replacement] of mutations) {
    assert.ok(source.includes(target), `missing target for ${label}: ${target}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source, label);
    assert.ok(checkNavExtraPositionals(mutated).length > 0, `expected failure for ${label}`);
  }
});
