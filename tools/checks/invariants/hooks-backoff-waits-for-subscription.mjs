import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

function unwrap(node) {
  let current = node;
  while (
    current &&
    (ts.isParenthesizedExpression(current) ||
      ts.isAsExpression(current) ||
      ts.isNonNullExpression(current) ||
      ts.isSatisfiesExpression?.(current) ||
      ts.isTypeAssertionExpression?.(current))
  ) {
    current = current.expression;
  }
  return current;
}

function isThisProp(node, prop) {
  const target = unwrap(node);
  return Boolean(
    target &&
      ts.isPropertyAccessExpression(target) &&
      target.expression.kind === ts.SyntaxKind.ThisKeyword &&
      target.name.text === prop,
  );
}

function isThisCall(node, prop) {
  const target = unwrap(node);
  return Boolean(target && ts.isCallExpression(target) && isThisProp(target.expression, prop));
}

function walk(node, visit) {
  visit(node);
  ts.forEachChild(node, (child) => walk(child, visit));
}

function requiresSubscribed(expr) {
  const target = unwrap(expr);
  if (!target) return false;
  if (isThisProp(target, "subscribed")) return true;
  if (ts.isBinaryExpression(target)) {
    const kind = target.operatorToken.kind;
    if (kind === ts.SyntaxKind.AmpersandAmpersandToken) {
      return requiresSubscribed(target.left) || requiresSubscribed(target.right);
    }
    if (kind === ts.SyntaxKind.EqualsEqualsEqualsToken || kind === ts.SyntaxKind.EqualsEqualsToken) {
      return (
        (isThisProp(target.left, "subscribed") && unwrap(target.right)?.kind === ts.SyntaxKind.TrueKeyword) ||
        (isThisProp(target.right, "subscribed") && unwrap(target.left)?.kind === ts.SyntaxKind.TrueKeyword)
      );
    }
  }
  return false;
}

function guardedBySubscribed(node, boundary) {
  for (let current = node.parent; current && current !== boundary; current = current.parent) {
    if (
      ts.isIfStatement(current) &&
      node.pos >= current.thenStatement.pos &&
      node.end <= current.thenStatement.end &&
      requiresSubscribed(current.expression)
    ) {
      return true;
    }
  }
  return false;
}

function isDelayReset(node, delayName) {
  if (!ts.isBinaryExpression(node) || node.operatorToken.kind !== ts.SyntaxKind.EqualsToken) return false;
  const left = unwrap(node.left);
  return Boolean(left && ts.isIdentifier(left) && left.text === delayName && isThisProp(node.right, "backoffStart"));
}

function isSubscribedAssign(node, value) {
  if (!ts.isBinaryExpression(node) || node.operatorToken.kind !== ts.SyntaxKind.EqualsToken) return false;
  const want = value ? ts.SyntaxKind.TrueKeyword : ts.SyntaxKind.FalseKeyword;
  return isThisProp(node.left, "subscribed") && unwrap(node.right)?.kind === want;
}

function contains(parent, node) {
  return Boolean(parent && node.pos >= parent.pos && node.end <= parent.end);
}

function enclosingBlock(node) {
  for (let current = node.parent; current; current = current.parent) {
    if (ts.isBlock(current)) return current;
  }
  return undefined;
}

function checkServiceBackoff(source) {
  const file = ts.createSourceFile("service.ts", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  let serviceClass;
  walk(file, (node) => {
    if (ts.isClassDeclaration(node) && node.name?.text === "Service") serviceClass = node;
  });
  if (!serviceClass) return ["class Service not found"];

  const methods = new Map();
  for (const member of serviceClass.members) {
    if (ts.isMethodDeclaration(member) && ts.isIdentifier(member.name) && member.body) {
      methods.set(member.name.text, member);
    }
  }
  const connectForever = methods.get("connectForever");
  const serve = methods.get("serve");
  const errors = [];
  if (!connectForever?.body) errors.push("Service.connectForever method body not found");
  if (!serve?.body) errors.push("Service.serve method body not found");
  if (errors.length > 0) return errors;

  let delayName;
  walk(connectForever.body, (node) => {
    if (!delayName && ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && isThisProp(node.initializer, "backoffStart")) {
      delayName = node.name.text;
    }
  });
  if (!delayName) return ["connectForever does not initialize a delay variable from this.backoffStart"];

  let whileStmt;
  walk(connectForever.body, (node) => {
    if (!whileStmt && ts.isWhileStatement(node)) whileStmt = node;
  });
  if (!whileStmt) return ["connectForever reconnect while loop not found"];

  let tryStmt;
  let serveCall;
  walk(whileStmt, (node) => {
    if (tryStmt || !ts.isTryStatement(node)) return;
    let found;
    walk(node.tryBlock, (inner) => {
      if (!found && isThisCall(inner, "serve")) found = inner;
    });
    if (found) {
      tryStmt = node;
      serveCall = found;
    }
  });
  if (!tryStmt || !serveCall) return ["connectForever try block calling this.serve not found"];
  if (!tryStmt.catchClause) errors.push("connectForever try block calling this.serve has no catch clause");
  if (!tryStmt.finallyBlock) errors.push("connectForever try block calling this.serve has no finally block");

  walk(whileStmt, (node) => {
    if (!isDelayReset(node, delayName)) return;
    const inTry = contains(tryStmt.tryBlock, node);
    const inCatch = tryStmt.catchClause && contains(tryStmt.catchClause.block, node);
    if (!inTry && !inCatch) {
      errors.push(`${delayName} reset outside try/catch around this.serve`);
      return;
    }
    if (inTry && node.pos < serveCall.end) {
      errors.push(`${delayName} reset inside try block before this.serve completes`);
    }
    if (!guardedBySubscribed(node, tryStmt)) {
      errors.push(`${delayName} reset is not guarded by this.subscribed`);
    }
  });

  if (tryStmt.catchClause) {
    const catchBlock = tryStmt.catchClause.block;
    const guardedResets = [];
    const pauses = [];
    walk(catchBlock, (node) => {
      if (isDelayReset(node, delayName) && guardedBySubscribed(node, tryStmt.catchClause)) {
        guardedResets.push(node);
      }
      if (isThisCall(node, "pause")) pauses.push(node);
    });
    if (guardedResets.length === 0) {
      errors.push(`catch clause does not reset ${delayName} when this.subscribed is true`);
    } else {
      const firstReset = guardedResets[0];
      for (const pauseCall of pauses) {
        if (firstReset.end > pauseCall.pos) {
          errors.push(`catch clause calls this.pause before resetting ${delayName} for an accepted subscription`);
        }
      }
    }
  }

  if (tryStmt.finallyBlock) {
    const clearsSubscribed = tryStmt.finallyBlock.statements.some(
      (stmt) => ts.isExpressionStatement(stmt) && isSubscribedAssign(stmt.expression, false),
    );
    if (!clearsSubscribed) {
      errors.push("finally block does not directly reset this.subscribed = false");
    }
  }

  const subscribeCalls = [];
  const subscribedTrue = [];
  walk(serve.body, (node) => {
    if (isThisCall(node, "subscribe")) subscribeCalls.push(node);
    if (isSubscribedAssign(node, true)) subscribedTrue.push(node);
  });
  if (subscribeCalls.length === 0) errors.push("serve does not call this.subscribe");
  if (subscribedTrue.length === 0) errors.push("serve does not set this.subscribed = true");

  for (const assign of subscribedTrue) {
    const block = enclosingBlock(assign);
    let awaitedBefore = false;
    if (block) {
      walk(block, (node) => {
        if (ts.isAwaitExpression(node) && isThisCall(node.expression, "subscribe") && node.end <= assign.pos) {
          awaitedBefore = true;
        }
      });
    }
    if (!awaitedBefore) {
      errors.push("serve sets this.subscribed = true without awaiting this.subscribe earlier in the same block");
    }
  }

  return errors;
}

const VALID_SERVICE = `
class Service {
  private async connectForever(): Promise<void> {
    let delay = this.backoffStart;
    while (!this.stopping) {
      const connection = await this.connect(this.socketPath);
      this.subscribed = false;
      try {
        await this.serve(connection);
        if (this.subscribed) delay = this.backoffStart;
      } catch (error) {
        if (this.subscribed) delay = this.backoffStart;
        await this.pause(delay);
        delay = Math.min(delay * 2, this.backoffMax);
      } finally {
        this.subscribed = false;
      }
    }
  }

  private async serve(connection: unknown): Promise<void> {
    if (this.changedFlag) {
      await this.subscribe(connection);
      this.subscribed = true;
    }
  }
}
`;

test("hooks Service only resets retry backoff once a subscription has been accepted (#20671)", () => {
  assert.deepEqual(checkServiceBackoff(read("plugins/cli/ts/src/hooks/service.ts")), []);
});

test("the hooks backoff invariant rejects premature resets and accepts renamed delay variables", () => {
  assert.deepEqual(checkServiceBackoff(VALID_SERVICE), []);
  assert.deepEqual(checkServiceBackoff(VALID_SERVICE.replaceAll("delay", "wait")), []);

  const beforeTry = VALID_SERVICE.replace(
    "this.subscribed = false;\n      try {",
    "delay = this.backoffStart;\n      this.subscribed = false;\n      try {",
  );
  assert.ok(checkServiceBackoff(beforeTry).length > 0, "reset before try");

  const unguardedCatch = VALID_SERVICE.replace(
    "catch (error) {\n        if (this.subscribed) delay = this.backoffStart;",
    "catch (error) {\n        delay = this.backoffStart;",
  );
  assert.ok(checkServiceBackoff(unguardedCatch).length > 0, "unguarded reset in catch");

  const negatedGuard = VALID_SERVICE.replaceAll("if (this.subscribed)", "if (!this.subscribed)");
  assert.ok(checkServiceBackoff(negatedGuard).length > 0, "negated subscribed guard");

  const orGuard = VALID_SERVICE.replaceAll("if (this.subscribed)", "if (this.subscribed || ready)");
  assert.ok(checkServiceBackoff(orGuard).length > 0, "disjunctive subscribed guard");

  const elseBranch = VALID_SERVICE.replace(
    "catch (error) {\n        if (this.subscribed) delay = this.backoffStart;",
    "catch (error) {\n        if (this.subscribed) {} else delay = this.backoffStart;",
  );
  assert.ok(checkServiceBackoff(elseBranch).length > 0, "reset in else branch");

  const finallyOnly = VALID_SERVICE.replace(
    "        if (this.subscribed) delay = this.backoffStart;\n        await this.pause(delay);",
    "        await this.pause(delay);",
  ).replace(
    "      } finally {\n        this.subscribed = false;",
    "      } finally {\n        if (this.subscribed) delay = this.backoffStart;\n        this.subscribed = false;",
  );
  assert.ok(checkServiceBackoff(finallyOnly).length > 0, "reset only in finally");

  const resetAfterPause = VALID_SERVICE.replace(
    "        if (this.subscribed) delay = this.backoffStart;\n        await this.pause(delay);",
    "        await this.pause(delay);\n        if (this.subscribed) delay = this.backoffStart;",
  );
  assert.ok(checkServiceBackoff(resetAfterPause).length > 0, "reset after pause in catch");

  const subscribedTooEarly = VALID_SERVICE.replace(
    "await this.subscribe(connection);\n      this.subscribed = true;",
    "this.subscribed = true;\n      await this.subscribe(connection);",
  );
  assert.ok(checkServiceBackoff(subscribedTooEarly).length > 0, "subscribed set before subscribe");

  const missingFinallyClear = VALID_SERVICE.replace(
    "      } finally {\n        this.subscribed = false;\n      }",
    "      } finally {\n      }",
  );
  assert.ok(checkServiceBackoff(missingFinallyClear).length > 0, "missing finally reset of subscribed");
});
