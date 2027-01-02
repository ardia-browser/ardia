import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const SRC_DIR = "plugins/cloud-vault/src";
const MASK_FILE = `${SRC_DIR}/mask.ts`;

function parseSource(path, source) {
  const kind = path.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  return ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, kind);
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

function staticString(node) {
  const expr = unwrap(node);
  return expr && (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) ? expr.text : null;
}

function numericValue(node, numConsts) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isNumericLiteral(expr)) return Number(expr.text);
  if (ts.isIdentifier(expr) && numConsts?.has(expr.text)) return numConsts.get(expr.text);
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.AsteriskToken) {
    const left = numericValue(expr.left, numConsts);
    const right = numericValue(expr.right, numConsts);
    if (left !== null && right !== null) return left * right;
  }
  return null;
}

function isConstDecl(decl) {
  return Boolean(decl.parent && ts.isVariableDeclarationList(decl.parent) && (decl.parent.flags & ts.NodeFlags.Const) !== 0);
}

function isMathCall(node, ...names) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr)) return false;
  const callee = unwrap(expr.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee)) return false;
  const owner = unwrap(callee.expression);
  return Boolean(owner && ts.isIdentifier(owner) && owner.text === "Math" && names.includes(callee.name.text));
}

function collectNumericConsts(sf, fnBody) {
  const numConsts = new Map();
  const record = (decl) => {
    if (!isConstDecl(decl) || !ts.isIdentifier(decl.name) || !decl.initializer) return;
    const value = numericValue(decl.initializer, numConsts);
    if (value !== null) numConsts.set(decl.name.text, value);
  };
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) record(decl);
  }
  visit(fnBody, (node) => {
    if (ts.isVariableDeclaration(node)) record(node);
  });
  return numConsts;
}

function isLastSyncExpr(node, lastSyncParam) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && expr.text === lastSyncParam) return true;
  return Boolean(
    ts.isBinaryExpression(expr) &&
      expr.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken &&
      isLastSyncExpr(expr.left, lastSyncParam),
  );
}

function isTimeDiff(node, ctx) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && ctx.diffVars.has(expr.text)) return true;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.MinusToken) {
    const left = unwrap(expr.left);
    return Boolean(left && ts.isIdentifier(left) && left.text === ctx.nowParam && isLastSyncExpr(expr.right, ctx.lastSyncParam));
  }
  if (isMathCall(expr, "max") && expr.arguments.length === 2) {
    return (
      (numericValue(expr.arguments[0], ctx.numConsts) === 0 && isTimeDiff(expr.arguments[1], ctx)) ||
      (numericValue(expr.arguments[1], ctx.numConsts) === 0 && isTimeDiff(expr.arguments[0], ctx))
    );
  }
  return false;
}

function isElapsedMinutesExpr(node, ctx) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && ctx.minuteVars.has(expr.text)) return true;
  const ratio = isMathCall(expr, "floor", "trunc") && expr.arguments.length === 1 ? unwrap(expr.arguments[0]) : expr;
  return Boolean(
    ratio &&
      ts.isBinaryExpression(ratio) &&
      ratio.operatorToken.kind === ts.SyntaxKind.SlashToken &&
      isTimeDiff(ratio.left, ctx) &&
      numericValue(ratio.right, ctx.numConsts) === 60_000,
  );
}

function isWholeDiv60(node, ctx) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && ctx.wholeHourVars.has(expr.text)) return true;
  if (!isMathCall(expr, "floor", "trunc") || expr.arguments.length !== 1) return false;
  const arg = unwrap(expr.arguments[0]);
  return Boolean(
    arg &&
      ts.isBinaryExpression(arg) &&
      arg.operatorToken.kind === ts.SyntaxKind.SlashToken &&
      isElapsedMinutesExpr(arg.left, ctx) &&
      numericValue(arg.right, ctx.numConsts) === 60,
  );
}

function collectElapsedBindings(sf, fn) {
  if (fn.parameters.length < 3 || !ts.isIdentifier(fn.parameters[0].name) || !ts.isIdentifier(fn.parameters[2].name)) {
    return null;
  }
  const ctx = {
    lastSyncParam: fn.parameters[0].name.text,
    nowParam: fn.parameters[2].name.text,
    numConsts: collectNumericConsts(sf, fn.body),
    diffVars: new Set(),
    minuteVars: new Set(),
    wholeHourVars: new Set(),
  };
  visit(fn.body, (node) => {
    if (!ts.isVariableDeclaration(node) || !isConstDecl(node) || !ts.isIdentifier(node.name) || !node.initializer) return;
    if (isTimeDiff(node.initializer, ctx)) ctx.diffVars.add(node.name.text);
    else if (isElapsedMinutesExpr(node.initializer, ctx)) ctx.minuteVars.add(node.name.text);
    else if (isWholeDiv60(node.initializer, ctx)) ctx.wholeHourVars.add(node.name.text);
  });
  return ctx;
}

function justNowCondition(node, ctx) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  return (
    (op === ts.SyntaxKind.LessThanToken && isElapsedMinutesExpr(expr.left, ctx) && numericValue(expr.right, ctx.numConsts) === 1) ||
    (op === ts.SyntaxKind.GreaterThanToken && numericValue(expr.left, ctx.numConsts) === 1 && isElapsedMinutesExpr(expr.right, ctx)) ||
    (op === ts.SyntaxKind.LessThanEqualsToken && isElapsedMinutesExpr(expr.left, ctx) && numericValue(expr.right, ctx.numConsts) === 0) ||
    (op === ts.SyntaxKind.GreaterThanEqualsToken && numericValue(expr.left, ctx.numConsts) === 0 && isElapsedMinutesExpr(expr.right, ctx))
  );
}

function returnExprOf(stmt) {
  if (ts.isReturnStatement(stmt)) return stmt.expression ?? null;
  if (ts.isBlock(stmt) && stmt.statements.length === 1 && ts.isReturnStatement(stmt.statements[0])) {
    return stmt.statements[0].expression ?? null;
  }
  return null;
}

function containsReturn(node) {
  let found = false;
  visit(node, (child) => {
    if (ts.isReturnStatement(child)) found = true;
  });
  return found;
}

function containsLiteralText(node, needle) {
  let found = false;
  visit(node, (child) => {
    if (
      (ts.isStringLiteral(child) ||
        ts.isNoSubstitutionTemplateLiteral(child) ||
        ts.isTemplateHead(child) ||
        ts.isTemplateMiddle(child) ||
        ts.isTemplateTail(child)) &&
      child.text.includes(needle)
    ) {
      found = true;
    }
  });
  return found;
}

function hourSplitCondition(node, ctx) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return null;
  const op = expr.operatorToken.kind;
  if (
    (op === ts.SyntaxKind.LessThanToken && isElapsedMinutesExpr(expr.left, ctx) && numericValue(expr.right, ctx.numConsts) === 60) ||
    (op === ts.SyntaxKind.GreaterThanToken && numericValue(expr.left, ctx.numConsts) === 60 && isElapsedMinutesExpr(expr.right, ctx))
  ) {
    return "lt60";
  }
  if (
    (op === ts.SyntaxKind.GreaterThanEqualsToken && isElapsedMinutesExpr(expr.left, ctx) && numericValue(expr.right, ctx.numConsts) === 60) ||
    (op === ts.SyntaxKind.LessThanEqualsToken && numericValue(expr.left, ctx.numConsts) === 60 && isElapsedMinutesExpr(expr.right, ctx))
  ) {
    return "gte60";
  }
  return null;
}

function isMinBranch(node) {
  return containsLiteralText(node, " min ago") && !containsLiteralText(node, " hr ago");
}

function hasWholeHourSpan(node, ctx) {
  let found = false;
  visit(node, (child) => {
    if (ts.isTemplateExpression(child)) {
      for (const span of child.templateSpans) {
        if (isWholeDiv60(span.expression, ctx)) found = true;
      }
    } else if (ts.isBinaryExpression(child) && child.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      if (isWholeDiv60(child.left, ctx) || isWholeDiv60(child.right, ctx)) found = true;
    }
  });
  return found;
}

function isHrBranch(node, ctx) {
  return containsLiteralText(node, " hr ago") && !containsLiteralText(node, " min ago") && hasWholeHourSpan(node, ctx);
}

function hasValidBranchPair(kind, thenNode, elseNode, ctx) {
  if (kind === "lt60") return isMinBranch(thenNode) && isHrBranch(elseNode, ctx);
  if (kind === "gte60") return isHrBranch(thenNode, ctx) && isMinBranch(elseNode);
  return false;
}

function checkSyncLabel(source) {
  const sf = parseSource(MASK_FILE, source);
  let fn = null;
  for (const stmt of sf.statements) {
    if (
      ts.isFunctionDeclaration(stmt) &&
      stmt.name?.text === "syncLabel" &&
      stmt.modifiers?.some((mod) => mod.kind === ts.SyntaxKind.ExportKeyword) &&
      stmt.body
    ) {
      fn = stmt;
    }
  }
  if (!fn) return [`${MASK_FILE}: missing exported syncLabel function`];

  const ctx = collectElapsedBindings(sf, fn);
  if (!ctx) return [`${MASK_FILE}: syncLabel must accept lastSyncAt and now parameters`];

  let hasJustNow = false;
  let hasHourSplit = false;

  visit(fn.body, (node) => {
    if (ts.isIfStatement(node) && justNowCondition(node.expression, ctx)) {
      if (staticString(returnExprOf(node.thenStatement) ?? node) === "Synced just now") hasJustNow = true;
    }
    if (ts.isConditionalExpression(node)) {
      if (justNowCondition(node.condition, ctx) && staticString(node.whenTrue) === "Synced just now") hasJustNow = true;
      const kind = hourSplitCondition(node.condition, ctx);
      if (kind && hasValidBranchPair(kind, node.whenTrue, node.whenFalse, ctx)) hasHourSplit = true;
    }
    if (ts.isIfStatement(node) && node.elseStatement) {
      const kind = hourSplitCondition(node.expression, ctx);
      if (kind && hasValidBranchPair(kind, node.thenStatement, node.elseStatement, ctx)) hasHourSplit = true;
    }
    if (ts.isBlock(node)) {
      const stmts = node.statements;
      for (let i = 0; i < stmts.length - 1; i++) {
        const stmt = stmts[i];
        if (!ts.isIfStatement(stmt) || stmt.elseStatement || !containsReturn(stmt.thenStatement)) continue;
        const kind = hourSplitCondition(stmt.expression, ctx);
        if (!kind) continue;
        const rest = ts.factory.createBlock(stmts.slice(i + 1));
        if (hasValidBranchPair(kind, stmt.thenStatement, rest, ctx)) hasHourSplit = true;
      }
    }
  });

  const issues = [];
  if (!hasJustNow) issues.push(`${MASK_FILE}: syncLabel must return "Synced just now" when minutes < 1`);
  if (!hasHourSplit) {
    issues.push(`${MASK_FILE}: syncLabel must switch at 60 minutes (< 60 or >= 60) from " min ago" to whole " hr ago"`);
  }
  return issues;
}

function findDuplicateMinAgo(source, path) {
  const sf = parseSource(path, source);
  const hits = [];
  if (containsLiteralText(sf, " min ago")) hits.push(`${path}: duplicate " min ago" formatter outside syncLabel`);
  return hits;
}

test("cloud-vault syncLabel converts >= 60 minutes into whole hours (#20852)", () => {
  assert.deepEqual(checkSyncLabel(read(MASK_FILE)), []);
  const siblings = readdirSync(join(root, SRC_DIR))
    .filter((name) => /\.(?:ts|tsx)$/.test(name) && name !== "mask.ts")
    .sort();
  assert.ok(siblings.length > 0);
  const duplicates = siblings.flatMap((name) => {
    const path = `${SRC_DIR}/${name}`;
    return findDuplicateMinAgo(read(path), path);
  });
  assert.deepEqual(duplicates, []);
});

test("cloud-vault syncLabel invariant accepts valid forms and rejects regressions", () => {
  const validTernary = `
    export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      if (pending > 0) return \`\${pending} change waiting to sync\`;
      if (lastSyncAt === null) return "Not synced yet";
      const minutes = Math.floor((now - lastSyncAt) / 60_000);
      if (minutes < 1) return "Synced just now";
      return minutes < 60 ? \`Synced \${minutes} min ago\` : \`Synced \${Math.floor(minutes / 60)} hr ago\`;
    }
  `;
  const validEarlyReturn = `
    export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      if (lastSyncAt === null) return "Not synced yet";
      const minutes = Math.floor((now - lastSyncAt) / 60_000);
      if (minutes <= 0) return "Synced just now";
      if (minutes >= 60) {
        const hours = Math.trunc(minutes / 60);
        return \`Synced \${hours} hr ago\`;
      }
      return \`Synced \${minutes} min ago\`;
    }
  `;
  const validAlias = `
    const MINUTE = 60_000;
    export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      if (pending > 0) return \`\${pending} change waiting to sync\`;
      if (lastSyncAt === null) return "Not synced yet";
      const diff = now - lastSyncAt;
      const minutes = Math.floor(diff / MINUTE);
      const elapsed = minutes;
      if (elapsed < 1) return "Synced just now";
      if (elapsed >= 60) {
        const hours = Math.floor(elapsed / 60);
        return \`Synced \${hours} hr ago\`;
      }
      return \`Synced \${elapsed} min ago\`;
    }
  `;
  assert.deepEqual(checkSyncLabel(validTernary), []);
  assert.deepEqual(checkSyncLabel(validEarlyReturn), []);
  assert.deepEqual(checkSyncLabel(validAlias), []);

  const invalidFixtures = [
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      return minutes < 1 ? "Synced just now" : \`Synced \${minutes} min ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      return minutes <= 60 ? \`Synced \${minutes} min ago\` : \`Synced \${Math.floor(minutes / 60)} hr ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      return minutes > 60 ? \`Synced \${Math.floor(minutes / 60)} hr ago\` : \`Synced \${minutes} min ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      return minutes < 60 ? \`Synced \${minutes} min ago\` : \`Synced \${minutes / 60} hr ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      return minutes < 60 ? \`Synced \${minutes} min ago\` : \`Synced \${Math.floor(minutes / 60)} min ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      return minutes < 60 ? \`Synced \${Math.floor(minutes / 60)} hr ago\` : \`Synced \${minutes} min ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      return minutes < 60 ? \`Synced \${minutes} min ago\` : \`Synced \${Math.floor(minutes / 60)} hr ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      return minutes < 60 ? \`Synced \${minutes} min ago\` : \`Synced \${Math.floor(pending / 60)} hr ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      if (pending >= 60) return \`Synced \${Math.floor(minutes / 60)} hr ago\`;
      return \`Synced \${minutes} min ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      if (minutes < 1) return "Synced just now";
      return pending < 60 ? \`Synced \${minutes} min ago\` : \`Synced \${Math.floor(minutes / 60)} hr ago\`;
    }`,
    `export function syncLabel(lastSyncAt: number | null, pending: number, now: number): string {
      const minutes = Math.floor((now - (lastSyncAt ?? now)) / 60_000);
      const wrong = pending;
      if (minutes < 1) return "Synced just now";
      return minutes < 60 ? \`Synced \${minutes} min ago\` : \`Synced \${Math.floor(wrong / 60)} hr ago\`;
    }`,
  ];
  for (const fixture of invalidFixtures) {
    assert.ok(checkSyncLabel(fixture).length > 0, fixture);
  }
  assert.equal(findDuplicateMinAgo("const label = `${m} min ago`;", `${SRC_DIR}/other.ts`).length, 1);
  assert.equal(findDuplicateMinAgo('const label = "2 min ago";', `${SRC_DIR}/other.ts`).length, 1);
  assert.deepEqual(findDuplicateMinAgo('const label = "Synced just now";', `${SRC_DIR}/other.ts`), []);
});
