import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const SNAPSHOT_FILE = "plugins/cli/ts/src/browse/commands/snapshot.ts";
const DEVTOOLS_FILE = "plugins/cli/ts/src/browse/capture/devtools.ts";
const SNAPSHOT_WORK = new Set(["built", "call", "locate", "page", "pairedBuilt", "planOf", "refreshFrames", "resolve", "send", "shoot", "siteHeaders"]);
const DEVTOOLS_WORK = new Set(["askArdia", "askArdiaAboutTab", "call", "devtoolsCall", "issueLog", "locate", "page", "resolve", "selectorFor", "send", "styleSheets"]);
const MUTATING_ARRAY_METHODS = new Set(["copyWithin", "fill", "pop", "push", "reverse", "shift", "sort", "splice", "unshift"]);
const UNKNOWN = Symbol("unknown");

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

function callsFn(root, name) {
  let found = false;
  const visit = (node) => {
    if (found) return;
    if (ts.isCallExpression(node) && isIdent(node.expression, name)) {
      found = true;
      return;
    }
    ts.forEachChild(node, visit);
  };
  visit(root);
  return found;
}

function targetRootIdent(node) {
  let cur = unwrap(node);
  while (cur && (ts.isElementAccessExpression(cur) || ts.isPropertyAccessExpression(cur))) cur = unwrap(cur.expression);
  return cur && ts.isIdentifier(cur) ? cur.text : null;
}

function collectMutatedNames(sf, root, limitPos = Number.POSITIVE_INFINITY, skipNestedFns = true) {
  const mutated = new Set();
  const markTarget = (node) => {
    const name = targetRootIdent(node);
    if (name !== null) mutated.add(name);
  };
  const visit = (node) => {
    if (node.getStart(sf) >= limitPos) return;
    if (skipNestedFns && ts.isFunctionLike(node) && node !== root.parent) return;
    if (ts.isBinaryExpression(node) && node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment && node.operatorToken.kind <= ts.SyntaxKind.LastAssignment) {
      markTarget(node.left);
    } else if ((ts.isPrefixUnaryExpression(node) || ts.isPostfixUnaryExpression(node)) && (node.operator === ts.SyntaxKind.PlusPlusToken || node.operator === ts.SyntaxKind.MinusMinusToken)) {
      markTarget(node.operand);
    } else if (ts.isDeleteExpression(node)) {
      markTarget(node.expression);
    } else if ((ts.isForInStatement(node) || ts.isForOfStatement(node)) && !ts.isVariableDeclarationList(node.initializer)) {
      markTarget(node.initializer);
    } else if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      if (callee && ts.isPropertyAccessExpression(callee) && MUTATING_ARRAY_METHODS.has(callee.name.text)) {
        markTarget(callee.expression);
      } else if (callee && ts.isElementAccessExpression(callee) && MUTATING_ARRAY_METHODS.has(strVal(callee.argumentExpression))) {
        markTarget(callee.expression);
      } else if (
        callee &&
        ts.isPropertyAccessExpression(callee) &&
        node.arguments.length >= 1 &&
        ((isIdent(callee.expression, "Object") && callee.name.text === "assign") ||
          (isIdent(callee.expression, "Reflect") && (callee.name.text === "set" || callee.name.text === "deleteProperty")))
      ) {
        markTarget(node.arguments[0]);
      }
    }
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(root, visit);
  return mutated;
}

function collectTopLevelConsts(sf) {
  const consts = new Map();
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt) || (stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (decl.initializer && ts.isIdentifier(decl.name)) consts.set(decl.name.text, decl.initializer);
    }
  }
  return consts;
}

function resolveObjectMap(node, topConsts, topMutated, seen = new Set()) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isIdentifier(expr)) {
    const name = expr.text;
    if (seen.has(name) || topMutated.has(name) || !topConsts.has(name)) return null;
    const next = new Set(seen);
    next.add(name);
    return resolveObjectMap(topConsts.get(name), topConsts, topMutated, next);
  }
  if (!ts.isObjectLiteralExpression(expr)) return null;
  const map = Object.create(null);
  for (const prop of expr.properties) {
    if (ts.isSpreadAssignment(prop)) {
      const nested = resolveObjectMap(prop.expression, topConsts, topMutated, seen);
      if (nested === null) return null;
      Object.assign(map, nested);
      continue;
    }
    if (!ts.isPropertyAssignment(prop)) return null;
    const key =
      ts.isStringLiteral(prop.name) || ts.isNoSubstitutionTemplateLiteral(prop.name)
        ? prop.name.text
        : ts.isIdentifier(prop.name)
          ? prop.name.text
          : null;
    const value = strVal(prop.initializer);
    if (key === null || value === null) return null;
    map[key] = value;
  }
  return map;
}

function firstWorkPos(sf, body, workCalls) {
  let first = Number.POSITIVE_INFINITY;
  const visit = (node) => {
    if (node.getStart(sf) >= first) return;
    if (ts.isFunctionLike(node) && node !== body.parent) return;
    if (ts.isAwaitExpression(node)) {
      first = Math.min(first, node.getStart(sf));
      return;
    }
    if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      const name = callee && ts.isIdentifier(callee)
        ? callee.text
        : callee && ts.isPropertyAccessExpression(callee)
          ? callee.name.text
          : null;
      if (name !== null && workCalls.has(name)) {
        first = Math.min(first, node.getStart(sf));
        return;
      }
    }
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(body, visit);
  return first;
}

function findParseCall(sf, fn, argvName, workAt, topConsts, topMutated) {
  for (const stmt of fn.body.statements) {
    if (stmt.getEnd() > workAt || !ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!decl.initializer || !ts.isArrayBindingPattern(decl.name) || decl.name.elements.length < 2) continue;
      const call = unwrap(decl.initializer);
      if (!call || !ts.isCallExpression(call) || !isIdent(call.expression, "parse") || call.arguments.length < 2) continue;
      if (!isIdent(call.arguments[0], argvName)) continue;
      const optElem = decl.name.elements[0];
      const argElem = decl.name.elements[1];
      if (!ts.isBindingElement(optElem) || !ts.isIdentifier(optElem.name)) continue;
      if (!ts.isBindingElement(argElem) || !ts.isIdentifier(argElem.name) || argElem.name.text.startsWith("_")) continue;
      const flags = resolveObjectMap(call.arguments[1], topConsts, topMutated);
      if (flags === null) return null;
      const aliases = call.arguments.length >= 3 ? resolveObjectMap(call.arguments[2], topConsts, topMutated) : Object.create(null);
      if (aliases === null) return null;
      return {
        optionsName: optElem.name.text,
        argsName: argElem.name.text,
        flags,
        aliases,
        parseDecl: decl,
        start: stmt.getStart(sf),
      };
    }
  }
  return null;
}

function isSelectorOptionAccess(node, optionsName) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isElementAccessExpression(expr) && isIdent(expr.expression, optionsName) && strVal(expr.argumentExpression) === "selector") return true;
  if (ts.isPropertyAccessExpression(expr) && isIdent(expr.expression, optionsName) && expr.name.text === "selector") return true;
  return false;
}

function exprMayAlias(node, aliasSet, optionsName, checkSelectorOption) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && aliasSet.has(expr.text)) return true;
  if (checkSelectorOption && isSelectorOptionAccess(expr, optionsName)) return true;
  if (ts.isBinaryExpression(expr)) {
    const op = expr.operatorToken.kind;
    if (op === ts.SyntaxKind.QuestionQuestionToken || op === ts.SyntaxKind.BarBarToken || op === ts.SyntaxKind.AmpersandAmpersandToken) {
      return exprMayAlias(expr.left, aliasSet, optionsName, checkSelectorOption) || exprMayAlias(expr.right, aliasSet, optionsName, checkSelectorOption);
    }
  }
  if (ts.isConditionalExpression(expr)) {
    return exprMayAlias(expr.whenTrue, aliasSet, optionsName, checkSelectorOption) || exprMayAlias(expr.whenFalse, aliasSet, optionsName, checkSelectorOption);
  }
  return false;
}

function collectAliasSets(sf, fn, limitPos, parsed) {
  const argsAliases = new Set([parsed.argsName]);
  const selectorAliases = new Set([parsed.optionsName]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const stmt of fn.body.statements) {
      if (stmt.getStart(sf) >= limitPos) break;
      if (!ts.isVariableStatement(stmt)) continue;
      for (const decl of stmt.declarationList.declarations) {
        if (decl === parsed.parseDecl || !decl.initializer || !ts.isIdentifier(decl.name)) continue;
        const name = decl.name.text;
        if (!argsAliases.has(name) && exprMayAlias(decl.initializer, argsAliases, parsed.optionsName, false)) {
          argsAliases.add(name);
          changed = true;
        }
        if (!selectorAliases.has(name) && exprMayAlias(decl.initializer, selectorAliases, parsed.optionsName, true)) {
          selectorAliases.add(name);
          changed = true;
        }
      }
    }
  }
  return { argsAliases, selectorAliases };
}

function collectConstBindings(sf, fn, limitPos, mutated, reserved, skipDecl) {
  const bindings = new Map();
  for (const stmt of fn.body.statements) {
    if (stmt.getStart(sf) >= limitPos) break;
    if (!ts.isVariableStatement(stmt) || (stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (decl === skipDecl || !decl.initializer || !ts.isIdentifier(decl.name)) continue;
      const name = decl.name.text;
      if (reserved.has(name) || mutated.has(name)) continue;
      bindings.set(name, decl.initializer);
    }
  }
  return bindings;
}

function evalExpr(node, ctx, state, seen = new Set()) {
  const expr = unwrap(node);
  if (!expr) return UNKNOWN;
  if (expr.kind === ts.SyntaxKind.UndefinedKeyword) return undefined;
  if (expr.kind === ts.SyntaxKind.NullKeyword) return null;
  if (expr.kind === ts.SyntaxKind.TrueKeyword) return true;
  if (expr.kind === ts.SyntaxKind.FalseKeyword) return false;
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) return expr.text;
  if (ts.isNumericLiteral(expr)) return Number(expr.text);
  if (ts.isArrayLiteralExpression(expr)) {
    const out = [];
    for (const elem of expr.elements) {
      if (ts.isSpreadElement(elem)) return UNKNOWN;
      const value = evalExpr(elem, ctx, state, seen);
      if (value === UNKNOWN) return UNKNOWN;
      out.push(value);
    }
    return out;
  }
  if (isSelectorOptionAccess(expr, ctx.optionsName)) return ctx.selectorMutated ? UNKNOWN : state.selList;
  if (ts.isIdentifier(expr)) {
    if (expr.text === "undefined") return undefined;
    if (expr.text === ctx.argsName) return ctx.argsMutated ? UNKNOWN : state.argList;
    if (seen.has(expr.text) || !ctx.bindings.has(expr.text)) return UNKNOWN;
    const next = new Set(seen);
    next.add(expr.text);
    return evalExpr(ctx.bindings.get(expr.text), ctx, state, next);
  }
  if (ts.isPropertyAccessExpression(expr) && expr.name.text === "length") {
    const target = evalExpr(expr.expression, ctx, state, seen);
    return Array.isArray(target) ? target.length : UNKNOWN;
  }
  if (ts.isElementAccessExpression(expr)) {
    const target = evalExpr(expr.expression, ctx, state, seen);
    const index = evalExpr(expr.argumentExpression, ctx, state, seen);
    if (Array.isArray(target) && typeof index === "number" && Number.isInteger(index) && index >= 0) return target[index];
    return UNKNOWN;
  }
  if (ts.isPrefixUnaryExpression(expr)) {
    const operand = evalExpr(expr.operand, ctx, state, seen);
    if (operand === UNKNOWN) return UNKNOWN;
    if (expr.operator === ts.SyntaxKind.ExclamationToken) return !operand;
    if (expr.operator === ts.SyntaxKind.PlusToken && typeof operand === "number") return +operand;
    if (expr.operator === ts.SyntaxKind.MinusToken && typeof operand === "number") return -operand;
    return UNKNOWN;
  }
  if (ts.isConditionalExpression(expr)) {
    const cond = evalBool(expr.condition, ctx, state, seen);
    if (cond === UNKNOWN) return UNKNOWN;
    return evalExpr(cond ? expr.whenTrue : expr.whenFalse, ctx, state, seen);
  }
  if (ts.isBinaryExpression(expr)) {
    const op = expr.operatorToken.kind;
    if (op === ts.SyntaxKind.QuestionQuestionToken) {
      const left = evalExpr(expr.left, ctx, state, seen);
      if (left === UNKNOWN) return UNKNOWN;
      return left !== null && left !== undefined ? left : evalExpr(expr.right, ctx, state, seen);
    }
    if (op === ts.SyntaxKind.BarBarToken) {
      const left = evalExpr(expr.left, ctx, state, seen);
      if (left === UNKNOWN) return UNKNOWN;
      return left ? left : evalExpr(expr.right, ctx, state, seen);
    }
    if (op === ts.SyntaxKind.AmpersandAmpersandToken) {
      const left = evalExpr(expr.left, ctx, state, seen);
      if (left === UNKNOWN) return UNKNOWN;
      return left ? evalExpr(expr.right, ctx, state, seen) : left;
    }
    const left = evalExpr(expr.left, ctx, state, seen);
    const right = evalExpr(expr.right, ctx, state, seen);
    if (left === UNKNOWN || right === UNKNOWN) return UNKNOWN;
    if (op === ts.SyntaxKind.PlusToken) return typeof left === "number" && typeof right === "number" ? left + right : UNKNOWN;
    if (op === ts.SyntaxKind.GreaterThanToken) return typeof left === "number" && typeof right === "number" ? left > right : UNKNOWN;
    if (op === ts.SyntaxKind.GreaterThanEqualsToken) return typeof left === "number" && typeof right === "number" ? left >= right : UNKNOWN;
    if (op === ts.SyntaxKind.LessThanToken) return typeof left === "number" && typeof right === "number" ? left < right : UNKNOWN;
    if (op === ts.SyntaxKind.LessThanEqualsToken) return typeof left === "number" && typeof right === "number" ? left <= right : UNKNOWN;
    if (op === ts.SyntaxKind.EqualsEqualsEqualsToken) return left === right;
    if (op === ts.SyntaxKind.ExclamationEqualsEqualsToken) return left !== right;
    if (op === ts.SyntaxKind.EqualsEqualsToken) return left == right;
    if (op === ts.SyntaxKind.ExclamationEqualsToken) return left != right;
  }
  return UNKNOWN;
}

function evalBool(node, ctx, state, seen = new Set()) {
  const expr = unwrap(node);
  if (!expr) return UNKNOWN;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
    const left = evalBool(expr.left, ctx, state, seen);
    const right = evalBool(expr.right, ctx, state, seen);
    if (left === false || right === false) return false;
    if (left === true && right === true) return true;
    return UNKNOWN;
  }
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
    const left = evalBool(expr.left, ctx, state, seen);
    const right = evalBool(expr.right, ctx, state, seen);
    if (left === true || right === true) return true;
    if (left === false && right === false) return false;
    return UNKNOWN;
  }
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    const inner = evalBool(expr.operand, ctx, state, seen);
    return inner === UNKNOWN ? UNKNOWN : !inner;
  }
  if (ts.isConditionalExpression(expr)) {
    const cond = evalBool(expr.condition, ctx, state, seen);
    if (cond === UNKNOWN) return UNKNOWN;
    return evalBool(cond ? expr.whenTrue : expr.whenFalse, ctx, state, seen);
  }
  const value = evalExpr(expr, ctx, state, seen);
  return value === UNKNOWN ? UNKNOWN : Boolean(value);
}

function isNeedCall(stmt, argsName) {
  const single = singleStmt(stmt);
  if (!single || !ts.isExpressionStatement(single)) return null;
  const call = unwrap(single.expression);
  if (!call || !ts.isCallExpression(call) || !isIdent(call.expression, "need") || call.arguments.length < 2) return null;
  if (!isIdent(call.arguments[0], argsName)) return null;
  return numVal(call.arguments[1]);
}

function isRejected(sf, fn, parsed, workAt, state, allowNeed) {
  const reserved = new Set([parsed.optionsName, parsed.argsName]);
  for (const stmt of fn.body.statements) {
    const stmtStart = stmt.getStart(sf);
    if (stmtStart <= parsed.start) continue;
    if (stmt.getEnd() > workAt) break;
    if (allowNeed) {
      const needed = isNeedCall(stmt, parsed.argsName);
      if (needed !== null) {
        const mutated = collectMutatedNames(sf, fn.body, stmtStart);
        const { argsAliases } = collectAliasSets(sf, fn, stmtStart, parsed);
        if (![...argsAliases].some((name) => mutated.has(name)) && state.argList.length < needed) return true;
      }
    }
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !throwsUsage(stmt.thenStatement)) continue;
    const mutated = collectMutatedNames(sf, fn.body, stmt.thenStatement.getStart(sf));
    const { argsAliases, selectorAliases } = collectAliasSets(sf, fn, stmtStart, parsed);
    const argsMutated = [...argsAliases].some((name) => mutated.has(name));
    const selectorMutated = [...selectorAliases].some((name) => mutated.has(name));
    const bindings = collectConstBindings(sf, fn, stmtStart, mutated, reserved, parsed.parseDecl);
    const ctx = { optionsName: parsed.optionsName, argsName: parsed.argsName, bindings, argsMutated, selectorMutated };
    if (evalBool(stmt.expression, ctx, state) === true) return true;
  }
  return false;
}

function checkHandler(sf, name, workCalls, topConsts, topMutated, problems, spec) {
  const fn = findFn(sf, name);
  if (!fn?.body) {
    problems.push(`missing ${name} handler`);
    return null;
  }
  const param = fn.parameters[1];
  const argvName = param && ts.isIdentifier(param.name) && !param.name.text.startsWith("_") ? param.name.text : null;
  if (!argvName) {
    problems.push(`${name} must accept its argv parameter`);
    return fn;
  }
  const workAt = firstWorkPos(sf, fn.body, workCalls);
  const parsed = findParseCall(sf, fn, argvName, workAt, topConsts, topMutated);
  if (!parsed) {
    problems.push(`${name} must parse argv into options and args before work`);
    return fn;
  }
  if (spec.forbidSelector) {
    if (Object.hasOwn(parsed.flags, "--selector") || Object.hasOwn(parsed.aliases, "-s")) {
      problems.push(`${name} must not define --selector or -s`);
      return fn;
    }
  } else if (parsed.flags["--selector"] !== "multi" || parsed.aliases["-s"] !== "--selector") {
    problems.push(`${name} must parse "--selector" as "multi" with "-s" aliased to "--selector"`);
    return fn;
  }
  for (const [label, state] of spec.mustReject) {
    if (!isRejected(sf, fn, parsed, workAt, state, Boolean(spec.allowNeed))) {
      problems.push(`${name} must reject ${label} with Usage before work`);
    }
  }
  for (const [label, state] of spec.mustAllow) {
    if (isRejected(sf, fn, parsed, workAt, state, Boolean(spec.allowNeed))) {
      problems.push(`${name} must allow ${label}`);
    }
  }
  return fn;
}

const SINGLE_OR_NONE_REJECT = [
  ["positional + -s", { selList: ["#b"], argList: ["#a"] }],
  ["empty -s + positional", { selList: [""], argList: ["#a"] }],
  ["-- -s + positional", { selList: ["--"], argList: ["#a"] }],
  ["two positionals", { selList: undefined, argList: ["#a", "#b"] }],
  ["two -s flags", { selList: ["#a", "#b"], argList: [] }],
  ["two -s flags + positional", { selList: ["#a", "#b"], argList: ["#c"] }],
  ["empty -s", { selList: [""], argList: [] }],
  ["-s --", { selList: ["--"], argList: [] }],
  ["empty positional", { selList: undefined, argList: [""] }],
];

function checkSnapshotSource(source) {
  const sf = ts.createSourceFile(`/${SNAPSHOT_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const topConsts = collectTopLevelConsts(sf);
  const topMutated = collectMutatedNames(sf, sf, Number.POSITIVE_INFINITY, false);
  const problems = [];
  const registered = findRegistered(sf);
  if (!sameSet(registered, ["cmdSnapshot"])) {
    problems.push(`snapshot.ts registered handlers must be cmdSnapshot, got ${registered.join(", ")}`);
  }
  const snapFn = checkHandler(sf, "cmdSnapshot", SNAPSHOT_WORK, topConsts, topMutated, problems, {
    mustReject: SINGLE_OR_NONE_REJECT,
    mustAllow: [
      ["no selector", { selList: undefined, argList: [] }],
      ["single positional", { selList: undefined, argList: ["#a"] }],
      ["single -s", { selList: ["#a"], argList: [] }],
      ["positional --", { selList: undefined, argList: ["--"] }],
    ],
  });
  if (snapFn?.body && !callsFn(snapFn.body, "snapshotFind")) {
    problems.push("cmdSnapshot must dispatch find to snapshotFind");
  }
  checkHandler(sf, "snapshotFind", SNAPSHOT_WORK, topConsts, topMutated, problems, {
    allowNeed: true,
    mustReject: [
      ["missing query", { selList: undefined, argList: [] }],
      ["two -s flags", { selList: ["#a", "#b"], argList: ["q"] }],
      ["empty -s", { selList: [""], argList: ["q"] }],
      ["-s --", { selList: ["--"], argList: ["q"] }],
    ],
    mustAllow: [
      ["query without selector", { selList: undefined, argList: ["q"] }],
      ["multi-word query with single -s", { selList: ["#a"], argList: ["q", "r"] }],
    ],
  });
  return problems;
}

function checkDevtoolsSource(source) {
  const sf = ts.createSourceFile(`/${DEVTOOLS_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const topConsts = collectTopLevelConsts(sf);
  const topMutated = collectMutatedNames(sf, sf, Number.POSITIVE_INFINITY, false);
  const problems = [];
  const registered = findRegistered(sf);
  if (!sameSet(registered, ["cmdIssues", "cmdStyles"])) {
    problems.push(`devtools.ts registered handlers must be cmdIssues, cmdStyles, got ${registered.join(", ")}`);
  }
  checkHandler(sf, "cmdStyles", DEVTOOLS_WORK, topConsts, topMutated, problems, {
    mustReject: [["missing selector", { selList: undefined, argList: [] }], ...SINGLE_OR_NONE_REJECT],
    mustAllow: [
      ["single positional", { selList: undefined, argList: ["#a"] }],
      ["single -s", { selList: ["#a"], argList: [] }],
      ["positional --", { selList: undefined, argList: ["--"] }],
    ],
  });
  checkHandler(sf, "cmdIssues", DEVTOOLS_WORK, topConsts, topMutated, problems, {
    forbidSelector: true,
    mustReject: [["extra positional", { selList: undefined, argList: ["extra"] }]],
    mustAllow: [["no positionals", { selList: undefined, argList: [] }]],
  });
  return problems;
}

const SNAPSHOT_FIXTURE = `
const FLAGS = {
  "--interactive": "bool",
  "--selector": "multi",
} as const;
const ALIASES = { "-i": "--interactive", "-s": "--selector" };

async function snapshotFind(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--all": "bool", "--selector": "multi" }, { "-s": "--selector" });
  const selectors = (options["selector"] as string[] | undefined) ?? [];
  if (selectors.length > 1) throw new Usage("usage");
  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");
  need(args, 1, "usage");
  const selector = selectors[0] ?? null;
  const page = await ctx.state.page();
  return shoot(page, selector);
}

export async function cmdSnapshot(ctx: Ctx, argv: string[]): Promise<Result> {
  if (argv[0] === "find") return snapshotFind(ctx, argv.slice(1));
  const [options, args] = parse(argv, { ...FLAGS }, ALIASES);
  const selectors = (options["selector"] as string[] | undefined) ?? [];
  if (selectors.length + args.length > 1) throw new Usage("usage");
  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");
  if (args.length === 1 && args[0] === "") throw new Usage("empty positional");
  const selector = selectors[0] ?? args[0] ?? null;
  const page = await ctx.state.page();
  return shoot(page, selector);
}

register("snapshot", cmdSnapshot);
`;

const DEVTOOLS_FIXTURE = `
export async function cmdStyles(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--all": "bool", "--property": "value", "--selector": "multi" }, { "-s": "--selector" });
  const selectors = (options["selector"] as string[] | undefined) ?? [];
  if (selectors.length + args.length !== 1) throw new Usage("usage");
  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");
  if (args.length === 1 && args[0] === "") throw new Usage("empty positional");
  const given = (selectors[0] ?? args[0]) as string;
  const [page, element] = await resolve(ctx, given);
  return new Result({ page, element });
}

export async function cmdIssues(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--kind": "value", "--clear": "bool" });
  if (args.length > 0) throw new Usage("usage");
  const page = await ctx.state.page();
  return new Result({ page, options });
}

register("styles", cmdStyles);
register("issues", cmdIssues);
`;

test("snapshot.ts and devtools.ts refuse conflicting, duplicate, and empty selectors before work (#20850)", () => {
  assert.deepEqual(checkSnapshotSource(read(SNAPSHOT_FILE)), []);
  assert.deepEqual(checkDevtoolsSource(read(DEVTOOLS_FILE)), []);
});

test("snapshot and styles selector invariant accepts equivalent forms and rejects weakened mutations", () => {
  assert.deepEqual(checkSnapshotSource(SNAPSHOT_FIXTURE), []);
  assert.deepEqual(checkDevtoolsSource(DEVTOOLS_FIXTURE), []);

  const snapParse = "  const [options, args] = parse(argv, { ...FLAGS }, ALIASES);";
  const snapSelectors = '  const selectors = (options["selector"] as string[] | undefined) ?? [];';
  const snapCount = '  if (selectors.length + args.length > 1) throw new Usage("usage");';
  const snapEmptyFlag = '  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");';
  const snapEmptyArg = '  if (args.length === 1 && args[0] === "") throw new Usage("empty positional");';
  const snapScope = "  const selector = selectors[0] ?? args[0] ?? null;";
  const snapPage = "  const page = await ctx.state.page();";
  const findParse = '  const [options, args] = parse(argv, { "--all": "bool", "--selector": "multi" }, { "-s": "--selector" });';
  const findCount = '  if (selectors.length > 1) throw new Usage("usage");';
  const findEmpty = '  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");';
  const findPage = '  const selector = selectors[0] ?? null;\n  const page = await ctx.state.page();';

  const snapEquiv1 = SNAPSHOT_FIXTURE.replace(
    snapCount,
    '  if (selectors.length > 1 || args.length > 1 || (selectors.length > 0 && args.length > 0)) throw new Usage("usage");',
  );
  const snapEquiv2 = SNAPSHOT_FIXTURE.replace(snapCount, '  if (args.length + selectors.length >= 2) throw new Usage("usage");');
  const snapEquiv3 = SNAPSHOT_FIXTURE.replace(
    snapParse,
    '  const [options, args] = parse(argv, { "--interactive": "bool", "--selector": "multi" }, { "-i": "--interactive", "-s": "--selector" });',
  );
  for (const [label, alt] of [["expanded count", snapEquiv1], [">= 2", snapEquiv2], ["inline flags", snapEquiv3]]) {
    assert.notEqual(alt, SNAPSHOT_FIXTURE, label);
    assert.deepEqual(checkSnapshotSource(alt), [], label);
  }

  const snapMutations = [
    [
      "origin/main cmdSnapshot",
      `${snapParse}\n${snapSelectors}\n${snapCount}\n${snapEmptyFlag}\n${snapEmptyArg}\n${snapScope}`,
      '  const [options, args] = parse(argv, { "--selector": "value" }, { "-s": "--selector" });\n  const selector = (options["selector"] as string | undefined) || (args[0] ?? null);',
    ],
    [
      "cmdSnapshot bare truthiness",
      `${snapCount}\n${snapEmptyFlag}`,
      '  if (args.length > (selectors[0] ? 0 : 1) || selectors.length > 1) throw new Usage("usage");\n  if (args.length === 0 && selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");',
    ],
    [
      "cmdSnapshot logical-OR fallback",
      `${snapEmptyFlag}\n${snapEmptyArg}\n${snapScope}`,
      '  const selector = selectors[0] || args[0] || null;\n  if (selector === "") throw new Usage("empty selector");',
    ],
    ["cmdSnapshot gated refusal", snapCount, '  if (options["interactive"] && selectors.length + args.length > 1) throw new Usage("usage");'],
    [
      "cmdSnapshot guard after page",
      `${snapCount}\n${snapEmptyFlag}\n${snapEmptyArg}\n${snapScope}\n${snapPage}`,
      `${snapScope}\n${snapPage}\n${snapCount}\n${snapEmptyFlag}\n${snapEmptyArg}`,
    ],
    ["cmdSnapshot removed empty -s guard", `${snapEmptyFlag}\n`, ""],
    ["cmdSnapshot removed empty positional guard", `${snapEmptyArg}\n`, ""],
    [
      "cmdSnapshot over-broad -- guard",
      `${snapEmptyFlag}\n${snapEmptyArg}\n${snapScope}`,
      `${snapScope}\n  if (selector === "" || selector === "--") throw new Usage("empty selector");`,
    ],
    ["cmdSnapshot throws Error", snapCount, snapCount.replace("new Usage(", "new Error(")],
    ["cmdSnapshot else branch", snapCount, `${snapCount} else { void 0; }`],
    ["cmdSnapshot let selectors reassigned", snapSelectors, '  let selectors = (options["selector"] as string[] | undefined) ?? [];\n  selectors = selectors.slice(0, 1);'],
    ["cmdSnapshot mutates args.length", snapSelectors, `${snapSelectors}\n  args.length = 0;`],
    ["cmdSnapshot mutates selectors.pop", snapSelectors, `${snapSelectors}\n  selectors.pop();`],
    ["cmdSnapshot mutates options[selector]", snapSelectors, `  options["selector"] = [];\n${snapSelectors}`],
    ["cmdSnapshot optional-chain pop", snapSelectors, `  (options["selector"] as string[] | undefined)?.pop();\n${snapSelectors}`],
    ["cmdSnapshot alias splice", snapSelectors, `${snapSelectors}\n  const copy = args;\n  copy.splice(0);`],
    ["top-level FLAGS mutated", 'const ALIASES = { "-i": "--interactive", "-s": "--selector" };', 'const ALIASES = { "-i": "--interactive", "-s": "--selector" };\n(FLAGS as Record<string, string>)["--selector"] = "value";'],
    ["snapshotFind value flag", findParse, '  const [options, args] = parse(argv, { "--all": "bool", "--selector": "value" }, { "-s": "--selector" });'],
    ["snapshotFind removed duplicate -s guard", `${findCount}\n`, ""],
    ["snapshotFind removed empty -s guard", `${findEmpty}\n`, ""],
    ["snapshotFind guard after page", `${findCount}\n${findEmpty}\n  need(args, 1, "usage");\n${findPage}`, `${findPage}\n${findCount}\n${findEmpty}\n  need(args, 1, "usage");`],
    ["snapshot extra registered command", 'register("snapshot", cmdSnapshot);', 'register("snapshot", cmdSnapshot);\nregister("other", cmdOther);'],
  ];

  for (const [label, target, replacement] of snapMutations) {
    assert.ok(SNAPSHOT_FIXTURE.includes(target), `missing snapshot target for ${label}`);
    const mutated = SNAPSHOT_FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, SNAPSHOT_FIXTURE, label);
    assert.ok(checkSnapshotSource(mutated).length > 0, `expected failure for ${label}`);
  }

  const stylesParse = '  const [options, args] = parse(argv, { "--all": "bool", "--property": "value", "--selector": "multi" }, { "-s": "--selector" });';
  const stylesSelectors = '  const selectors = (options["selector"] as string[] | undefined) ?? [];';
  const stylesCount = '  if (selectors.length + args.length !== 1) throw new Usage("usage");';
  const stylesEmptyFlag = '  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");';
  const stylesEmptyArg = '  if (args.length === 1 && args[0] === "") throw new Usage("empty positional");';
  const stylesGiven = "  const given = (selectors[0] ?? args[0]) as string;";
  const stylesResolve = "  const [page, element] = await resolve(ctx, given);";
  const issuesParse = '  const [options, args] = parse(argv, { "--kind": "value", "--clear": "bool" });';
  const issuesCheck = '  if (args.length > 0) throw new Usage("usage");';

  const stylesEquiv = DEVTOOLS_FIXTURE.replace(
    stylesCount,
    '  if ((selectors.length === 0 && args.length === 0) || selectors.length + args.length > 1) throw new Usage("usage");',
  );
  assert.notEqual(stylesEquiv, DEVTOOLS_FIXTURE);
  assert.deepEqual(checkDevtoolsSource(stylesEquiv), []);

  const devtoolsMutations = [
    [
      "origin/main cmdStyles",
      `${stylesParse}\n${stylesSelectors}\n${stylesCount}\n${stylesEmptyFlag}\n${stylesEmptyArg}\n${stylesGiven}`,
      '  const [options, args] = parse(argv, { "--all": "bool", "--property": "value", "--selector": "value" }, { "-s": "--selector" });\n  const given = (options["selector"] as string | undefined) ?? args[0];\n  if (given === undefined) need(args, 1, "usage");',
    ],
    ["cmdStyles missing lower bound", stylesCount, stylesCount.replace("!== 1", "> 1")],
    ["cmdStyles missing upper bound", stylesCount, stylesCount.replace("!== 1", "< 1")],
    ["cmdStyles removed empty -s guard", `${stylesEmptyFlag}\n`, ""],
    ["cmdStyles removed empty positional guard", `${stylesEmptyArg}\n`, ""],
    [
      "cmdStyles over-broad -- guard",
      `${stylesEmptyFlag}\n${stylesEmptyArg}\n${stylesGiven}`,
      `${stylesGiven}\n  if (given === "" || given === "--") throw new Usage("empty selector");`,
    ],
    [
      "cmdStyles guard after resolve",
      `${stylesCount}\n${stylesEmptyFlag}\n${stylesEmptyArg}\n${stylesGiven}\n${stylesResolve}`,
      `${stylesGiven}\n${stylesResolve}\n${stylesCount}\n${stylesEmptyFlag}\n${stylesEmptyArg}`,
    ],
    ["cmdStyles mutates args.length", stylesSelectors, `${stylesSelectors}\n  args.length = 0;`],
    ["cmdStyles mutates selectors.pop", stylesSelectors, `${stylesSelectors}\n  selectors.pop();`],
    ["cmdStyles mutates options[selector]", stylesSelectors, `  options["selector"] = [];\n${stylesSelectors}`],
    ["cmdStyles alias splice", stylesSelectors, `${stylesSelectors}\n  const copy = args;\n  copy.splice(0);`],
    ["cmdIssues adds --selector", issuesParse, '  const [options, args] = parse(argv, { "--kind": "value", "--clear": "bool", "--selector": "value" });'],
    ["cmdIssues removes extra arg check", `${issuesCheck}\n`, ""],
    ["devtools extra registered command", 'register("issues", cmdIssues);', 'register("issues", cmdIssues);\nregister("extra", cmdExtra);'],
  ];

  for (const [label, target, replacement] of devtoolsMutations) {
    assert.ok(DEVTOOLS_FIXTURE.includes(target), `missing devtools target for ${label}`);
    const mutated = DEVTOOLS_FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, DEVTOOLS_FIXTURE, label);
    assert.ok(checkDevtoolsSource(mutated).length > 0, `expected failure for ${label}`);
  }
});
