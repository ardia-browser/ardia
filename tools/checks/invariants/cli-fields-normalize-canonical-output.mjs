import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const FIELDS_FILE = "plugins/cli/ts/src/browse/fields.ts";
const RAW_PARAM_NAMES = new Set(["text", "value"]);
const PARSE_FLOAT_CALLS = new Set(["tryParseFloat", "parseFloatText"]);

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

function lineOf(sf, node) {
  return sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1;
}

function isCallNamed(node, name) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr)) return false;
  const callee = unwrap(expr.expression);
  return Boolean(callee && ts.isIdentifier(callee) && callee.text === name);
}

function isRawTextExpr(node, rawAliases) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr)) return rawAliases.has(expr.text);
  if (ts.isTemplateExpression(expr)) return expr.templateSpans.some((span) => isRawTextExpr(span.expression, rawAliases));
  if (ts.isConditionalExpression(expr)) return isRawTextExpr(expr.whenTrue, rawAliases) || isRawTextExpr(expr.whenFalse, rawAliases);
  if (ts.isBinaryExpression(expr)) {
    const kind = expr.operatorToken.kind;
    if (
      kind === ts.SyntaxKind.BarBarToken ||
      kind === ts.SyntaxKind.QuestionQuestionToken ||
      kind === ts.SyntaxKind.PlusToken
    ) {
      return isRawTextExpr(expr.left, rawAliases) || isRawTextExpr(expr.right, rawAliases);
    }
  }
  if (ts.isCallExpression(expr)) {
    const callee = unwrap(expr.expression);
    if (callee && ts.isIdentifier(callee) && (callee.text === "trimSpace" || callee.text === "String")) {
      return expr.arguments.length >= 1 && isRawTextExpr(expr.arguments[0], rawAliases);
    }
    if (callee && ts.isPropertyAccessExpression(callee) && (callee.name.text === "trim" || callee.name.text === "slice" || callee.name.text === "toString")) {
      return isRawTextExpr(callee.expression, rawAliases);
    }
  }
  return false;
}

function collectRawAliases(fnNode, seedNames) {
  const aliases = new Set(seedNames);
  const decls = [];
  const collect = (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) decls.push(node);
    ts.forEachChild(node, collect);
  };
  collect(fnNode.body);
  let changed = true;
  while (changed) {
    changed = false;
    for (const decl of decls) {
      if (!aliases.has(decl.name.text) && isRawTextExpr(decl.initializer, aliases)) {
        aliases.add(decl.name.text);
        changed = true;
      }
    }
  }
  return aliases;
}

function isRangeCheck(expr, kindParam) {
  const inner = unwrap(expr);
  if (!inner || !ts.isBinaryExpression(inner)) return false;
  if (inner.operatorToken.kind !== ts.SyntaxKind.EqualsEqualsEqualsToken && inner.operatorToken.kind !== ts.SyntaxKind.EqualsEqualsToken) {
    return false;
  }
  const left = unwrap(inner.left);
  const right = unwrap(inner.right);
  return (
    Boolean(left && ts.isIdentifier(left) && left.text === kindParam && stringText(right) === "range") ||
    Boolean(right && ts.isIdentifier(right) && right.text === kindParam && stringText(left) === "range")
  );
}

function findRangeBranch(normalizeBody, kindParam) {
  let found = null;
  const visit = (node) => {
    if (found) return;
    if (ts.isIfStatement(node) && isRangeCheck(node.expression, kindParam)) {
      found = node.thenStatement;
      return;
    }
    if (ts.isSwitchStatement(node)) {
      const switched = unwrap(node.expression);
      if (switched && ts.isIdentifier(switched) && switched.text === kindParam) {
        const clause = node.caseBlock.clauses.find((entry) => ts.isCaseClause(entry) && stringText(entry.expression) === "range");
        if (clause) {
          found = clause;
          return;
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(normalizeBody);
  return found;
}

function isNumericStringExpr(node, numAliases, rawAliases) {
  const expr = unwrap(node);
  if (!expr || isRawTextExpr(expr, rawAliases)) return false;
  if (ts.isCallExpression(expr)) {
    const callee = unwrap(expr.expression);
    if (callee && ts.isIdentifier(callee) && callee.text === "String" && expr.arguments.length === 1) {
      const arg = unwrap(expr.arguments[0]);
      return Boolean(arg && ts.isIdentifier(arg) && numAliases.has(arg.text));
    }
    if (callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "toString" && expr.arguments.length === 0) {
      const target = unwrap(callee.expression);
      return Boolean(target && ts.isIdentifier(target) && numAliases.has(target.text));
    }
  }
  if (ts.isTemplateExpression(expr) && expr.head.text === "" && expr.templateSpans.length === 1) {
    const span = expr.templateSpans[0];
    const inner = unwrap(span.expression);
    return Boolean(span.literal.text === "" && inner && ts.isIdentifier(inner) && numAliases.has(inner.text));
  }
  return false;
}

function isFiniteGuard(node, numAliases) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr) || expr.arguments.length !== 1) return false;
  const arg = unwrap(expr.arguments[0]);
  if (!arg || !ts.isIdentifier(arg) || !numAliases.has(arg.text)) return false;
  const callee = unwrap(expr.expression);
  if (callee && ts.isIdentifier(callee) && callee.text === "isFinite") return true;
  if (callee && ts.isPropertyAccessExpression(callee)) {
    const target = unwrap(callee.expression);
    return Boolean(target && ts.isIdentifier(target) && target.text === "Number" && callee.name.text === "isFinite");
  }
  return false;
}

function isDigitPatternMatch(node, patternNames, matchNames) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr)) return matchNames.has(expr.text);
  if (ts.isCallExpression(expr)) {
    const callee = unwrap(expr.expression);
    if (callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "fullmatch") {
      const target = unwrap(callee.expression);
      return Boolean(target && ts.isIdentifier(target) && patternNames.has(target.text));
    }
  }
  return false;
}

function collectCalledHelpers(normalizeBody, topFns) {
  const called = new Set();
  const visit = (node) => {
    if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      if (callee && ts.isIdentifier(callee) && topFns.has(callee.text)) called.add(callee.text);
    }
    ts.forEachChild(node, visit);
  };
  visit(normalizeBody);
  return called;
}

function collectReturns(rootNode) {
  const returns = [];
  const visit = (node) => {
    if (node !== rootNode && (ts.isFunctionDeclaration(node) || ts.isFunctionExpression(node) || ts.isArrowFunction(node))) return;
    if (ts.isReturnStatement(node)) returns.push(node);
    ts.forEachChild(node, visit);
  };
  visit(rootNode);
  return returns;
}

function fieldsNormalizeProblems(source, path) {
  const sf = ts.createSourceFile(`/${path}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const topFns = new Map();
  const patternNames = new Set();
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name && stmt.body) topFns.set(stmt.name.text, stmt);
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (ts.isIdentifier(decl.name) && decl.initializer) {
          const init = unwrap(decl.initializer);
          if (init && ts.isNewExpression(init) && ts.isIdentifier(init.expression) && init.expression.text === "DigitPattern") {
            patternNames.add(decl.name.text);
          }
        }
      }
    }
  }

  const normalizeFn = topFns.get("normalize");
  if (!normalizeFn || normalizeFn.parameters.length < 2) {
    return [`${path}:1: missing normalize(kind, text) declaration`];
  }
  const kindParam = ts.isIdentifier(normalizeFn.parameters[0].name) ? normalizeFn.parameters[0].name.text : null;
  const textParam = ts.isIdentifier(normalizeFn.parameters[1].name) ? normalizeFn.parameters[1].name.text : null;
  if (!kindParam || !textParam) return [`${path}:${lineOf(sf, normalizeFn)}: normalize parameters must be identifiers`];

  const normalizeRawAliases = collectRawAliases(normalizeFn, [textParam]);
  for (const ret of collectReturns(normalizeFn.body)) {
    if (ret.expression && isRawTextExpr(ret.expression, normalizeRawAliases)) {
      problems.push(`${path}:${lineOf(sf, ret)}: normalize returns raw text`);
    }
  }

  for (const helperName of collectCalledHelpers(normalizeFn.body, topFns)) {
    const helper = topFns.get(helperName);
    const seeds = helper.parameters
      .filter((param) => ts.isIdentifier(param.name) && RAW_PARAM_NAMES.has(param.name.text))
      .map((param) => param.name.text);
    if (seeds.length === 0) continue;
    const rawAliases = collectRawAliases(helper, seeds);
    for (const ret of collectReturns(helper.body)) {
      if (ret.expression && isRawTextExpr(ret.expression, rawAliases)) {
        problems.push(`${path}:${lineOf(sf, ret)}: ${helperName} returns raw text`);
      }
    }
  }

  const rangeBranch = findRangeBranch(normalizeFn.body, kindParam);
  if (!rangeBranch) {
    problems.push(`${path}:${lineOf(sf, normalizeFn)}: missing range branch in normalize`);
  } else {
    const decls = [];
    const collectDecls = (node) => {
      if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) decls.push(node);
      ts.forEachChild(node, collectDecls);
    };
    collectDecls(rangeBranch);

    const numAliases = new Set();
    for (const decl of decls) {
      const init = unwrap(decl.initializer);
      if (init && (isCallNamed(init, "tryParseFloat") || isCallNamed(init, "parseFloatText"))) {
        numAliases.add(decl.name.text);
      }
    }
    let changed = true;
    while (changed) {
      changed = false;
      for (const decl of decls) {
        const init = unwrap(decl.initializer);
        if (!numAliases.has(decl.name.text) && init && ts.isIdentifier(init) && numAliases.has(init.text)) {
          numAliases.add(decl.name.text);
          changed = true;
        }
      }
    }
    if (numAliases.size === 0) {
      problems.push(`${path}:${lineOf(sf, rangeBranch)}: range branch does not parse a float`);
    } else {
      const canonicalAliases = new Set();
      changed = true;
      while (changed) {
        changed = false;
        for (const decl of decls) {
          if (canonicalAliases.has(decl.name.text)) continue;
          const init = unwrap(decl.initializer);
          if (
            isNumericStringExpr(init, numAliases, normalizeRawAliases) ||
            (init && ts.isIdentifier(init) && canonicalAliases.has(init.text))
          ) {
            canonicalAliases.add(decl.name.text);
            changed = true;
          }
        }
      }
      const finitePositions = [];
      const findGuards = (node) => {
        if (isFiniteGuard(node, numAliases)) finitePositions.push(node.getStart(sf));
        ts.forEachChild(node, findGuards);
      };
      findGuards(rangeBranch);
      if (finitePositions.length === 0) {
        problems.push(`${path}:${lineOf(sf, rangeBranch)}: range branch omits Number.isFinite check`);
      }
      const returns = collectReturns(rangeBranch);
      if (returns.length === 0) {
        problems.push(`${path}:${lineOf(sf, rangeBranch)}: range branch has no return statement`);
      }
      for (const ret of returns) {
        if (finitePositions.length > 0 && !finitePositions.some((pos) => pos < ret.getStart(sf))) {
          problems.push(`${path}:${lineOf(sf, ret)}: range branch returns before Number.isFinite check`);
        }
        const expr = ret.expression ? unwrap(ret.expression) : null;
        const ok =
          expr !== null &&
          (isNumericStringExpr(expr, numAliases, normalizeRawAliases) ||
            (ts.isIdentifier(expr) && canonicalAliases.has(expr.text) && !normalizeRawAliases.has(expr.text)));
        if (!ok) problems.push(`${path}:${lineOf(sf, ret)}: range branch must return canonical parsed number`);
      }
    }
  }

  const matchNames = new Set();
  const matchDecls = [];
  const collectMatchDecls = (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) matchDecls.push(node);
    ts.forEachChild(node, collectMatchDecls);
  };
  collectMatchDecls(sf);
  let matchChanged = true;
  while (matchChanged) {
    matchChanged = false;
    for (const decl of matchDecls) {
      if (!matchNames.has(decl.name.text) && isDigitPatternMatch(decl.initializer, patternNames, matchNames)) {
        matchNames.add(decl.name.text);
        matchChanged = true;
      }
    }
  }

  const visitGroups = (node) => {
    if (
      ts.isPropertyAccessExpression(node) &&
      node.name.text === "groups" &&
      isDigitPatternMatch(node.expression, patternNames, matchNames)
    ) {
      problems.push(`${path}:${lineOf(sf, node)}: DigitPattern match uses raw .groups`);
    } else if (
      ts.isElementAccessExpression(node) &&
      stringText(node.argumentExpression) === "groups" &&
      isDigitPatternMatch(node.expression, patternNames, matchNames)
    ) {
      problems.push(`${path}:${lineOf(sf, node)}: DigitPattern match uses raw ["groups"]`);
    } else if (
      ts.isVariableDeclaration(node) &&
      ts.isObjectBindingPattern(node.name) &&
      node.initializer &&
      isDigitPatternMatch(node.initializer, patternNames, matchNames)
    ) {
      for (const element of node.name.elements) {
        const prop = element.propertyName ? element.propertyName.getText(sf) : element.name.getText(sf);
        if (prop === "groups") problems.push(`${path}:${lineOf(sf, element)}: DigitPattern match destructures raw groups`);
      }
    }
    ts.forEachChild(node, visitGroups);
  };
  visitGroups(sf);

  const timePart = topFns.get("timePart");
  if (!timePart) {
    problems.push(`${path}:1: missing timePart helper`);
  } else {
    let usesDigits = false;
    const findDigits = (node) => {
      if (usesDigits) return;
      if (ts.isPropertyAccessExpression(node) && node.name.text === "digits" && isDigitPatternMatch(node.expression, patternNames, matchNames)) {
        usesDigits = true;
        return;
      }
      ts.forEachChild(node, findDigits);
    };
    findDigits(timePart.body);
    if (!usesDigits) problems.push(`${path}:${lineOf(sf, timePart)}: timePart does not read DigitPattern match.digits`);
  }

  return problems;
}

const VALID_FIXTURE = `
const DATE = new DigitPattern("(\\\\d{4})-(\\\\d{1,2})-(\\\\d{1,2})");
const TIME = new DigitPattern("(\\\\d{1,2})(?::(\\\\d{2})(?::(\\\\d{2})(?:\\\\.(\\\\d{1,3}))?)?)?", "i");
function datePart(kind: string, text: string, value: string): string {
  const match = DATE.fullmatch(value);
  if (!match) refuse(kind, text);
  const [y, m, d] = match.digits.map((part) => Number(part));
  return \`\${zeroPad(y, 4)}-\${zeroPad(m, 2)}-\${zeroPad(d, 2)}\`;
}
function timePart(kind: string, text: string, value: string): string {
  const match = TIME.fullmatch(trimSpace(value));
  if (!match || (match.digits[1] === undefined && !match.digits[4])) refuse(kind, text);
  const [h, m, s, fraction] = match.digits;
  let out = \`\${zeroPad(Number(h), 2)}:\${zeroPad(Number(m), 2)}\`;
  if (s !== undefined) {
    out += \`:\${zeroPad(Number(s), 2)}\`;
    if (fraction !== undefined) out += \`.\${fraction}\`;
  }
  return out;
}
export function normalize(kind: string, text: string): string {
  const value = trimSpace(text);
  if (value === "") return "";
  if (kind === "date") return datePart(kind, text, value);
  if (kind === "time") return timePart(kind, text, value);
  if (kind === "range") {
    const number = tryParseFloat(value);
    if (number === undefined || !Number.isFinite(number)) refuse(kind, text);
    return String(number);
  }
  throw new Error(kind);
}
`;

test("browse/fields.ts normalize returns canonical numeric and digit-normalized values (#20859)", () => {
  assert.deepEqual(fieldsNormalizeProblems(read(FIELDS_FILE), FIELDS_FILE), []);
});

test("fields normalize invariant accepts canonical variants and rejects raw-text regressions", () => {
  assert.deepEqual(fieldsNormalizeProblems(VALID_FIXTURE, "fixture.ts"), []);
  assert.deepEqual(fieldsNormalizeProblems(VALID_FIXTURE.replace("return String(number);", "return number.toString();"), "fixture.ts"), []);
  assert.deepEqual(fieldsNormalizeProblems(VALID_FIXTURE.replace("return String(number);", "return `${number}`;"), "fixture.ts"), []);
  assert.deepEqual(
    fieldsNormalizeProblems(VALID_FIXTURE.replace("return String(number);", "const canonical = String(number); return canonical;"), "fixture.ts"),
    [],
  );
  assert.deepEqual(
    fieldsNormalizeProblems(
      VALID_FIXTURE.replace(
        'if (kind === "range") {\n    const number = tryParseFloat(value);\n    if (number === undefined || !Number.isFinite(number)) refuse(kind, text);\n    return String(number);\n  }',
        'switch (kind) { case "range": { const number = tryParseFloat(value); if (number === undefined || !Number.isFinite(number)) refuse(kind, text); return String(number); } }',
      ),
      "fixture.ts",
    ),
    [],
  );

  const rejected = [
    ["range returns value", VALID_FIXTURE.replace("return String(number);", "return value;")],
    ["range returns text", VALID_FIXTURE.replace("return String(number);", "return text;")],
    ["range returns raw alias", VALID_FIXTURE.replace("return String(number);", "const raw = value; return raw;")],
    ["range returns String(value)", VALID_FIXTURE.replace("return String(number);", "return String(value);")],
    ["range returns template value", VALID_FIXTURE.replace("return String(number);", "return `${value}`;")],
    ["range returns value.trim()", VALID_FIXTURE.replace("return String(number);", "return value.trim();")],
    ["range omits isFinite", VALID_FIXTURE.replace(" || !Number.isFinite(number)", "")],
    ["timePart reads match.groups[3]", VALID_FIXTURE.replace("const [h, m, s, fraction] = match.digits;", "const [h, m, s] = match.digits; const fraction = match.groups[3];")],
    ["timePart reads match['groups'][3]", VALID_FIXTURE.replace("const [h, m, s, fraction] = match.digits;", 'const [h, m, s] = match.digits; const fraction = match["groups"][3];')],
    ["timePart destructures groups", VALID_FIXTURE.replace("const [h, m, s, fraction] = match.digits;", "const { groups } = match; const [h, m, s] = match.digits; const fraction = groups[3];")],
    ["datePart returns raw value", VALID_FIXTURE.replace("return `${zeroPad(y, 4)}-${zeroPad(m, 2)}-${zeroPad(d, 2)}`;", "return value;")],
    ["timePart returns template value", VALID_FIXTURE.replace("return out;", "return `${value}`;")],
    ["missing range branch", VALID_FIXTURE.replace('if (kind === "range") {', 'if (kind === "other") {')],
    ["missing normalize function", "const x = 1;"],
  ];
  for (const [label, sample] of rejected) {
    assert.ok(fieldsNormalizeProblems(sample, "fixture.ts").length > 0, label);
  }
});
