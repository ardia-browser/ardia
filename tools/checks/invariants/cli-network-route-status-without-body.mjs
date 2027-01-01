import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const NETWORK_FILE = "plugins/cli/ts/src/browse/capture/network.ts";
const UNRESOLVED = Symbol("UNRESOLVED");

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

function isFulfillSend(node) {
  let found = false;
  const visit = (current) => {
    if (found) return;
    if (ts.isCallExpression(current) && current.arguments.length >= 1) {
      const callee = unwrap(current.expression);
      if (
        callee &&
        ts.isPropertyAccessExpression(callee) &&
        callee.name.text === "send" &&
        ts.isIdentifier(unwrap(callee.expression)) &&
        unwrap(callee.expression).text === "page" &&
        stringText(current.arguments[0]) === "Fetch.fulfillRequest"
      ) {
        found = true;
        return;
      }
    }
    ts.forEachChild(current, visit);
  };
  visit(node);
  return found;
}

function checkNetworkRoute(fn) {
  const problems = [];
  let optionsName = null;
  let parseSpec = null;
  let routeStmtIndex = -1;
  let routeObject = null;

  for (let index = 0; index < fn.body.statements.length; index += 1) {
    const stmt = fn.body.statements[index];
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

  return problems;
}

function checkHandlePaused(sf, fn) {
  let fulfillIf = null;
  const visit = (node) => {
    if (ts.isIfStatement(node) && isFulfillSend(node.thenStatement)) {
      if (fulfillIf === null || node.getStart(sf) > fulfillIf.getStart(sf)) fulfillIf = node;
    }
    ts.forEachChild(node, visit);
  };
  visit(fn.body);
  if (fulfillIf === null) return ["handlePaused: missing if branch calling page.send(\"Fetch.fulfillRequest\", ...)"];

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
  const source = read(NETWORK_FILE);
  const bodyLine = '    body: (options["body"] as string | undefined) ?? (options["status"] !== undefined || options["content_type"] !== undefined ? "" : null),';
  const statusLine = '    status: options["status"] !== undefined ? intArg(options["status"] as string) : 200,';
  const pausedLine = "      if (route.body !== null) {";

  const validRefactor = source.replace(
    bodyLine,
    '    body: (options["body"] as string | undefined) ?? (options["content_type"] !== undefined || options["status"] !== undefined ? "" : null),',
  );
  assert.notEqual(validRefactor, source);
  assert.deepEqual(checkNetworkRouteStatusWithoutBody(validRefactor), []);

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
    [statusLine, '    status: options["status"] ? intArg(options["status"] as string) : 200,'],
    [pausedLine, "      if (route.body) {"],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(source.includes(target), `expected target in ${NETWORK_FILE}: ${target}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source);
    assert.ok(
      checkNetworkRouteStatusWithoutBody(mutated).length > 0,
      `expected invariant failure for mutation: ${replacement}`,
    );
  }
});
