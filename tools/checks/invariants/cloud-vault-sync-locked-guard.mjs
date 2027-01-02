import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const CONTROLLER_FILE = "plugins/cloud-vault/src/controller.ts";

function parseSource(source) {
  return ts.createSourceFile(CONTROLLER_FILE, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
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

function isThisProp(node, name) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isPropertyAccessExpression(expr) && expr.expression.kind === ts.SyntaxKind.ThisKeyword && expr.name.text === name);
}

function isThisCall(node, name) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isCallExpression(expr) && isThisProp(expr.expression, name));
}

function staticString(node) {
  const expr = unwrap(node);
  return expr && (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) ? expr.text : null;
}

function findControllerMethods(source) {
  const sf = parseSource(source);
  const methods = new Map();
  visit(sf, (node) => {
    if (!ts.isClassDeclaration(node) || node.name?.text !== "Controller") return;
    for (const member of node.members) {
      if (ts.isMethodDeclaration(member) && ts.isIdentifier(member.name) && member.body) {
        methods.set(member.name.text, member);
      }
    }
  });
  return methods;
}

function thrownPlainErrorMessage(node) {
  let message = null;
  visit(node, (child) => {
    if (message !== null || !ts.isThrowStatement(child) || !child.expression) return;
    const expr = unwrap(child.expression);
    if (!expr || !ts.isNewExpression(expr)) return;
    const ctor = unwrap(expr.expression);
    if (!ctor || !ts.isIdentifier(ctor) || ctor.text !== "Error") return;
    const firstArg = expr.arguments?.[0];
    message = firstArg ? staticString(firstArg) : null;
  });
  return message;
}

function isNegatedThisVault(expr) {
  const node = unwrap(expr);
  return Boolean(node && ts.isPrefixUnaryExpression(node) && node.operator === ts.SyntaxKind.ExclamationToken && isThisProp(node.operand, "vault"));
}

function isNegatedUnlockedCheck(expr) {
  const node = unwrap(expr);
  if (!node || !ts.isPrefixUnaryExpression(node) || node.operator !== ts.SyntaxKind.ExclamationToken) return false;
  const operand = unwrap(node.operand);
  if (isThisCall(operand, "unlockedNow")) return true;
  if (operand && ts.isPropertyAccessExpression(operand) && operand.name.text === "unlocked" && isThisProp(operand.expression, "vault")) return true;
  return false;
}

function returnsThisStarting(node) {
  let found = false;
  visit(node, (child) => {
    if (ts.isReturnStatement(child) && child.expression && isThisProp(child.expression, "starting")) found = true;
  });
  return found;
}

function checkStartMethod(startMethod) {
  const issues = [];
  let reusesStarting = false;
  let assignsStarting = false;
  let clearsStartingInFinally = false;
  visit(startMethod.body, (node) => {
    if (ts.isIfStatement(node) && isThisProp(node.expression, "starting") && returnsThisStarting(node.thenStatement)) {
      reusesStarting = true;
    }
    if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && isThisProp(node.left, "starting")) {
      const rhs = unwrap(node.right);
      if (rhs && rhs.kind !== ts.SyntaxKind.NullKeyword) assignsStarting = true;
    }
    if (ts.isTryStatement(node) && node.finallyBlock) {
      visit(node.finallyBlock, (inner) => {
        if (
          ts.isBinaryExpression(inner) &&
          inner.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
          isThisProp(inner.left, "starting") &&
          unwrap(inner.right)?.kind === ts.SyntaxKind.NullKeyword
        ) {
          clearsStartingInFinally = true;
        }
      });
    }
  });
  if (!reusesStarting) issues.push(`${CONTROLLER_FILE}: Controller.start() must reuse an in-flight this.starting promise`);
  if (!assignsStarting) issues.push(`${CONTROLLER_FILE}: Controller.start() must track its in-flight restore promise on this.starting`);
  if (!clearsStartingInFinally) issues.push(`${CONTROLLER_FILE}: Controller.start() must clear this.starting in a finally block`);
  return issues;
}

function checkSyncMethod(syncMethod) {
  const issues = [];
  let runCall = null;
  let preRunUnlockedNowPos = -1;
  visit(syncMethod.body, (node) => {
    if (!runCall && isThisCall(node, "run")) runCall = node;
    if (isThisCall(node, "unlockedNow") && preRunUnlockedNowPos === -1) preRunUnlockedNowPos = node.getStart();
  });
  if (!runCall) return [`${CONTROLLER_FILE}: Controller.sync() must execute through this.run(...)`];
  if (preRunUnlockedNowPos === -1 || preRunUnlockedNowPos > runCall.getStart()) {
    issues.push(`${CONTROLLER_FILE}: Controller.sync() must call this.unlockedNow() before this.run(...) so touch() cannot revive an idle vault`);
  }
  const callback = runCall.arguments[1] ? unwrap(runCall.arguments[1]) : null;
  if (!callback || (!ts.isArrowFunction(callback) && !ts.isFunctionExpression(callback))) {
    return [...issues, `${CONTROLLER_FILE}: Controller.sync() must pass a callback to this.run(...)`];
  }
  let awaitStartingPos = -1;
  let signedOutGuardPos = -1;
  let lockedGuardPos = -1;
  let syncQuietlyPos = -1;
  visit(callback.body, (node) => {
    if (ts.isAwaitExpression(node) && isThisProp(node.expression, "starting") && awaitStartingPos === -1) {
      awaitStartingPos = node.getStart();
    }
    if (ts.isIfStatement(node)) {
      if (isNegatedThisVault(node.expression) && thrownPlainErrorMessage(node.thenStatement) === "sign in first" && signedOutGuardPos === -1) {
        signedOutGuardPos = node.getStart();
      }
      if (isNegatedUnlockedCheck(node.expression) && thrownPlainErrorMessage(node.thenStatement) === "unlock Cloud Vault first" && lockedGuardPos === -1) {
        lockedGuardPos = node.getStart();
      }
    }
    if (isThisCall(node, "syncQuietly") && syncQuietlyPos === -1) {
      syncQuietlyPos = node.getStart();
    }
  });
  if (awaitStartingPos === -1) issues.push(`${CONTROLLER_FILE}: Controller.sync() must await this.starting before checking vault state`);
  if (signedOutGuardPos === -1) issues.push(`${CONTROLLER_FILE}: Controller.sync() must throw plain Error("sign in first") when !this.vault`);
  if (lockedGuardPos === -1) issues.push(`${CONTROLLER_FILE}: Controller.sync() must throw plain Error("unlock Cloud Vault first") when the vault is locked`);
  if (syncQuietlyPos === -1) issues.push(`${CONTROLLER_FILE}: Controller.sync() must delegate to this.syncQuietly() when unlocked`);
  if (awaitStartingPos !== -1 && signedOutGuardPos !== -1 && awaitStartingPos > signedOutGuardPos) {
    issues.push(`${CONTROLLER_FILE}: Controller.sync() must await this.starting before checking !this.vault`);
  }
  if (signedOutGuardPos !== -1 && lockedGuardPos !== -1 && signedOutGuardPos > lockedGuardPos) {
    issues.push(`${CONTROLLER_FILE}: Controller.sync() must check !this.vault before checking unlocked state`);
  }
  if (lockedGuardPos !== -1 && syncQuietlyPos !== -1 && lockedGuardPos > syncQuietlyPos) {
    issues.push(`${CONTROLLER_FILE}: Controller.sync() must check unlocked state before calling this.syncQuietly()`);
  }
  return issues;
}

function checkControllerSource(source) {
  const methods = findControllerMethods(source);
  const startMethod = methods.get("start");
  const syncMethod = methods.get("sync");
  if (!startMethod) return [`${CONTROLLER_FILE}: missing Controller.start()`];
  if (!syncMethod) return [`${CONTROLLER_FILE}: missing Controller.sync()`];
  return [...checkStartMethod(startMethod), ...checkSyncMethod(syncMethod)];
}

test("cloud-vault Sync Now waits for startup restore, locks idle vaults, and explains signed-out/locked states (#20930)", () => {
  assert.deepEqual(checkControllerSource(read(CONTROLLER_FILE)), []);

  const valid = `
    export class Controller {
      private starting: Promise<void> | null = null;
      start(): Promise<void> {
        if (this.starting) return this.starting;
        let settled = false;
        const running = (async () => {
          try {
            await this.deps.storage.get("settings");
          } finally {
            settled = true;
            this.starting = null;
          }
        })();
        if (!settled) this.starting = running;
        return running;
      }
      sync(): Promise<void | null> {
        this.unlockedNow();
        return this.run("Syncing", async () => {
          if (this.starting) await this.starting;
          if (!this.vault) throw new Error("sign in first");
          if (!this.unlockedNow()) throw new Error("unlock Cloud Vault first");
          await this.syncQuietly();
        });
      }
    }
  `;
  assert.deepEqual(checkControllerSource(valid), []);

  const invalidFixtures = [
    `export class Controller {
      async start() { await this.deps.storage.get("settings"); }
      sync() { return this.run("Syncing", () => this.syncQuietly()); }
    }`,
    `export class Controller {
      private starting: Promise<void> | null = null;
      start() { if (this.starting) return this.starting; const r = (async () => { try {} finally { this.starting = null; } })(); this.starting = r; return r; }
      sync() {
        return this.run("Syncing", async () => {
          if (this.starting) await this.starting;
          if (!this.vault) throw new Error("sign in first");
          if (!this.vault.unlocked) throw new Error("unlock Cloud Vault first");
          await this.syncQuietly();
        });
      }
    }`,
    `export class Controller {
      private starting: Promise<void> | null = null;
      start() { if (this.starting) return this.starting; const r = (async () => { try {} finally { this.starting = null; } })(); this.starting = r; return r; }
      sync() {
        this.unlockedNow();
        return this.run("Syncing", async () => {
          if (!this.vault) throw new Error("sign in first");
          if (this.starting) await this.starting;
          if (!this.unlockedNow()) throw new Error("unlock Cloud Vault first");
          await this.syncQuietly();
        });
      }
    }`,
    `export class Controller {
      private starting: Promise<void> | null = null;
      start() { if (this.starting) return this.starting; const r = (async () => { try {} finally { this.starting = null; } })(); this.starting = r; return r; }
      sync() {
        this.unlockedNow();
        return this.run("Syncing", async () => {
          if (this.starting) await this.starting;
          if (!this.vault) throw new Error("sign in first");
          if (!this.unlockedNow()) throw new LockedError("unlock Cloud Vault first");
          await this.syncQuietly();
        });
      }
    }`,
    `export class Controller {
      private starting: Promise<void> | null = null;
      start() {
        if (this.starting) return this.starting;
        this.starting = Promise.resolve();
        return this.starting;
      }
      sync() {
        this.unlockedNow();
        return this.run("Syncing", async () => {
          if (this.starting) await this.starting;
          if (!this.vault) throw new Error("sign in first");
          if (!this.unlockedNow()) throw new Error("unlock Cloud Vault first");
          await this.syncQuietly();
        });
      }
    }`,
    `export class Controller {
      private starting: Promise<void> | null = null;
      start() {
        const r = (async () => { try {} finally { this.starting = null; } })();
        this.starting = r;
        return r;
      }
      sync() {
        this.unlockedNow();
        return this.run("Syncing", async () => {
          if (this.starting) await this.starting;
          if (!this.vault) throw new Error("sign in first");
          if (!this.unlockedNow()) throw new Error("unlock Cloud Vault first");
          await this.syncQuietly();
        });
      }
    }`,
  ];
  for (const fixture of invalidFixtures) {
    assert.ok(checkControllerSource(fixture).length > 0, fixture);
  }
});
