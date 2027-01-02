import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const LOGPOINTS_PATH = "plugins/cli/ts/src/browse/capture/logpoints.ts";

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

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
}

function numberValue(node) {
  const inner = unwrap(node);
  if (!inner) return null;
  if (ts.isNumericLiteral(inner)) return Number(inner.text);
  if (
    ts.isPrefixUnaryExpression(inner) &&
    inner.operator === ts.SyntaxKind.MinusToken &&
    ts.isNumericLiteral(unwrap(inner.operand))
  ) {
    return -Number(unwrap(inner.operand).text);
  }
  return null;
}

function isNewSetOf(node, idsParam) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isNewExpression(inner) &&
      isIdent(inner.expression, "Set") &&
      inner.arguments?.length === 1 &&
      isIdent(inner.arguments[0], idsParam),
  );
}

function isDedupInit(node, idsParam) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (isNewSetOf(inner, idsParam)) return true;
  if (ts.isArrayLiteralExpression(inner) && inner.elements.length === 1) {
    const elem = inner.elements[0];
    if (ts.isSpreadElement(elem) && isNewSetOf(elem.expression, idsParam)) return true;
  }
  if (ts.isCallExpression(inner) && inner.arguments.length === 1) {
    const callee = unwrap(inner.expression);
    if (
      callee &&
      ts.isPropertyAccessExpression(callee) &&
      isIdent(callee.expression, "Array") &&
      callee.name.text === "from" &&
      isNewSetOf(inner.arguments[0], idsParam)
    ) {
      return true;
    }
  }
  return false;
}

function isIndexOfCall(node) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner)) return false;
  const callee = unwrap(inner.expression);
  return Boolean(
    callee &&
      ts.isPropertyAccessExpression(callee) &&
      (callee.name.text === "indexOf" || callee.name.text === "findIndex"),
  );
}

function isSpliceCall(node) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner)) return false;
  const callee = unwrap(inner.expression);
  return Boolean(callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "splice");
}

function isFunctionLike(node) {
  return (
    ts.isFunctionDeclaration(node) ||
    ts.isFunctionExpression(node) ||
    ts.isArrowFunction(node) ||
    ts.isMethodDeclaration(node) ||
    ts.isGetAccessorDeclaration(node) ||
    ts.isSetAccessorDeclaration(node)
  );
}

function isLoopStatement(node) {
  return (
    ts.isForStatement(node) ||
    ts.isForOfStatement(node) ||
    ts.isForInStatement(node) ||
    ts.isWhileStatement(node) ||
    ts.isDoStatement(node)
  );
}

function bindingContainsIdent(nameNode, varName) {
  if (!nameNode) return false;
  if (ts.isIdentifier(nameNode)) return nameNode.text === varName;
  if (ts.isObjectBindingPattern(nameNode) || ts.isArrayBindingPattern(nameNode)) {
    for (const elem of nameNode.elements) {
      if (ts.isBindingElement(elem) && bindingContainsIdent(elem.name, varName)) return true;
    }
  }
  return false;
}

function patternContainsIdent(node, varName) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isIdentifier(inner)) return inner.text === varName;
  if (ts.isArrayLiteralExpression(inner)) return inner.elements.some((elem) => patternContainsIdent(elem, varName));
  if (ts.isObjectLiteralExpression(inner)) {
    return inner.properties.some((prop) => {
      if (ts.isShorthandPropertyAssignment(prop)) return prop.name.text === varName;
      if (ts.isPropertyAssignment(prop)) return patternContainsIdent(prop.initializer, varName);
      if (ts.isSpreadAssignment(prop)) return patternContainsIdent(prop.expression, varName);
      return false;
    });
  }
  if (ts.isSpreadElement(inner)) return patternContainsIdent(inner.expression, varName);
  return false;
}

function isAssignmentToken(kind) {
  return kind >= ts.SyntaxKind.FirstAssignment && kind <= ts.SyntaxKind.LastAssignment;
}

function mutatesVar(root, varName, limitPos = Infinity, sf = null) {
  let mutated = false;
  const visit = (node) => {
    if (mutated) return;
    if (limitPos !== Infinity && sf && node.getStart(sf) >= limitPos) return;
    if (ts.isVariableDeclaration(node) && bindingContainsIdent(node.name, varName)) {
      mutated = true;
      return;
    }
    if (
      ts.isBinaryExpression(node) &&
      isAssignmentToken(node.operatorToken.kind) &&
      patternContainsIdent(node.left, varName)
    ) {
      mutated = true;
      return;
    }
    if (
      (ts.isPrefixUnaryExpression(node) || ts.isPostfixUnaryExpression(node)) &&
      (node.operator === ts.SyntaxKind.PlusPlusToken || node.operator === ts.SyntaxKind.MinusMinusToken) &&
      isIdent(node.operand, varName)
    ) {
      mutated = true;
      return;
    }
    ts.forEachChild(node, visit);
  };
  visit(root);
  return mutated;
}

function collectPatternIdents(nameNode, out) {
  if (!nameNode) return;
  if (ts.isIdentifier(nameNode)) {
    out.push(nameNode.text);
    return;
  }
  if (ts.isObjectBindingPattern(nameNode) || ts.isArrayBindingPattern(nameNode)) {
    for (const elem of nameNode.elements) {
      if (ts.isBindingElement(elem)) collectPatternIdents(elem.name, out);
    }
  }
}

function containsIndexOfCall(root) {
  let found = false;
  const visit = (node) => {
    if (found) return;
    if (isIndexOfCall(node)) {
      found = true;
      return;
    }
    ts.forEachChild(node, visit);
  };
  visit(root);
  return found;
}

function referencedIdents(root) {
  const names = new Set();
  const visit = (node) => {
    if (ts.isIdentifier(node)) {
      const parent = node.parent;
      if (
        !(
          (parent && ts.isPropertyAccessExpression(parent) && parent.name === node) ||
          (parent && ts.isPropertyAssignment(parent) && parent.name === node) ||
          (parent && ts.isMethodDeclaration(parent) && parent.name === node)
        )
      ) {
        names.add(node.text);
      }
      return;
    }
    ts.forEachChild(node, visit);
  };
  visit(root);
  return names;
}

function collectIndexVars(body) {
  const indexVars = new Set();
  const aliasEdges = [];
  const visit = (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
      if (containsIndexOfCall(node.initializer)) indexVars.add(node.name.text);
      else {
        for (const from of referencedIdents(node.initializer)) aliasEdges.push([node.name.text, from]);
      }
    } else if (
      ts.isBinaryExpression(node) &&
      isAssignmentToken(node.operatorToken.kind) &&
      ts.isIdentifier(unwrap(node.left))
    ) {
      const target = unwrap(node.left).text;
      if (containsIndexOfCall(node.right)) indexVars.add(target);
      else {
        for (const from of referencedIdents(node.right)) aliasEdges.push([target, from]);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(body);

  let changed = true;
  while (changed) {
    changed = false;
    for (const [to, from] of aliasEdges) {
      if (indexVars.has(from) && !indexVars.has(to)) {
        indexVars.add(to);
        changed = true;
      }
    }
  }
  return indexVars;
}

function compareVar(expr, varName) {
  if (!ts.isBinaryExpression(expr)) return null;
  const op = expr.operatorToken.kind;
  const leftNum = numberValue(expr.left);
  const rightNum = numberValue(expr.right);
  if (isIdent(expr.left, varName) && rightNum !== null) {
    return { op, value: rightNum, varOnLeft: true };
  }
  if (isIdent(expr.right, varName) && leftNum !== null) {
    return { op, value: leftNum, varOnLeft: false };
  }
  return null;
}

function isNonNegativeCheck(node, varName) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return isNegativeCheck(expr.operand, varName);
  }
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
    return isNonNegativeCheck(expr.left, varName) || isNonNegativeCheck(expr.right, varName);
  }
  const cmp = compareVar(expr, varName);
  if (!cmp) return false;
  if (cmp.varOnLeft) {
    if (cmp.op === ts.SyntaxKind.GreaterThanEqualsToken && cmp.value >= 0) return true;
    if (cmp.op === ts.SyntaxKind.GreaterThanToken && cmp.value >= -1) return true;
    if (
      (cmp.op === ts.SyntaxKind.ExclamationEqualsEqualsToken || cmp.op === ts.SyntaxKind.ExclamationEqualsToken) &&
      cmp.value === -1
    ) {
      return true;
    }
  } else {
    if (cmp.op === ts.SyntaxKind.LessThanEqualsToken && cmp.value >= 0) return true;
    if (cmp.op === ts.SyntaxKind.LessThanToken && cmp.value >= -1) return true;
    if (
      (cmp.op === ts.SyntaxKind.ExclamationEqualsEqualsToken || cmp.op === ts.SyntaxKind.ExclamationEqualsToken) &&
      cmp.value === -1
    ) {
      return true;
    }
  }
  return false;
}

function isNegativeCheck(node, varName) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return isNonNegativeCheck(expr.operand, varName);
  }
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
    return isNegativeCheck(expr.left, varName) || isNegativeCheck(expr.right, varName);
  }
  const cmp = compareVar(expr, varName);
  if (!cmp) return false;
  if (cmp.varOnLeft) {
    if (cmp.op === ts.SyntaxKind.LessThanToken && cmp.value >= 0) return true;
    if (cmp.op === ts.SyntaxKind.LessThanEqualsToken && cmp.value >= -1) return true;
    if (
      (cmp.op === ts.SyntaxKind.EqualsEqualsEqualsToken || cmp.op === ts.SyntaxKind.EqualsEqualsToken) &&
      cmp.value === -1
    ) {
      return true;
    }
  } else {
    if (cmp.op === ts.SyntaxKind.GreaterThanToken && cmp.value >= 0) return true;
    if (cmp.op === ts.SyntaxKind.GreaterThanEqualsToken && cmp.value >= -1) return true;
    if (
      (cmp.op === ts.SyntaxKind.EqualsEqualsEqualsToken || cmp.op === ts.SyntaxKind.EqualsEqualsToken) &&
      cmp.value === -1
    ) {
      return true;
    }
  }
  return false;
}

function alwaysExits(stmt) {
  if (!stmt) return false;
  if (
    ts.isContinueStatement(stmt) ||
    ts.isBreakStatement(stmt) ||
    ts.isReturnStatement(stmt) ||
    ts.isThrowStatement(stmt)
  ) {
    return true;
  }
  if (ts.isBlock(stmt)) {
    return stmt.statements.some((inner) => alwaysExits(inner));
  }
  if (ts.isIfStatement(stmt)) {
    return Boolean(stmt.elseStatement && alwaysExits(stmt.thenStatement) && alwaysExits(stmt.elseStatement));
  }
  return false;
}

function isGuardedIndex(sf, call, varName, body) {
  const callPos = call.getStart(sf);
  let child = call;
  let parent = call.parent;
  while (parent && parent !== body.parent) {
    if (isFunctionLike(parent)) return false;

    if (ts.isIfStatement(parent)) {
      if (child === parent.thenStatement) {
        if (mutatesVar(parent.thenStatement, varName, callPos, sf)) return false;
        if (isNonNegativeCheck(parent.expression, varName) && !mutatesVar(parent.expression, varName)) {
          return true;
        }
        if (mutatesVar(parent.expression, varName)) return false;
      } else if (child === parent.elseStatement) {
        if (mutatesVar(parent.elseStatement, varName, callPos, sf)) return false;
        if (isNegativeCheck(parent.expression, varName) && !mutatesVar(parent.expression, varName)) {
          return true;
        }
        if (mutatesVar(parent.expression, varName)) return false;
      }
    }

    if (ts.isConditionalExpression(parent)) {
      if (child === parent.whenTrue) {
        if (mutatesVar(parent.whenTrue, varName, callPos, sf)) return false;
        if (isNonNegativeCheck(parent.condition, varName) && !mutatesVar(parent.condition, varName)) {
          return true;
        }
        if (mutatesVar(parent.condition, varName)) return false;
      } else if (child === parent.whenFalse) {
        if (mutatesVar(parent.whenFalse, varName, callPos, sf)) return false;
        if (isNegativeCheck(parent.condition, varName) && !mutatesVar(parent.condition, varName)) {
          return true;
        }
        if (mutatesVar(parent.condition, varName)) return false;
      }
    }

    if (ts.isBinaryExpression(parent) && child === parent.right) {
      if (mutatesVar(parent.right, varName, callPos, sf)) return false;
      if (
        parent.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken &&
        isNonNegativeCheck(parent.left, varName) &&
        !mutatesVar(parent.left, varName)
      ) {
        return true;
      }
      if (
        parent.operatorToken.kind === ts.SyntaxKind.BarBarToken &&
        isNegativeCheck(parent.left, varName) &&
        !mutatesVar(parent.left, varName)
      ) {
        return true;
      }
      if (mutatesVar(parent.left, varName)) return false;
    }

    if (ts.isBlock(parent)) {
      const idx = parent.statements.indexOf(child);
      if (idx >= 0) {
        if (mutatesVar(child, varName, callPos, sf)) return false;
        for (let i = idx - 1; i >= 0; i -= 1) {
          const prev = parent.statements[i];
          if (
            ts.isIfStatement(prev) &&
            isNegativeCheck(prev.expression, varName) &&
            !mutatesVar(prev.expression, varName) &&
            alwaysExits(prev.thenStatement) &&
            (!prev.elseStatement || !mutatesVar(prev.elseStatement, varName))
          ) {
            return true;
          }
          if (mutatesVar(prev, varName)) return false;
        }
      }
      if (parent === body) break;
    }

    child = parent;
    parent = parent.parent;
  }
  return false;
}

function removePointsProblems(source) {
  const sf = ts.createSourceFile(`/${LOGPOINTS_PATH}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const fn = sf.statements.find((stmt) => ts.isFunctionDeclaration(stmt) && stmt.name?.text === "removePoints");
  if (!fn || !fn.body) return ["removePoints function missing"];
  const third = fn.parameters[2];
  const idsParam = third && ts.isIdentifier(third.name) ? third.name.text : undefined;
  if (!idsParam) return ["removePoints third parameter (ids) missing"];

  const problems = [];
  let dedupVar = null;
  let dedupDeclEnd = null;
  let dedupStmtIndex = -1;
  for (let i = 0; i < fn.body.statements.length; i += 1) {
    const stmt = fn.body.statements[i];
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (ts.isIdentifier(decl.name) && decl.initializer && isDedupInit(decl.initializer, idsParam)) {
        dedupVar = decl.name.text;
        dedupDeclEnd = decl.getEnd();
        dedupStmtIndex = i;
        break;
      }
    }
    if (dedupVar !== null) break;
  }

  let firstLoopPos = Infinity;
  let firstSplicePos = Infinity;
  const loops = [];
  const splices = [];
  const visit = (node) => {
    if (isLoopStatement(node) && node.getStart(sf) < firstLoopPos) firstLoopPos = node.getStart(sf);
    if (ts.isForOfStatement(node)) loops.push(node);
    if (isSpliceCall(node)) {
      splices.push(node);
      if (node.getStart(sf) < firstSplicePos) firstSplicePos = node.getStart(sf);
    }
    ts.forEachChild(node, visit);
  };
  visit(fn.body);

  if (dedupVar === null) {
    problems.push(`removePoints must deduplicate ${idsParam} with new Set(${idsParam})`);
  } else {
    if (dedupDeclEnd > firstLoopPos) {
      problems.push("removePoints must deduplicate ids before the first loop");
    }
    if (dedupDeclEnd > firstSplicePos) {
      problems.push("removePoints must deduplicate ids before splicing");
    }
    for (let i = dedupStmtIndex + 1; i < fn.body.statements.length; i += 1) {
      if (mutatesVar(fn.body.statements[i], dedupVar)) {
        problems.push(`removePoints must not reassign ${dedupVar}`);
        break;
      }
    }
  }

  for (const loop of loops) {
    const iter = unwrap(loop.expression);
    if (!iter || !ts.isIdentifier(iter)) continue;
    if (iter.text === idsParam) {
      problems.push(`removePoints loop iterates raw ${idsParam} instead of deduplicated ids`);
    } else if (dedupVar !== null && iter.text !== dedupVar) {
      problems.push(`removePoints loop iterates ${iter.text} instead of ${dedupVar}`);
    }
  }

  const indexVars = collectIndexVars(fn.body);
  for (const call of splices) {
    if (call.arguments.length === 0) {
      problems.push("removePoints splice call missing index argument");
      continue;
    }
    const arg = unwrap(call.arguments[0]);
    if (!arg) continue;
    if (containsIndexOfCall(arg)) {
      problems.push("removePoints must check indexOf result before calling splice");
      continue;
    }
    for (const name of referencedIdents(arg)) {
      if (indexVars.has(name) && !isGuardedIndex(sf, call, name, fn.body)) {
        problems.push(`removePoints must guard ${name} as nonnegative before calling splice`);
      }
    }
  }

  const shadowed = [];
  for (const stmt of fn.body.statements) {
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) collectPatternIdents(decl.name, shadowed);
    }
  }
  if (dedupVar === null && shadowed.includes(idsParam)) {
    problems.push(`removePoints shadows ${idsParam} without deduplicating via new Set`);
  }

  return problems;
}

function wrapBody(body) {
  return `export async function removePoints(ctx: Ctx, page: Page, ids: readonly string[]): Promise<Result> {
  const uniqueIds = [...new Set(ids)];
  const points = pointsOf(page);
  for (const id of uniqueIds) if (!points.some((point) => point.id === id)) throw new BrowseError(\`No logpoint \${id}\`, { id }, "not_found");
  const removed: string[] = [];
  for (const id of uniqueIds) {
    const point = points.find((candidate) => candidate.id === id);
    if (point === undefined) continue;
    await removeOne(ctx, page, point);
    ${body}
    removed.push(id);
  }
  return new Result({ removed }, removed.join(", "));
}`;
}

test("removePoints deduplicates ids before validating or removing and guards splice index (#20664)", () => {
  const vulnerableRawIds = `async function removePoints(ctx: Ctx, page: Page, ids: readonly string[]): Promise<Result> {
    const points = pointsOf(page);
    for (const id of ids) if (!points.some((point) => point.id === id)) throw new BrowseError(\`No logpoint \${id}\`, { id }, "not_found");
    const removed: string[] = [];
    for (const id of ids) {
      const point = points.find((candidate) => candidate.id === id) as Logpoint;
      await removeOne(ctx, page, point);
      points.splice(points.indexOf(point), 1);
      removed.push(id);
    }
    return new Result({ removed }, removed.join(", "));
  }`;
  assert.ok(removePointsProblems(vulnerableRawIds).length > 0);

  const vulnerablePartialDedup = `async function removePoints(ctx: Ctx, page: Page, ids: readonly string[]): Promise<Result> {
    const uniqueIds = [...new Set(ids)];
    const points = pointsOf(page);
    for (const id of uniqueIds) if (!points.some((point) => point.id === id)) throw new BrowseError(\`No logpoint \${id}\`, { id }, "not_found");
    const removed: string[] = [];
    for (const id of ids) {
      const point = points.find((candidate) => candidate.id === id);
      if (point === undefined) continue;
      await removeOne(ctx, page, point);
      const at = points.indexOf(point);
      if (at >= 0) points.splice(at, 1);
      removed.push(id);
    }
    return new Result({ removed }, removed.join(", "));
  }`;
  assert.ok(removePointsProblems(vulnerablePartialDedup).length > 0);

  const rejectedBodies = [
    "points.splice(points.indexOf(point), 1);",
    "points.splice(points.indexOf(point) + 0, 1);",
    "const at = points.indexOf(point);\n    points.splice(at, 1);",
    "const at = points.indexOf(point);\n    points.splice(at + 0, 1);",
    "const idx = points.indexOf(point) + 0;\n    points.splice(idx, 1);",
    "const at = points.indexOf(point);\n    const idx = at + 0;\n    points.splice(idx, 1);",
    "const ok = true;\n    points.splice(ok ? points.indexOf(point) : 0, 1);",
    "const at = points.indexOf(point);\n    const other = 0;\n    if (other >= 0) points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (at >= -1) points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (at < -1) continue;\n    points.splice(at, 1);",
    "const at = points.indexOf(point);\n    const ok = true;\n    if (at >= 0 || ok) points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (at < 0) {}\n    points.splice(at, 1);",
    "const at = points.indexOf(point);\n    const ok = true;\n    if (at < 0 && ok) continue;\n    points.splice(at, 1);",
    "let at = points.indexOf(point);\n    if (at < 0) continue;\n    at = points.indexOf(point);\n    points.splice(at, 1);",
    "let at = 0;\n    if (at >= 0) {\n      at = points.indexOf(point);\n      points.splice(at, 1);\n    }",
  ];
  for (const body of rejectedBodies) {
    assert.ok(removePointsProblems(wrapBody(body)).length > 0, `expected failure for: ${body}`);
  }

  const acceptedBodies = [
    "const at = points.indexOf(point);\n    if (at >= 0) points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (at !== -1) points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (0 <= at) points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (-1 !== at) points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (at < 0) continue;\n    points.splice(at, 1);",
    "const at = points.indexOf(point);\n    if (at === -1) return new Result({ removed }, \"\");\n    points.splice(at, 1);",
  ];
  for (const body of acceptedBodies) {
    assert.deepEqual(removePointsProblems(wrapBody(body)), [], `expected pass for: ${body}`);
  }

  const live = read(LOGPOINTS_PATH);
  assert.deepEqual(removePointsProblems(live), []);
  const unguardedLive = live.replace("if (at >= 0) points.splice(at, 1);", "points.splice(at, 1);");
  assert.notEqual(unguardedLive, live);
  assert.ok(removePointsProblems(unguardedLive).length > 0);
});
