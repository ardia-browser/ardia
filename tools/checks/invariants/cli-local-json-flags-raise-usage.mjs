import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const LOCAL_FILE = "plugins/cli/ts/src/browse/local.ts";
const DECODER_NAMES = new Set(["loadJson", "decodeJson", "parseConfigJson", "pyLoads", "parseText"]);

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

function stringLiteralText(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function decoderName(call) {
  const callee = unwrap(call.expression);
  if (ts.isIdentifier(callee) && DECODER_NAMES.has(callee.text)) return callee.text;
  if (ts.isPropertyAccessExpression(callee)) {
    const target = unwrap(callee.expression);
    if (ts.isIdentifier(target) && target.text === "JSON" && callee.name.text === "parse") return "JSON.parse";
    if (DECODER_NAMES.has(callee.name.text)) return callee.name.text;
  }
  if (ts.isElementAccessExpression(callee)) {
    const target = unwrap(callee.expression);
    const key = stringLiteralText(callee.argumentExpression);
    if (ts.isIdentifier(target) && target.text === "JSON" && key === "parse") return "JSON.parse";
    if (key !== null && DECODER_NAMES.has(key)) return key;
  }
  return null;
}

function isNewUsage(node) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isNewExpression(inner) && ts.isIdentifier(unwrap(inner.expression)) && unwrap(inner.expression).text === "Usage");
}

function expressionThrowsUsage(node) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (isNewUsage(inner)) return true;
  if (ts.isConditionalExpression(inner)) return expressionThrowsUsage(inner.whenTrue) || expressionThrowsUsage(inner.whenFalse);
  return false;
}

function nodeThrowsUsage(node) {
  let found = false;
  const visit = (current) => {
    if (found || !current || ts.isFunctionLike(current)) return;
    if (ts.isThrowStatement(current) && expressionThrowsUsage(current.expression)) {
      found = true;
      return;
    }
    ts.forEachChild(current, visit);
  };
  visit(node);
  return found;
}

function isInstanceofCheck(node, errorVar, className) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isBinaryExpression(inner)) {
    if (inner.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
      return isInstanceofCheck(inner.left, errorVar, className) || isInstanceofCheck(inner.right, errorVar, className);
    }
    if (inner.operatorToken.kind !== ts.SyntaxKind.InstanceOfKeyword) return false;
    const left = unwrap(inner.left);
    const right = unwrap(inner.right);
    return (
      errorVar !== null &&
      ts.isIdentifier(left) &&
      left.text === errorVar &&
      ts.isIdentifier(right) &&
      right.text === className
    );
  }
  return false;
}

function conditionalMapsInstanceofToUsage(node, errorVar, className) {
  const inner = unwrap(node);
  if (!inner || !ts.isConditionalExpression(inner)) return false;
  if (isInstanceofCheck(inner.condition, errorVar, className) && isNewUsage(inner.whenTrue)) return true;
  return conditionalMapsInstanceofToUsage(inner.whenFalse, errorVar, className);
}

function catchMapsErrorToUsage(catchClause, className) {
  const decl = catchClause.variableDeclaration?.name;
  const errorVar = decl && ts.isIdentifier(decl) ? decl.text : null;
  if (errorVar === null) return false;
  let mapped = false;
  const visit = (current) => {
    if (mapped || !current || ts.isFunctionLike(current)) return;
    if (ts.isIfStatement(current) && isInstanceofCheck(current.expression, errorVar, className) && nodeThrowsUsage(current.thenStatement)) {
      mapped = true;
      return;
    }
    if (ts.isThrowStatement(current) && conditionalMapsInstanceofToUsage(current.expression, errorVar, className)) {
      mapped = true;
      return;
    }
    ts.forEachChild(current, visit);
  };
  visit(catchClause.block);
  return mapped;
}

function isParsedFlagLookup(node) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isElementAccessExpression(inner) || ts.isPropertyAccessExpression(inner)) {
    const obj = unwrap(inner.expression);
    return ts.isIdentifier(obj) && /^(?:parsed|options|flags)$/i.test(obj.text);
  }
  return false;
}

function hasBareFlagTruthiness(node) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isBinaryExpression(inner)) {
    const kind = inner.operatorToken.kind;
    if (
      kind === ts.SyntaxKind.EqualsEqualsEqualsToken ||
      kind === ts.SyntaxKind.ExclamationEqualsEqualsToken ||
      kind === ts.SyntaxKind.EqualsEqualsToken ||
      kind === ts.SyntaxKind.ExclamationEqualsToken
    ) {
      return false;
    }
    if (kind === ts.SyntaxKind.AmpersandAmpersandToken || kind === ts.SyntaxKind.BarBarToken) {
      return hasBareFlagTruthiness(inner.left) || hasBareFlagTruthiness(inner.right);
    }
    return false;
  }
  if (ts.isPrefixUnaryExpression(inner) && inner.operator === ts.SyntaxKind.ExclamationToken) {
    return hasBareFlagTruthiness(inner.operand);
  }
  if (ts.isCallExpression(inner) && ts.isIdentifier(unwrap(inner.expression)) && unwrap(inner.expression).text === "Boolean" && inner.arguments.length > 0) {
    return hasBareFlagTruthiness(inner.arguments[0]);
  }
  return isParsedFlagLookup(inner);
}

function enclosingTryCatch(call) {
  let child = call;
  let parent = call.parent;
  while (parent && !ts.isFunctionLike(parent)) {
    if (ts.isTryStatement(parent) && parent.tryBlock === child) return parent.catchClause ?? null;
    child = parent;
    parent = parent.parent;
  }
  return null;
}

function gatedByBareFlagTruthiness(call) {
  let child = call;
  let parent = call.parent;
  while (parent && !ts.isFunctionLike(parent)) {
    if (ts.isIfStatement(parent) && parent.thenStatement === child && hasBareFlagTruthiness(parent.expression)) return true;
    if (ts.isIfStatement(parent) && parent.elseStatement === child && hasBareFlagTruthiness(parent.expression)) return true;
    if (ts.isConditionalExpression(parent) && (parent.whenTrue === child || parent.whenFalse === child) && hasBareFlagTruthiness(parent.condition)) return true;
    if (ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken && parent.right === child && hasBareFlagTruthiness(parent.left)) return true;
    child = parent;
    parent = parent.parent;
  }
  return false;
}

function violations(source) {
  const sourceFile = ts.createSourceFile("local.ts", source, ts.ScriptTarget.Latest, true);
  const calls = [];
  const collect = (node) => {
    if (ts.isCallExpression(node)) {
      const name = decoderName(node);
      if (name !== null) calls.push({ node, name });
    }
    ts.forEachChild(node, collect);
  };
  collect(sourceFile);
  if (calls.length === 0) return ["local.ts must contain at least one JSON decode call"];
  const found = [];
  for (const { node, name } of calls) {
    const line = sourceFile.getLineAndCharacterOfPosition(node.getStart(sourceFile)).line + 1;
    if (gatedByBareFlagTruthiness(node)) found.push(`line ${line}: ${name} must not be gated by a bare truthiness check on a parsed flag`);
    const catchClause = enclosingTryCatch(node);
    if (catchClause === null) {
      found.push(`line ${line}: ${name} must run inside try/catch that throws Usage`);
      continue;
    }
    if (!nodeThrowsUsage(catchClause.block)) found.push(`line ${line}: ${name} catch must throw Usage`);
    if (name === "loadJson") {
      if (!catchMapsErrorToUsage(catchClause, "JsonDecodeError")) found.push(`line ${line}: loadJson catch must convert JsonDecodeError to Usage`);
      if (!catchMapsErrorToUsage(catchClause, "TooDeepToJudge")) found.push(`line ${line}: loadJson catch must convert TooDeepToJudge to Usage`);
    }
  }
  return found;
}

test("every JSON decode call in browse/local.ts converts invalid input to Usage without skipping empty flag values", () => {
  assert.deepEqual(violations(read(LOCAL_FILE)), []);
});

test("the local.ts JSON-flag guard rejects unguarded, truthiness-gated, incomplete, and swallowing decoders", () => {
  const current = read(LOCAL_FILE);

  const originalLine = 'const payload = parsed["payload"] ? (await import("../util/json-decode.ts")).loadJson(parsed["payload"] as string) : new Map();';
  const unguarded = current.replace(/const \{ JsonDecodeError[\s\S]*?return new Result\(shown\.data, shown\.text\);/, `${originalLine}\n    return new Result(shown.data, shown.text);`);
  assert.notEqual(unguarded, current);
  assert.ok(violations(unguarded).some((item) => item.includes("bare truthiness check")));
  assert.ok(violations(unguarded).some((item) => item.includes("must run inside try/catch")));

  const bareIf = current.replace('if (parsed["payload"] !== undefined)', 'if (parsed["payload"])');
  assert.notEqual(bareIf, current);
  assert.ok(violations(bareIf).some((item) => item.includes("bare truthiness check")));

  const noTooDeep = current.replace(/^\s*if \(error instanceof TooDeepToJudge\).*\n/m, "");
  assert.notEqual(noTooDeep, current);
  assert.ok(violations(noTooDeep).some((item) => item.includes("TooDeepToJudge")));

  const noDecodeErr = current.replace(/^\s*if \(error instanceof JsonDecodeError\).*\n/m, "");
  assert.notEqual(noDecodeErr, current);
  assert.ok(violations(noDecodeErr).some((item) => item.includes("JsonDecodeError")));

  const swallowing = current.replace(
    /catch \(error\) \{\s*if \(error instanceof JsonDecodeError\)[\s\S]*?throw error;\s*\}/,
    "catch { payload = new Map(); }",
  );
  assert.notEqual(swallowing, current);
  assert.ok(violations(swallowing).some((item) => item.includes("catch must throw Usage")));

  const siblingUnguarded = current.replace("return new Result(shown.data, shown.text);", 'const extra = JSON.parse(parsed["extra"] as string);\n    return new Result(extra, shown.text);');
  assert.notEqual(siblingUnguarded, current);
  assert.ok(violations(siblingUnguarded).some((item) => item.includes("JSON.parse must run inside try/catch")));

  const siblingSwallowing = current.replace("return new Result(shown.data, shown.text);", 'let extra = null;\n    try { extra = JSON.parse(parsed["extra"] as string); } catch { return null as never; }\n    return new Result(extra, shown.text);');
  assert.notEqual(siblingSwallowing, current);
  assert.ok(violations(siblingSwallowing).some((item) => item.includes("JSON.parse catch must throw Usage")));
});
