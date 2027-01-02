import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const AUTOMATION_CLI = "plugins/cli/ts/src/automation-cli.ts";
const EVENTS_FILE = "plugins/cli/ts/src/events.ts";

function parseSource(path, source) {
  return ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
}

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

function visit(node, fn) {
  fn(node);
  ts.forEachChild(node, (child) => visit(child, fn));
}

function visitShallow(node, fn) {
  fn(node);
  ts.forEachChild(node, (child) => {
    if (ts.isFunctionLike(child) || ts.isClassLike(child)) return;
    visitShallow(child, fn);
  });
}

function staticString(node) {
  const expr = unwrap(node);
  return expr && (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) ? expr.text : null;
}

function isNullish(node) {
  const expr = unwrap(node);
  return Boolean(expr && (expr.kind === ts.SyntaxKind.NullKeyword || (ts.isIdentifier(expr) && expr.text === "undefined")));
}

function isIdIn(node, names) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isIdentifier(expr) && names.has(expr.text));
}

function isCallTo(node, name) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr)) return false;
  const callee = unwrap(expr.expression);
  return Boolean(callee && ts.isIdentifier(callee) && callee.text === name);
}

function isExportedFunction(stmt, name) {
  return (
    ts.isFunctionDeclaration(stmt) &&
    stmt.name?.text === name &&
    Boolean(stmt.body) &&
    Boolean(stmt.modifiers?.some((mod) => mod.kind === ts.SyntaxKind.ExportKeyword))
  );
}

function arrayStrings(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isArrayLiteralExpression(expr)) return null;
  return expr.elements.map((el) => staticString(el)).filter((value) => value !== null);
}

function checkIdleEventsDef(source) {
  const sf = parseSource(EVENTS_FILE, source);
  const lists = new Map();
  let isIdleFn = null;
  for (const stmt of sf.statements) {
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (ts.isIdentifier(decl.name) && decl.initializer && (decl.name.text === "TAB_IDLE_EVENTS" || decl.name.text === "USER_IDLE_EVENTS")) {
          lists.set(decl.name.text, arrayStrings(decl.initializer));
        }
      }
    }
    if (isExportedFunction(stmt, "isIdleEvent")) isIdleFn = stmt;
  }
  const issues = [];
  const required = {
    TAB_IDLE_EVENTS: ["tab.idle", "tab.resumed"],
    USER_IDLE_EVENTS: ["user.idle", "user.active"],
  };
  for (const [name, expected] of Object.entries(required)) {
    const items = lists.get(name);
    if (!items) {
      issues.push(`${EVENTS_FILE}: missing ${name} string array`);
      continue;
    }
    for (const eventName of expected) {
      if (!items.includes(eventName)) issues.push(`${EVENTS_FILE}: ${name} must include ${eventName}`);
    }
  }
  if (!isIdleFn) {
    issues.push(`${EVENTS_FILE}: missing exported isIdleEvent function`);
    return issues;
  }
  const refs = new Set();
  visit(isIdleFn.body, (node) => {
    if (ts.isIdentifier(node)) refs.add(node.text);
  });
  for (const name of Object.keys(required)) {
    if (!refs.has(name)) issues.push(`${EVENTS_FILE}: isIdleEvent must reference ${name}`);
  }
  return issues;
}

function findIdleCheckImport(sf) {
  for (const stmt of sf.statements) {
    if (!ts.isImportDeclaration(stmt) || staticString(stmt.moduleSpecifier) !== "./events.ts") continue;
    const clause = stmt.importClause;
    if (!clause || clause.isTypeOnly || !clause.namedBindings || !ts.isNamedImports(clause.namedBindings)) continue;
    for (const spec of clause.namedBindings.elements) {
      if (spec.isTypeOnly) continue;
      const imported = (spec.propertyName ?? spec.name).text;
      if (imported === "isIdleEvent") return spec.name.text;
    }
  }
  return null;
}

function isConnectOrSubscribeCall(node) {
  if (isCallTo(node, "withSession")) return true;
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr)) return false;
  const callee = unwrap(expr.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee)) return false;
  if (callee.name.text === "subscribe") return true;
  return callee.name.text === "call" && expr.arguments.length >= 1 && staticString(expr.arguments[0]) === "subscribe";
}

function callsIdleSeconds(node) {
  let found = false;
  visitShallow(node, (child) => {
    if (isCallTo(child, "idleSeconds")) found = true;
  });
  return found;
}

function usesIdleCheck(node, idleCheckName) {
  let found = false;
  visitShallow(node, (child) => {
    const expr = unwrap(child);
    if (!expr || !ts.isCallExpression(expr)) return;
    const callee = unwrap(expr.expression);
    if (callee && ts.isIdentifier(callee) && callee.text === idleCheckName) {
      found = true;
      return;
    }
    if (expr.arguments.some((arg) => {
      const unwrapped = unwrap(arg);
      return Boolean(unwrapped && ts.isIdentifier(unwrapped) && unwrapped.text === idleCheckName);
    })) {
      found = true;
    }
  });
  return found;
}

function splitConjuncts(node, out = []) {
  const expr = unwrap(node);
  if (!expr) return out;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
    splitConjuncts(expr.left, out);
    splitConjuncts(expr.right, out);
  } else {
    out.push(expr);
  }
  return out;
}

function isIdleAbsent(node, idleVars) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return isIdIn(expr.operand, idleVars);
  }
  if (
    ts.isBinaryExpression(expr) &&
    (expr.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken || expr.operatorToken.kind === ts.SyntaxKind.EqualsEqualsToken)
  ) {
    return (isIdIn(expr.left, idleVars) && isNullish(expr.right)) || (isIdIn(expr.right, idleVars) && isNullish(expr.left));
  }
  return false;
}

function isIdleEventExpr(node, idleMatchVars, idleCheckName) {
  const expr = unwrap(node);
  if (!expr) return false;
  return isIdIn(expr, idleMatchVars) || (ts.isCallExpression(expr) && usesIdleCheck(expr, idleCheckName));
}

function isIdleLengthExpr(node, idleMatchVars, idleCheckName) {
  const expr = unwrap(node);
  if (!expr || !ts.isPropertyAccessExpression(expr) || expr.name.text !== "length") return false;
  return isIdleEventExpr(expr.expression, idleMatchVars, idleCheckName);
}

function numericValue(node) {
  const expr = unwrap(node);
  return expr && ts.isNumericLiteral(expr) ? Number(expr.text) : null;
}

function isPositiveLengthCheck(expr, idleMatchVars, idleCheckName) {
  const kind = expr.operatorToken.kind;
  const leftIsLen = isIdleLengthExpr(expr.left, idleMatchVars, idleCheckName);
  const rightIsLen = isIdleLengthExpr(expr.right, idleMatchVars, idleCheckName);
  if (leftIsLen) {
    const rightNum = numericValue(expr.right);
    if (rightNum === null) return false;
    return (kind === ts.SyntaxKind.GreaterThanToken && rightNum >= 0) || (kind === ts.SyntaxKind.GreaterThanEqualsToken && rightNum >= 1);
  }
  if (rightIsLen) {
    const leftNum = numericValue(expr.left);
    if (leftNum === null) return false;
    return (kind === ts.SyntaxKind.LessThanToken && leftNum >= 0) || (kind === ts.SyntaxKind.LessThanEqualsToken && leftNum >= 1);
  }
  return false;
}

function isIdleEventMatch(node, idleMatchVars, idleCheckName) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (isIdleEventExpr(expr, idleMatchVars, idleCheckName)) return true;
  if (!ts.isBinaryExpression(expr)) return false;
  const kind = expr.operatorToken.kind;
  if (kind === ts.SyntaxKind.ExclamationEqualsEqualsToken || kind === ts.SyntaxKind.ExclamationEqualsToken) {
    return (
      (isIdleEventExpr(expr.left, idleMatchVars, idleCheckName) && isNullish(expr.right)) ||
      (isIdleEventExpr(expr.right, idleMatchVars, idleCheckName) && isNullish(expr.left))
    );
  }
  return isPositiveLengthCheck(expr, idleMatchVars, idleCheckName);
}

function alwaysRefuses(stmt) {
  if (ts.isThrowStatement(stmt)) return true;
  if (ts.isReturnStatement(stmt)) {
    const value = numericValue(stmt.expression);
    return value !== null && value !== 0;
  }
  return ts.isBlock(stmt) && stmt.statements.some(alwaysRefuses);
}

function checkRunEvents(source) {
  const sf = parseSource(AUTOMATION_CLI, source);
  const idleCheckName = findIdleCheckImport(sf);
  if (!idleCheckName) return [`${AUTOMATION_CLI}: must import isIdleEvent from ./events.ts`];
  let runEventsFn = null;
  for (const stmt of sf.statements) {
    if (isExportedFunction(stmt, "runEvents")) runEventsFn = stmt;
  }
  if (!runEventsFn) return [`${AUTOMATION_CLI}: missing exported runEvents function`];
  const connectPositions = [];
  visit(runEventsFn.body, (node) => {
    if (isConnectOrSubscribeCall(node)) connectPositions.push(node.getStart(sf));
  });
  if (connectPositions.length === 0) return [`${AUTOMATION_CLI}: runEvents has no connect or subscribe call`];
  const firstConnectPos = Math.min(...connectPositions);
  const idleVars = new Set();
  const idleMatchVars = new Set();
  let guarded = false;

  const recordBinding = (name, init) => {
    if (!ts.isIdentifier(name) || !init) return;
    if (callsIdleSeconds(init)) idleVars.add(name.text);
    if (usesIdleCheck(init, idleCheckName)) idleMatchVars.add(name.text);
  };

  const walk = (stmt, idleAbsentEnclosing) => {
    if (stmt.getStart(sf) >= firstConnectPos) return;
    if (ts.isFunctionLike(stmt) || ts.isClassLike(stmt)) return;
    if (ts.isBlock(stmt)) {
      for (const child of stmt.statements) walk(child, idleAbsentEnclosing);
      return;
    }
    if (ts.isTryStatement(stmt)) {
      walk(stmt.tryBlock, idleAbsentEnclosing);
      return;
    }
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) recordBinding(decl.name, decl.initializer);
      return;
    }
    if (ts.isExpressionStatement(stmt)) {
      const expr = unwrap(stmt.expression);
      if (expr && ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
        recordBinding(expr.left, expr.right);
      }
      return;
    }
    if (ts.isIfStatement(stmt)) {
      const conjuncts = splitConjuncts(stmt.expression);
      const hasMatch = conjuncts.some((part) => isIdleEventMatch(part, idleMatchVars, idleCheckName));
      const hasIdleAbsent = conjuncts.some((part) => isIdleAbsent(part, idleVars));
      if (hasMatch && (idleAbsentEnclosing || hasIdleAbsent) && alwaysRefuses(stmt.thenStatement)) {
        guarded = true;
      } else if (!hasMatch && hasIdleAbsent) {
        walk(stmt.thenStatement, true);
      }
    }
  };

  walk(runEventsFn.body, false);
  if (!guarded) {
    return [`${AUTOMATION_CLI}: runEvents must refuse named idle events via isIdleEvent when idle is unset before connecting or subscribing`];
  }
  return [];
}

function wrapRunEvents(body, header = 'import { isIdleEvent } from "./events.ts";') {
  return `${header}\nexport async function runEvents(context, parsed) {\n${body}\n}`;
}

test("ardia events checks isIdleEvent before connecting or subscribing (#20659)", () => {
  const unfixed = wrapRunEvents(`
    let names;
    let idle;
    try {
      names = parsed.lists.get("events") ?? [];
      idle = idleSeconds(parsed.values.get("idle"));
    } catch (error) {
      context.complain(error.message);
      return 1;
    }
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.ok(checkRunEvents(unfixed).length > 0);

  const shadowedImport = wrapRunEvents(
    `
      let names = ["user.idle"];
      let idle;
      try {
        idle = idleSeconds(parsed.values.get("idle"));
        const waits = names.find(isIdleEvent);
        if (waits !== undefined && idle === undefined) throw new EventsRefused(waits);
      } catch (error) {
        return 1;
      }
      await withSession(undefined, async (session) => {
        await session.call("subscribe", { events: names });
      });
      return 0;
    `,
    "function isIdleEvent(name) { return false; }",
  );
  assert.ok(checkRunEvents(shadowedImport).length > 0);

  const afterConnect = wrapRunEvents(`
    let names = ["user.idle"];
    let idle = idleSeconds(parsed.values.get("idle"));
    await withSession(undefined, async (session) => {
      const waits = names.find(isIdleEvent);
      if (waits !== undefined && idle === undefined) throw new EventsRefused(waits);
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.ok(checkRunEvents(afterConnect).length > 0);

  const inCatch = wrapRunEvents(`
    let names = ["user.idle"];
    let idle;
    try {
      idle = idleSeconds(parsed.values.get("idle"));
    } catch (error) {
      const waits = names.find(isIdleEvent);
      if (waits !== undefined && idle === undefined) throw new EventsRefused(waits);
      return 1;
    }
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.ok(checkRunEvents(inCatch).length > 0);

  const noRefusal = wrapRunEvents(`
    let names = ["user.idle"];
    let idle = idleSeconds(parsed.values.get("idle"));
    const waits = names.find(isIdleEvent);
    if (waits !== undefined && idle === undefined) {
      context.complain(waits);
    }
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.ok(checkRunEvents(noRefusal).length > 0);

  const wrongOperator = wrapRunEvents(`
    let names = ["user.idle"];
    let idle = idleSeconds(parsed.values.get("idle"));
    const waits = names.find(isIdleEvent);
    if (waits !== undefined || idle === undefined) throw new EventsRefused(waits);
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.ok(checkRunEvents(wrongOperator).length > 0);

  const invertedEventCheck = wrapRunEvents(`
    let names = ["user.idle"];
    let idle = idleSeconds(parsed.values.get("idle"));
    const waits = names.find(isIdleEvent);
    if (waits === undefined && idle === undefined) throw new EventsRefused(waits);
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.ok(checkRunEvents(invertedEventCheck).length > 0);

  const missingIdleCheck = wrapRunEvents(`
    let names = ["user.idle"];
    let idle = idleSeconds(parsed.values.get("idle"));
    const waits = names.find(isIdleEvent);
    if (waits !== undefined) throw new EventsRefused(waits);
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.ok(checkRunEvents(missingIdleCheck).length > 0);

  const inlineSomeReturn = wrapRunEvents(`
    let names = ["user.idle"];
    let idle = idleSeconds(parsed.values.get("idle"));
    if (idle === undefined && names.some(isIdleEvent)) {
      context.complain("x");
      return 1;
    }
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.deepEqual(checkRunEvents(inlineSomeReturn), []);

  const nestedIf = wrapRunEvents(`
    let names = ["user.idle"];
    let idle = idleSeconds(parsed.values.get("idle"));
    if (idle === undefined) {
      const w = names.find(isIdleEvent);
      if (w !== undefined) throw new EventsRefused(w);
    }
    await withSession(undefined, async (session) => {
      await session.call("subscribe", { events: names });
    });
    return 0;
  `);
  assert.deepEqual(checkRunEvents(nestedIf), []);

  const missingUserActive = `
    export const TAB_IDLE_EVENTS = ["tab.idle", "tab.resumed"];
    export const USER_IDLE_EVENTS = ["user.idle"];
    export function isIdleEvent(name) {
      return TAB_IDLE_EVENTS.includes(name) || USER_IDLE_EVENTS.includes(name);
    }
  `;
  assert.ok(checkIdleEventsDef(missingUserActive).length > 0);

  const onlyTabIdle = `
    export const TAB_IDLE_EVENTS = ["tab.idle", "tab.resumed"];
    export const USER_IDLE_EVENTS = ["user.idle", "user.active"];
    export function isIdleEvent(name) {
      return TAB_IDLE_EVENTS.includes(name);
    }
  `;
  assert.ok(checkIdleEventsDef(onlyTabIdle).length > 0);

  assert.deepEqual(checkIdleEventsDef(read(EVENTS_FILE)), []);
  assert.deepEqual(checkRunEvents(read(AUTOMATION_CLI)), []);
});
