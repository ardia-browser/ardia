import assert from "node:assert/strict";
import { STATUS_CODES } from "node:http";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const NETWORK_FILE = "plugins/cli/ts/src/browse/capture/network.ts";
const UNRESOLVED = Symbol("UNRESOLVED");

const FIXTURE_SOURCE = `async function networkRoute(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--abort": "bool", "--body": "value", "--resource-type": "value", "--status": "value", "--content-type": "value" });
  need(args, 1, "network route <url> [--abort | --body <json>] [--resource-type <csv>]");
  const status = options["status"] !== undefined ? intArg(options["status"] as string) : 200;
  if (status < 100 || status > 599) throw new Usage("--status takes an HTTP status code from 100 to 599");
  const page = await ctx.state.page();
  const capture = captureOf(ctx.state);
  const types = typeList(options["resource_type"]);
  const route: Route = {
    pattern: args[0] as string,
    abort: Boolean(options["abort"]),
    body: (options["body"] as string | undefined) ?? (options["status"] !== undefined || options["content_type"] !== undefined ? "" : null),
    types: types.length > 0 ? new Set(types) : null,
    status,
    contentType: (options["content_type"] as string | undefined) ?? null,
  };
  await intercept(ctx, page, { patterns: ROUTE_PATTERNS }, (error) => error.during("network route"));
  capture.routes.push(route);
  return new Result({ routed: route.pattern, abort: route.abort }, route.pattern);
}

export async function handlePaused(ctx: Ctx, page: Page, params: Json): Promise<void> {
  const requestId = params["requestId"];
  try {
    for (const route of [...captureOf(ctx.state).routes].reverse()) {
      if (route.abort) {
        await page.send("Fetch.failRequest", { requestId, errorReason: "BlockedByClient" });
        return;
      }
      if (route.body !== null) {
        const body = route.body;
        try {
          await page.send("Fetch.fulfillRequest", {
            requestId,
            responseCode: route.status,
            ...(route.status === 200 ? {} : { responsePhrase: STATUS_CODES[route.status] ?? "Status" }),
            responseHeaders: [],
            body: Buffer.from(body, "utf8").toString("base64"),
          });
        } catch (error) {
          if (!(error instanceof BrowseError)) throw error;
          await page.send("Fetch.failRequest", { requestId, errorReason: "Failed" });
        }
        return;
      }
      break;
    }
    await page.send("Fetch.continueRequest", { requestId });
  } catch (error) {
    if (!(error instanceof BrowseError)) throw error;
  }
}
`;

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

function stringText(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function propertyName(node) {
  if (!node) return null;
  if (ts.isIdentifier(node)) return node.text;
  if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) return node.text;
  return null;
}

function findFunction(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) return stmt;
  }
  return null;
}

function objectPropertyMap(obj) {
  const props = new Map();
  for (const prop of obj.properties) {
    if (ts.isPropertyAssignment(prop)) {
      const key = propertyName(prop.name);
      if (key !== null) props.set(key, prop.initializer);
    } else if (ts.isShorthandPropertyAssignment(prop)) {
      props.set(prop.name.text, prop.name);
    }
  }
  return props;
}

function isObjectHasOwnCall(callee) {
  const inner = unwrap(callee);
  if (!inner || !ts.isPropertyAccessExpression(inner) || inner.name.text !== "hasOwn") return false;
  const target = unwrap(inner.expression);
  return Boolean(target && ts.isIdentifier(target) && target.text === "Object");
}

function isSameValue(a, b) {
  if (a === b) return true;
  if (a && b && typeof a === "object" && typeof b === "object" && Object.hasOwn(a, "intArg") && Object.hasOwn(b, "intArg")) {
    return a.intArg === b.intArg;
  }
  return false;
}

function formatValue(value) {
  if (value === UNRESOLVED) return "<unresolved>";
  if (value === undefined) return "undefined";
  return JSON.stringify(value);
}

function singleStatement(node) {
  if (!node) return null;
  if (ts.isBlock(node)) return node.statements.length === 1 ? node.statements[0] : null;
  return node;
}

function isUsageThrow(stmt) {
  const single = singleStatement(stmt);
  if (!single || !ts.isThrowStatement(single)) return false;
  const expr = unwrap(single.expression);
  return Boolean(expr && ts.isNewExpression(expr) && ts.isIdentifier(unwrap(expr.expression)) && unwrap(expr.expression).text === "Usage");
}

function evalExpr(node, env, locals, visiting = new Set()) {
  const expr = unwrap(node);
  if (!expr) return UNRESOLVED;
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) return expr.text;
  if (ts.isNumericLiteral(expr)) return Number(expr.text);
  if (expr.kind === ts.SyntaxKind.TrueKeyword) return true;
  if (expr.kind === ts.SyntaxKind.FalseKeyword) return false;
  if (expr.kind === ts.SyntaxKind.NullKeyword) return null;
  if (ts.isIdentifier(expr)) {
    if (expr.text === "undefined") return undefined;
    if (Object.hasOwn(env, expr.text)) return env[expr.text];
    if (locals.has(expr.text) && !visiting.has(expr.text)) {
      visiting.add(expr.text);
      try {
        return evalExpr(locals.get(expr.text), env, locals, visiting);
      } finally {
        visiting.delete(expr.text);
      }
    }
    return UNRESOLVED;
  }
  if (ts.isPropertyAccessExpression(expr)) {
    const obj = evalExpr(expr.expression, env, locals, visiting);
    if (obj === UNRESOLVED) return UNRESOLVED;
    if (expr.questionDotToken && (obj === null || obj === undefined)) return undefined;
    if (obj !== null && typeof obj === "object") {
      return Object.hasOwn(obj, expr.name.text) ? obj[expr.name.text] : undefined;
    }
    return UNRESOLVED;
  }
  if (ts.isElementAccessExpression(expr)) {
    const obj = evalExpr(expr.expression, env, locals, visiting);
    const key = evalExpr(expr.argumentExpression, env, locals, visiting);
    if (obj === UNRESOLVED || key === UNRESOLVED) return UNRESOLVED;
    if (expr.questionDotToken && (obj === null || obj === undefined)) return undefined;
    if (obj !== null && typeof obj === "object" && (typeof key === "string" || typeof key === "number")) {
      const name = String(key);
      return Object.hasOwn(obj, name) ? obj[name] : undefined;
    }
    return UNRESOLVED;
  }
  if (ts.isTypeOfExpression(expr)) {
    const value = evalExpr(expr.expression, env, locals, visiting);
    return value === UNRESOLVED ? UNRESOLVED : typeof value;
  }
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    const value = evalExpr(expr.operand, env, locals, visiting);
    return value === UNRESOLVED ? UNRESOLVED : !value;
  }
  if (ts.isBinaryExpression(expr)) {
    const op = expr.operatorToken.kind;
    if (op === ts.SyntaxKind.QuestionQuestionToken) {
      const left = evalExpr(expr.left, env, locals, visiting);
      if (left === UNRESOLVED) return UNRESOLVED;
      return left !== null && left !== undefined ? left : evalExpr(expr.right, env, locals, visiting);
    }
    if (op === ts.SyntaxKind.BarBarToken) {
      const left = evalExpr(expr.left, env, locals, visiting);
      if (left === UNRESOLVED) return UNRESOLVED;
      return left ? left : evalExpr(expr.right, env, locals, visiting);
    }
    if (op === ts.SyntaxKind.AmpersandAmpersandToken) {
      const left = evalExpr(expr.left, env, locals, visiting);
      if (left === UNRESOLVED) return UNRESOLVED;
      return left ? evalExpr(expr.right, env, locals, visiting) : left;
    }
    const left = evalExpr(expr.left, env, locals, visiting);
    const right = evalExpr(expr.right, env, locals, visiting);
    if (left === UNRESOLVED || right === UNRESOLVED) return UNRESOLVED;
    if (op === ts.SyntaxKind.EqualsEqualsEqualsToken) return left === right;
    if (op === ts.SyntaxKind.ExclamationEqualsEqualsToken) return left !== right;
    if (op === ts.SyntaxKind.EqualsEqualsToken) return left == right;
    if (op === ts.SyntaxKind.ExclamationEqualsToken) return left != right;
    if (op === ts.SyntaxKind.LessThanToken) return left < right;
    if (op === ts.SyntaxKind.LessThanEqualsToken) return left <= right;
    if (op === ts.SyntaxKind.GreaterThanToken) return left > right;
    if (op === ts.SyntaxKind.GreaterThanEqualsToken) return left >= right;
    if (op === ts.SyntaxKind.InKeyword) {
      if (right !== null && typeof right === "object") return Object.hasOwn(right, String(left));
      return UNRESOLVED;
    }
    return UNRESOLVED;
  }
  if (ts.isConditionalExpression(expr)) {
    const cond = evalExpr(expr.condition, env, locals, visiting);
    if (cond === UNRESOLVED) return UNRESOLVED;
    return cond ? evalExpr(expr.whenTrue, env, locals, visiting) : evalExpr(expr.whenFalse, env, locals, visiting);
  }
  if (ts.isCallExpression(expr)) {
    const callee = unwrap(expr.expression);
    if (callee && ts.isIdentifier(callee) && callee.text === "Boolean" && expr.arguments.length === 1) {
      const value = evalExpr(expr.arguments[0], env, locals, visiting);
      return value === UNRESOLVED ? UNRESOLVED : Boolean(value);
    }
    if (callee && ts.isIdentifier(callee) && callee.text === "intArg" && expr.arguments.length === 1) {
      const value = evalExpr(expr.arguments[0], env, locals, visiting);
      return value === UNRESOLVED ? UNRESOLVED : { intArg: value };
    }
    if (isObjectHasOwnCall(callee) && expr.arguments.length === 2) {
      const obj = evalExpr(expr.arguments[0], env, locals, visiting);
      const key = evalExpr(expr.arguments[1], env, locals, visiting);
      if (obj === UNRESOLVED || key === UNRESOLVED) return UNRESOLVED;
      return obj !== null && typeof obj === "object" && Object.hasOwn(obj, String(key));
    }
  }
  return UNRESOLVED;
}

function containsCall(rootNode, predicate) {
  let found = false;
  const visit = (current) => {
    if (found) return;
    if (ts.isCallExpression(current) && predicate(current)) {
      found = true;
      return;
    }
    ts.forEachChild(current, visit);
  };
  visit(rootNode);
  return found;
}

function isPageSend(node, methodName) {
  if (node.arguments.length < 1) return false;
  const callee = unwrap(node.expression);
  return Boolean(
    callee &&
      ts.isPropertyAccessExpression(callee) &&
      callee.name.text === "send" &&
      ts.isIdentifier(unwrap(callee.expression)) &&
      unwrap(callee.expression).text === "page" &&
      stringText(node.arguments[0]) === methodName,
  );
}

function findFulfillCall(rootNode) {
  let found = null;
  const visit = (current) => {
    if (found !== null) return;
    if (ts.isCallExpression(current) && isPageSend(current, "Fetch.fulfillRequest")) {
      found = current;
      return;
    }
    ts.forEachChild(current, visit);
  };
  visit(rootNode);
  return found;
}

function evalFulfillResponsePhrase(node, env, locals) {
  const expr = unwrap(node);
  if (!expr) return UNRESOLVED;
  if (ts.isConditionalExpression(expr)) {
    const cond = evalExpr(expr.condition, env, locals);
    if (cond === UNRESOLVED) return UNRESOLVED;
    return evalFulfillResponsePhrase(cond ? expr.whenTrue : expr.whenFalse, env, locals);
  }
  if (!ts.isObjectLiteralExpression(expr)) return UNRESOLVED;
  let found = undefined;
  for (const prop of expr.properties) {
    if (ts.isPropertyAssignment(prop) && propertyName(prop.name) === "responsePhrase") {
      found = evalExpr(prop.initializer, env, locals);
    } else if (ts.isShorthandPropertyAssignment(prop) && prop.name.text === "responsePhrase") {
      found = evalExpr(prop.name, env, locals);
    } else if (ts.isSpreadAssignment(prop)) {
      const inner = evalFulfillResponsePhrase(prop.expression, env, locals);
      if (inner === UNRESOLVED) return UNRESOLVED;
      if (inner !== undefined) found = inner;
    }
  }
  return found;
}

function hasFulfillTryFallback(rootNode) {
  let found = false;
  const visit = (current) => {
    if (found) return;
    if (
      ts.isTryStatement(current) &&
      containsCall(current.tryBlock, (call) => isPageSend(call, "Fetch.fulfillRequest")) &&
      current.catchClause &&
      containsCall(current.catchClause.block, (call) => isPageSend(call, "Fetch.failRequest") || isPageSend(call, "Fetch.continueRequest"))
    ) {
      found = true;
      return;
    }
    ts.forEachChild(current, visit);
  };
  visit(rootNode);
  return found;
}

function checkNetworkRoute(fn) {
  const problems = [];
  let optionsName = null;
  let parseSpec = null;
  let routeStmtIndex = -1;
  let interceptStmtIndex = -1;
  let routeObject = null;

  for (let index = 0; index < fn.body.statements.length; index += 1) {
    const stmt = fn.body.statements[index];
    if (interceptStmtIndex < 0 && containsCall(stmt, (call) => ts.isIdentifier(unwrap(call.expression)) && unwrap(call.expression).text === "intercept")) {
      interceptStmtIndex = index;
    }
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      const init = unwrap(decl.initializer);
      if (
        parseSpec === null &&
        init &&
        ts.isCallExpression(init) &&
        ts.isIdentifier(unwrap(init.expression)) &&
        unwrap(init.expression).text === "parse" &&
        init.arguments.length >= 2 &&
        ts.isObjectLiteralExpression(unwrap(init.arguments[1])) &&
        ts.isArrayBindingPattern(decl.name) &&
        decl.name.elements.length >= 1 &&
        ts.isBindingElement(decl.name.elements[0]) &&
        ts.isIdentifier(decl.name.elements[0].name)
      ) {
        optionsName = decl.name.elements[0].name.text;
        parseSpec = objectPropertyMap(unwrap(init.arguments[1]));
      }
      if (ts.isIdentifier(decl.name) && decl.name.text === "route" && init && ts.isObjectLiteralExpression(init)) {
        routeStmtIndex = index;
        routeObject = objectPropertyMap(init);
      }
    }
  }

  if (optionsName === null || parseSpec === null) {
    return ["networkRoute: missing `const [options, ...] = parse(argv, { ... })`"];
  }
  for (const flag of ["--body", "--status", "--content-type"]) {
    if (stringText(parseSpec.get(flag)) !== "value") {
      problems.push(`networkRoute: parse spec must declare "${flag}": "value"`);
    }
  }
  if (routeObject === null) {
    problems.push("networkRoute: missing `const route = { ... }` object literal");
    return problems;
  }

  const locals = new Map();
  for (let index = 0; index < routeStmtIndex; index += 1) {
    const stmt = fn.body.statements[index];
    if (!ts.isVariableStatement(stmt)) continue;
    if ((stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (ts.isIdentifier(decl.name) && decl.name.text !== optionsName && decl.name.text !== "route" && decl.initializer) {
        locals.set(decl.name.text, decl.initializer);
      }
    }
  }

  const bodyExpr = routeObject.get("body");
  if (!bodyExpr) {
    problems.push("networkRoute: route object missing `body` property");
  } else {
    const bodyCases = [
      [{}, null],
      [{ resource_type: "fetch" }, null],
      [{ abort: true }, null],
      [{ status: "503" }, ""],
      [{ status: "0" }, ""],
      [{ content_type: "text/csv" }, ""],
      [{ content_type: "" }, ""],
      [{ status: "204", content_type: "application/json" }, ""],
      [{ body: '{"ok":true}' }, '{"ok":true}'],
      [{ body: '{"ok":true}', status: "201" }, '{"ok":true}'],
      [{ body: "" }, ""],
      [{ body: "", status: "503" }, ""],
    ];
    for (const [opts, expected] of bodyCases) {
      const actual = evalExpr(bodyExpr, { [optionsName]: opts }, locals);
      if (!isSameValue(actual, expected)) {
        problems.push(`networkRoute: route.body for ${JSON.stringify(opts)} expected ${formatValue(expected)}, got ${formatValue(actual)}`);
      }
    }
  }

  const statusExpr = routeObject.get("status");
  if (!statusExpr) {
    problems.push("networkRoute: route object missing `status` property");
  } else {
    const statusCases = [
      [{}, 200],
      [{ status: "503" }, { intArg: "503" }],
      [{ status: "" }, { intArg: "" }],
    ];
    for (const [opts, expected] of statusCases) {
      const actual = evalExpr(statusExpr, { [optionsName]: opts }, locals);
      if (!isSameValue(actual, expected)) {
        problems.push(`networkRoute: route.status for ${JSON.stringify(opts)} expected ${formatValue(expected)}, got ${formatValue(actual)}`);
      }
    }
  }

  if (interceptStmtIndex < 0) {
    problems.push("networkRoute: missing intercept(...) call");
  } else if (statusExpr) {
    const statusInner = unwrap(statusExpr);
    const statusName = statusInner && ts.isIdentifier(statusInner) ? statusInner.text : "status";
    const rangeCases = [
      [0, true],
      [99, true],
      [100, false],
      [200, false],
      [599, false],
      [600, true],
    ];
    const hasRangeCheck = fn.body.statements.slice(0, interceptStmtIndex).some(
      (stmt) =>
        ts.isIfStatement(stmt) &&
        !stmt.elseStatement &&
        isUsageThrow(stmt.thenStatement) &&
        rangeCases.every(([code, expected]) => {
          const actual = evalExpr(stmt.expression, { [statusName]: code }, new Map());
          return actual !== UNRESOLVED && Boolean(actual) === expected;
        }),
    );
    if (!hasRangeCheck) {
      problems.push("networkRoute: missing HTTP status range Usage check (100..599) before intercept(...)");
    }
  }

  return problems;
}

function checkHandlePaused(sf, fn) {
  let fulfillIf = null;
  const visit = (node) => {
    if (ts.isIfStatement(node) && containsCall(node.thenStatement, (call) => isPageSend(call, "Fetch.fulfillRequest"))) {
      if (fulfillIf === null || node.getStart(sf) > fulfillIf.getStart(sf)) fulfillIf = node;
    }
    ts.forEachChild(node, visit);
  };
  visit(fn.body);
  if (fulfillIf === null) return ['handlePaused: missing if branch calling page.send("Fetch.fulfillRequest", ...)'];

  const problems = [];
  for (const [body, expected] of [
    ["", true],
    ["ok", true],
    [null, false],
  ]) {
    const actual = evalExpr(fulfillIf.expression, { route: { body } }, new Map());
    if (actual === UNRESOLVED || Boolean(actual) !== expected) {
      problems.push(`handlePaused: fulfill condition for route.body=${formatValue(body)} expected ${expected}, got ${formatValue(actual)}`);
    }
  }
  if (!hasFulfillTryFallback(fulfillIf.thenStatement)) {
    problems.push('handlePaused: Fetch.fulfillRequest must be wrapped in try/catch falling back to Fetch.failRequest or Fetch.continueRequest');
  }
  const fulfillCall = findFulfillCall(fulfillIf.thenStatement);
  if (fulfillCall === null || fulfillCall.arguments.length < 2) {
    problems.push("handlePaused: Fetch.fulfillRequest missing params object");
  } else {
    const paramsNode = fulfillCall.arguments[1];
    const phrase200 = evalFulfillResponsePhrase(paramsNode, { route: { status: 200, body: "" }, STATUS_CODES, requestId: "R1" }, new Map());
    if (phrase200 !== undefined && phrase200 !== "OK") {
      problems.push(`handlePaused: responsePhrase for status 200 expected undefined or "OK", got ${formatValue(phrase200)}`);
    }
    for (const code of [100, 102, 299, 503, 509, 520, 599]) {
      const phrase = evalFulfillResponsePhrase(paramsNode, { route: { status: code, body: "" }, STATUS_CODES, requestId: "R1" }, new Map());
      if (typeof phrase !== "string" || phrase.length === 0) {
        problems.push(`handlePaused: responsePhrase for status ${code} expected non-empty string, got ${formatValue(phrase)}`);
      }
    }
  }
  return problems;
}

function checkNetworkRouteStatusWithoutBody(source) {
  const sf = ts.createSourceFile(`/${NETWORK_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const routeFn = findFunction(sf, "networkRoute");
  if (!routeFn) problems.push("missing networkRoute function body");
  else problems.push(...checkNetworkRoute(routeFn));
  const pausedFn = findFunction(sf, "handlePaused");
  if (!pausedFn) problems.push("missing handlePaused function body");
  else problems.push(...checkHandlePaused(sf, pausedFn));
  return problems;
}

test("networkRoute defaults body to empty string for --status or --content-type without --body (#20679)", () => {
  assert.deepEqual(checkNetworkRouteStatusWithoutBody(read(NETWORK_FILE)), []);
});

test("networkRoute invariant rejects regressions and accepts equivalent refactors", () => {
  const bodyLine = '    body: (options["body"] as string | undefined) ?? (options["status"] !== undefined || options["content_type"] !== undefined ? "" : null),';
  const statusDecl = '  const status = options["status"] !== undefined ? intArg(options["status"] as string) : 200;';
  const rangeCheck = '  if (status < 100 || status > 599) throw new Usage("--status takes an HTTP status code from 100 to 599");';
  const interceptLine = '  await intercept(ctx, page, { patterns: ROUTE_PATTERNS }, (error) => error.during("network route"));';
  const pausedLine = "      if (route.body !== null) {";
  const phraseLine = '            ...(route.status === 200 ? {} : { responsePhrase: STATUS_CODES[route.status] ?? "Status" }),';
  const fulfillTryBlock = `        try {
          await page.send("Fetch.fulfillRequest", {
            requestId,
            responseCode: route.status,
            ...(route.status === 200 ? {} : { responsePhrase: STATUS_CODES[route.status] ?? "Status" }),
            responseHeaders: [],
            body: Buffer.from(body, "utf8").toString("base64"),
          });
        } catch (error) {
          if (!(error instanceof BrowseError)) throw error;
          await page.send("Fetch.failRequest", { requestId, errorReason: "Failed" });
        }`;

  assert.deepEqual(checkNetworkRouteStatusWithoutBody(FIXTURE_SOURCE), []);

  const validRefactor = FIXTURE_SOURCE.replace(
    bodyLine,
    '    body: (options["body"] as string | undefined) ?? (options["content_type"] !== undefined || options["status"] !== undefined ? "" : null),',
  );
  assert.notEqual(validRefactor, FIXTURE_SOURCE);
  assert.deepEqual(checkNetworkRouteStatusWithoutBody(validRefactor), []);

  const unconditionalPhrase = FIXTURE_SOURCE.replace(
    phraseLine,
    '            responsePhrase: STATUS_CODES[route.status] ?? "Status",',
  );
  assert.notEqual(unconditionalPhrase, FIXTURE_SOURCE);
  assert.deepEqual(checkNetworkRouteStatusWithoutBody(unconditionalPhrase), []);

  const mutations = [
    [bodyLine, '    body: (options["body"] as string | undefined) ?? null,'],
    [bodyLine, '    body: (options["body"] as string | undefined) ?? (options["status"] !== undefined ? "" : null),'],
    [bodyLine, '    body: (options["body"] as string | undefined) ?? (options["content_type"] !== undefined ? "" : null),'],
    [bodyLine, '    body: (options["body"] as string | undefined) ?? (options["status"] || options["content_type"] ? "" : null),'],
    [bodyLine, '    body: (options["body"] as string | undefined) ?? (options["status"] !== undefined && options["content_type"] !== undefined ? "" : null),'],
    [bodyLine, '    body: (options["body"] as string | undefined) ?? "",'],
    [bodyLine, '    body: (options["body"] as string | undefined) ?? (options["status"] !== undefined || options["content_type"] !== undefined ? null : ""),'],
    [bodyLine, '    body: (options["body"] as string | undefined) ?? (options["status"] !== undefined || options["content_type"] !== undefined || options["resource_type"] !== undefined ? "" : null),'],
    [bodyLine, '    body: (options["body"] as string | undefined) || (options["status"] !== undefined || options["content_type"] !== undefined ? "" : null),'],
    [statusDecl, '  const status = options["status"] ? intArg(options["status"] as string) : 200;'],
    [rangeCheck, ""],
    [rangeCheck, '  if (status < 99 || status > 599) throw new Usage("--status takes an HTTP status code from 100 to 599");'],
    [rangeCheck, '  if (status < 100 || status > 600) throw new Usage("--status takes an HTTP status code from 100 to 599");'],
    [pausedLine, "      if (route.body) {"],
    [`${phraseLine}\n`, ""],
    [phraseLine, "            ...(route.status === 200 ? {} : { responsePhrase: STATUS_CODES[route.status] }),"],
    [fulfillTryBlock, `        await page.send("Fetch.fulfillRequest", {
          requestId,
          responseCode: route.status,
          ...(route.status === 200 ? {} : { responsePhrase: STATUS_CODES[route.status] ?? "Status" }),
          responseHeaders: [],
          body: Buffer.from(body, "utf8").toString("base64"),
        });`],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(FIXTURE_SOURCE.includes(target), `expected target in FIXTURE_SOURCE: ${target}`);
    const mutated = FIXTURE_SOURCE.replace(target, replacement);
    assert.notEqual(mutated, FIXTURE_SOURCE);
    assert.ok(
      checkNetworkRouteStatusWithoutBody(mutated).length > 0,
      `expected invariant failure for mutation: ${replacement || "<removed>"}`,
    );
  }

  const movedRangeCheck = FIXTURE_SOURCE
    .replace(`${rangeCheck}\n`, "")
    .replace(interceptLine, `${interceptLine}\n${rangeCheck}`);
  assert.notEqual(movedRangeCheck, FIXTURE_SOURCE);
  assert.ok(
    checkNetworkRouteStatusWithoutBody(movedRangeCheck).length > 0,
    "expected invariant failure when status range check is moved after intercept(...)",
  );
});
