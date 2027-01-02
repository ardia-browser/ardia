import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const EXTRACT_FILE = "plugins/cli/ts/src/browse/commands/extract.ts";
const EXPECTED_HANDLERS = ["cmdForm", "cmdQuery"];
const WORK_CALLS = new Set(["call", "frameOrMain", "page", "refreshFrames", "scanForm", "send"]);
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

function stringObjectMap(node) {
  const obj = unwrap(node);
  if (!obj || !ts.isObjectLiteralExpression(obj)) return null;
  const map = Object.create(null);
  for (const prop of obj.properties) {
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

function firstWorkPos(sf, body) {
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
      if (name !== null && WORK_CALLS.has(name)) {
        first = Math.min(first, node.getStart(sf));
        return;
      }
    }
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(body, visit);
  return first;
}

function findParseCall(sf, fn, argvName, workAt) {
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
      const flags = stringObjectMap(call.arguments[1]);
      if (flags === null) return null;
      const aliases = call.arguments.length >= 3 ? stringObjectMap(call.arguments[2]) : Object.create(null);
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

function targetRootIdent(node) {
  let cur = unwrap(node);
  while (cur && (ts.isElementAccessExpression(cur) || ts.isPropertyAccessExpression(cur))) cur = unwrap(cur.expression);
  return cur && ts.isIdentifier(cur) ? cur.text : null;
}

function collectMutatedNames(sf, body, limitPos) {
  const mutated = new Set();
  const markTarget = (node) => {
    const name = targetRootIdent(node);
    if (name !== null) mutated.add(name);
  };
  const visit = (node) => {
    if (node.getStart(sf) >= limitPos) return;
    if (ts.isFunctionLike(node) && node !== body.parent) return;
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
  ts.forEachChild(body, visit);
  return mutated;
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
    if (!ts.isVariableStatement(stmt)) continue;
    if ((stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (decl === skipDecl || !decl.initializer || !ts.isIdentifier(decl.name)) continue;
      const name = decl.name.text;
      if (reserved.has(name) || mutated.has(name)) continue;
      bindings.set(name, decl.initializer);
    }
  }
  return bindings;
}

function isSelectorOptionAccess(node, optionsName) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isElementAccessExpression(expr) && isIdent(expr.expression, optionsName) && strVal(expr.argumentExpression) === "selector") return true;
  if (ts.isPropertyAccessExpression(expr) && isIdent(expr.expression, optionsName) && expr.name.text === "selector") return true;
  return false;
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
  if (ts.isTypeOfExpression(expr)) {
    const operand = evalExpr(expr.expression, ctx, state, seen);
    return operand === UNKNOWN ? UNKNOWN : typeof operand;
  }
  if (ts.isConditionalExpression(expr)) {
    const cond = evalBool(expr.condition, ctx, state, seen);
    if (cond === UNKNOWN) return UNKNOWN;
    return evalExpr(cond ? expr.whenTrue : expr.whenFalse, ctx, state, seen);
  }
  if (ts.isCallExpression(expr)) {
    if (isIdent(expr.expression, "Boolean") && expr.arguments.length === 1) {
      const value = evalExpr(expr.arguments[0], ctx, state, seen);
      return value === UNKNOWN ? UNKNOWN : Boolean(value);
    }
    const callee = unwrap(expr.expression);
    if (callee && ts.isPropertyAccessExpression(callee) && isIdent(callee.expression, "Array") && callee.name.text === "isArray" && expr.arguments.length === 1) {
      const value = evalExpr(expr.arguments[0], ctx, state, seen);
      return value === UNKNOWN ? UNKNOWN : Array.isArray(value);
    }
    return UNKNOWN;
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

function checkForm(sf, problems) {
  const fn = findFn(sf, "cmdForm");
  if (!fn?.body) {
    problems.push("missing cmdForm handler");
    return;
  }
  const param = fn.parameters[1];
  const argvName = param && ts.isIdentifier(param.name) && !param.name.text.startsWith("_") ? param.name.text : null;
  if (!argvName) {
    problems.push("cmdForm must accept its argv parameter");
    return;
  }
  const workAt = firstWorkPos(sf, fn.body);
  const parsed = findParseCall(sf, fn, argvName, workAt);
  if (!parsed) {
    problems.push("cmdForm must parse argv into options and args before work");
    return;
  }
  if (parsed.flags["--selector"] !== "multi" || parsed.aliases["-s"] !== "--selector") {
    problems.push('cmdForm must parse "--selector" as "multi" with "-s" aliased to "--selector"');
    return;
  }
  const mustReject = [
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
  const mustAllow = [
    ["no selector", { selList: undefined, argList: [] }],
    ["single positional", { selList: undefined, argList: ["#a"] }],
    ["single -s", { selList: ["#a"], argList: [] }],
    ["positional --", { selList: undefined, argList: ["--"] }],
  ];
  for (const [label, state] of mustReject) {
    if (!isRejected(sf, fn, parsed, workAt, state, false)) {
      problems.push(`cmdForm must reject ${label} with Usage before work`);
    }
  }
  for (const [label, state] of mustAllow) {
    if (isRejected(sf, fn, parsed, workAt, state, false)) {
      problems.push(`cmdForm must allow ${label}`);
    }
  }
}

function checkQuery(sf, problems) {
  const fn = findFn(sf, "cmdQuery");
  if (!fn?.body) {
    problems.push("missing cmdQuery handler");
    return;
  }
  const param = fn.parameters[1];
  const argvName = param && ts.isIdentifier(param.name) && !param.name.text.startsWith("_") ? param.name.text : null;
  if (!argvName) {
    problems.push("cmdQuery must accept its argv parameter");
    return;
  }
  const workAt = firstWorkPos(sf, fn.body);
  const parsed = findParseCall(sf, fn, argvName, workAt);
  if (!parsed) {
    problems.push("cmdQuery must parse argv into options and args before work");
    return;
  }
  if (Object.hasOwn(parsed.flags, "--selector") || Object.hasOwn(parsed.aliases, "-s")) {
    problems.push("cmdQuery must not define --selector or -s");
    return;
  }
  for (const [label, state] of [
    ["missing selector", { selList: undefined, argList: [] }],
    ["two positionals", { selList: undefined, argList: [".a", ".b"] }],
  ]) {
    if (!isRejected(sf, fn, parsed, workAt, state, true)) {
      problems.push(`cmdQuery must reject ${label} with Usage before work`);
    }
  }
  if (isRejected(sf, fn, parsed, workAt, { selList: undefined, argList: [".a"] }, true)) {
    problems.push("cmdQuery must allow a single positional selector");
  }
}

function checkExtractSelectors(source) {
  const sf = ts.createSourceFile(`/${EXTRACT_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const registered = findRegistered(sf);
  if (!sameSet(registered, EXPECTED_HANDLERS)) {
    problems.push(`extract.ts registered handlers must be ${EXPECTED_HANDLERS.join(", ")}, got ${registered.join(", ")}`);
  }
  checkForm(sf, problems);
  checkQuery(sf, problems);
  return problems;
}

const FIXTURE = `
export async function cmdForm(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--selector": "multi", "--all": "bool" }, { "-s": "--selector" });
  const selectors = (options["selector"] as string[] | undefined) ?? [];
  if (selectors.length + args.length > 1) throw new Usage("usage");
  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");
  if (args.length === 1 && args[0] === "") throw new Usage("empty positional");
  const scope = selectors[0] ?? args[0] ?? null;
  const page = await ctx.state.page();
  return scanForm(page, scope);
}

export async function cmdQuery(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--fields": "multi", "--all": "bool" });
  if (args.length !== 1) throw new Usage("usage");
  const selector = args[0] as string;
  const page = await ctx.state.page();
  return page.call(selector, options);
}

register("form", cmdForm);
register("query", cmdQuery);
`;

test("browse extract.ts handlers refuse conflicting, duplicate, and empty selectors before work (#20813)", () => {
  assert.deepEqual(checkExtractSelectors(read(EXTRACT_FILE)), []);
});

test("extract.ts selector invariant accepts equivalent forms and rejects weakened mutations", () => {
  assert.deepEqual(checkExtractSelectors(FIXTURE), []);
  const formParse = '  const [options, args] = parse(argv, { "--selector": "multi", "--all": "bool" }, { "-s": "--selector" });';
  const formSelectors = '  const selectors = (options["selector"] as string[] | undefined) ?? [];';
  const formCount = '  if (selectors.length + args.length > 1) throw new Usage("usage");';
  const formEmptyFlag = '  if (selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");';
  const formEmptyArg = '  if (args.length === 1 && args[0] === "") throw new Usage("empty positional");';
  const formScope = "  const scope = selectors[0] ?? args[0] ?? null;";
  const formPage = "  const page = await ctx.state.page();";
  const queryParse = '  const [options, args] = parse(argv, { "--fields": "multi", "--all": "bool" });';
  const queryCount = '  if (args.length !== 1) throw new Usage("usage");';
  const queryPage = "  const selector = args[0] as string;\n  const page = await ctx.state.page();";

  const equivalentOne = FIXTURE
    .replace(formCount, '  if (selectors.length > 1 || args.length > 1 || (selectors.length > 0 && args.length > 0)) throw new Usage("usage");')
    .replace(queryCount, '  need(args, 1, "usage");\n  if (args.length > 1) throw new Usage("usage");');
  assert.notEqual(equivalentOne, FIXTURE);
  assert.deepEqual(checkExtractSelectors(equivalentOne), []);

  const equivalentTwo = FIXTURE.replace(formCount, '  if (args.length + selectors.length >= 2) throw new Usage("usage");');
  assert.notEqual(equivalentTwo, FIXTURE);
  assert.deepEqual(checkExtractSelectors(equivalentTwo), []);

  const mutations = [
    [
      "origin/main cmdForm",
      `${formParse}\n${formSelectors}\n${formCount}\n${formEmptyFlag}\n${formEmptyArg}\n${formScope}`,
      '  const [options, args] = parse(argv, { "--selector": "value", "--all": "bool" }, { "-s": "--selector" });\n  if (args.length > 1) throw new Usage("usage");\n  const scope = (options["selector"] as string | undefined) ?? args[0] ?? null;',
    ],
    [
      "PR 20831 cmdForm",
      `${formParse}\n${formSelectors}\n${formCount}\n${formEmptyFlag}\n${formEmptyArg}\n${formScope}`,
      '  const [options, args] = parse(argv, { "--selector": "value", "--all": "bool" }, { "-s": "--selector" });\n  if (args.length > (options["selector"] === undefined ? 1 : 0)) throw new Usage("usage");\n  const scope = (options["selector"] as string | undefined) ?? args[0] ?? null;',
    ],
    [
      "bare truthiness bug",
      `${formCount}\n${formEmptyFlag}`,
      '  if (args.length > (selectors[0] ? 0 : 1) || selectors.length > 1) throw new Usage("usage");\n  if (args.length === 0 && selectors.length === 1 && (selectors[0] === "" || selectors[0] === "--")) throw new Usage("empty selector");',
    ],
    [
      "logical-OR scope bug",
      `${formEmptyFlag}\n${formEmptyArg}\n${formScope}`,
      '  const scope = selectors[0] || args[0] || null;\n  if (scope === "") throw new Usage("empty selector");',
    ],
    [
      "gated refusal",
      formCount,
      '  if (options["all"] && selectors.length + args.length > 1) throw new Usage("usage");',
    ],
    [
      "cmdForm guard after page",
      `${formCount}\n${formEmptyFlag}\n${formEmptyArg}\n${formScope}\n${formPage}`,
      `${formScope}\n${formPage}\n${formCount}\n${formEmptyFlag}\n${formEmptyArg}`,
    ],
    [
      "widened upper bound",
      formCount,
      formCount.replace("> 1", "> 2"),
    ],
    [
      "removed empty -s guard",
      `${formEmptyFlag}\n`,
      "",
    ],
    [
      "removed empty positional guard",
      `${formEmptyArg}\n`,
      "",
    ],
    [
      "over-broad -- guard rejecting positional --",
      `${formEmptyFlag}\n${formEmptyArg}\n${formScope}`,
      `${formScope}\n  if (scope === "" || scope === "--") throw new Usage("empty selector");`,
    ],
    [
      "guard throws Error instead of Usage",
      formCount,
      formCount.replace("new Usage(", "new Error("),
    ],
    [
      "guard has else branch",
      formCount,
      `${formCount} else { void 0; }`,
    ],
    [
      "let selectors reassigned before guard",
      formSelectors,
      '  let selectors = (options["selector"] as string[] | undefined) ?? [];\n  selectors = selectors.slice(0, 1);',
    ],
    [
      "cmdForm mutates args.length before guards",
      formSelectors,
      `${formSelectors}\n  args.length = 0;`,
    ],
    [
      "cmdForm mutates args[0] before guards",
      formSelectors,
      `${formSelectors}\n  args[0] = "#x";`,
    ],
    [
      "cmdForm mutates selectors.pop() before guards",
      formSelectors,
      `${formSelectors}\n  selectors.pop();`,
    ],
    [
      "cmdForm mutates options[selector] before guards",
      formSelectors,
      `  options["selector"] = [];\n${formSelectors}`,
    ],
    [
      "cmdForm mutates optional options[selector]?.pop() before guards",
      formSelectors,
      `  (options["selector"] as string[] | undefined)?.pop();\n${formSelectors}`,
    ],
    [
      "cmdForm mutates args via alias before guards",
      formSelectors,
      `${formSelectors}\n  const copy = args;\n  copy.splice(0);`,
    ],
    [
      "cmdQuery adds --selector",
      queryParse,
      '  const [options, args] = parse(argv, { "--selector": "value", "--fields": "multi", "--all": "bool" });',
    ],
    [
      "cmdQuery reverted to need only",
      queryCount,
      '  need(args, 1, "usage");',
    ],
    [
      "cmdQuery missing lower bound",
      queryCount,
      queryCount.replace("args.length !== 1", "args.length > 1"),
    ],
    [
      "cmdQuery guard after page",
      `${queryCount}\n${queryPage}`,
      `${queryPage}\n${queryCount}`,
    ],
    [
      "cmdQuery mutates args.length before guard",
      queryCount,
      `  args.length = 0;\n${queryCount}`,
    ],
    [
      "extra registered command",
      'register("query", cmdQuery);',
      'register("query", cmdQuery);\nregister("table", cmdTable);',
    ],
  ];

  for (const [label, target, replacement] of mutations) {
    assert.ok(FIXTURE.includes(target), `missing target for ${label}: ${target}`);
    const mutated = FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, FIXTURE, label);
    assert.ok(checkExtractSelectors(mutated).length > 0, `expected failure for ${label}`);
  }
});
