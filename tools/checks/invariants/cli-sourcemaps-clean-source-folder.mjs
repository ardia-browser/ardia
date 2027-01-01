import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const SOURCEMAPS_FILE = "plugins/cli/ts/src/browse/capture/sourcemaps.ts";

const CLEAN_SOURCE_CASES = [
  ["webpack:///src/index.js", "src/index.js"],
  ["webpack:///lib/index.js", "lib/index.js"],
  ["webpack://app/src/index.js", "src/index.js"],
  ["webpack://app/lib/index.js", "lib/index.js"],
  ["webpack:///./src/index.js", "src/index.js"],
  ["webpack:///./lib/index.js", "lib/index.js"],
  ["webpack://app/./src/index.js", "src/index.js"],
  ["vite:///src/index.js", "src/index.js"],
  ["vite:///lib/index.js", "lib/index.js"],
  ["vite://app/src/index.js", "src/index.js"],
  ["file:///Users/me/src/index.js", "Users/me/src/index.js"],
  ["file:///Other/me/src/index.js", "Other/me/src/index.js"],
  ["file://localhost/Users/me/src/index.js", "Users/me/src/index.js"],
  ["/src/index.js", "src/index.js"],
  ["./src/index.js", "src/index.js"],
  ["webpack:///src/index.js?v=1", "src/index.js"],
  ["vite:///src/index.js?import", "src/index.js"],
  ["file:///Users/me/src/index.js?raw", "Users/me/src/index.js"],
  ["https://site.example/bundle.js", "https://site.example/bundle.js"],
  ["src/index.js", "src/index.js"],
];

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

function walk(node, visit) {
  visit(node);
  ts.forEachChild(node, (child) => walk(child, visit));
}

function parseRegexNode(node, regexConsts) {
  const inner = unwrap(node);
  if (!inner) return null;
  if (ts.isRegularExpressionLiteral(inner)) {
    const raw = inner.text;
    const slash = raw.lastIndexOf("/");
    if (!raw.startsWith("/") || slash <= 1) return null;
    try {
      return new RegExp(raw.slice(1, slash), raw.slice(slash + 1));
    } catch {
      return null;
    }
  }
  if (ts.isNewExpression(inner) && isIdent(inner.expression, "RegExp")) {
    const args = inner.arguments ?? [];
    if (args.length < 1 || args.length > 2) return null;
    const pattern = stringText(args[0]);
    const flags = args.length === 2 ? stringText(args[1]) : "";
    if (pattern === null || flags === null) return null;
    try {
      return new RegExp(pattern, flags);
    } catch {
      return null;
    }
  }
  if (ts.isIdentifier(inner) && regexConsts.has(inner.text)) {
    return regexConsts.get(inner.text);
  }
  return null;
}

function collectTopLevelRegexConsts(sf) {
  const map = new Map();
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt) || (stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const regex = parseRegexNode(decl.initializer, map);
      if (regex !== null) map.set(decl.name.text, regex);
    }
  }
  return map;
}

function findTopLevelFn(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) {
      return { params: stmt.parameters, body: stmt.body };
    }
    if (ts.isVariableStatement(stmt) && (stmt.declarationList.flags & ts.NodeFlags.Const) !== 0) {
      for (const decl of stmt.declarationList.declarations) {
        if (!ts.isIdentifier(decl.name) || decl.name.text !== name || !decl.initializer) continue;
        const init = unwrap(decl.initializer);
        if (init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init))) {
          return { params: init.parameters, body: init.body };
        }
      }
    }
  }
  return null;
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

function parseReplaceChain(node, paramName, bindings, regexConsts) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isIdentifier(expr)) {
    if (expr.text === paramName) return [];
    if (bindings.has(expr.text)) return [...bindings.get(expr.text)];
    return null;
  }
  if (ts.isCallExpression(expr) && expr.arguments.length === 2) {
    const callee = unwrap(expr.expression);
    if (callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "replace") {
      const prior = parseReplaceChain(callee.expression, paramName, bindings, regexConsts);
      if (prior === null) return null;
      const regex = parseRegexNode(expr.arguments[0], regexConsts);
      const replacement = stringText(expr.arguments[1]);
      if (regex === null || replacement === null) return null;
      return [...prior, { regex, replacement }];
    }
  }
  return null;
}

function checkCleanSourceFn(sf, regexConsts) {
  const fn = findTopLevelFn(sf, "cleanSource");
  if (!fn || fn.params.length !== 1 || !ts.isIdentifier(fn.params[0].name)) {
    return ["missing top-level cleanSource(text) function"];
  }
  const paramName = fn.params[0].name.text;
  const bindings = new Map();
  let steps = null;

  if (!ts.isBlock(fn.body)) {
    steps = parseReplaceChain(fn.body, paramName, bindings, regexConsts);
    if (steps === null) return ["cleanSource must return a static .replace(...) pipeline over its parameter"];
  } else {
    for (const stmt of fn.body.statements) {
      if (steps !== null) {
        return ["cleanSource must not contain statements after its return statement"];
      }
      if (ts.isVariableStatement(stmt)) {
        for (const decl of stmt.declarationList.declarations) {
          if (!ts.isIdentifier(decl.name) || !decl.initializer) {
            return ["cleanSource variable declarations must bind an identifier to a static .replace(...) pipeline"];
          }
          const chain = parseReplaceChain(decl.initializer, paramName, bindings, regexConsts);
          if (chain === null) {
            return [`cleanSource variable ${decl.name.text} must be a static .replace(...) pipeline over its parameter`];
          }
          bindings.set(decl.name.text, chain);
        }
      } else if (
        ts.isExpressionStatement(stmt) &&
        ts.isBinaryExpression(stmt.expression) &&
        stmt.expression.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        ts.isIdentifier(stmt.expression.left)
      ) {
        const chain = parseReplaceChain(stmt.expression.right, paramName, bindings, regexConsts);
        if (chain === null) {
          return [`cleanSource assignment to ${stmt.expression.left.text} must be a static .replace(...) pipeline`];
        }
        bindings.set(stmt.expression.left.text, chain);
      } else if (ts.isReturnStatement(stmt) && stmt.expression) {
        steps = parseReplaceChain(stmt.expression, paramName, bindings, regexConsts);
        if (steps === null) {
          return ["cleanSource must return a static .replace(...) pipeline over its parameter"];
        }
      } else {
        return ["cleanSource must be a straight-line static .replace(...) pipeline"];
      }
    }
  }

  if (steps === null) {
    return ["cleanSource must return its cleaned source string"];
  }

  const problems = [];
  for (const [input, expected] of CLEAN_SOURCE_CASES) {
    let actual = input;
    for (const step of steps) {
      actual = actual.replace(new RegExp(step.regex.source, step.regex.flags), step.replacement);
    }
    if (actual !== expected) {
      problems.push(`cleanSource(${JSON.stringify(input)}) returned ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`);
    }
  }
  return problems;
}

function findInlineRegexOrReplace(body) {
  const found = [];
  walk(body, (node) => {
    if (ts.isRegularExpressionLiteral(node)) {
      found.push("inline regex literal");
    } else if (ts.isNewExpression(node) && isIdent(node.expression, "RegExp")) {
      found.push("RegExp constructor");
    } else if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      if (callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "replace") {
        found.push(".replace(...) call");
      }
    }
  });
  return found;
}

function isCleanSourceCall(node, argPredicate) {
  const call = unwrap(node);
  return Boolean(
    call &&
      ts.isCallExpression(call) &&
      isIdent(call.expression, "cleanSource") &&
      call.arguments.length === 1 &&
      argPredicate(call.arguments[0]),
  );
}

function flattenOr(node, out = []) {
  const expr = unwrap(node);
  if (expr && ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
    flattenOr(expr.left, out);
    flattenOr(expr.right, out);
  } else if (expr) {
    out.push(expr);
  }
  return out;
}

function isSlashPrefixed(node, pred) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isTemplateExpression(inner)) {
    return (
      inner.head.text === "/" &&
      inner.templateSpans.length === 1 &&
      inner.templateSpans[0].literal.text === "" &&
      pred(inner.templateSpans[0].expression)
    );
  }
  if (ts.isBinaryExpression(inner) && inner.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    return stringText(inner.left) === "/" && pred(inner.right);
  }
  return false;
}

function isEndsWithSlash(node, receiverPred, argPred) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "endsWith") return false;
  return receiverPred(callee.expression) && isSlashPrefixed(call.arguments[0], argPred);
}

function collectReturnExpressions(body) {
  if (!ts.isBlock(body)) return [unwrap(body)];
  const returns = [];
  walk(body, (node) => {
    if (ts.isReturnStatement(node) && node.expression) returns.push(unwrap(node.expression));
  });
  return returns;
}

function hasRawIdentifierOutsideCleanSource(rootNode, name) {
  let found = false;
  const visit = (node) => {
    if (found) return;
    if (ts.isCallExpression(node) && isIdent(node.expression, "cleanSource") && node.arguments.length === 1) {
      return;
    }
    if (ts.isIdentifier(node) && node.text === name) {
      found = true;
      return;
    }
    ts.forEachChild(node, visit);
  };
  visit(rootNode);
  return found;
}

function checkSourceMatchesFn(sf) {
  const fn = findTopLevelFn(sf, "sourceMatches");
  if (!fn || fn.params.length !== 2 || !ts.isIdentifier(fn.params[0].name) || !ts.isIdentifier(fn.params[1].name)) {
    return ["missing top-level sourceMatches(source, wanted) function"];
  }
  const sourceParam = fn.params[0].name.text;
  const wantedParam = fn.params[1].name.text;
  const problems = [];

  for (const kind of findInlineRegexOrReplace(fn.body)) {
    problems.push(`sourceMatches must delegate to cleanSource instead of using its own ${kind}`);
  }

  const returns = collectReturnExpressions(fn.body);
  if (returns.length !== 1) {
    problems.push("sourceMatches must have a single return expression comparing cleaned source and wanted");
    return problems;
  }

  const haveVars = collectConstLocals(fn.body, (init) => isCleanSourceCall(init, (arg) => isIdent(arg, sourceParam)));
  const wantVars = collectConstLocals(fn.body, (init) => isCleanSourceCall(init, (arg) => isIdent(arg, wantedParam)));
  const isCleanedSource = (node) => {
    const inner = unwrap(node);
    return isCleanSourceCall(inner, (arg) => isIdent(arg, sourceParam)) || Boolean(inner && ts.isIdentifier(inner) && haveVars.has(inner.text));
  };
  const isCleanedWanted = (node) => {
    const inner = unwrap(node);
    return isCleanSourceCall(inner, (arg) => isIdent(arg, wantedParam)) || Boolean(inner && ts.isIdentifier(inner) && wantVars.has(inner.text));
  };

  const returnExpr = returns[0];
  if (hasRawIdentifierOutsideCleanSource(returnExpr, sourceParam)) {
    problems.push(`sourceMatches must normalize ${sourceParam} via cleanSource before comparing`);
  }
  if (hasRawIdentifierOutsideCleanSource(returnExpr, wantedParam)) {
    problems.push(`sourceMatches must normalize ${wantedParam} via cleanSource before comparing`);
  }

  const clauses = flattenOr(returnExpr);
  const hasExact = clauses.some(
    (clause) =>
      ts.isBinaryExpression(clause) &&
      clause.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken &&
      ((isCleanedSource(clause.left) && isCleanedWanted(clause.right)) || (isCleanedWanted(clause.left) && isCleanedSource(clause.right))),
  );
  const hasSourceEnds = clauses.some((clause) => isEndsWithSlash(clause, isCleanedSource, isCleanedWanted));
  const hasWantedEnds = clauses.some((clause) => isEndsWithSlash(clause, isCleanedWanted, isCleanedSource));

  if (!hasExact) problems.push("sourceMatches must compare cleanSource(source) === cleanSource(wanted)");
  if (!hasSourceEnds) problems.push("sourceMatches must check cleaned source endsWith('/' + cleaned wanted)");
  if (!hasWantedEnds) problems.push("sourceMatches must check cleaned wanted endsWith('/' + cleaned source)");

  return problems;
}

function singleReturnExpr(body) {
  if (!ts.isBlock(body)) return unwrap(body);
  if (body.statements.length === 1 && ts.isReturnStatement(body.statements[0]) && body.statements[0].expression) {
    return unwrap(body.statements[0].expression);
  }
  return null;
}

function checkMatchingSourceFn(sf) {
  const fn = findTopLevelFn(sf, "matchingSource");
  if (!fn || fn.params.length !== 2 || !ts.isIdentifier(fn.params[0].name) || !ts.isIdentifier(fn.params[1].name)) {
    return ["missing top-level matchingSource(sources, wanted) function"];
  }
  const sourcesParam = fn.params[0].name.text;
  const wantedParam = fn.params[1].name.text;
  const problems = [];

  for (const kind of findInlineRegexOrReplace(fn.body)) {
    problems.push(`matchingSource must delegate to cleanSource/sourceMatches instead of using its own ${kind}`);
  }

  const wantVars = collectConstLocals(fn.body, (init) => isCleanSourceCall(init, (arg) => isIdent(arg, wantedParam)));
  const isCleanedWanted = (node) => {
    const inner = unwrap(node);
    return isCleanSourceCall(inner, (arg) => isIdent(arg, wantedParam)) || Boolean(inner && ts.isIdentifier(inner) && wantVars.has(inner.text));
  };

  let hasExact = false;
  let hasFallback = false;

  walk(fn.body, (node) => {
    if (!ts.isCallExpression(node) || node.arguments.length !== 1) return;
    const callee = unwrap(node.expression);
    if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "findIndex") return;
    if (!isIdent(callee.expression, sourcesParam)) return;
    const cb = unwrap(node.arguments[0]);
    if (!cb || (!ts.isArrowFunction(cb) && !ts.isFunctionExpression(cb))) return;
    if (cb.parameters.length !== 1 || !ts.isIdentifier(cb.parameters[0].name)) return;
    const itemParam = cb.parameters[0].name.text;
    const expr = singleReturnExpr(cb.body);
    if (!expr) return;
    if (
      ts.isBinaryExpression(expr) &&
      expr.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken &&
      ((isCleanSourceCall(expr.left, (arg) => isIdent(arg, itemParam)) && isCleanedWanted(expr.right)) ||
        (isCleanedWanted(expr.left) && isCleanSourceCall(expr.right, (arg) => isIdent(arg, itemParam))))
    ) {
      hasExact = true;
    } else if (
      ts.isCallExpression(expr) &&
      isIdent(expr.expression, "sourceMatches") &&
      expr.arguments.length === 2 &&
      isIdent(expr.arguments[0], itemParam) &&
      isIdent(expr.arguments[1], wantedParam)
    ) {
      hasFallback = true;
    }
  });

  if (!hasExact) problems.push("matchingSource must prefer an exact cleanSource(source) === cleanSource(wanted) match");
  if (!hasFallback) problems.push("matchingSource must fall back to sourceMatches(source, wanted)");

  return problems;
}

function checkSourcemapsCleanSource(source) {
  const sf = ts.createSourceFile(`/${SOURCEMAPS_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const regexConsts = collectTopLevelRegexConsts(sf);
  return [
    ...checkCleanSourceFn(sf, regexConsts),
    ...checkSourceMatchesFn(sf),
    ...checkMatchingSourceFn(sf),
  ];
}

test("sourcemaps cleanSource and sourceMatches keep the first folder after webpack:///, vite:///, and file:/// (#20637)", () => {
  assert.deepEqual(checkSourcemapsCleanSource(read(SOURCEMAPS_FILE)), []);
});

const FIXTURE = `export function sourceMatches(source: string, wanted: string): boolean {
  const have = cleanSource(source);
  const want = cleanSource(wanted);
  return have === want || have.endsWith(\`/\${want}\`) || want.endsWith(\`/\${have}\`);
}

function cleanSource(text: string): string {
  return text.replace(/^(webpack|vite|file):\\/\\/[^/]*\\/?/u, "").replace(/^\\.?\\//u, "").replace(/\\?.*$/u, "");
}

export function matchingSource(sources: readonly string[], wanted: string): number {
  const want = cleanSource(wanted);
  const exact = sources.findIndex((source) => cleanSource(source) === want);
  return exact >= 0 ? exact : sources.findIndex((source) => sourceMatches(source, wanted));
}
`;

test("sourcemaps cleanSource invariant rejects regressions and accepts valid refactors", () => {
  assert.deepEqual(checkSourcemapsCleanSource(FIXTURE), []);

  const oldCleanBody =
    '  const have = cleanSource(source);\n  const want = cleanSource(wanted);';
  const cleanRegex = '/^(webpack|vite|file):\\/\\/[^/]*\\/?/u';
  const dotSlashStep = '.replace(/^\\.?\\//u, "")';
  const queryStep = '.replace(/\\?.*$/u, "")';
  const exactMatchLine = "const exact = sources.findIndex((source) => cleanSource(source) === want);";
  const cleanSourceFn =
    'function cleanSource(text: string): string {\n  return text.replace(/^(webpack|vite|file):\\/\\/[^/]*\\/?/u, "").replace(/^\\.?\\//u, "").replace(/\\?.*$/u, "");\n}';
  const returnLine = "return have === want || have.endsWith(`/${want}`) || want.endsWith(`/${have}`);";

  const mutations = [
    [cleanRegex, '/^(webpack|vite|file):\\/\\/\\/?[^/]*\\/?/u'],
    [cleanRegex, '/^(webpack|vite|file):\\/\\/+[^/]*\\/?/u'],
    [cleanRegex, '/^(vite|file):\\/\\/[^/]*\\/?/u'],
    [cleanRegex, '/^(webpack|file):\\/\\/[^/]*\\/?/u'],
    [cleanRegex, '/^(webpack|vite):\\/\\/[^/]*\\/?/u'],
    [cleanRegex, '/^(webpack|vite|file):\\/\\/\\//u'],
    [dotSlashStep, ""],
    [queryStep, ""],
    [
      oldCleanBody,
      '  const clean = (text: string) => text.replace(/^(webpack|vite|file):\\/\\/\\/?[^/]*\\/?/u, "").replace(/^\\.?\\//u, "").replace(/\\?.*$/u, "");\n  const have = clean(source);\n  const want = clean(wanted);',
    ],
    [
      oldCleanBody,
      '  const clean = (text: string) => text.replace(/^(webpack|vite|file):\\/\\/[^/]*\\/?/u, "").replace(/^\\.?\\//u, "").replace(/\\?.*$/u, "");\n  const have = clean(source);\n  const want = clean(wanted);',
    ],
    ["const have = cleanSource(source);", "const have = source;"],
    ["const want = cleanSource(wanted);", "const want = wanted;"],
    [
      `${oldCleanBody}\n  ${returnLine}`,
      "  cleanSource(source);\n  const want = cleanSource(wanted);\n  return source === want || source.endsWith(`/${want}`) || want.endsWith(`/${source}`);",
    ],
    [exactMatchLine, "const exact = sources.findIndex((source) => source === want);"],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const mutated = FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, FIXTURE);
    assert.ok(checkSourcemapsCleanSource(mutated).length > 0, `expected invariant failure for mutation: ${replacement || "<removed>"}`);
  }

  const validRefactors = [
    [cleanRegex, '/^(?:webpack|vite|file):\\/\\/[^/]*\\/?/u'],
    [
      cleanSourceFn,
      `const SOURCE_SCHEME = /^(webpack|vite|file):\\/\\/[^/]*\\/?/u;\nfunction cleanSource(text: string): string {\n  return text.replace(SOURCE_SCHEME, "").replace(/^\\.?\\//u, "").replace(/\\?.*$/u, "");\n}`,
    ],
    [
      cleanSourceFn,
      `function cleanSource(text: string): string {\n  let out = text.replace(/^(webpack|vite|file):\\/\\/[^/]*\\/?/u, "");\n  out = out.replace(/^\\.?\\//u, "");\n  return out.replace(/\\?.*$/u, "");\n}`,
    ],
    [
      `${oldCleanBody}\n  ${returnLine}`,
      '  return cleanSource(source) === cleanSource(wanted) || cleanSource(source).endsWith("/" + cleanSource(wanted)) || cleanSource(wanted).endsWith("/" + cleanSource(source));',
    ],
    ["function cleanSource(text: string): string {", "export function cleanSource(text: string): string {"],
  ];

  for (const [target, replacement] of validRefactors) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const refactored = FIXTURE.replace(target, replacement);
    assert.deepEqual(checkSourcemapsCleanSource(refactored), [], `expected valid refactor to pass: ${replacement}`);
  }
});
