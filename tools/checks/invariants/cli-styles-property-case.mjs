import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const DEVTOOLS_FILE = "plugins/cli/ts/src/browse/capture/devtools.ts";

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

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
}

function isMemberAccess(node, objName, propName) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isPropertyAccessExpression(inner)) {
    return isIdent(inner.expression, objName) && inner.name.text === propName;
  }
  if (ts.isElementAccessExpression(inner)) {
    return isIdent(inner.expression, objName) && stringText(inner.argumentExpression) === propName;
  }
  return false;
}

function findFunction(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) {
      return stmt;
    }
  }
  return null;
}

function singleReturnExpr(node) {
  if (!node) return null;
  if (ts.isReturnStatement(node)) return node.expression ? unwrap(node.expression) : null;
  if (ts.isBlock(node) && node.statements.length === 1) return singleReturnExpr(node.statements[0]);
  return null;
}

function isStartsWithCustomPrefix(node, param) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "startsWith") return false;
  return isIdent(callee.expression, param) && stringText(call.arguments[0]) === "--";
}

function isNegatedStartsWithCustomPrefix(node, param) {
  const expr = unwrap(node);
  return Boolean(
    expr &&
      ts.isPrefixUnaryExpression(expr) &&
      expr.operator === ts.SyntaxKind.ExclamationToken &&
      isStartsWithCustomPrefix(expr.operand, param),
  );
}

function isToLowerCaseCall(node, identName) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 0) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "toLowerCase") return false;
  return isIdent(callee.expression, identName);
}

function isAsciiLowercaseReplace(node, param) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 2) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "replace") return false;
  if (!isIdent(callee.expression, param)) return false;
  const pattern = unwrap(call.arguments[0]);
  if (!pattern || !ts.isRegularExpressionLiteral(pattern)) return false;
  const raw = pattern.text;
  const lastSlash = raw.lastIndexOf("/");
  if (!raw.startsWith("/") || lastSlash <= 1) return false;
  const source = raw.slice(1, lastSlash);
  const flags = raw.slice(lastSlash + 1);
  if ((source !== "[A-Z]+" && source !== "[A-Z]") || !flags.includes("g") || flags.includes("i")) return false;
  const callback = unwrap(call.arguments[1]);
  if (!callback || (!ts.isArrowFunction(callback) && !ts.isFunctionExpression(callback))) return false;
  if (callback.parameters.length !== 1 || !ts.isIdentifier(callback.parameters[0].name)) return false;
  const cbParam = callback.parameters[0].name.text;
  const body = ts.isBlock(callback.body) ? singleReturnExpr(callback.body) : unwrap(callback.body);
  return isToLowerCaseCall(body, cbParam);
}

function isPropertyNameCall(node, argPredicate) {
  const call = unwrap(node);
  return Boolean(
    call &&
      ts.isCallExpression(call) &&
      isIdent(call.expression, "propertyName") &&
      call.arguments.length === 1 &&
      argPredicate(call.arguments[0]),
  );
}

function objectPropertyKey(prop) {
  if (ts.isShorthandPropertyAssignment(prop)) return prop.name.text;
  if (ts.isPropertyAssignment(prop)) {
    if (ts.isIdentifier(prop.name)) return prop.name.text;
    if (ts.isStringLiteral(prop.name) || ts.isNoSubstitutionTemplateLiteral(prop.name)) return prop.name.text;
  }
  return null;
}

function walk(node, visit) {
  visit(node);
  ts.forEachChild(node, (child) => walk(child, visit));
}

function isAssignedTo(rootNode, identName) {
  let assigned = false;
  walk(rootNode, (node) => {
    if (assigned) return;
    if (
      ts.isBinaryExpression(node) &&
      node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment &&
      node.operatorToken.kind <= ts.SyntaxKind.LastAssignment &&
      isIdent(node.left, identName)
    ) {
      assigned = true;
    } else if (
      ts.isPrefixUnaryExpression(node) &&
      (node.operator === ts.SyntaxKind.PlusPlusToken || node.operator === ts.SyntaxKind.MinusMinusToken) &&
      isIdent(node.operand, identName)
    ) {
      assigned = true;
    } else if (ts.isPostfixUnaryExpression(node) && isIdent(node.operand, identName)) {
      assigned = true;
    }
  });
  return assigned;
}

function collectConstLocals(body, initPredicate) {
  const locals = new Set();
  walk(body, (node) => {
    if (
      ts.isVariableDeclaration(node) &&
      ts.isIdentifier(node.name) &&
      node.initializer &&
      ts.isVariableDeclarationList(node.parent) &&
      (node.parent.flags & ts.NodeFlags.Const) !== 0 &&
      initPredicate(node.initializer)
    ) {
      const name = node.name.text;
      if (!isAssignedTo(body, name)) locals.add(name);
    }
  });
  return locals;
}

function checkPropertyNameFn(sf) {
  const fn = findFunction(sf, "propertyName");
  if (!fn || fn.parameters.length !== 1 || !ts.isIdentifier(fn.parameters[0].name)) {
    return ["missing top-level propertyName(name) function"];
  }
  const param = fn.parameters[0].name.text;
  const stmts = fn.body.statements;
  if (stmts.length === 1) {
    const expr = singleReturnExpr(stmts[0]);
    if (expr && ts.isConditionalExpression(expr)) {
      const normal =
        isStartsWithCustomPrefix(expr.condition, param) &&
        isIdent(expr.whenTrue, param) &&
        isAsciiLowercaseReplace(expr.whenFalse, param);
      const negated =
        isNegatedStartsWithCustomPrefix(expr.condition, param) &&
        isAsciiLowercaseReplace(expr.whenTrue, param) &&
        isIdent(expr.whenFalse, param);
      if (normal || negated) return [];
    }
  } else if (stmts.length === 2 && ts.isIfStatement(stmts[0]) && !stmts[0].elseStatement) {
    const first = singleReturnExpr(stmts[0].thenStatement);
    const second = singleReturnExpr(stmts[1]);
    const normal =
      isStartsWithCustomPrefix(stmts[0].expression, param) &&
      isIdent(first, param) &&
      isAsciiLowercaseReplace(second, param);
    const negated =
      isNegatedStartsWithCustomPrefix(stmts[0].expression, param) &&
      isAsciiLowercaseReplace(first, param) &&
      isIdent(second, param);
    if (normal || negated) return [];
  }
  return ['propertyName must return param unchanged when param.startsWith("--") and ASCII-lowercase [A-Z] with /g (without /i) otherwise'];
}

function checkDeclarationsFn(sf) {
  const fn = findFunction(sf, "declarations");
  if (!fn) return ["missing top-level declarations function"];
  const problems = [];
  const normalizedLocals = collectConstLocals(fn.body, (init) =>
    isPropertyNameCall(init, (arg) => isMemberAccess(arg, "property", "name")),
  );
  const declVars = new Set();
  let foundDeclObject = false;

  walk(fn.body, (node) => {
    if (!ts.isObjectLiteralExpression(node)) return;
    let nameProp = null;
    let hasValue = false;
    for (const prop of node.properties) {
      const key = objectPropertyKey(prop);
      if (key === "name") nameProp = prop;
      if (key === "value") hasValue = true;
    }
    if (!nameProp || !hasValue) return;
    foundDeclObject = true;
    const valid = ts.isShorthandPropertyAssignment(nameProp)
      ? normalizedLocals.has(nameProp.name.text)
      : isPropertyNameCall(nameProp.initializer, (arg) => isMemberAccess(arg, "property", "name")) ||
        (ts.isIdentifier(unwrap(nameProp.initializer)) && normalizedLocals.has(unwrap(nameProp.initializer).text));
    if (!valid) {
      problems.push("declarations must normalize property name via propertyName(property[\"name\"]) in declaration object");
      return;
    }
    if (
      ts.isVariableDeclaration(node.parent) &&
      node.parent.initializer === node &&
      ts.isIdentifier(node.parent.name) &&
      ts.isVariableDeclarationList(node.parent.parent) &&
      (node.parent.parent.flags & ts.NodeFlags.Const) !== 0 &&
      !isAssignedTo(fn.body, node.parent.name.text)
    ) {
      declVars.add(node.parent.name.text);
    }
  });

  if (!foundDeclObject) {
    problems.push("declarations must construct a declaration object with normalized name and value");
  }

  let foundByNameOp = false;
  walk(fn.body, (node) => {
    if (!ts.isCallExpression(node)) return;
    const callee = unwrap(node.expression);
    if (!callee || !ts.isPropertyAccessExpression(callee) || !isIdent(callee.expression, "byName")) return;
    if (!["get", "delete", "set"].includes(callee.name.text)) return;
    foundByNameOp = true;
    const keyArg = unwrap(node.arguments[0]);
    const validDeclMember =
      keyArg &&
      ts.isPropertyAccessExpression(keyArg) &&
      keyArg.name.text === "name" &&
      ts.isIdentifier(unwrap(keyArg.expression)) &&
      declVars.has(unwrap(keyArg.expression).text);
    const validLocal = keyArg && ts.isIdentifier(keyArg) && normalizedLocals.has(keyArg.text);
    if (!validDeclMember && !validLocal) {
      problems.push(`declarations must key byName.${callee.name.text} by the normalized declaration name`);
    }
  });

  if (!foundByNameOp) problems.push("declarations must store and look up entries in byName using the normalized name");
  return problems;
}

function isPropertyNameCallback(node) {
  const cb = unwrap(node);
  if (!cb) return false;
  if (ts.isIdentifier(cb)) return cb.text === "propertyName";
  if (!ts.isArrowFunction(cb) && !ts.isFunctionExpression(cb)) return false;
  if (cb.parameters.length !== 1 || !ts.isIdentifier(cb.parameters[0].name)) return false;
  const param = cb.parameters[0].name.text;
  const body = ts.isBlock(cb.body) ? singleReturnExpr(cb.body) : unwrap(cb.body);
  return isPropertyNameCall(body, (arg) => isIdent(arg, param));
}

function isSplitCsvCall(node, param) {
  const call = unwrap(node);
  return Boolean(
    call &&
      ts.isCallExpression(call) &&
      isIdent(call.expression, "splitCsv") &&
      call.arguments.length === 1 &&
      isIdent(call.arguments[0], param),
  );
}

function isNormalizedSplit(node, param) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "map") return false;
  return isSplitCsvCall(callee.expression, param) && isPropertyNameCallback(call.arguments[0]);
}

function checkWantedPropertiesFn(sf) {
  const fn = findFunction(sf, "wantedProperties");
  if (!fn || fn.parameters.length !== 1 || !ts.isIdentifier(fn.parameters[0].name)) {
    return ["missing top-level wantedProperties(given) function"];
  }
  const param = fn.parameters[0].name.text;
  const normalizedLocals = collectConstLocals(fn.body, (init) => isNormalizedSplit(init, param));
  const problems = [];
  let foundReturnedSet = false;

  walk(fn.body, (node) => {
    if (!ts.isReturnStatement(node) || !node.expression) return;
    walk(node.expression, (inner) => {
      if (!ts.isNewExpression(inner) || !isIdent(inner.expression, "Set")) return;
      foundReturnedSet = true;
      const args = inner.arguments ?? [];
      if (args.length !== 1) {
        problems.push("wantedProperties must construct the returned Set from propertyName-normalized splitCsv output");
        return;
      }
      const arg = unwrap(args[0]);
      const valid = isNormalizedSplit(arg, param) || (arg && ts.isIdentifier(arg) && normalizedLocals.has(arg.text));
      if (!valid) {
        problems.push("wantedProperties must pass splitCsv(given).map(propertyName) into the returned Set");
      }
    });
  });

  if (!foundReturnedSet) problems.push("wantedProperties must return a Set normalized with propertyName");
  return problems;
}

function checkComputedStylesFn(sf) {
  const fn = findFunction(sf, "computedStyles");
  if (!fn) return ["missing top-level computedStyles function"];
  const normalizedLocals = collectConstLocals(fn.body, (init) =>
    isPropertyNameCall(init, (arg) => isMemberAccess(arg, "item", "name")),
  );
  const problems = [];
  let foundSet = false;

  walk(fn.body, (node) => {
    if (!ts.isCallExpression(node)) return;
    const callee = unwrap(node.expression);
    if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "set") return;
    foundSet = true;
    const key = node.arguments[0];
    const valid =
      isPropertyNameCall(key, (arg) => isMemberAccess(arg, "item", "name")) ||
      (key && ts.isIdentifier(unwrap(key)) && normalizedLocals.has(unwrap(key).text));
    if (!valid) {
      problems.push("computedStyles must normalize keys with propertyName(item[\"name\"]) before storing them");
    }
  });

  if (!foundSet) problems.push("computedStyles must store computed style entries using propertyName-normalized keys");
  return problems;
}

function checkStylesPropertyCase(source) {
  const sf = ts.createSourceFile(`/${DEVTOOLS_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  return [
    ...checkPropertyNameFn(sf),
    ...checkDeclarationsFn(sf),
    ...checkWantedPropertiesFn(sf),
    ...checkComputedStylesFn(sf),
  ];
}

test("styles command normalizes standard CSS property names to ASCII lowercase while keeping custom properties case-sensitive (#20635)", () => {
  assert.deepEqual(checkStylesPropertyCase(read(DEVTOOLS_FILE)), []);
});

const FIXTURE = `export function propertyName(name: string): string {
  return name.startsWith("--") ? name : name.replace(/[A-Z]+/gu, (letters) => letters.toLowerCase());
}

function declarations(style: Record<string, unknown>, origin: string, order: number, agent = false) {
  const byName = new Map<string, { name: string }>();
  for (const property of [] as Record<string, string>[]) {
    const important = false;
    const declared = { name: propertyName(property["name"]), value: property["value"].replace(IMPORTANT, ""), important, origin, order, agent };
    const earlier = byName.get(declared.name);
    if (earlier !== undefined) continue;
    byName.delete(declared.name);
    byName.set(declared.name, declared);
  }
  return [...byName.values()];
}

async function computedStyles() {
  const out = new Map<string, string>();
  for (const item of [] as Record<string, string>[]) {
    out.set(propertyName(item["name"]), item["value"]);
  }
  return out;
}

export function wantedProperties(given: unknown): Set<string> | null {
  if (typeof given !== "string") return null;
  const names = splitCsv(given).map(propertyName);
  return names.length > 0 ? new Set(names) : null;
}
`;

test("styles property-case invariant rejects regressions across propertyName, declarations, wantedProperties, and computedStyles", () => {
  assert.deepEqual(checkStylesPropertyCase(FIXTURE), []);

  const propertyNameLine = 'return name.startsWith("--") ? name : name.replace(/[A-Z]+/gu, (letters) => letters.toLowerCase());';
  const declarationLine = 'const declared = { name: propertyName(property["name"]), value: property["value"].replace(IMPORTANT, ""), important, origin, order, agent };';
  const wantedLine = "const names = splitCsv(given).map(propertyName);";
  const computedLine = 'out.set(propertyName(item["name"]), item["value"]);';

  const mutations = [
    [propertyNameLine, "return name.replace(/[A-Z]+/gu, (letters) => letters.toLowerCase());"],
    [propertyNameLine, 'return name.startsWith("-") ? name : name.replace(/[A-Z]+/gu, (letters) => letters.toLowerCase());'],
    [propertyNameLine, 'return name.startsWith("--") ? name.replace(/[A-Z]+/gu, (letters) => letters.toLowerCase()) : name;'],
    [propertyNameLine, 'return name.startsWith("--") ? name.toLowerCase() : name.replace(/[A-Z]+/gu, (letters) => letters.toLowerCase());'],
    [propertyNameLine, 'return name.startsWith("--") ? name : name.toLowerCase();'],
    [propertyNameLine, 'return name.startsWith("--") ? name : name.replace(/[A-Z]+/u, (letters) => letters.toLowerCase());'],
    [propertyNameLine, 'return name.startsWith("--") ? name : name.replace(/[A-Z]+/giu, (letters) => letters.toLowerCase());'],
    [declarationLine, 'const declared = { name: property["name"], value: property["value"].replace(IMPORTANT, ""), important, origin, order, agent };'],
    [declarationLine, 'propertyName(property["name"]);\n    const declared = { name: property["name"], value: property["value"].replace(IMPORTANT, ""), important, origin, order, agent };'],
    [wantedLine, "const names = splitCsv(given);"],
    [wantedLine, "const names = splitCsv(given).map((name) => name.toLowerCase());"],
    [computedLine, 'out.set(item["name"], item["value"]);'],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const mutated = FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, FIXTURE);
    assert.ok(checkStylesPropertyCase(mutated).length > 0, `expected invariant failure for mutation: ${replacement}`);
  }

  const validRefactors = [
    [wantedLine, "const names = splitCsv(given).map((name) => propertyName(name));"],
    [propertyNameLine, 'if (name.startsWith("--")) return name;\n  return name.replace(/[A-Z]+/gu, (letters) => letters.toLowerCase());'],
  ];

  for (const [target, replacement] of validRefactors) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const refactored = FIXTURE.replace(target, replacement);
    assert.deepEqual(checkStylesPropertyCase(refactored), [], `expected valid refactor to pass: ${replacement}`);
  }
});
