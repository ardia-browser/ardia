import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const TOTP_FILE = "plugins/cloud-vault/src/totp.ts";
const OPTIONAL_PARAMS = ["algorithm", "digits", "period"];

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

function isEmptyOrNullish(node) {
  return isEmptyStringLiteral(node) || isNullLiteral(node) || isUndefinedExpr(node);
}

function isValidOptionalDefault(node, param) {
  if (isUndefinedExpr(node) || isEmptyStringLiteral(node)) return false;
  if (isNullLiteral(node)) return param === "algorithm";
  return true;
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

function isInsideCondition(node, pred, param, requireOptionalDefault) {
  let current = node.parent;
  while (current) {
    if (ts.isConditionalExpression(current) && isDescendantOf(node, current.condition)) {
      const dir = checkConditionDirection(current.condition, pred);
      if (dir === "nonempty") {
        return requireOptionalDefault ? isValidOptionalDefault(current.whenFalse, param) : isEmptyOrNullish(current.whenFalse);
      }
      if (dir === "empty") {
        return requireOptionalDefault ? isValidOptionalDefault(current.whenTrue, param) : isEmptyOrNullish(current.whenTrue);
      }
    }
    if (ts.isIfStatement(current) && isDescendantOf(node, current.expression)) {
      const dir = checkConditionDirection(current.expression, pred);
      if (dir !== null) return true;
    }
    if (ts.isStatement(current)) break;
    current = current.parent;
  }
  return false;
}

function isGuardedByEnclosingTernary(node, pred, param) {
  let current = node.parent;
  while (current) {
    if (ts.isConditionalExpression(current)) {
      const dir = checkConditionDirection(current.condition, pred);
      if (dir === "nonempty" && isDescendantOf(node, current.whenTrue) && isValidOptionalDefault(current.whenFalse, param)) {
        return true;
      }
      if (dir === "empty" && isDescendantOf(node, current.whenFalse) && isValidOptionalDefault(current.whenTrue, param)) {
        return true;
      }
    }
    if (ts.isStatement(current)) break;
    current = current.parent;
  }
  return false;
}

function blockHasEmptyReassign(block, varName, param, beforePos) {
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
        isValidOptionalDefault(child.right, param)
      ) {
        guarded = true;
      }
    });
  }
  return guarded;
}

function isOptionalExprDefaulted(node, pred, param) {
  let current = skipTrimUp(node);
  while (current.parent) {
    const parent = current.parent;
    if (ts.isBinaryExpression(parent) && parent.left === current) {
      if (parent.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
        return isValidOptionalDefault(parent.right, param);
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
  if (isGuardedByEnclosingTernary(current, pred, param)) return true;
  if (isInsideCondition(current, pred, param, true)) return true;
  return false;
}

function checkOptionalVarUses(decl, param) {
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
    if (blockHasEmptyReassign(block, varName, param, node.pos)) return;
    if (!isOptionalExprDefaulted(node, pred, param)) allGuarded = false;
  });
  return readCount > 0 && allGuarded;
}

function checkOptionalCall(call, param) {
  if (isOptionalExprDefaulted(call, (expr) => isQueryGetCall(expr, param), param)) return true;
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
  if (current.parent && ts.isVariableDeclaration(current.parent) && current.parent.initializer === current && ts.isIdentifier(current.parent.name)) {
    return checkOptionalVarUses(current.parent, param);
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

function isSecretRef(node) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && expr.text === "secret") return true;
  if (ts.isPropertyAccessExpression(expr) && expr.name.text === "secret") return true;
  return false;
}

function containsThrow(stmt) {
  let found = false;
  visit(stmt, (node) => {
    if (ts.isThrowStatement(node)) found = true;
  });
  return found;
}

function hasEmptySecretThrow(body) {
  let found = false;
  visit(body, (node) => {
    if (!ts.isIfStatement(node)) return;
    if (checkConditionDirection(node.expression, isSecretRef) === "empty" && containsThrow(node.thenStatement)) {
      found = true;
    }
  });
  return found;
}

function checkParseTotp(source) {
  const sf = parseSource(source);
  let target = null;
  for (const stmt of sf.statements) {
    if (
      ts.isFunctionDeclaration(stmt) &&
      stmt.name?.text === "parseTotp" &&
      stmt.modifiers?.some((mod) => mod.kind === ts.SyntaxKind.ExportKeyword) &&
      stmt.body
    ) {
      target = stmt;
    }
  }
  if (!target) return [`${TOTP_FILE}: missing exported parseTotp function`];

  const issues = [];
  for (const param of OPTIONAL_PARAMS) {
    const calls = [];
    visit(target.body, (node) => {
      if (isQueryGetCall(node, param)) calls.push(node);
    });
    if (calls.length === 0) {
      issues.push(`${TOTP_FILE}: parseTotp must read ${param} from the otpauth query`);
      continue;
    }
    for (const call of calls) {
      if (!checkOptionalCall(call, param)) {
        issues.push(`${TOTP_FILE}: parseTotp must treat empty ${param} values as defaults instead of bare ??`);
      }
    }
  }

  const secretCalls = [];
  visit(target.body, (node) => {
    if (isQueryGetCall(node, "secret")) secretCalls.push(node);
  });
  if (secretCalls.length === 0) {
    issues.push(`${TOTP_FILE}: parseTotp must read secret from the otpauth query`);
  }
  for (const call of secretCalls) {
    if (hasNonEmptySecretFallback(call, (expr) => isQueryGetCall(expr, "secret"))) {
      issues.push(`${TOTP_FILE}: parseTotp must not fall back to a non-empty default secret`);
    }
    const current = skipTrimUp(call);
    if (current.parent && ts.isVariableDeclaration(current.parent) && current.parent.initializer === current && ts.isIdentifier(current.parent.name)) {
      const varName = current.parent.name.text;
      const block = findEnclosingBlock(current.parent);
      if (block) {
        visit(block, (node) => {
          if (!ts.isIdentifier(node) || node.text !== varName || node === current.parent.name) return;
          if (hasNonEmptySecretFallback(node, (expr) => Boolean(expr && ts.isIdentifier(expr) && expr.text === varName))) {
            issues.push(`${TOTP_FILE}: parseTotp must not fall back to a non-empty default secret`);
          }
        });
      }
    }
  }
  if (!hasEmptySecretThrow(target.body)) {
    issues.push(`${TOTP_FILE}: parseTotp must throw when secret is empty`);
  }
  return issues;
}

function makeFixture({
  algorithmLine = 'const algorithm = algorithmOf(query.get("algorithm") || null);',
  digitsLine = 'const digits = Number(query.get("digits") || "6");',
  periodLine = 'const period = Number(query.get("period") || "30");',
  secretExpr = 'query.get("secret") ?? ""',
  emptySecretGuard = 'if (secret.length === 0) throw new Error("the code has no secret");',
} = {}) {
  return [
    "export function parseTotp(input: string) {",
    "  const query = new Map<string, string>();",
    `  ${algorithmLine}`,
    '  if (!algorithm) throw new Error("the code uses an unsupported algorithm");',
    `  ${digitsLine}`,
    `  ${periodLine}`,
    `  const config = { secret: ${secretExpr}, algorithm, digits, period };`,
    "  const secret = decode(config.secret);",
    `  ${emptySecretGuard}`,
    "  return config;",
    "}",
  ].join("\n");
}

test("cloud-vault parseTotp treats empty algorithm, digits, and period settings as defaults while keeping secret required (#20701)", () => {
  assert.deepEqual(checkParseTotp(read(TOTP_FILE)), []);
});

test("the parseTotp empty-settings invariant accepts valid empty-string checks and rejects bare ?? or defaulted secrets", () => {
  assert.deepEqual(checkParseTotp(makeFixture()), []);
  assert.deepEqual(
    checkParseTotp(
      makeFixture({
        algorithmLine: 'const rawAlg = query.get("algorithm"); const algorithm = algorithmOf(rawAlg && rawAlg !== "" ? rawAlg : null);',
        digitsLine: 'const rawDigits = query.get("digits"); const digits = Number(rawDigits === undefined || rawDigits === "" ? "6" : rawDigits);',
        periodLine: 'const rawPeriod = query.get("period"); const period = Number(rawPeriod ? rawPeriod : "30");',
      }),
    ),
    [],
  );

  const badAlgorithm = checkParseTotp(makeFixture({ algorithmLine: 'const algorithm = algorithmOf(query.get("algorithm") ?? null);' }));
  assert.ok(badAlgorithm.some((msg) => msg.includes("algorithm")), badAlgorithm.join("\n"));

  const badDigits = checkParseTotp(makeFixture({ digitsLine: 'const digits = Number(query.get("digits") ?? "6");' }));
  assert.ok(badDigits.some((msg) => msg.includes("digits")), badDigits.join("\n"));

  const badPeriod = checkParseTotp(makeFixture({ periodLine: 'const period = Number(query.get("period") ?? "30");' }));
  assert.ok(badPeriod.some((msg) => msg.includes("period")), badPeriod.join("\n"));

  const allNullish = checkParseTotp(
    makeFixture({
      algorithmLine: 'const algorithm = algorithmOf(query.get("algorithm") ?? null);',
      digitsLine: 'const digits = Number(query.get("digits") ?? "6");',
      periodLine: 'const period = Number(query.get("period") ?? "30");',
    }),
  );
  assert.ok(allNullish.length >= 3, allNullish.join("\n"));

  const badLocalNullish = checkParseTotp(
    makeFixture({
      digitsLine: 'const rawDigits = query.get("digits"); const digits = Number(rawDigits ?? "6");',
    }),
  );
  assert.ok(badLocalNullish.some((msg) => msg.includes("digits")), badLocalNullish.join("\n"));

  const badUnguardedPeriod = checkParseTotp(makeFixture({ periodLine: 'const period = Number(query.get("period"));' }));
  assert.ok(badUnguardedPeriod.some((msg) => msg.includes("period")), badUnguardedPeriod.join("\n"));

  const badEmptyDigitsFallback = checkParseTotp(makeFixture({ digitsLine: 'const digits = Number(query.get("digits") || "");' }));
  assert.ok(badEmptyDigitsFallback.some((msg) => msg.includes("digits")), badEmptyDigitsFallback.join("\n"));

  const badSecretOr = checkParseTotp(makeFixture({ secretExpr: 'query.get("secret") || "JBSWY3DPEHPK3PXP"' }));
  assert.ok(badSecretOr.some((msg) => msg.includes("secret")), badSecretOr.join("\n"));

  const badSecretNullish = checkParseTotp(makeFixture({ secretExpr: 'query.get("secret") ?? "JBSWY3DPEHPK3PXP"' }));
  assert.ok(badSecretNullish.some((msg) => msg.includes("secret")), badSecretNullish.join("\n"));

  const missingSecretGuard = checkParseTotp(makeFixture({ emptySecretGuard: "" }));
  assert.ok(missingSecretGuard.some((msg) => msg.includes("secret")), missingSecretGuard.join("\n"));

  const missingExport = checkParseTotp("function parseTotp() {}");
  assert.ok(missingExport.some((msg) => msg.includes("missing exported parseTotp")), missingExport.join("\n"));
});
