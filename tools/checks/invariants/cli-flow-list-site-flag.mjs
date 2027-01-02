import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const FLOWS_FILE = "plugins/cli/ts/src/browse/flows/flows.ts";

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

function numberValue(node) {
  const inner = unwrap(node);
  return inner && ts.isNumericLiteral(inner) ? Number(inner.text) : null;
}

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && (name === undefined || inner.text === name));
}

function isFunctionNode(node) {
  return (
    ts.isFunctionDeclaration(node) ||
    ts.isFunctionExpression(node) ||
    ts.isArrowFunction(node) ||
    ts.isMethodDeclaration(node)
  );
}

function walkNoNestedFn(node, visit) {
  if (!node) return;
  visit(node);
  if (isFunctionNode(node)) return;
  ts.forEachChild(node, (child) => walkNoNestedFn(child, visit));
}

function containsNoNestedFn(node, predicate) {
  let found = false;
  walkNoNestedFn(node, (current) => {
    if (!found && predicate(current)) found = true;
  });
  return found;
}

function findRunLocal(sf) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === "runLocal" && stmt.body) return stmt;
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (!ts.isIdentifier(decl.name) || decl.name.text !== "runLocal" || !decl.initializer) continue;
        const init = unwrap(decl.initializer);
        if (init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init)) && init.body) return init;
      }
    }
  }
  return null;
}

function findActionName(body) {
  for (const stmt of body.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (!init) continue;
      if (
        ts.isBinaryExpression(init) &&
        init.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken &&
        stringText(init.right) === "list"
      ) {
        return decl.name.text;
      }
      if (ts.isElementAccessExpression(init) && numberValue(init.argumentExpression) === 0 && isIdent(init.expression, "args")) {
        return decl.name.text;
      }
    }
  }
  return "action";
}

function isActionListCondition(expr, actionName) {
  const inner = unwrap(expr);
  if (!inner || !ts.isBinaryExpression(inner)) return false;
  const op = inner.operatorToken.kind;
  if (op !== ts.SyntaxKind.EqualsEqualsEqualsToken && op !== ts.SyntaxKind.EqualsEqualsToken) return false;
  return (
    (isIdent(inner.left, actionName) && stringText(inner.right) === "list") ||
    (stringText(inner.left) === "list" && isIdent(inner.right, actionName))
  );
}

function findListBranchStatements(body) {
  if (!ts.isBlock(body)) return null;
  const actionName = findActionName(body);
  for (const stmt of body.statements) {
    if (ts.isIfStatement(stmt) && isActionListCondition(stmt.expression, actionName)) {
      return ts.isBlock(stmt.thenStatement) ? [...stmt.thenStatement.statements] : [stmt.thenStatement];
    }
    if (ts.isSwitchStatement(stmt) && isIdent(stmt.expression, actionName)) {
      for (const clause of stmt.caseBlock.clauses) {
        if (ts.isCaseClause(clause) && stringText(clause.expression) === "list") return [...clause.statements];
      }
    }
  }
  return null;
}

function isParseSiteFlagsCall(node) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner) || inner.arguments.length < 2) return false;
  return isIdent(inner.expression, "parse") && isIdent(inner.arguments[1], "SITE_FLAGS");
}

function bindingKeyName(element) {
  const prop = element.propertyName ?? element.name;
  return ts.isIdentifier(prop) || ts.isStringLiteral(prop) ? prop.text : null;
}

function findSiteParse(stmts) {
  for (const stmt of stmts) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!decl.initializer || !isParseSiteFlagsCall(decl.initializer)) continue;
      if (!ts.isArrayBindingPattern(decl.name) || decl.name.elements.length < 2) return { error: "runLocal list branch must destructure [options, positional] from parse(..., SITE_FLAGS)" };
      const first = decl.name.elements[0];
      const second = decl.name.elements[1];
      if (!ts.isBindingElement(first)) return { error: "runLocal list branch discards options from parse(..., SITE_FLAGS)" };
      if (!ts.isBindingElement(second) || !ts.isIdentifier(second.name)) return { error: "runLocal list branch must bind positional as an identifier" };
      let optionsName = null;
      let siteBindingName = null;
      if (ts.isIdentifier(first.name)) {
        optionsName = first.name.text;
      } else if (ts.isObjectBindingPattern(first.name)) {
        const siteEl = first.name.elements.find((el) => bindingKeyName(el) === "site");
        if (!siteEl || !ts.isIdentifier(siteEl.name)) {
          return { error: "runLocal list branch must capture site from parse(..., SITE_FLAGS) options" };
        }
        siteBindingName = siteEl.name.text;
      } else {
        return { error: "runLocal list branch must bind options from parse(..., SITE_FLAGS)" };
      }
      return { optionsName, siteBindingName, positionalName: second.name.text };
    }
  }
  return { error: "runLocal list branch must call parse(..., SITE_FLAGS) and capture options and positional" };
}

function isDirectSiteOptionAccess(node, parsed) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (parsed.siteBindingName && ts.isIdentifier(inner) && inner.text === parsed.siteBindingName) return true;
  if (!parsed.optionsName) return false;
  if (ts.isPropertyAccessExpression(inner) && isIdent(inner.expression, parsed.optionsName) && inner.name.text === "site") return true;
  if (
    ts.isElementAccessExpression(inner) &&
    isIdent(inner.expression, parsed.optionsName) &&
    stringText(inner.argumentExpression) === "site"
  ) {
    return true;
  }
  return false;
}

function isDirectPositionalFirst(node, parsed) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isElementAccessExpression(inner) &&
      isIdent(inner.expression, parsed.positionalName) &&
      numberValue(inner.argumentExpression) === 0,
  );
}

function isPositionalLength(node, parsed) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isPropertyAccessExpression(inner) &&
      isIdent(inner.expression, parsed.positionalName) &&
      inner.name.text === "length",
  );
}

function isUsageThrow(stmt) {
  if (!stmt || !ts.isThrowStatement(stmt)) return false;
  const expr = unwrap(stmt.expression);
  return Boolean(expr && ts.isNewExpression(expr) && isIdent(expr.expression, "Usage"));
}

function hasDirectUsageThrow(stmt) {
  if (!stmt) return false;
  if (isUsageThrow(stmt)) return true;
  if (ts.isBlock(stmt)) return stmt.statements.some((inner) => isUsageThrow(inner));
  return false;
}

function disjuncts(node, out = []) {
  const expr = unwrap(node);
  if (!expr) return out;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
    disjuncts(expr.left, out);
    disjuncts(expr.right, out);
  } else {
    out.push(expr);
  }
  return out;
}

function conjuncts(node, out = []) {
  const expr = unwrap(node);
  if (!expr) return out;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
    conjuncts(expr.left, out);
    conjuncts(expr.right, out);
  } else {
    out.push(expr);
  }
  return out;
}

function isUndefinedIdent(node) {
  return isIdent(node, "undefined");
}

function isExtraPositionalCheck(node, parsed) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.GreaterThanToken) return isPositionalLength(expr.left, parsed) && numberValue(expr.right) === 1;
  if (op === ts.SyntaxKind.LessThanToken) return numberValue(expr.left) === 1 && isPositionalLength(expr.right, parsed);
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return isPositionalLength(expr.left, parsed) && numberValue(expr.right) === 2;
  if (op === ts.SyntaxKind.LessThanEqualsToken) return numberValue(expr.left) === 2 && isPositionalLength(expr.right, parsed);
  return false;
}

function isPositionalPresentCheck(node, parsed, isPosFirstRef) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.GreaterThanToken) return isPositionalLength(expr.left, parsed) && numberValue(expr.right) === 0;
  if (op === ts.SyntaxKind.LessThanToken) return numberValue(expr.left) === 0 && isPositionalLength(expr.right, parsed);
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) return isPositionalLength(expr.left, parsed) && numberValue(expr.right) === 1;
  if (op === ts.SyntaxKind.LessThanEqualsToken) return numberValue(expr.left) === 1 && isPositionalLength(expr.right, parsed);
  if (op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken) {
    if (isPositionalLength(expr.left, parsed) && numberValue(expr.right) === 0) return true;
    if (numberValue(expr.left) === 0 && isPositionalLength(expr.right, parsed)) return true;
    if (isPosFirstRef(expr.left) && isUndefinedIdent(expr.right)) return true;
    if (isUndefinedIdent(expr.left) && isPosFirstRef(expr.right)) return true;
  }
  return false;
}

function isPositionalAbsentCheck(node, parsed, isPosFirstRef) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken) {
    if (isPositionalLength(expr.left, parsed) && numberValue(expr.right) === 0) return true;
    if (numberValue(expr.left) === 0 && isPositionalLength(expr.right, parsed)) return true;
    if (isPosFirstRef(expr.left) && isUndefinedIdent(expr.right)) return true;
    if (isUndefinedIdent(expr.left) && isPosFirstRef(expr.right)) return true;
  }
  return false;
}

function isExplicitSiteDefinedCheck(node, parsed, isSiteRef) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isBinaryExpression(expr)) {
    const op = expr.operatorToken.kind;
    if (op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken) {
      return (isSiteRef(expr.left) && isUndefinedIdent(expr.right)) || (isUndefinedIdent(expr.left) && isSiteRef(expr.right));
    }
    if (op === ts.SyntaxKind.InKeyword && parsed.optionsName) {
      return stringText(expr.left) === "site" && isIdent(expr.right, parsed.optionsName);
    }
  }
  if (ts.isCallExpression(expr) && parsed.optionsName && expr.arguments.length === 2) {
    const callee = unwrap(expr.expression);
    if (
      callee &&
      ts.isPropertyAccessExpression(callee) &&
      isIdent(callee.expression, "Object") &&
      callee.name.text === "hasOwn" &&
      isIdent(expr.arguments[0], parsed.optionsName) &&
      stringText(expr.arguments[1]) === "site"
    ) {
      return true;
    }
  }
  return false;
}

function isExplicitSiteUndefinedCheck(node, isSiteRef) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken) {
    return (isSiteRef(expr.left) && isUndefinedIdent(expr.right)) || (isUndefinedIdent(expr.left) && isSiteRef(expr.right));
  }
  return false;
}

function undefinedComparison(node, identName) {
  let negated = false;
  let current = unwrap(node);
  while (current && ts.isPrefixUnaryExpression(current) && current.operator === ts.SyntaxKind.ExclamationToken) {
    negated = !negated;
    current = unwrap(current.operand);
  }
  if (!current || !ts.isBinaryExpression(current)) return null;
  const op = current.operatorToken.kind;
  const isEq = op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsToken;
  const isNeq = op === ts.SyntaxKind.ExclamationEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsToken;
  if (!isEq && !isNeq) return null;
  const matches =
    (isIdent(current.left, identName) && isUndefinedIdent(current.right)) ||
    (isUndefinedIdent(current.left) && isIdent(current.right, identName));
  if (!matches) return null;
  const isUndefined = isEq ? !negated : negated;
  return isUndefined ? "isUndefined" : "isDefined";
}

function isCheckSiteCallOf(node, identName) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner) || !isIdent(inner.expression, "checkSite")) return false;
  return inner.arguments.some((arg) => containsNoNestedFn(arg, (sub) => isIdent(sub, identName)));
}

function containsCheckSiteCall(node) {
  return containsNoNestedFn(node, (sub) => ts.isCallExpression(sub) && isIdent(sub.expression, "checkSite"));
}

function containsCheckSiteCallOf(node, identName) {
  return containsNoNestedFn(node, (sub) => isCheckSiteCallOf(sub, identName));
}

function isAssignmentTo(stmt, varName, predicate) {
  if (!stmt) return false;
  const target = ts.isBlock(stmt) ? stmt.statements : [stmt];
  return target.some((entry) => {
    if (!ts.isExpressionStatement(entry)) return false;
    const expr = unwrap(entry.expression);
    return Boolean(
      expr &&
        ts.isBinaryExpression(expr) &&
        expr.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        isIdent(expr.left, varName) &&
        predicate(expr.right),
    );
  });
}

function isSafeGivenInit(init, parsed, isPosFirstRef, isSiteRef) {
  const expr = unwrap(init);
  if (!expr) return false;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.QuestionQuestionToken) {
    return (
      (isPosFirstRef(expr.left) && isSiteRef(expr.right)) ||
      (isSiteRef(expr.left) && isPosFirstRef(expr.right))
    );
  }
  if (ts.isConditionalExpression(expr)) {
    if (isPositionalPresentCheck(expr.condition, parsed, isPosFirstRef)) {
      return isPosFirstRef(expr.whenTrue) && isSiteRef(expr.whenFalse);
    }
    if (isPositionalAbsentCheck(expr.condition, parsed, isPosFirstRef)) {
      return isSiteRef(expr.whenTrue) && isPosFirstRef(expr.whenFalse);
    }
    if (isExplicitSiteDefinedCheck(expr.condition, parsed, isSiteRef)) {
      return isSiteRef(expr.whenTrue) && isPosFirstRef(expr.whenFalse);
    }
    if (isExplicitSiteUndefinedCheck(expr.condition, isSiteRef)) {
      return isPosFirstRef(expr.whenTrue) && isSiteRef(expr.whenFalse);
    }
  }
  return false;
}

export function flowListSiteProblems(source) {
  const sf = ts.createSourceFile(FLOWS_FILE, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const runLocal = findRunLocal(sf);
  if (!runLocal) return ["missing runLocal function"];
  const listStmts = findListBranchStatements(runLocal.body);
  if (!listStmts) return ['missing action === "list" branch in runLocal'];

  const parsed = findSiteParse(listStmts);
  if (parsed.error) return [parsed.error];

  const siteOptionVars = new Set();
  const posFirstVars = new Set();
  const isSiteRef = (node) => {
    const inner = unwrap(node);
    return isDirectSiteOptionAccess(inner, parsed) || Boolean(inner && ts.isIdentifier(inner) && siteOptionVars.has(inner.text));
  };
  const isPosFirstRef = (node) => {
    const inner = unwrap(node);
    return isDirectPositionalFirst(inner, parsed) || Boolean(inner && ts.isIdentifier(inner) && posFirstVars.has(inner.text));
  };

  for (const stmt of listStmts) {
    walkNoNestedFn(stmt, (node) => {
      if (!ts.isVariableDeclaration(node) || !ts.isIdentifier(node.name) || !node.initializer) return;
      if (isSiteRef(node.initializer)) siteOptionVars.add(node.name.text);
      if (isPosFirstRef(node.initializer)) posFirstVars.add(node.name.text);
    });
  }

  const problems = [];
  let readsSiteOption = false;
  let truthinessCombine = false;
  let listingCall = null;
  for (const stmt of listStmts) {
    walkNoNestedFn(stmt, (node) => {
      if (isDirectSiteOptionAccess(node, parsed)) readsSiteOption = true;
      if (ts.isCallExpression(node) && isIdent(node.expression, "listing")) {
        if (!listingCall || node.getStart(sf) < listingCall.getStart(sf)) listingCall = node;
      }
      if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
        const leftSite = containsNoNestedFn(node.left, isSiteRef);
        const rightSite = containsNoNestedFn(node.right, isSiteRef);
        const leftPos = containsNoNestedFn(node.left, isPosFirstRef);
        const rightPos = containsNoNestedFn(node.right, isPosFirstRef);
        if ((leftPos && rightSite) || (leftSite && rightPos)) truthinessCombine = true;
      }
    });
  }

  if (!readsSiteOption) {
    problems.push('runLocal list branch must read options["site"] or options.site');
  }
  if (truthinessCombine) {
    problems.push("runLocal list branch must not combine positional[0] and site option with ||");
  }

  const listingStart = listingCall ? listingCall.getStart(sf) : Number.POSITIVE_INFINITY;
  let hasExtraPositionalGuard = false;
  let hasConflictGuard = false;

  const walkGuards = (stmts, outerConjuncts) => {
    for (const stmt of stmts) {
      if (stmt.getStart(sf) >= listingStart) break;
      if (!ts.isIfStatement(stmt)) continue;
      if (hasDirectUsageThrow(stmt.thenStatement)) {
        for (const branch of disjuncts(stmt.expression)) {
          const terms = [...outerConjuncts, ...conjuncts(branch)];
          if (terms.some((term) => isExtraPositionalCheck(term, parsed))) hasExtraPositionalGuard = true;
          if (terms.some((term) => isPositionalPresentCheck(term, parsed, isPosFirstRef)) && terms.some((term) => isExplicitSiteDefinedCheck(term, parsed, isSiteRef))) {
            hasConflictGuard = true;
          }
        }
      }
      const hasOr = disjuncts(stmt.expression).length > 1;
      const innerConjuncts = hasOr ? outerConjuncts : [...outerConjuncts, ...conjuncts(stmt.expression)];
      const innerStmts = ts.isBlock(stmt.thenStatement) ? [...stmt.thenStatement.statements] : [stmt.thenStatement];
      walkGuards(innerStmts, innerConjuncts);
    }
  };
  walkGuards(listStmts, []);

  if (!hasExtraPositionalGuard) {
    problems.push("runLocal list branch must throw Usage before listing() when positional.length > 1");
  }
  if (!hasConflictGuard) {
    problems.push('runLocal list branch must throw Usage before listing() when positional[0] and options["site"] !== undefined are both given');
  }

  let givenVar = null;
  for (const stmt of listStmts) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      if (isSafeGivenInit(decl.initializer, parsed, isPosFirstRef, isSiteRef)) {
        givenVar = decl.name.text;
      }
    }
  }
  if (!givenVar) {
    problems.push('runLocal list branch must combine positional[0] and options["site"] without truthiness before checkSite');
    return problems;
  }

  let siteVar = null;
  let hasExplicitUndefinedCheck = false;
  for (const stmt of listStmts) {
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
        const init = unwrap(decl.initializer);
        if (init && ts.isConditionalExpression(init)) {
          const cmp = undefinedComparison(init.condition, givenVar);
          if (cmp === "isUndefined" && !containsCheckSiteCall(init.whenTrue) && containsCheckSiteCallOf(init.whenFalse, givenVar)) {
            hasExplicitUndefinedCheck = true;
            siteVar = decl.name.text;
          } else if (cmp === "isDefined" && containsCheckSiteCallOf(init.whenTrue, givenVar) && !containsCheckSiteCall(init.whenFalse)) {
            hasExplicitUndefinedCheck = true;
            siteVar = decl.name.text;
          }
        }
      }
    }
    if (ts.isIfStatement(stmt)) {
      const cmp = undefinedComparison(stmt.expression, givenVar);
      if (!cmp) continue;
      for (const candidate of listStmts) {
        if (!ts.isVariableStatement(candidate)) continue;
        for (const decl of candidate.declarationList.declarations) {
          if (!ts.isIdentifier(decl.name)) continue;
          const name = decl.name.text;
          const initIsNull = decl.initializer ? unwrap(decl.initializer)?.kind === ts.SyntaxKind.NullKeyword : false;
          if (
            cmp === "isDefined" &&
            isAssignmentTo(stmt.thenStatement, name, (rhs) => containsCheckSiteCallOf(rhs, givenVar)) &&
            !containsCheckSiteCall(stmt.elseStatement) &&
            (initIsNull || (stmt.elseStatement && isAssignmentTo(stmt.elseStatement, name, (rhs) => unwrap(rhs)?.kind === ts.SyntaxKind.NullKeyword)))
          ) {
            hasExplicitUndefinedCheck = true;
            siteVar = name;
          } else if (
            cmp === "isUndefined" &&
            stmt.elseStatement &&
            !containsCheckSiteCall(stmt.thenStatement) &&
            isAssignmentTo(stmt.elseStatement, name, (rhs) => containsCheckSiteCallOf(rhs, givenVar)) &&
            (initIsNull || isAssignmentTo(stmt.thenStatement, name, (rhs) => unwrap(rhs)?.kind === ts.SyntaxKind.NullKeyword))
          ) {
            hasExplicitUndefinedCheck = true;
            siteVar = name;
          }
        }
      }
    }
  }

  if (!hasExplicitUndefinedCheck) {
    problems.push("runLocal list branch must check given === undefined (not truthiness) before calling checkSite");
  }
  if (!listingCall) {
    problems.push("runLocal list branch must call listing(root, site)");
  } else if (siteVar && (listingCall.arguments.length < 2 || !isIdent(listingCall.arguments[1], siteVar))) {
    problems.push("runLocal list branch must pass the checked site variable to listing()");
  }
  return problems;
}

test("runLocal list branch honors --site, rejects extra/conflicting args, and checks undefined before checkSite (#20698)", () => {
  assert.deepEqual(flowListSiteProblems(read(FLOWS_FILE)), []);
});

test("the flow list --site invariant rejects regressions and accepts valid AST forms (#20698)", () => {
  const wrapListBranch = (body) =>
    `export function runLocal(root: string, args: string[], pageUrl: string | null = null): Result {\n  const action = args[0] ?? "list";\n  if (action === "list") {\n${body}\n  }\n  return new Result({}, "", true);\n}`;

  const rejected = [
    [
      "elided options",
      wrapListBranch(`
        const [, positional] = parse(args.slice(1), SITE_FLAGS);
        const site = positional.length > 0 ? checkSite(siteOf(positional[0] as string) || (positional[0] as string)) : null;
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "options captured but unused",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1) throw new Usage("bad");
        const given = positional[0];
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "missing extra positional guard",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 0 && options["site"] !== undefined) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "missing conflict guard",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "truthiness conflict guard",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"])) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "guard throws Error instead of Usage",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Error("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "guard after listing",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Usage("bad");
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "truthiness || combine",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Usage("bad");
        const given = positional[0] || (options["site"] as string | undefined);
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "truthiness ternary before checkSite",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given ? checkSite(siteOf(given) || given) : null;
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "negated truthiness ternary before checkSite",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = !given ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "truthiness if before checkSite",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        let site: string | null = null;
        if (given) site = checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "inverted undefined check before checkSite",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? checkSite(siteOf(given) || given) : null;
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "missing checkSite call",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) throw new Usage("bad");
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? null : (siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "missing runLocal",
      "export function other(): void {}",
    ],
    [
      "missing list branch",
      `export function runLocal(root: string, args: string[]): Result { const action = args[0] ?? "list"; if (action === "show") return new Result({}, "", true); throw new Usage("bad"); }`,
    ],
  ];

  for (const [label, source] of rejected) {
    assert.ok(flowListSiteProblems(source).length > 0, `expected rejection for: ${label}`);
  }

  const accepted = [
    [
      "production form",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1 || (positional.length > 0 && options["site"] !== undefined)) {
          throw new Usage("Usage: ardia browse flow list [site] | --site <site>");
        }
        const given = positional[0] ?? (options["site"] as string | undefined);
        const site = given === undefined ? null : checkSite(siteOf(given) || given);
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "dot access, separate guards, !== undefined",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        if (positional.length > 1) throw new Usage("bad");
        if (positional.length > 0 && options.site !== undefined) throw new Usage("bad");
        const given = positional[0] ?? (options.site as string | undefined);
        const site = given !== undefined ? checkSite(siteOf(given) || given) : null;
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
    [
      "aliased siteOption, nested if, if !== undefined",
      wrapListBranch(`
        const [options, positional] = parse(args.slice(1), SITE_FLAGS);
        const siteOption = options["site"] as string | undefined;
        if (positional.length > 1) throw new Usage("bad");
        if (positional.length > 0) {
          if (siteOption !== undefined) throw new Usage("bad");
        }
        const given = positional[0] ?? siteOption;
        let site: string | null = null;
        if (given !== undefined) {
          site = checkSite(siteOf(given) || given);
        }
        const rows = listing(root, site);
        return new Result({ flows: rows }, listingText(rows), true);
      `),
    ],
  ];

  for (const [label, source] of accepted) {
    assert.deepEqual(flowListSiteProblems(source), [], `expected acceptance for: ${label}`);
  }
});
