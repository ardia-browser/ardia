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

function numericValue(node) {
  const expr = unwrap(node);
  return expr && ts.isNumericLiteral(expr) ? Number(expr.text) : null;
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

function isWholeDiv60(node, wholeHourVars) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && wholeHourVars.has(expr.text)) return true;
  if (!ts.isCallExpression(expr) || expr.arguments.length !== 1) return false;
  const callee = unwrap(expr.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee)) return false;
  const owner = unwrap(callee.expression);
  if (!owner || !ts.isIdentifier(owner) || owner.text !== "Math") return false;
  if (callee.name.text !== "floor" && callee.name.text !== "trunc") return false;
  const arg = unwrap(expr.arguments[0]);
  return Boolean(
    arg &&
      ts.isBinaryExpression(arg) &&
      arg.operatorToken.kind === ts.SyntaxKind.SlashToken &&
      numericValue(arg.right) === 60,
  );
}

function collectWholeHourVars(body) {
  const vars = new Set();
  visit(body, (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer && isWholeDiv60(node.initializer, vars)) {
      vars.add(node.name.text);
    }
  });
  return vars;
}

function justNowCondition(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  const left = numericValue(expr.left);
  const right = numericValue(expr.right);
  return (
    (op === ts.SyntaxKind.LessThanToken && right === 1) ||
    (op === ts.SyntaxKind.GreaterThanToken && left === 1) ||
    (op === ts.SyntaxKind.LessThanEqualsToken && right === 0) ||
    (op === ts.SyntaxKind.GreaterThanEqualsToken && left === 0)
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

function hourSplitCondition(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return null;
  const op = expr.operatorToken.kind;
  const left = numericValue(expr.left);
  const right = numericValue(expr.right);
  if ((op === ts.SyntaxKind.LessThanToken && right === 60) || (op === ts.SyntaxKind.GreaterThanToken && left === 60)) {
    return "lt60";
  }
  if ((op === ts.SyntaxKind.GreaterThanEqualsToken && right === 60) || (op === ts.SyntaxKind.LessThanEqualsToken && left === 60)) {
    return "gte60";
  }
  return null;
}

function isMinBranch(node) {
  return containsLiteralText(node, " min ago") && !containsLiteralText(node, " hr ago");
}

function hasWholeHourSpan(node, wholeHourVars) {
  let found = false;
  visit(node, (child) => {
    if (ts.isTemplateExpression(child)) {
      for (const span of child.templateSpans) {
        if (isWholeDiv60(span.expression, wholeHourVars)) found = true;
      }
    } else if (ts.isBinaryExpression(child) && child.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      if (isWholeDiv60(child.left, wholeHourVars) || isWholeDiv60(child.right, wholeHourVars)) found = true;
    }
  });
  return found;
}

function isHrBranch(node, wholeHourVars) {
  return containsLiteralText(node, " hr ago") && !containsLiteralText(node, " min ago") && hasWholeHourSpan(node, wholeHourVars);
}

function hasValidBranchPair(kind, thenNode, elseNode, wholeHourVars) {
  if (kind === "lt60") return isMinBranch(thenNode) && isHrBranch(elseNode, wholeHourVars);
  if (kind === "gte60") return isHrBranch(thenNode, wholeHourVars) && isMinBranch(elseNode);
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

  const wholeHourVars = collectWholeHourVars(fn.body);
  let hasJustNow = false;
  let hasHourSplit = false;

  visit(fn.body, (node) => {
    if (ts.isIfStatement(node) && justNowCondition(node.expression)) {
      if (staticString(returnExprOf(node.thenStatement) ?? node) === "Synced just now") hasJustNow = true;
    }
    if (ts.isConditionalExpression(node)) {
      if (justNowCondition(node.condition) && staticString(node.whenTrue) === "Synced just now") hasJustNow = true;
      const kind = hourSplitCondition(node.condition);
      if (kind && hasValidBranchPair(kind, node.whenTrue, node.whenFalse, wholeHourVars)) hasHourSplit = true;
    }
    if (ts.isIfStatement(node) && node.elseStatement) {
      const kind = hourSplitCondition(node.expression);
      if (kind && hasValidBranchPair(kind, node.thenStatement, node.elseStatement, wholeHourVars)) hasHourSplit = true;
    }
    if (ts.isBlock(node)) {
      const stmts = node.statements;
      for (let i = 0; i < stmts.length - 1; i++) {
        const stmt = stmts[i];
        if (!ts.isIfStatement(stmt) || stmt.elseStatement || !containsReturn(stmt.thenStatement)) continue;
        const kind = hourSplitCondition(stmt.expression);
        if (!kind) continue;
        const rest = ts.factory.createBlock(stmts.slice(i + 1));
        if (hasValidBranchPair(kind, stmt.thenStatement, rest, wholeHourVars)) hasHourSplit = true;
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
  assert.deepEqual(checkSyncLabel(validTernary), []);
  assert.deepEqual(checkSyncLabel(validEarlyReturn), []);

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
  ];
  for (const fixture of invalidFixtures) {
    assert.ok(checkSyncLabel(fixture).length > 0, fixture);
  }
  assert.equal(findDuplicateMinAgo("const label = `${m} min ago`;", `${SRC_DIR}/other.ts`).length, 1);
  assert.equal(findDuplicateMinAgo('const label = "2 min ago";', `${SRC_DIR}/other.ts`).length, 1);
  assert.deepEqual(findDuplicateMinAgo('const label = "Synced just now";', `${SRC_DIR}/other.ts`), []);
});
