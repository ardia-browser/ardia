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

function isEqStr(node, matcher, value) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op !== ts.SyntaxKind.EqualsEqualsEqualsToken && op !== ts.SyntaxKind.EqualsEqualsToken) return false;
  return (matcher(expr.left) && strVal(expr.right) === value) || (matcher(expr.right) && strVal(expr.left) === value);
}

function isNeqStr(node, matcher, value) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op !== ts.SyntaxKind.ExclamationEqualsEqualsToken && op !== ts.SyntaxKind.ExclamationEqualsToken) return false;
  return (matcher(expr.left) && strVal(expr.right) === value) || (matcher(expr.right) && strVal(expr.left) === value);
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

function isGreaterThan(node, matcher, minExclusive) {
  const found = cmp(node, matcher);
  if (found) {
    if (found.op === ts.SyntaxKind.GreaterThanToken && found.value <= minExclusive) return true;
    if (found.op === ts.SyntaxKind.GreaterThanEqualsToken && found.value <= minExclusive + 1) return true;
    if (
      minExclusive === 0 &&
      (found.op === ts.SyntaxKind.ExclamationEqualsEqualsToken || found.op === ts.SyntaxKind.ExclamationEqualsToken) &&
      found.value === 0
    ) {
      return true;
    }
    return false;
  }
  return minExclusive === 0 && matcher(node);
}

function isLessThan(node, matcher, maxExclusive) {
  const found = cmp(node, matcher);
  if (!found) return false;
  if (found.op === ts.SyntaxKind.LessThanToken && found.value >= maxExclusive) return true;
  if (found.op === ts.SyntaxKind.LessThanEqualsToken && found.value >= maxExclusive - 1) return true;
  return false;
}

function isNeqNum(node, matcher, target) {
  const found = cmp(node, matcher);
  return Boolean(
    found &&
      (found.op === ts.SyntaxKind.ExclamationEqualsEqualsToken || found.op === ts.SyntaxKind.ExclamationEqualsToken) &&
      found.value === target,
  );
}

function isRejectsUpper(node, matcher, exactOrMax) {
  return isGreaterThan(node, matcher, exactOrMax) || isNeqNum(node, matcher, exactOrMax);
}

function isRejectsLower(node, matcher, min) {
  return isLessThan(node, matcher, min) || isNeqNum(node, matcher, min);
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

function isNonEmptyOptions(node, optionsName, keyAliases) {
  if (isGreaterThan(node, (inner) => isObjectKeysLength(inner, optionsName), 0)) return true;
  for (const alias of keyAliases) {
    if (isGreaterThan(node, (inner) => isProp(inner, alias, "length"), 0)) return true;
  }
  return false;
}

function isCurlSetCheck(node, optionsName) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (isElemAccess(inner, optionsName, "curl")) return true;
  if (ts.isBinaryExpression(inner) && (inner.operatorToken.kind === ts.SyntaxKind.ExclamationEqualsEqualsToken || inner.operatorToken.kind === ts.SyntaxKind.ExclamationEqualsToken)) {
    return (
      (isElemAccess(inner.left, optionsName, "curl") && isIdent(inner.right, "undefined")) ||
      (isElemAccess(inner.right, optionsName, "curl") && isIdent(inner.left, "undefined"))
    );
  }
  return false;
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
  let hasClear = false;
  let hasRemove = false;
  let hasGet = false;
  for (const { conds } of throws) {
    const parts = conds.flatMap((cond) => conjuncts(cond));
    const isClear = parts.some((part) => isEqStr(part, (node) => isIdent(node, "op"), "clear"));
    const isRemove = parts.some((part) => isEqStr(part, (node) => isIdent(node, "op"), "remove"));
    const isGet = parts.some((part) => isEqStr(part, (node) => isIdent(node, "op"), "get"));
    if (isClear && parts.some((part) => disjuncts(part).some((term) => isGreaterThan(term, (node) => isProp(node, "rest", "length"), 0)))) hasClear = true;
    if (isRemove && parts.some((part) => disjuncts(part).some((term) => isRejectsUpper(term, (node) => isProp(node, "rest", "length"), 1)))) hasRemove = true;
    if (isGet && parts.some((part) => disjuncts(part).some((term) => isGreaterThan(term, (node) => isProp(node, "rest", "length"), 1)))) hasGet = true;
  }
  if (!hasClear) problems.push("cmdStorage must reject remaining args on clear before work");
  if (!hasRemove) problems.push("cmdStorage must reject extra args on remove before work");
  if (!hasGet) problems.push("cmdStorage must reject extra args on get before work");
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

  let hasClearPos = false;
  let hasClearOpt = false;
  let hasGetPos = false;
  let hasGetOpt = false;
  let hasSetPosLower = false;
  let hasSetPosUpper = false;
  let hasCurlPos = false;
  let hasCurlOpt = false;

  for (const { conds, negated } of throws) {
    const parts = conds.flatMap((cond) => conjuncts(cond));
    const isClear = parts.some((part) => isEqStr(part, (node) => isIdent(node, "action"), "clear"));
    const isGet = parts.some((part) => isEqStr(part, (node) => isIdent(node, "action"), "get"));
    const isSet = parts.some((part) => isEqStr(part, (node) => isIdent(node, "action"), "set"));
    const terms = parts.flatMap((part) => disjuncts(part));

    if (isClear) {
      if (terms.some((term) => isRejectsUpper(term, lenMatcher, 1))) hasClearPos = true;
      if (terms.some((term) => isNonEmptyOptions(term, optionsName, keyAliases))) hasClearOpt = true;
    }
    if (isGet) {
      if (terms.some((term) => isRejectsUpper(term, lenMatcher, 1))) hasGetPos = true;
      if (terms.some((term) => isNonEmptyOptions(term, optionsName, keyAliases))) hasGetOpt = true;
    }
    if (isSet) {
      const inCurl = parts.some((part) => isCurlSetCheck(part, optionsName));
      const notCurl = negated.some((part) => isCurlSetCheck(part, optionsName));
      if (inCurl) {
        if (terms.some((term) => isRejectsUpper(term, lenMatcher, 1))) hasCurlPos = true;
        if (terms.some((term) => isDisallowedCurlOptions(term, optionsName, keyAliases, stringSets))) hasCurlOpt = true;
      } else if (notCurl) {
        if (terms.some((term) => isRejectsLower(term, lenMatcher, 3))) hasSetPosLower = true;
        if (terms.some((term) => isRejectsUpper(term, lenMatcher, 3))) hasSetPosUpper = true;
      }
    }
  }

  if (!hasClearPos || !hasClearOpt) problems.push("cmdCookies must reject extra args and options on clear before work");
  if (!hasGetPos || !hasGetOpt) problems.push("cmdCookies must reject extra args and options on get before work");
  if (!hasSetPosLower || !hasSetPosUpper) problems.push("cmdCookies must require exact args on set before work");
  if (!hasCurlPos || !hasCurlOpt) problems.push("cmdCookies must reject extra args and disallowed options on set --curl before work");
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

  let hasLower = false;
  let hasUpper = false;
  let rejectsNotSave = false;
  let rejectsNotLoad = false;

  for (const { conds } of throws) {
    const terms = conds.flatMap((cond) => conjuncts(cond)).flatMap((part) => disjuncts(part));
    if (terms.some((term) => isRejectsLower(term, lenMatcher, 2))) hasLower = true;
    if (terms.some((term) => isRejectsUpper(term, lenMatcher, 2))) hasUpper = true;
    if (terms.some((term) => conjuncts(term).some((item) => isNeqStr(item, actionMatcher, "save")))) rejectsNotSave = true;
    if (terms.some((term) => conjuncts(term).some((item) => isNeqStr(item, actionMatcher, "load")))) rejectsNotLoad = true;
  }

  if (!hasLower || !hasUpper) problems.push("cmdState must require exact positional count before work");
  if (!rejectsNotSave || !rejectsNotLoad) problems.push("cmdState must reject unknown actions before work");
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
    ["cookies clear guard after page", `${cookiesClear}\n${cookiesGet}\n${cookiesSetBlock}\n${storagePage}`, `${cookiesGet}\n${cookiesSetBlock}\n${storagePage}\n${cookiesClear}`],
    ["removed cookies get guard", `${cookiesGet}\n`, ""],
    ["cookies get drops options check", 'action === "get" && (args.length > 1 || optionKeys.length > 0)', 'action === "get" && args.length > 1'],
    ["cookies get drops positionals check", 'action === "get" && (args.length > 1 || optionKeys.length > 0)', 'action === "get" && optionKeys.length > 0'],
    ["cookies set drops upper bound", "else if (args.length !== 3)", "else if (args.length < 3)"],
    ["cookies set curl drops extra args check", 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length > 1 ||', 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) ||'],
    ["cookies set curl drops disallowed options check", 'optionKeys.some((key) => !CURL_COOKIE_OPTIONS.has(key)) || args.length > 1 ||', 'args.length > 1 ||'],
    ["cookies set curl widens allowed options", 'new Set(["curl", "domain"])', 'new Set(["curl", "domain", "path"])'],
    ["cookies post-page need reintroduced", 'const params: Record<string, unknown> = { name: args[1], value: args[2] };', 'need(args, 3, "cookies set");\n      const params: Record<string, unknown> = { name: args[1], value: args[2] };'],
    ["state drops upper bound", 'args.length !== 2 || (args[0] !== "save" && args[0] !== "load")', 'args.length < 2 || (args[0] !== "save" && args[0] !== "load")'],
    ["state drops action check", 'args.length !== 2 || (args[0] !== "save" && args[0] !== "load")', 'args.length !== 2'],
    ["state guard after page", `${stateGuard}\n  const action = args[0];\n${storagePage}`, `  const action = args[0];\n${storagePage}\n${stateGuard}`],
    ["extra registered handler", 'register("state", cmdState);', 'register("state", cmdState);\nregister("extra", cmdExtra);'],
  ];

  for (const [label, target, replacement] of mutations) {
    assert.ok(source.includes(target), `missing target for ${label}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source, label);
    assert.ok(checkStorageCookiesGuards(mutated).length > 0, `expected failure for ${label}`);
  }
});
