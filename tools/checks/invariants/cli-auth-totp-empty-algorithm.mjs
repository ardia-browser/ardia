import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const TOTP_FILE = "plugins/cli/ts/src/browse/auth/totp.ts";

function parseSource(source) {
  return ts.createSourceFile(TOTP_FILE, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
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

function unwrapUp(node) {
  let current = node;
  while (
    current.parent &&
    (ts.isParenthesizedExpression(current.parent) ||
      ts.isNonNullExpression(current.parent) ||
      ts.isAsExpression(current.parent) ||
      ts.isSatisfiesExpression?.(current.parent) ||
      ts.isTypeAssertionExpression?.(current.parent))
  ) {
    current = current.parent;
  }
  return current;
}

function stripTrimDown(node) {
  const expr = unwrap(node);
  if (
    expr &&
    ts.isCallExpression(expr) &&
    expr.arguments.length === 0 &&
    ts.isPropertyAccessExpression(expr.expression) &&
    expr.expression.name.text === "trim"
  ) {
    return unwrap(expr.expression.expression);
  }
  return expr;
}

function skipTrimUp(node) {
  let current = unwrapUp(node);
  while (
    current.parent &&
    ts.isPropertyAccessExpression(current.parent) &&
    current.parent.expression === current &&
    current.parent.name.text === "trim" &&
    current.parent.parent &&
    ts.isCallExpression(current.parent.parent) &&
    current.parent.parent.expression === current.parent &&
    current.parent.parent.arguments.length === 0
  ) {
    current = unwrapUp(current.parent.parent);
  }
  return current;
}

function visit(node, fn) {
  fn(node);
  ts.forEachChild(node, (child) => visit(child, fn));
}

function staticString(node) {
  const expr = unwrap(node);
  return expr && (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) ? expr.text : null;
}

function isNullLiteral(node) {
  const expr = unwrap(node);
  return Boolean(expr && expr.kind === ts.SyntaxKind.NullKeyword);
}

function isUndefinedExpr(node) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isIdentifier(expr) && expr.text === "undefined");
}

function isEmptyStringLiteral(node) {
  return staticString(node) === "";
}

function isZeroLiteral(node) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isNumericLiteral(expr) && Number(expr.text) === 0);
}

function isOneLiteral(node) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isNumericLiteral(expr) && Number(expr.text) === 1);
}

function isPositiveNumberLiteral(node) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isNumericLiteral(expr) && Number(expr.text) > 0);
}

function isNonNegativeNumberLiteral(node) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isNumericLiteral(expr) && Number(expr.text) >= 0);
}

function isEmptyOrNullish(node) {
  return isEmptyStringLiteral(node) || isNullLiteral(node) || isUndefinedExpr(node);
}

function isValidAlgorithmDefault(node) {
  return Boolean(node) && !isEmptyOrNullish(node);
}

function isQueryGetCall(node, key) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr) || expr.arguments.length !== 1) return false;
  if (staticString(expr.arguments[0]) !== key) return false;
  const callee = unwrap(expr.expression);
  return Boolean(callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "get");
}

function matchesWithTrim(node, pred) {
  return pred(unwrap(node)) || pred(stripTrimDown(node));
}

function isLengthOf(node, pred) {
  const expr = unwrap(node);
  return Boolean(
    expr &&
      ts.isPropertyAccessExpression(expr) &&
      expr.name.text === "length" &&
      matchesWithTrim(expr.expression, pred),
  );
}

function isLengthLessThanPositive(node, pred) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.LessThanToken) {
    return isLengthOf(expr.left, pred) && isPositiveNumberLiteral(expr.right);
  }
  if (op === ts.SyntaxKind.LessThanEqualsToken) {
    return isLengthOf(expr.left, pred) && isNonNegativeNumberLiteral(expr.right);
  }
  if (op === ts.SyntaxKind.GreaterThanToken) {
    return isPositiveNumberLiteral(expr.left) && isLengthOf(expr.right, pred);
  }
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) {
    return isNonNegativeNumberLiteral(expr.left) && isLengthOf(expr.right, pred);
  }
  return false;
}

function checkConditionDirection(node, pred) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (matchesWithTrim(expr, pred) || isLengthOf(expr, pred)) return "nonempty";
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    const inner = checkConditionDirection(expr.operand, pred);
    if (inner === "nonempty") return "empty";
    if (inner === "empty") return "nonempty";
    return null;
  }
  if (ts.isBinaryExpression(expr)) {
    const op = expr.operatorToken.kind;
    if (op === ts.SyntaxKind.AmpersandAmpersandToken) {
      const left = checkConditionDirection(expr.left, pred);
      const right = checkConditionDirection(expr.right, pred);
      if (left === "nonempty" || right === "nonempty") return "nonempty";
      if (left === "empty" && right === "empty") return "empty";
      return null;
    }
    if (op === ts.SyntaxKind.BarBarToken) {
      const left = checkConditionDirection(expr.left, pred);
      const right = checkConditionDirection(expr.right, pred);
      if (left === "empty" || right === "empty") return "empty";
      if (left === "nonempty" && right === "nonempty") return "nonempty";
      return null;
    }
    const equalOp = op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken;
    const notEqualOp = op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken;
    if (equalOp || notEqualOp) {
      const leftIsTarget = matchesWithTrim(expr.left, pred);
      const rightIsTarget = matchesWithTrim(expr.right, pred);
      if ((leftIsTarget && isEmptyStringLiteral(expr.right)) || (rightIsTarget && isEmptyStringLiteral(expr.left))) {
        return equalOp ? "empty" : "nonempty";
      }
      const leftIsLen = isLengthOf(expr.left, pred);
      const rightIsLen = isLengthOf(expr.right, pred);
      if ((leftIsLen && isZeroLiteral(expr.right)) || (rightIsLen && isZeroLiteral(expr.left))) {
        return equalOp ? "empty" : "nonempty";
      }
    }
    if (op === ts.SyntaxKind.GreaterThanToken && isLengthOf(expr.left, pred) && isZeroLiteral(expr.right)) return "nonempty";
    if (op === ts.SyntaxKind.GreaterThanEqualsToken && isLengthOf(expr.left, pred) && isOneLiteral(expr.right)) return "nonempty";
    if (op === ts.SyntaxKind.LessThanToken && isLengthOf(expr.left, pred) && isOneLiteral(expr.right)) return "empty";
    if (op === ts.SyntaxKind.LessThanEqualsToken && isLengthOf(expr.left, pred) && isZeroLiteral(expr.right)) return "empty";
  }
  return null;
}

function isNullishCheck(node, pred) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return matchesWithTrim(expr.operand, pred);
  }
  if (ts.isBinaryExpression(expr)) {
    const op = expr.operatorToken.kind;
    if (op === ts.SyntaxKind.BarBarToken) {
      return isNullishCheck(expr.left, pred) || isNullishCheck(expr.right, pred);
    }
    if (op === ts.SyntaxKind.AmpersandAmpersandToken) {
      return isNullishCheck(expr.left, pred) && isNullishCheck(expr.right, pred);
    }
    if (op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken) {
      const leftIsTarget = matchesWithTrim(expr.left, pred);
      const rightIsTarget = matchesWithTrim(expr.right, pred);
      if (op === ts.SyntaxKind.EqualsEqualsToken) {
        return (
          (leftIsTarget && (isNullLiteral(expr.right) || isUndefinedExpr(expr.right))) ||
          (rightIsTarget && (isNullLiteral(expr.left) || isUndefinedExpr(expr.left)))
        );
      }
      return (leftIsTarget && isNullLiteral(expr.right)) || (rightIsTarget && isNullLiteral(expr.left));
    }
  }
  return false;
}

function isDescendantOf(node, ancestor) {
  let current = node;
  while (current) {
    if (current === ancestor) return true;
    current = current.parent;
  }
  return false;
}

function findEnclosingBlock(node) {
  let current = node.parent;
  while (current && !ts.isBlock(current)) current = current.parent;
  return current ?? null;
}

function isDeclarationPropertyName(node) {
  return Boolean(node.parent && ts.isPropertyAssignment(node.parent) && node.parent.name === node);
}

function isInsideCondition(node, pred, requireValidDefault) {
  let current = node.parent;
  while (current) {
    if (ts.isConditionalExpression(current) && isDescendantOf(node, current.condition)) {
      const dir = checkConditionDirection(current.condition, pred);
      if (dir === "nonempty") {
        return requireValidDefault ? isValidAlgorithmDefault(current.whenFalse) : isEmptyOrNullish(current.whenFalse);
      }
      if (dir === "empty") {
        return requireValidDefault ? isValidAlgorithmDefault(current.whenTrue) : isEmptyOrNullish(current.whenTrue);
      }
    }
    if (ts.isIfStatement(current) && isDescendantOf(node, current.expression)) {
      if (checkConditionDirection(current.expression, pred) !== null) return true;
    }
    if (ts.isStatement(current)) break;
    current = current.parent;
  }
  return false;
}

function isGuardedByEnclosingTernary(node, pred) {
  let current = node.parent;
  while (current) {
    if (ts.isConditionalExpression(current)) {
      const dir = checkConditionDirection(current.condition, pred);
      if (dir === "nonempty" && isDescendantOf(node, current.whenTrue) && isValidAlgorithmDefault(current.whenFalse)) {
        return true;
      }
      if (dir === "empty" && isDescendantOf(node, current.whenFalse) && isValidAlgorithmDefault(current.whenTrue)) {
        return true;
      }
    }
    if (ts.isStatement(current)) break;
    current = current.parent;
  }
  return false;
}

function blockHasEmptyReassign(block, varName, beforePos) {
  const pred = (expr) => Boolean(expr && ts.isIdentifier(expr) && expr.text === varName);
  let guarded = false;
  for (const stmt of block.statements) {
    if (stmt.pos >= beforePos) break;
    if (!ts.isIfStatement(stmt)) continue;
    if (checkConditionDirection(stmt.expression, pred) !== "empty") continue;
    visit(stmt.thenStatement, (child) => {
      if (
        ts.isBinaryExpression(child) &&
        child.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        ts.isIdentifier(child.left) &&
        child.left.text === varName &&
        isValidAlgorithmDefault(child.right)
      ) {
        guarded = true;
      }
    });
  }
  return guarded;
}

function isAlgorithmExprDefaulted(node, pred) {
  let current = skipTrimUp(node);
  while (current.parent) {
    const parent = current.parent;
    if (ts.isBinaryExpression(parent) && parent.left === current) {
      if (parent.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
        return isValidAlgorithmDefault(parent.right);
      }
      if (parent.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken) {
        if (isEmptyStringLiteral(parent.right)) {
          current = skipTrimUp(parent);
          continue;
        }
        return false;
      }
    }
    break;
  }
  if (isGuardedByEnclosingTernary(current, pred)) return true;
  if (isInsideCondition(current, pred, true)) return true;
  return false;
}

function checkAlgorithmVarUses(decl) {
  const varName = decl.name.text;
  const block = findEnclosingBlock(decl);
  if (!block) return false;
  const pred = (expr) => Boolean(expr && ts.isIdentifier(expr) && expr.text === varName);
  let readCount = 0;
  let allGuarded = true;
  visit(block, (node) => {
    if (!ts.isIdentifier(node) || node.text !== varName) return;
    if (node === decl.name) return;
    if (isDeclarationPropertyName(node)) return;
    if (ts.isPropertyAccessExpression(node.parent) && node.parent.name === node) return;
    if (
      ts.isBinaryExpression(node.parent) &&
      node.parent.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
      node.parent.left === node
    ) {
      return;
    }
    readCount += 1;
    if (blockHasEmptyReassign(block, varName, node.pos)) return;
    if (!isAlgorithmExprDefaulted(node, pred)) allGuarded = false;
  });
  return readCount > 0 && allGuarded;
}

function checkAlgorithmCall(call) {
  if (isAlgorithmExprDefaulted(call, (expr) => isQueryGetCall(expr, "algorithm"))) return true;
  let current = skipTrimUp(call);
  if (
    current.parent &&
    ts.isBinaryExpression(current.parent) &&
    current.parent.left === current &&
    current.parent.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken &&
    isEmptyStringLiteral(current.parent.right)
  ) {
    current = skipTrimUp(current.parent);
  }
  if (
    current.parent &&
    ts.isVariableDeclaration(current.parent) &&
    current.parent.initializer === current &&
    ts.isIdentifier(current.parent.name)
  ) {
    return checkAlgorithmVarUses(current.parent);
  }
  return false;
}

function hasNonEmptySecretFallback(node, pred) {
  let current = skipTrimUp(node);
  if (current.parent && ts.isBinaryExpression(current.parent) && current.parent.left === current) {
    const op = current.parent.operatorToken.kind;
    if (op === ts.SyntaxKind.QuestionQuestionToken || op === ts.SyntaxKind.BarBarToken) {
      if (!isEmptyOrNullish(current.parent.right)) return true;
    }
  }
  let bad = false;
  let ancestor = current.parent;
  while (ancestor) {
    if (ts.isConditionalExpression(ancestor)) {
      const dir = checkConditionDirection(ancestor.condition, pred);
      if (dir === "nonempty" && !isEmptyOrNullish(ancestor.whenFalse)) bad = true;
      if (dir === "empty" && !isEmptyOrNullish(ancestor.whenTrue)) bad = true;
    }
    if (ts.isStatement(ancestor)) break;
    ancestor = ancestor.parent;
  }
  return bad;
}

function containsThrow(stmt) {
  let found = false;
  visit(stmt, (node) => {
    if (ts.isThrowStatement(node)) found = true;
  });
  return found;
}

function findFunction(sf, name, requireExport) {
  for (const stmt of sf.statements) {
    if (!ts.isFunctionDeclaration(stmt) || stmt.name?.text !== name || !stmt.body) continue;
    const isExported = Boolean(stmt.modifiers?.some((mod) => mod.kind === ts.SyntaxKind.ExportKeyword));
    if (requireExport && !isExported) continue;
    return stmt;
  }
  return null;
}

function rootIdentifierName(node) {
  let current = unwrap(node);
  while (current) {
    if (ts.isIdentifier(current)) return current.text;
    if (ts.isCallExpression(current)) {
      current = unwrap(current.expression);
      continue;
    }
    if (ts.isPropertyAccessExpression(current) || ts.isElementAccessExpression(current)) {
      current = unwrap(current.expression);
      continue;
    }
    return null;
  }
  return null;
}

function hasEmptyGuardInBase32Decode(fn) {
  if (!fn || fn.parameters.length === 0 || !ts.isIdentifier(fn.parameters[0].name)) return false;
  const stringVars = new Set([fn.parameters[0].name.text]);
  const outVars = new Set();
  visit(fn.body, (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
      const root = rootIdentifierName(node.initializer);
      if (root && stringVars.has(root)) stringVars.add(node.name.text);
      const init = unwrap(node.initializer);
      if (init && ts.isArrayLiteralExpression(init) && init.elements.length === 0) outVars.add(node.name.text);
    }
    if (ts.isReturnStatement(node) && node.expression) {
      const expr = unwrap(node.expression);
      if (
        expr &&
        ts.isCallExpression(expr) &&
        expr.arguments.length === 1 &&
        ts.isPropertyAccessExpression(expr.expression) &&
        isIdentifierNamed(expr.expression.expression, "Buffer") &&
        expr.expression.name.text === "from"
      ) {
        const arg = unwrap(expr.arguments[0]);
        if (arg && ts.isIdentifier(arg)) outVars.add(arg.text);
      }
    }
  });
  let guarded = false;
  const isStringVar = (expr) => Boolean(expr && ts.isIdentifier(expr) && stringVars.has(expr.text));
  const isOutVar = (expr) => Boolean(expr && ts.isIdentifier(expr) && outVars.has(expr.text));
  visit(fn.body, (node) => {
    if (!ts.isIfStatement(node) || !containsThrow(node.thenStatement)) return;
    if (checkConditionDirection(node.expression, isStringVar) === "empty") guarded = true;
    if (isLengthLessThanPositive(node.expression, isOutVar)) guarded = true;
  });
  return guarded;
}

function isIdentifierNamed(node, name) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isIdentifier(expr) && expr.text === name);
}

function checkParseSeed(source) {
  const sf = parseSource(source);
  const target = findFunction(sf, "parseSeed", true);
  if (!target) return [`${TOTP_FILE}: missing exported parseSeed function`];

  const issues = [];
  const algorithmCalls = [];
  visit(target.body, (node) => {
    if (isQueryGetCall(node, "algorithm")) algorithmCalls.push(node);
  });
  if (algorithmCalls.length === 0) {
    issues.push(`${TOTP_FILE}: parseSeed must read algorithm from url.searchParams`);
  }
  for (const call of algorithmCalls) {
    if (!checkAlgorithmCall(call)) {
      issues.push(`${TOTP_FILE}: parseSeed must default empty algorithm= values instead of bare ??`);
    }
  }

  const secretCalls = [];
  visit(target.body, (node) => {
    if (isQueryGetCall(node, "secret")) secretCalls.push(node);
  });
  if (secretCalls.length === 0) {
    issues.push(`${TOTP_FILE}: parseSeed must read secret from url.searchParams`);
    return issues;
  }

  const secretVars = new Set();
  const coalescedNullToEmpty = new Set();
  for (const call of secretCalls) {
    if (hasNonEmptySecretFallback(call, (expr) => isQueryGetCall(expr, "secret"))) {
      issues.push(`${TOTP_FILE}: parseSeed must not fall back to a non-empty default secret`);
    }
    let current = skipTrimUp(call);
    let coalesced = false;
    if (
      current.parent &&
      ts.isBinaryExpression(current.parent) &&
      current.parent.left === current &&
      current.parent.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken &&
      isEmptyStringLiteral(current.parent.right)
    ) {
      coalesced = true;
      current = skipTrimUp(current.parent);
    }
    if (
      current.parent &&
      ts.isVariableDeclaration(current.parent) &&
      current.parent.initializer === current &&
      ts.isIdentifier(current.parent.name)
    ) {
      const varName = current.parent.name.text;
      secretVars.add(varName);
      if (coalesced) coalescedNullToEmpty.add(varName);
      const block = findEnclosingBlock(current.parent);
      if (block) {
        visit(block, (node) => {
          if (!ts.isIdentifier(node) || node.text !== varName || node === current.parent.name) return;
          if (isDeclarationPropertyName(node)) return;
          if (ts.isPropertyAccessExpression(node.parent) && node.parent.name === node) return;
          if (hasNonEmptySecretFallback(node, (expr) => isIdentifierNamed(expr, varName))) {
            issues.push(`${TOTP_FILE}: parseSeed must not fall back to a non-empty default secret`);
          }
        });
      }
    }
  }

  const isSecretRef = (expr) => {
    const inner = unwrap(expr);
    if (!inner) return false;
    if (isQueryGetCall(inner, "secret")) return true;
    if (ts.isIdentifier(inner) && secretVars.has(inner.text)) return true;
    return false;
  };
  const isCoalescedSecretRef = (expr) => {
    const inner = unwrap(expr);
    return Boolean(inner && ts.isIdentifier(inner) && coalescedNullToEmpty.has(inner.text));
  };

  let throwsOnNullSecret = false;
  let throwsOnEmptySecret = false;
  visit(target.body, (node) => {
    if (!ts.isIfStatement(node) || !containsThrow(node.thenStatement)) return;
    if (isNullishCheck(node.expression, isSecretRef)) throwsOnNullSecret = true;
    if (checkConditionDirection(node.expression, isSecretRef) === "empty") {
      throwsOnEmptySecret = true;
      if (isNullishCheck(node.expression, isCoalescedSecretRef) || checkConditionDirection(node.expression, isCoalescedSecretRef) === "empty") {
        throwsOnNullSecret = true;
      }
    }
  });

  if (!throwsOnNullSecret) {
    issues.push(`${TOTP_FILE}: parseSeed must reject a missing secret`);
  }

  if (!throwsOnEmptySecret) {
    let callsGuardedDecode = false;
    const decodeFn = findFunction(sf, "base32Decode", false);
    if (hasEmptyGuardInBase32Decode(decodeFn)) {
      visit(target.body, (node) => {
        if (
          ts.isCallExpression(node) &&
          isIdentifierNamed(node.expression, "base32Decode") &&
          node.arguments.length >= 1 &&
          isSecretRef(node.arguments[0])
        ) {
          callsGuardedDecode = true;
        }
      });
    }
    if (!callsGuardedDecode) {
      issues.push(`${TOTP_FILE}: parseSeed must reject an empty secret`);
    }
  }

  return issues;
}

function makeFixture({
  decodeEmptyGuard = 'if (clean === "") throw new BrowseError("The TOTP secret is empty", null, "bad_totp");',
  decodeLengthGuard = 'if (out.length < 10) throw new BrowseError("The TOTP secret is too short", null, "bad_totp");',
  secretLine = 'const secret = url.searchParams.get("secret");',
  secretGuard = 'if (secret === null) throw new BrowseError("The otpauth:// link has no secret", null, "bad_totp");',
  algorithmLine = 'const algorithm = (url.searchParams.get("algorithm") || "SHA1").toUpperCase();',
  secretArg = "secret",
} = {}) {
  return [
    "export function base32Decode(text: string): Buffer {",
    '  const clean = text.replace(/[\\s-]/gu, "").replace(/=+$/u, "").toUpperCase();',
    `  ${decodeEmptyGuard}`,
    "  const out: number[] = [];",
    `  ${decodeLengthGuard}`,
    "  return Buffer.from(out);",
    "}",
    "export function parseSeed(input: string) {",
    "  const url = new URL(input);",
    `  ${secretLine}`,
    `  ${secretGuard}`,
    `  ${algorithmLine}`,
    '  if (!Object.hasOwn(ALGORITHMS, algorithm)) throw new BrowseError("bad", null, "bad_totp");',
    `  return { secret: base32Decode(${secretArg}), digits: 6, period: 30, algorithm };`,
    "}",
  ].join("\n");
}

test("cli parseSeed defaults empty algorithm query params while keeping secret required (#20716)", () => {
  assert.deepEqual(checkParseSeed(read(TOTP_FILE)), []);
});

test("cli parseSeed empty-algorithm invariant accepts valid empty-string checks and rejects bare ?? or defaulted secrets", () => {
  assert.deepEqual(checkParseSeed(makeFixture()), []);
  assert.deepEqual(
    checkParseSeed(
      makeFixture({
        algorithmLine: 'const raw = url.searchParams.get("algorithm"); const algorithm = (raw && raw !== "" ? raw : "SHA1").toUpperCase();',
      }),
    ),
    [],
  );
  assert.deepEqual(
    checkParseSeed(
      makeFixture({
        algorithmLine: 'let raw = url.searchParams.get("algorithm"); if (!raw) raw = "SHA1"; const algorithm = raw.toUpperCase();',
      }),
    ),
    [],
  );
  assert.deepEqual(
    checkParseSeed(
      makeFixture({
        algorithmLine: 'const algorithm = (url.searchParams.get("algorithm")?.trim() || "SHA1").toUpperCase();',
      }),
    ),
    [],
  );
  assert.deepEqual(
    checkParseSeed(
      makeFixture({
        algorithmLine: 'const algorithm = ((url.searchParams.get("algorithm") ?? "") || "SHA1").toUpperCase();',
      }),
    ),
    [],
  );
  assert.deepEqual(
    checkParseSeed(
      makeFixture({
        decodeEmptyGuard: "",
        decodeLengthGuard: "",
        secretGuard: 'if (!secret) throw new BrowseError("The otpauth:// link has no secret", null, "bad_totp");',
      }),
    ),
    [],
  );

  const badCases = [
    ["bare ??", { algorithmLine: 'const algorithm = (url.searchParams.get("algorithm") ?? "SHA1").toUpperCase();' }, "algorithm"],
    [
      "local var with bare ??",
      { algorithmLine: 'const raw = url.searchParams.get("algorithm"); const algorithm = (raw ?? "SHA1").toUpperCase();' },
      "algorithm",
    ],
    ["unguarded algorithm", { algorithmLine: 'const algorithm = (url.searchParams.get("algorithm")!).toUpperCase();' }, "algorithm"],
    ["empty fallback || ''", { algorithmLine: 'const algorithm = (url.searchParams.get("algorithm") || "").toUpperCase();' }, "algorithm"],
    ["null fallback || null", { algorithmLine: 'const algorithm = url.searchParams.get("algorithm") || null;' }, "algorithm"],
    ["defaulted secret with ||", { secretLine: 'const secret = url.searchParams.get("secret") || "GEZDGNBVGY3TQOJQ";' }, "secret"],
    ["defaulted secret with ??", { secretLine: 'const secret = url.searchParams.get("secret") ?? "GEZDGNBVGY3TQOJQ";' }, "secret"],
    ["local secret defaulted at use site", { secretArg: 'secret || "GEZDGNBVGY3TQOJQ"' }, "secret"],
    ["missing null-secret guard", { secretGuard: "" }, "secret"],
    [
      "missing empty-secret guard in parseSeed and base32Decode",
      { decodeEmptyGuard: "", decodeLengthGuard: "" },
      "secret",
    ],
  ];

  for (const [label, overrides, expected] of badCases) {
    const issues = checkParseSeed(makeFixture(overrides));
    assert.ok(
      issues.some((msg) => msg.includes(expected)),
      `expected invariant failure mentioning ${expected} for ${label}, got: ${issues.join("\n")}`,
    );
  }

  const missingExport = checkParseSeed("function parseSeed() {}");
  assert.ok(missingExport.some((msg) => msg.includes("parseSeed")), missingExport.join("\n"));
});
