import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const STORAGE_FILE = "plugins/cli/ts/src/browse/commands/storage.ts";
const EXPECTED_HANDLERS = ["cmdCookies", "cmdState", "cmdStorage"];
const WORK_CALLS = new Set(["call", "page", "readTextFile", "refuseOnBorrowed", "send", "writePrivateJson"]);
const ALLOWED_CURL_OPTIONS = new Set(["curl", "domain"]);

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

function isProp(node, objName, propName) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isPropertyAccessExpression(expr) && isIdent(expr.expression, objName) && expr.name.text === propName);
}

function isElemAccess(node, objName, key) {
  const expr = unwrap(node);
  if (!expr || !ts.isElementAccessExpression(expr) || !isIdent(expr.expression, objName)) return false;
  return typeof key === "number" ? numVal(expr.argumentExpression) === key : strVal(expr.argumentExpression) === key;
}

function isObjectKeysOf(node, optionsName) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr) || expr.arguments.length !== 1) return false;
  return isProp(expr.expression, "Object", "keys") && isIdent(expr.arguments[0], optionsName);
}

function isObjectKeysLength(node, optionsName) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isPropertyAccessExpression(expr) && expr.name.text === "length" && isObjectKeysOf(expr.expression, optionsName));
}

function evalStrEq(node, matcher, actual) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return null;
  const op = expr.operatorToken.kind;
  const isEq = op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken;
  const isNeq = op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken;
  if (!isEq && !isNeq) return null;
  let expected = null;
  if (matcher(expr.left)) expected = strVal(expr.right);
  else if (matcher(expr.right)) expected = strVal(expr.left);
  if (expected === null) return null;
  return isEq ? actual === expected : actual !== expected;
}

function flipOp(op) {
  if (op === ts.SyntaxKind.GreaterThanToken) return ts.SyntaxKind.LessThanToken;
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return ts.SyntaxKind.LessThanEqualsToken;
  if (op === ts.SyntaxKind.LessThanToken) return ts.SyntaxKind.GreaterThanToken;
  if (op === ts.SyntaxKind.LessThanEqualsToken) return ts.SyntaxKind.GreaterThanEqualsToken;
  return op;
}

function cmp(node, matcher) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return null;
  const op = expr.operatorToken.kind;
  if (matcher(expr.left)) {
    const right = numVal(expr.right);
    if (right !== null) return { op, value: right };
  }
  if (matcher(expr.right)) {
    const left = numVal(expr.left);
    if (left !== null) return { op: flipOp(op), value: left };
  }
  return null;
}

function evalCmp(node, matcher, actual) {
  const found = cmp(node, matcher);
  if (found) {
    if (found.op === ts.SyntaxKind.GreaterThanToken) return actual > found.value;
    if (found.op === ts.SyntaxKind.GreaterThanEqualsToken) return actual >= found.value;
    if (found.op === ts.SyntaxKind.LessThanToken) return actual < found.value;
    if (found.op === ts.SyntaxKind.LessThanEqualsToken) return actual <= found.value;
    if (found.op === ts.SyntaxKind.EqualsEqualsEqualsToken || found.op === ts.SyntaxKind.EqualsEqualsToken) return actual === found.value;
    if (found.op === ts.SyntaxKind.ExclamationEqualsEqualsToken || found.op === ts.SyntaxKind.ExclamationEqualsToken) return actual !== found.value;
    return null;
  }
  return matcher(node) ? actual > 0 : null;
}

function evalCurlCheck(node, optionsName, hasCurl) {
  const inner = unwrap(node);
  if (!inner) return null;
  if (isElemAccess(inner, optionsName, "curl")) return hasCurl;
  if (ts.isBinaryExpression(inner)) {
    const op = inner.operatorToken.kind;
    const isNeq = op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken;
    const isEq = op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken;
    if (isNeq || isEq) {
      const comparesUndefined =
        (isElemAccess(inner.left, optionsName, "curl") && isIdent(inner.right, "undefined")) ||
        (isElemAccess(inner.right, optionsName, "curl") && isIdent(inner.left, "undefined"));
      if (comparesUndefined) return isNeq ? hasCurl : !hasCurl;
    }
  }
  return null;
}

function evalGuard(node, evalAtom) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isBinaryExpression(expr)) {
    const op = expr.operatorToken.kind;
    if (op === ts.SyntaxKind.AmpersandAmpersandToken) {
      const left = evalGuard(expr.left, evalAtom);
      if (left === false) return false;
      const right = evalGuard(expr.right, evalAtom);
      if (right === false) return false;
      return left === true && right === true ? true : null;
    }
    if (op === ts.SyntaxKind.BarBarToken) {
      const left = evalGuard(expr.left, evalAtom);
      if (left === true) return true;
      const right = evalGuard(expr.right, evalAtom);
      if (right === true) return true;
      return left === false && right === false ? false : null;
    }
  }
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    const inner = evalGuard(expr.operand, evalAtom);
    return inner === null ? null : !inner;
  }
  if (ts.isCallExpression(expr) && isIdent(expr.expression, "Boolean") && expr.arguments.length === 1) {
    return evalGuard(expr.arguments[0], evalAtom);
  }
  return evalAtom(expr);
}

function rejectsScenario(throws, evalAtom) {
  return throws.some(
    ({ conds, negated }) =>
      conds.every((cond) => evalGuard(cond, evalAtom) === true) &&
      negated.every((cond) => evalGuard(cond, evalAtom) === false),
  );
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

function findTopLevelStringSets(sf) {
  const sets = new Map();
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (init && ts.isNewExpression(init) && isIdent(init.expression, "Set") && init.arguments?.length === 1) {
        const arg = unwrap(init.arguments[0]);
        if (arg && ts.isArrayLiteralExpression(arg)) {
          const items = arg.elements.map(strVal);
          if (items.every((item) => item !== null)) sets.set(decl.name.text, new Set(items));
        }
      }
    }
  }
  return sets;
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

function findParseBinding(fn, workAt) {
  const param = fn.parameters[1];
  if (!param || !ts.isIdentifier(param.name) || param.name.text.startsWith("_")) return null;
  const argvName = param.name.text;
  for (const stmt of fn.body.statements) {
    if (stmt.getEnd() > workAt || !ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!decl.initializer || !ts.isArrayBindingPattern(decl.name)) continue;
      const call = unwrap(decl.initializer);
      if (!call || !ts.isCallExpression(call) || !isIdent(call.expression, "parse") || !isIdent(call.arguments[0], argvName)) continue;
      const optElem = decl.name.elements[0];
      const argElem = decl.name.elements[1];
      const optionsName = optElem && ts.isBindingElement(optElem) && ts.isIdentifier(optElem.name) && !optElem.name.text.startsWith("_") ? optElem.name.text : null;
      const argsName = argElem && ts.isBindingElement(argElem) && ts.isIdentifier(argElem.name) && !argElem.name.text.startsWith("_") ? argElem.name.text : null;
      return { optionsName, argsName, end: stmt.getEnd() };
    }
  }
  return null;
}

function findOptionKeyAliases(fn, optionsName, workAt) {
  const aliases = new Set();
  if (!optionsName) return aliases;
  for (const stmt of fn.body.statements) {
    if (stmt.getEnd() > workAt || !ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (ts.isIdentifier(decl.name) && decl.initializer && isObjectKeysOf(decl.initializer, optionsName)) {
        aliases.add(decl.name.text);
      }
    }
  }
  return aliases;
}

function isDisallowedCurlOptions(node, optionsName, keyAliases, stringSets) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "some") return false;
  const receiver = callee.expression;
  const fromOptions = isObjectKeysOf(receiver, optionsName) || [...keyAliases].some((alias) => isIdent(receiver, alias));
  if (!fromOptions) return false;
  const cb = unwrap(call.arguments[0]);
  if (!cb || (!ts.isArrowFunction(cb) && !ts.isFunctionExpression(cb)) || cb.parameters.length < 1) return false;
  if (!ts.isIdentifier(cb.parameters[0].name)) return false;
  const param = cb.parameters[0].name.text;
  const body = unwrap(cb.body);
  if (!body || !ts.isPrefixUnaryExpression(body) || body.operator !== ts.SyntaxKind.ExclamationToken) return false;
  const check = unwrap(body.operand);
  if (!check || !ts.isCallExpression(check) || check.arguments.length !== 1 || !isIdent(check.arguments[0], param)) return false;
  if (!ts.isPropertyAccessExpression(check.expression) || check.expression.name.text !== "has") return false;
  const setNode = unwrap(check.expression.expression);
  if (setNode && ts.isIdentifier(setNode)) {
    const known = stringSets.get(setNode.text);
    return Boolean(known && known.size > 0 && [...known].every((key) => ALLOWED_CURL_OPTIONS.has(key)));
  }
  if (setNode && ts.isNewExpression(setNode) && isIdent(setNode.expression, "Set") && setNode.arguments?.length === 1) {
    const arg = unwrap(setNode.arguments[0]);
    if (arg && ts.isArrayLiteralExpression(arg)) {
      const items = arg.elements.map(strVal);
      return items.length > 0 && items.every((item) => item !== null && ALLOWED_CURL_OPTIONS.has(item));
    }
  }
  return false;
}

function collectPreWorkThrows(sf, body, workAt) {
  const found = [];
  const visit = (node, active, activeNegated) => {
    if (node.getStart(sf) >= workAt) return;
    if (ts.isIfStatement(node)) {
      const cond = unwrap(node.expression);
      const nextActive = [...active, cond];
      if (throwsUsage(node.thenStatement)) found.push({ conds: nextActive, negated: activeNegated });
      else visit(node.thenStatement, nextActive, activeNegated);
      if (node.elseStatement) {
        const nextNegated = [...activeNegated, cond];
        if (throwsUsage(node.elseStatement)) found.push({ conds: active, negated: nextNegated });
        else visit(node.elseStatement, active, nextNegated);
      }
      return;
    }
    ts.forEachChild(node, (child) => visit(child, active, activeNegated));
  };
  visit(body, [], []);
  return found;
}

function checkCmdStorage(sf, problems) {
  const fn = findFn(sf, "cmdStorage");
  if (!fn || !fn.body) {
    problems.push("missing cmdStorage");
    return;
  }
  const workAt = firstWorkPos(sf, fn.body);
  if (!Number.isFinite(workAt)) {
    problems.push("cmdStorage has no page/work call");
    return;
  }
  if (!findParseBinding(fn, workAt)?.argsName) {
    problems.push("cmdStorage must parse argv before work");
    return;
  }
  const throws = collectPreWorkThrows(sf, fn.body, workAt);
  const evalStorage = ({ op, restLen }) => (expr) => {
    const opResult = evalStrEq(expr, (node) => isIdent(node, "op"), op);
    if (opResult !== null) return opResult;
    return evalCmp(expr, (node) => isProp(node, "rest", "length"), restLen);
  };
  const mustReject = [
    [{ op: "clear", restLen: 1 }, "cmdStorage must reject remaining args on clear before work"],
    [{ op: "clear", restLen: 2 }, "cmdStorage must reject remaining args on clear before work"],
    [{ op: "remove", restLen: 2 }, "cmdStorage must reject extra args on remove before work"],
    [{ op: "remove", restLen: 3 }, "cmdStorage must reject extra args on remove before work"],
    [{ op: "get", restLen: 2 }, "cmdStorage must reject extra args on get before work"],
    [{ op: "get", restLen: 3 }, "cmdStorage must reject extra args on get before work"],
  ];
  for (const [scenario, message] of mustReject) {
    if (!rejectsScenario(throws, evalStorage(scenario))) problems.push(message);
  }
  const mustAllow = [
    { op: "clear", restLen: 0 },
    { op: "remove", restLen: 1 },
    { op: "get", restLen: 0 },
    { op: "get", restLen: 1 },
    { op: "set", restLen: 2 },
    { op: "set", restLen: 3 },
  ];
  for (const scenario of mustAllow) {
    if (rejectsScenario(throws, evalStorage(scenario))) {
      problems.push(`cmdStorage must allow ${scenario.op} with ${scenario.restLen} arg(s)`);
    }
  }
}

function checkCmdCookies(sf, stringSets, problems) {
  const fn = findFn(sf, "cmdCookies");
  if (!fn || !fn.body) {
    problems.push("missing cmdCookies");
    return;
  }
  const workAt = firstWorkPos(sf, fn.body);
  if (!Number.isFinite(workAt)) {
    problems.push("cmdCookies has no page/work call");
    return;
  }
  const visitNeed = (node) => {
    if (ts.isCallExpression(node) && isIdent(node.expression, "need") && node.getStart(sf) >= workAt) {
      problems.push("cmdCookies must not call need() at or after work");
    }
    ts.forEachChild(node, visitNeed);
  };
  visitNeed(fn.body);

  const binding = findParseBinding(fn, workAt);
  if (!binding?.optionsName || !binding?.argsName) {
    problems.push("cmdCookies must bind options and args from parse(argv, ...) before work");
    return;
  }
  const { optionsName, argsName } = binding;
  const keyAliases = findOptionKeyAliases(fn, optionsName, workAt);
  const throws = collectPreWorkThrows(sf, fn.body, workAt);
  const lenMatcher = (node) => isProp(node, argsName, "length");
  const optCountMatcher = (node) =>
    isObjectKeysLength(node, optionsName) || [...keyAliases].some((alias) => isProp(node, alias, "length"));
  const evalCookies = ({ action, argsLen, optCount, hasCurl, hasDisallowedCurlOpt }) => (expr) => {
    const actionResult = evalStrEq(expr, (node) => isIdent(node, "action"), action);
    if (actionResult !== null) return actionResult;
    const argsResult = evalCmp(expr, lenMatcher, argsLen);
    if (argsResult !== null) return argsResult;
    const optResult = evalCmp(expr, optCountMatcher, optCount);
    if (optResult !== null) return optResult;
    const curlResult = evalCurlCheck(expr, optionsName, hasCurl);
    if (curlResult !== null) return curlResult;
    if (isDisallowedCurlOptions(expr, optionsName, keyAliases, stringSets)) return hasDisallowedCurlOpt;
    return null;
  };
  const mustReject = [
    [{ action: "clear", argsLen: 2, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on clear before work"],
    [{ action: "clear", argsLen: 3, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on clear before work"],
    [{ action: "clear", argsLen: 1, optCount: 1, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject options on clear before work"],
    [{ action: "clear", argsLen: 1, optCount: 2, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject options on clear before work"],
    [{ action: "get", argsLen: 2, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on get before work"],
    [{ action: "get", argsLen: 3, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on get before work"],
    [{ action: "get", argsLen: 1, optCount: 1, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject options on get before work"],
    [{ action: "get", argsLen: 1, optCount: 2, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject options on get before work"],
    [{ action: "get", argsLen: 0, optCount: 1, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject options on bare cookies before work"],
    [{ action: "get", argsLen: 0, optCount: 2, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject options on bare cookies before work"],
    [{ action: "set", argsLen: 2, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject missing args on set before work"],
    [{ action: "set", argsLen: 4, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on set before work"],
    [{ action: "set", argsLen: 5, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on set before work"],
    [{ action: "set", argsLen: 2, optCount: 1, hasCurl: true, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on set --curl before work"],
    [{ action: "set", argsLen: 3, optCount: 1, hasCurl: true, hasDisallowedCurlOpt: false }, "cmdCookies must reject extra args on set --curl before work"],
    [{ action: "set", argsLen: 1, optCount: 2, hasCurl: true, hasDisallowedCurlOpt: true }, "cmdCookies must reject disallowed options on set --curl before work"],
    [{ action: "set", argsLen: 1, optCount: 3, hasCurl: true, hasDisallowedCurlOpt: true }, "cmdCookies must reject disallowed options on set --curl before work"],
  ];
  for (const [scenario, message] of mustReject) {
    if (!rejectsScenario(throws, evalCookies(scenario))) problems.push(message);
  }
  const mustAllow = [
    { action: "clear", argsLen: 1, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false },
    { action: "get", argsLen: 0, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false },
    { action: "get", argsLen: 1, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false },
    { action: "set", argsLen: 3, optCount: 0, hasCurl: false, hasDisallowedCurlOpt: false },
    { action: "set", argsLen: 3, optCount: 2, hasCurl: false, hasDisallowedCurlOpt: false },
    { action: "set", argsLen: 1, optCount: 1, hasCurl: true, hasDisallowedCurlOpt: false },
    { action: "set", argsLen: 1, optCount: 2, hasCurl: true, hasDisallowedCurlOpt: false },
  ];
  for (const scenario of mustAllow) {
    if (rejectsScenario(throws, evalCookies(scenario))) {
      problems.push(`cmdCookies must allow ${scenario.action} with argsLen=${scenario.argsLen} optCount=${scenario.optCount}`);
    }
  }
}

function checkCmdState(sf, problems) {
  const fn = findFn(sf, "cmdState");
  if (!fn || !fn.body) {
    problems.push("missing cmdState");
    return;
  }
  const workAt = firstWorkPos(sf, fn.body);
  if (!Number.isFinite(workAt)) {
    problems.push("cmdState has no page/work call");
    return;
  }
  const binding = findParseBinding(fn, workAt);
  if (!binding?.argsName) {
    problems.push("cmdState must parse argv before work");
    return;
  }
  const { argsName } = binding;
  const lenMatcher = (node) => isProp(node, argsName, "length");
  const actionMatcher = (node) => isElemAccess(node, argsName, 0);
  const throws = collectPreWorkThrows(sf, fn.body, workAt);
  const evalState = ({ argsLen, action }) => (expr) => {
    const argsResult = evalCmp(expr, lenMatcher, argsLen);
    if (argsResult !== null) return argsResult;
    return evalStrEq(expr, actionMatcher, action);
  };
  const mustReject = [
    [{ argsLen: 1, action: "save" }, "cmdState must reject too few args before work"],
    [{ argsLen: 3, action: "save" }, "cmdState must reject extra args on save before work"],
    [{ argsLen: 4, action: "save" }, "cmdState must reject extra args on save before work"],
    [{ argsLen: 3, action: "load" }, "cmdState must reject extra args on load before work"],
    [{ argsLen: 4, action: "load" }, "cmdState must reject extra args on load before work"],
    [{ argsLen: 2, action: "clear" }, "cmdState must reject unknown actions before work"],
    [{ argsLen: 3, action: "clear" }, "cmdState must reject unknown actions before work"],
  ];
  for (const [scenario, message] of mustReject) {
    if (!rejectsScenario(throws, evalState(scenario))) problems.push(message);
  }
  const mustAllow = [
    { argsLen: 2, action: "save" },
    { argsLen: 2, action: "load" },
  ];
  for (const scenario of mustAllow) {
    if (rejectsScenario(throws, evalState(scenario))) {
      problems.push(`cmdState must allow ${scenario.action} with ${scenario.argsLen} args`);
    }
  }
}

function checkStorageCookiesGuards(source) {
  const sf = ts.createSourceFile(`/${STORAGE_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const registered = findRegistered(sf);
  if (!sameSet(registered, EXPECTED_HANDLERS)) {
    problems.push(`storage.ts registered handlers must be ${EXPECTED_HANDLERS.join(", ")}, got ${registered.join(", ")}`);
  }
  const stringSets = findTopLevelStringSets(sf);
  checkCmdStorage(sf, problems);
  checkCmdCookies(sf, stringSets, problems);
  checkCmdState(sf, problems);
  return problems;
}

test("browse storage.ts handlers refuse unexpected args and flags before touching the tab", () => {
  assert.deepEqual(checkStorageCookiesGuards(read(STORAGE_FILE)), []);
});

test("storage.ts arg guard accepts equivalent forms and rejects weakened mutations", () => {
  const source = read(STORAGE_FILE);

  const equivalent = source
    .replaceAll("optionKeys.length > 0", "Object.keys(options).length > 0")
    .replace("op === \"clear\" && rest.length > 0", "op === \"clear\" && rest.length !== 0")
    .replace("args.length > 1 || Object.keys(options).length > 0", "args.length >= 2 || Object.keys(options).length > 0")
    .replace("op === \"remove\" && rest.length > 1", "op === \"remove\" && rest.length >= 2");
  assert.notEqual(equivalent, source);
  assert.deepEqual(checkStorageCookiesGuards(equivalent), []);

  const splitClear = source.replace(
    '  if (action === "clear" && (args.length > 1 || optionKeys.length > 0)) {\n    throw new Usage("cookies clear takes no name or options, because it clears every cookie in the browser");\n  }',
    '  if (action === "clear" && args.length > 1) {\n    throw new Usage("cookies clear takes no name or options, because it clears every cookie in the browser");\n  }\n  if (action === "clear" && optionKeys.length > 0) {\n    throw new Usage("cookies clear takes no name or options, because it clears every cookie in the browser");\n  }',
  );
  assert.notEqual(splitClear, source);
  assert.deepEqual(checkStorageCookiesGuards(splitClear), []);

  const storageClear = '  if (op === "clear" && rest.length > 0) throw new Usage(`storage ${kind} clear takes no key, because it empties the whole store; use storage ${kind} remove <key> for one key`);';
  const storageRemove = '  if (op === "remove" && rest.length > 1) throw new Usage(`Usage: ardia browse storage ${kind} remove <key>`);';
  const storageGet = '  if (op === "get" && rest.length > 1) {\n    throw new Usage(\n      explicit\n        ? `Usage: ardia browse storage ${kind} get [key]`\n        : `Usage: ardia browse storage ${kind} [get [key] | set <key> <value> | clear | remove <key>]`,\n    );\n  }';
  const storagePage = "  const page = await ctx.state.page();";
  const cookiesClear = '  if (action === "clear" && (args.length > 1 || optionKeys.length > 0)) {\n    throw new Usage("cookies clear takes no name or options, because it clears every cookie in the browser");\n  }';
  const cookiesGet = '  if (action === "get" && (args.length > 1 || optionKeys.length > 0)) {\n    throw new Usage("cookies get takes no name or options; it lists the current page\'s cookies");\n  }';
  const cookiesSetBlock = '  if (action === "set") {\n    if (options["curl"] !== undefined) {\n      if (optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length > 1 || trimSpace(options["curl"] as string) === "") {\n        throw new Usage("Usage: ardia browse cookies set --curl <file> [--domain <domain>]");\n      }\n    } else if (args.length !== 3) {\n      throw new Usage("Usage: ardia browse cookies set <name> <value> [--url|--domain|--path|--httpOnly|--secure|--sameSite|--expires]");\n    }\n  }';
  const stateGuard = '  if (args.length !== 2 || (args[0] !== "save" && args[0] !== "load")) {\n    throw new Usage("Usage: ardia browse state save|load <path>");\n  }';

  const mutations = [
    ["removed storage clear guard", `${storageClear}\n`, ""],
    ["storage clear guard after page", `${storageClear}\n${storageRemove}\n${storageGet}\n  if (op === "set") need(rest, 2, \`storage \${kind} set <key> <value>\`);\n  if (op === "remove") need(rest, 1, \`storage \${kind} remove <key>\`);\n${storagePage}`, `${storageRemove}\n${storageGet}\n  if (op === "set") need(rest, 2, \`storage \${kind} set <key> <value>\`);\n  if (op === "remove") need(rest, 1, \`storage \${kind} remove <key>\`);\n${storagePage}\n${storageClear}`],
    ["removed storage remove upper bound", `${storageRemove}\n`, ""],
    ["removed storage get upper bound", `${storageGet}\n`, ""],
    ["removed cookies clear guard", `${cookiesClear}\n`, ""],
    ["cookies clear drops options check", 'action === "clear" && (args.length > 1 || optionKeys.length > 0)', 'action === "clear" && args.length > 1'],
    ["cookies clear drops positionals check", 'action === "clear" && (args.length > 1 || optionKeys.length > 0)', 'action === "clear" && optionKeys.length > 0'],
    ["cookies clear weakens || to &&", 'action === "clear" && (args.length > 1 || optionKeys.length > 0)', 'action === "clear" && (args.length > 1 && optionKeys.length > 0)'],
    ["cookies clear guard after page", `${cookiesClear}\n${cookiesGet}\n${cookiesSetBlock}\n${storagePage}`, `${cookiesGet}\n${cookiesSetBlock}\n${storagePage}\n${cookiesClear}`],
    ["removed cookies get guard", `${cookiesGet}\n`, ""],
    ["cookies get drops options check", 'action === "get" && (args.length > 1 || optionKeys.length > 0)', 'action === "get" && args.length > 1'],
    ["cookies get drops positionals check", 'action === "get" && (args.length > 1 || optionKeys.length > 0)', 'action === "get" && optionKeys.length > 0'],
    ["cookies get weakens || to &&", 'action === "get" && (args.length > 1 || optionKeys.length > 0)', 'action === "get" && (args.length > 1 && optionKeys.length > 0)'],
    ["cookies set drops upper bound", "else if (args.length !== 3)", "else if (args.length < 3)"],
    ["cookies set curl drops extra args check", 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length > 1 ||', 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) ||'],
    ["cookies set curl drops disallowed options check", 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length > 1 ||', 'args.length > 1 ||'],
    ["cookies set curl weakens || to &&", 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length > 1 ||', 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) && args.length > 1 ||'],
    ["cookies set curl widens allowed options", 'new Set(["curl", "domain"])', 'new Set(["curl", "domain", "path"])'],
    ["cookies post-page need reintroduced", 'const params: Record<string, unknown> = { name: args[1], value: args[2] };', 'need(args, 3, "cookies set");\n      const params: Record<string, unknown> = { name: args[1], value: args[2] };'],
    ["state drops upper bound", 'args.length !== 2 || (args[0] !== "save" && args[0] !== "load")', 'args.length < 2 || (args[0] !== "save" && args[0] !== "load")'],
    ["state drops action check", 'args.length !== 2 || (args[0] !== "save" && args[0] !== "load")', 'args.length !== 2'],
    ["state weakens outer || to &&", 'args.length !== 2 || (args[0] !== "save" && args[0] !== "load")', 'args.length !== 2 && (args[0] !== "save" && args[0] !== "load")'],
    ["state weakens action && to ||", 'args.length !== 2 || (args[0] !== "save" && args[0] !== "load")', 'args.length !== 2 || (args[0] !== "save" || args[0] !== "load")'],
    ["state guard after page", `${stateGuard}\n  const action = args[0];\n${storagePage}`, `  const action = args[0];\n${storagePage}\n${stateGuard}`],
    ["extra registered handler", 'register("state", cmdState);', 'register("state", cmdState);\nregister("extra", cmdExtra);'],
    ["storage clear equality-only guard", 'op === "clear" && rest.length > 0', 'op === "clear" && rest.length === 1'],
    ["storage remove equality-only guard", 'op === "remove" && rest.length > 1', 'op === "remove" && rest.length === 2'],
    ["storage get equality-only guard", 'op === "get" && rest.length > 1', 'op === "get" && rest.length === 2'],
    ["cookies clear equality-only args guard", 'action === "clear" && (args.length > 1 || optionKeys.length > 0)', 'action === "clear" && (args.length === 2 || optionKeys.length > 0)'],
    ["cookies get equality-only args guard", 'action === "get" && (args.length > 1 || optionKeys.length > 0)', 'action === "get" && (args.length === 2 || optionKeys.length > 0)'],
    ["cookies clear equality-only options guard", 'action === "clear" && (args.length > 1 || optionKeys.length > 0)', 'action === "clear" && (args.length > 1 || optionKeys.length === 1)'],
    ["cookies get equality-only options guard", 'action === "get" && (args.length > 1 || optionKeys.length > 0)', 'action === "get" && (args.length > 1 || optionKeys.length === 1)'],
    ["cookies set equality-only upper bound", "else if (args.length !== 3)", "else if (args.length < 3 || args.length === 4)"],
    ["cookies set curl equality-only args guard", 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length > 1 ||', 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length === 2 ||'],
    ["state equality-only length guard", 'args.length !== 2 || (args[0] !== "save" && args[0] !== "load")', 'args.length < 2 || args.length === 3 || (args[0] !== "save" && args[0] !== "load")'],
  ];

  for (const [label, target, replacement] of mutations) {
    assert.ok(source.includes(target), `missing target for ${label}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source, label);
    assert.ok(checkStorageCookiesGuards(mutated).length > 0, `expected failure for ${label}`);
  }
});
