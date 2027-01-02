import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const READ_FILE = "plugins/cli/ts/src/browse/commands/read.ts";
const MEDIA_FILE = "plugins/cli/ts/src/browse/media/commands.ts";
const EXPECTED_REGISTERED = ["get", "is", "vitals", "diff"];
const GET_GROUPS = {
  GET_NO_ARG: ["cdp-url", "title", "url"],
  GET_ONE_ARG: ["count", "texts", "values", "boxes", "text", "html", "value", "box", "styles"],
  GET_TWO_ARGS: ["attr", "attrs"],
};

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
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
}

function isPropOrElem(node, objName, propName) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isPropertyAccessExpression(inner)) return isIdent(inner.expression, objName) && inner.name.text === propName;
  if (ts.isElementAccessExpression(inner)) return isIdent(inner.expression, objName) && stringText(inner.argumentExpression) === propName;
  return false;
}

function isOptionsKey(node, key) {
  return isPropOrElem(node, "options", key);
}

function isNullLit(node) {
  const inner = unwrap(node);
  return Boolean(inner && inner.kind === ts.SyntaxKind.NullKeyword);
}

function isUndefinedIdent(node) {
  return isIdent(node, "undefined");
}

function isStrictNeq(node, lhsPred, rhsPred) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  if (expr.operatorToken.kind !== ts.SyntaxKind.ExclamationEqualsEqualsToken) return false;
  return (lhsPred(expr.left) && rhsPred(expr.right)) || (lhsPred(expr.right) && rhsPred(expr.left));
}

function isStrictEqString(node, lhsPred, value) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  if (expr.operatorToken.kind !== ts.SyntaxKind.EqualsEqualsEqualsToken) return false;
  return (lhsPred(expr.left) && stringText(expr.right) === value) || (lhsPred(expr.right) && stringText(expr.left) === value);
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

function walk(node, visit) {
  if (!node) return;
  visit(node);
  ts.forEachChild(node, (child) => walk(child, visit));
}

function findTopLevelFn(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) return stmt;
  }
  return null;
}

function findRegistered(sf) {
  const names = [];
  for (const stmt of sf.statements) {
    if (!ts.isExpressionStatement(stmt)) continue;
    const call = unwrap(stmt.expression);
    if (!call || !ts.isCallExpression(call) || !isIdent(call.expression, "register") || call.arguments.length < 1) continue;
    const name = stringText(call.arguments[0]);
    if (name !== null) names.push(name);
  }
  return names;
}

function collectTopLevelSets(sf) {
  const sets = new Map();
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    if ((stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (!init || !ts.isNewExpression(init) || !isIdent(init.expression, "Set") || init.arguments?.length !== 1) continue;
      const arg = unwrap(init.arguments[0]);
      if (!arg || !ts.isArrayLiteralExpression(arg)) continue;
      const items = new Set();
      for (const el of arg.elements) {
        const text = stringText(el);
        if (text !== null) items.add(text);
      }
      sets.set(decl.name.text, items);
    }
  }
  return sets;
}

function findEarliestCall(sf, root, matcher) {
  let best = null;
  walk(root, (node) => {
    if (!ts.isCallExpression(node)) return;
    if (!matcher(node)) return;
    const pos = node.getStart(sf);
    if (best === null || pos < best) best = pos;
  });
  return best;
}

function isCallTo(node, name) {
  return ts.isCallExpression(node) && isIdent(node.expression, name);
}

function isCtxStateCall(node, method) {
  if (!ts.isCallExpression(node)) return false;
  const callee = unwrap(node.expression);
  return Boolean(callee && ts.isPropertyAccessExpression(callee) && callee.name.text === method && isPropOrElem(callee.expression, "ctx", "state"));
}

function isFsReadFileSync(node) {
  return ts.isCallExpression(node) && isPropOrElem(node.expression, "fs", "readFileSync");
}

function containsUsageThrow(node) {
  let found = false;
  walk(node, (cur) => {
    if (found || !ts.isThrowStatement(cur)) return;
    const expr = unwrap(cur.expression);
    if (expr && ts.isNewExpression(expr) && isIdent(expr.expression, "Usage")) found = true;
  });
  return found;
}

function isStrictPresentCheck(cond, targetPred, requireNullCheck) {
  const parts = conjuncts(cond);
  const hasUndef = parts.some((part) => isStrictNeq(part, targetPred, isUndefinedIdent));
  const hasNull = parts.some((part) => isStrictNeq(part, targetPred, isNullLit));
  return hasUndef && (!requireNullCheck || hasNull);
}

function isCallPassing(node, fnName, argPred) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner) || !isIdent(inner.expression, fnName) || inner.arguments.length !== 1) return false;
  const arg = unwrap(inner.arguments[0]);
  if (argPred(arg)) return true;
  if (ts.isCallExpression(arg) && isIdent(arg.expression, "String") && arg.arguments.length === 1) {
    return argPred(unwrap(arg.arguments[0]));
  }
  return false;
}

function isStrictParserTernary(init, targetPred, parserName, requireNullCheck) {
  const expr = unwrap(init);
  if (!expr || !ts.isConditionalExpression(expr)) return false;
  if (!isStrictPresentCheck(expr.condition, targetPred, requireNullCheck)) return false;
  return isCallPassing(expr.whenTrue, parserName, targetPred);
}

function checkIntOption(sf, problems) {
  const fn = findTopLevelFn(sf, "intOption");
  if (!fn) {
    problems.push("read.ts: missing top-level intOption function");
    return false;
  }
  if (fn.parameters.length !== 1 || !ts.isIdentifier(fn.parameters[0].name)) {
    problems.push("read.ts: intOption must take a single identifier parameter");
    return false;
  }
  const param = fn.parameters[0].name.text;
  const paramPred = (node) => isIdent(node, param);
  const valid = fn.body.statements.some((stmt) => {
    if (!ts.isReturnStatement(stmt) || !stmt.expression) return false;
    const expr = unwrap(stmt.expression);
    return isStrictParserTernary(expr, paramPred, "intArg", true) && isNullLit(expr.whenFalse);
  });
  if (!valid) problems.push("read.ts: intOption must strictly check value !== undefined && value !== null before calling intArg");
  return valid;
}

function findKindBranch(fnBody, kindValue) {
  for (const stmt of fnBody.statements) {
    if (!ts.isIfStatement(stmt)) continue;
    if (isStrictEqString(stmt.expression, (node) => isIdent(node, "kind"), kindValue)) {
      return ts.isBlock(stmt.thenStatement) ? stmt.thenStatement : null;
    }
  }
  return null;
}

function findPreValidatedConst(sf, block, beforePos, validator) {
  for (const stmt of block.statements) {
    if (stmt.getEnd() > beforePos || !ts.isVariableStatement(stmt)) continue;
    if ((stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      if (validator(decl.initializer)) return decl.name.text;
    }
  }
  return null;
}

function takeDepthMatches(block, depthVar) {
  let foundTake = false;
  let passedPreValidated = true;
  walk(block, (node) => {
    if (!isCallTo(node, "take") || node.arguments.length < 3) return;
    foundTake = true;
    const opts = unwrap(node.arguments[2]);
    if (!opts || !ts.isObjectLiteralExpression(opts)) {
      passedPreValidated = false;
      return;
    }
    const prop = opts.properties.find((item) => {
      if (ts.isShorthandPropertyAssignment(item)) return item.name.text === "depth";
      if (ts.isPropertyAssignment(item)) return (ts.isIdentifier(item.name) ? item.name.text : stringText(item.name)) === "depth";
      return false;
    });
    if (!prop) {
      passedPreValidated = false;
      return;
    }
    const value = ts.isShorthandPropertyAssignment(prop) ? prop.name : prop.initializer;
    if (!isIdent(value, depthVar)) passedPreValidated = false;
  });
  return foundTake && passedPreValidated;
}

function checkCmdDiffBranch(sf, branch, label, intOptionOk, earliestMatcher, problems) {
  if (!branch) {
    problems.push(`cmdDiff: missing ${label} branch`);
    return;
  }
  const earliest = findEarliestCall(sf, branch, earliestMatcher);
  if (earliest === null) {
    problems.push(`cmdDiff ${label}: missing expected page or I/O call`);
    return;
  }
  const depthPred = (node) => isOptionsKey(node, "depth");
  const depthVar = findPreValidatedConst(sf, branch, earliest, (init) => {
    if (intOptionOk && isCallPassing(init, "intOption", depthPred)) return true;
    return isStrictParserTernary(init, depthPred, "intArg", false) && isNullLit(unwrap(init).whenFalse);
  });
  if (depthVar === null) {
    problems.push(`cmdDiff ${label}: must bind --depth via const intOption/strict !== undefined intArg before page/IO`);
  }
  let lateParse = false;
  walk(branch, (node) => {
    if ((isCallTo(node, "intArg") || isCallTo(node, "intOption")) && node.getStart(sf) >= earliest) lateParse = true;
  });
  if (lateParse) problems.push(`cmdDiff ${label}: must not parse --depth at or after page/IO`);
  if (depthVar !== null && !takeDepthMatches(branch, depthVar)) {
    problems.push(`cmdDiff ${label}: take() must receive the pre-validated ${depthVar} binding`);
  }
}

function isNegatedSetHas(node, setName, identName) {
  const expr = unwrap(node);
  if (!expr || !ts.isPrefixUnaryExpression(expr) || expr.operator !== ts.SyntaxKind.ExclamationToken) return false;
  const call = unwrap(expr.operand);
  return Boolean(call && ts.isCallExpression(call) && isPropOrElem(call.expression, setName, "has") && call.arguments.length === 1 && isIdent(call.arguments[0], identName));
}

function isSetHas(node, setName, identName) {
  const call = unwrap(node);
  return Boolean(call && ts.isCallExpression(call) && isPropOrElem(call.expression, setName, "has") && call.arguments.length === 1 && isIdent(call.arguments[0], identName));
}

function isLengthCmp(node, arrayName, opKind, expected) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  if (expr.operatorToken.kind === opKind) return isPropOrElem(expr.left, arrayName, "length") && numberValue(expr.right) === expected;
  const flipped = opKind === ts.SyntaxKind.GreaterThanToken ? ts.SyntaxKind.LessThanToken : opKind === ts.SyntaxKind.ExclamationEqualsEqualsToken ? ts.SyntaxKind.ExclamationEqualsEqualsToken : null;
  return flipped !== null && expr.operatorToken.kind === flipped && numberValue(expr.left) === expected && isPropOrElem(expr.right, arrayName, "length");
}

function hasExactSetArityGuard(statements, beforePos, setName, expectedLen) {
  return statements.some((stmt) => {
    if (stmt.getEnd() > beforePos || !ts.isIfStatement(stmt) || stmt.elseStatement || !containsUsageThrow(stmt.thenStatement)) return false;
    const parts = conjuncts(stmt.expression);
    return (
      parts.some((part) => isSetHas(part, setName, "what")) &&
      parts.some((part) => isLengthCmp(part, "args", ts.SyntaxKind.ExclamationEqualsEqualsToken, expectedLen))
    );
  });
}

function checkCmdGet(sf, sets, problems) {
  for (const [name, required] of Object.entries(GET_GROUPS)) {
    const found = sets.get(name);
    if (!found || !required.every((item) => found.has(item)) || found.size !== required.length) {
      problems.push(`read.ts: ${name} must list exactly ${required.join(", ")}`);
    }
  }
  const fn = findTopLevelFn(sf, "cmdGet");
  if (!fn) {
    problems.push("read.ts: missing cmdGet function");
    return;
  }
  const earliest = findEarliestCall(
    sf,
    fn.body,
    (node) => isCtxStateCall(node, "connect") || isCtxStateCall(node, "page") || isCallTo(node, "resolve"),
  );
  if (earliest === null) {
    problems.push("cmdGet: missing connect/page/resolve call");
    return;
  }
  const hasUnknownGuard = fn.body.statements.some((stmt) => {
    if (stmt.getEnd() > earliest || !ts.isIfStatement(stmt) || stmt.elseStatement || !containsUsageThrow(stmt.thenStatement)) return false;
    const parts = conjuncts(stmt.expression);
    return Object.keys(GET_GROUPS).every((name) => parts.some((part) => isNegatedSetHas(part, name, "what")));
  });
  if (!hasUnknownGuard) problems.push("cmdGet: must reject unknown subcommands with Usage before connect/page/resolve");
  if (!hasExactSetArityGuard(fn.body.statements, earliest, "GET_NO_ARG", 1)) {
    problems.push("cmdGet: must enforce args.length !== 1 for GET_NO_ARG before connect/page/resolve");
  }
  if (!hasExactSetArityGuard(fn.body.statements, earliest, "GET_ONE_ARG", 2)) {
    problems.push("cmdGet: must enforce args.length !== 2 for GET_ONE_ARG before connect/page/resolve");
  }
  if (!hasExactSetArityGuard(fn.body.statements, earliest, "GET_TWO_ARGS", 3)) {
    problems.push("cmdGet: must enforce args.length !== 3 for GET_TWO_ARGS before connect/page/resolve");
  }
  let lateNeed = false;
  walk(fn.body, (node) => {
    if (isCallTo(node, "need") && node.getStart(sf) >= earliest) lateNeed = true;
  });
  if (lateNeed) problems.push("cmdGet: must not call need() at or after connect/page/resolve");
}

function checkCmdIs(sf, problems) {
  const fn = findTopLevelFn(sf, "cmdIs");
  if (!fn) {
    problems.push("read.ts: missing cmdIs function");
    return;
  }
  const earliest = findEarliestCall(sf, fn.body, (node) => isCallTo(node, "resolve"));
  if (earliest === null) {
    problems.push("cmdIs: missing resolve() call");
    return;
  }
  const hasExact = fn.body.statements.some(
    (stmt) =>
      stmt.getEnd() <= earliest &&
      ts.isIfStatement(stmt) &&
      !stmt.elseStatement &&
      containsUsageThrow(stmt.thenStatement) &&
      disjuncts(stmt.expression).some((part) => isLengthCmp(part, "args", ts.SyntaxKind.ExclamationEqualsEqualsToken, 2)),
  );
  const hasNeed2 = fn.body.statements.some((stmt) => {
    if (stmt.getEnd() > earliest || !ts.isExpressionStatement(stmt)) return false;
    const call = unwrap(stmt.expression);
    return Boolean(call && isCallTo(call, "need") && call.arguments.length >= 2 && isIdent(call.arguments[0], "args") && numberValue(call.arguments[1]) === 2);
  });
  const hasUpper = fn.body.statements.some(
    (stmt) =>
      stmt.getEnd() <= earliest &&
      ts.isIfStatement(stmt) &&
      !stmt.elseStatement &&
      containsUsageThrow(stmt.thenStatement) &&
      disjuncts(stmt.expression).some((part) => isLengthCmp(part, "args", ts.SyntaxKind.GreaterThanToken, 2)),
  );
  if (!hasExact && !(hasNeed2 && hasUpper)) {
    problems.push("cmdIs: must enforce exact arity (2) with Usage before resolve()");
  }
  const hasCheckedState = fn.body.statements.some((stmt) => {
    if (stmt.getEnd() > earliest || !ts.isExpressionStatement(stmt)) return false;
    return isCallTo(unwrap(stmt.expression), "checkedState");
  });
  if (!hasCheckedState) problems.push("cmdIs: must call checkedState() before resolve()");
}

function checkCmdVitals(sf, problems) {
  const fn = findTopLevelFn(sf, "cmdVitals");
  if (!fn) {
    problems.push("read.ts: missing cmdVitals function");
    return;
  }
  const earliest = findEarliestCall(
    sf,
    fn.body,
    (node) => isCallTo(node, "currentOrNew") || isCtxStateCall(node, "page") || isCallTo(node, "navigate"),
  );
  if (earliest === null) {
    problems.push("cmdVitals: missing page/navigate call");
    return;
  }
  const hasUpper = fn.body.statements.some(
    (stmt) =>
      stmt.getEnd() <= earliest &&
      ts.isIfStatement(stmt) &&
      !stmt.elseStatement &&
      containsUsageThrow(stmt.thenStatement) &&
      disjuncts(stmt.expression).some((part) => isLengthCmp(part, "args", ts.SyntaxKind.GreaterThanToken, 1)),
  );
  if (!hasUpper) problems.push("cmdVitals: must reject args.length > 1 with Usage before currentOrNew/page/navigate");
}

function checkReadSource(source) {
  const sf = ts.createSourceFile(`/${READ_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const registered = findRegistered(sf);
  if (
    registered.length !== EXPECTED_REGISTERED.length ||
    !EXPECTED_REGISTERED.every((name) => registered.includes(name))
  ) {
    problems.push(`read.ts: registered commands must be exactly ${EXPECTED_REGISTERED.join(", ")}, got ${registered.join(", ")}`);
  }
  const intOptionOk = checkIntOption(sf, problems);
  const diffFn = findTopLevelFn(sf, "cmdDiff");
  if (!diffFn) {
    problems.push("read.ts: missing cmdDiff function");
  } else {
    checkCmdDiffBranch(
      sf,
      findKindBranch(diffFn.body, "snapshot"),
      "snapshot",
      intOptionOk,
      (node) => isCallTo(node, "readTextFile") || isCtxStateCall(node, "page") || isCallTo(node, "take"),
      problems,
    );
    checkCmdDiffBranch(
      sf,
      findKindBranch(diffFn.body, "url"),
      "url",
      intOptionOk,
      (node) => isCallTo(node, "currentOrNew") || isCtxStateCall(node, "page") || isCallTo(node, "navigate") || isCallTo(node, "arriving"),
      problems,
    );
  }
  checkCmdGet(sf, collectTopLevelSets(sf), problems);
  checkCmdIs(sf, problems);
  checkCmdVitals(sf, problems);
  return problems;
}

function checkDiffScreenshotSource(source) {
  const sf = ts.createSourceFile(`/${MEDIA_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const fn = findTopLevelFn(sf, "diffScreenshot");
  if (!fn) return ["media/commands.ts: missing diffScreenshot function"];
  const earliest = findEarliestCall(
    sf,
    fn.body,
    (node) => isFsReadFileSync(node) || isCtxStateCall(node, "page") || isCtxStateCall(node, "locate") || isCallTo(node, "capturePng"),
  );
  if (earliest === null) return ["diffScreenshot: missing baseline/page/locate/capturePng call"];
  const thresholdPred = (node) => isOptionsKey(node, "threshold");
  const thresholdVar = findPreValidatedConst(sf, fn.body, earliest, (init) => isStrictParserTernary(init, thresholdPred, "pyFloatArg", false));
  if (thresholdVar === null) {
    problems.push("diffScreenshot: must bind --threshold with strict !== undefined check before readFileSync/page/locate/capturePng");
  }
  let lateParse = false;
  walk(fn.body, (node) => {
    if (isCallTo(node, "pyFloatArg") && node.getStart(sf) >= earliest) lateParse = true;
  });
  if (lateParse) problems.push("diffScreenshot: must not call pyFloatArg() at or after readFileSync/page/locate/capturePng");
  return problems;
}

test("read.ts commands and diffScreenshot validate options and arguments before touching pages or disk (#20832)", () => {
  assert.deepEqual(checkReadSource(read(READ_FILE)), []);
  assert.deepEqual(checkDiffScreenshotSource(read(MEDIA_FILE)), []);
});

test("read.ts and diffScreenshot invariant accepts strict equivalent refactors", () => {
  const readSource = read(READ_FILE);
  const refactoredRead = readSource
    .replace(
      '    const depth = intOption(options["depth"]);\n    const page = await currentOrNew(ctx);',
      '    const depth = options["depth"] !== undefined && options["depth"] !== null ? intArg(String(options["depth"])) : null;\n    const page = await currentOrNew(ctx);',
    )
    .replace(
      '  if (args.length !== 2) throw new Usage("Usage: ardia browse is visible|enabled|checked <selector>");',
      '  need(args, 2, "is visible|enabled|checked <selector>");\n  if (args.length > 2) throw new Usage("Usage: ardia browse is visible|enabled|checked <selector>");',
    );
  assert.notEqual(refactoredRead, readSource);
  assert.deepEqual(checkReadSource(refactoredRead), []);
});

test("read.ts and diffScreenshot invariant catches ordering, truthiness, arity, and registration regressions", () => {
  const readSource = read(READ_FILE);
  const mediaSource = read(MEDIA_FILE);

  const readMutations = [
    [
      "diff url depth inside loop",
      '    const depth = intOption(options["depth"]);\n    const page = await currentOrNew(ctx);\n    refuseOnBorrowed(ctx, page, "navigate");\n    const shots: Uint8Array[] = [];\n    const texts: string[] = [];\n    for (const url of positional.slice(0, 2)) {\n      const until = options["wait_until"] as string | undefined;\n      const open = () => navigate(ctx, page, normalizeUrl(url), until || "load");\n      await (until ? open() : arriving(ctx, page, open));\n      const [text] = await take(ctx.state, page, {\n        compact: Boolean(options["compact"]),\n        depth,',
      '    const page = await currentOrNew(ctx);\n    refuseOnBorrowed(ctx, page, "navigate");\n    const shots: Uint8Array[] = [];\n    const texts: string[] = [];\n    for (const url of positional.slice(0, 2)) {\n      const until = options["wait_until"] as string | undefined;\n      const open = () => navigate(ctx, page, normalizeUrl(url), until || "load");\n      await (until ? open() : arriving(ctx, page, open));\n      const [text] = await take(ctx.state, page, {\n        compact: Boolean(options["compact"]),\n        depth: intOption(options["depth"]),',
    ],
    [
      "diff url depth after currentOrNew",
      '    const depth = intOption(options["depth"]);\n    const page = await currentOrNew(ctx);',
      '    const page = await currentOrNew(ctx);\n    const depth = intOption(options["depth"]);',
    ],
    [
      "diff url bare truthiness",
      '    const depth = intOption(options["depth"]);\n    const page = await currentOrNew(ctx);',
      '    const depth = options["depth"] ? intArg(options["depth"] as string) : null;\n    const page = await currentOrNew(ctx);',
    ],
    [
      "diff snapshot depth inside take",
      '    const depth = intOption(options["depth"]);\n    const before = options["baseline"] ? readTextFile(ctx.path(options["baseline"] as string)) : (ctx.state.lastSnapshot ?? "");\n    const page = await ctx.state.page();\n    const [after] = await take(ctx.state, page, {\n      interactive: Boolean(options["interactive"]),\n      compact: Boolean(options["compact"]),\n      depth,',
      '    const before = options["baseline"] ? readTextFile(ctx.path(options["baseline"] as string)) : (ctx.state.lastSnapshot ?? "");\n    const page = await ctx.state.page();\n    const [after] = await take(ctx.state, page, {\n      interactive: Boolean(options["interactive"]),\n      compact: Boolean(options["compact"]),\n      depth: intOption(options["depth"]),',
    ],
    [
      "diff snapshot depth after readTextFile",
      '    const depth = intOption(options["depth"]);\n    const before = options["baseline"] ? readTextFile(ctx.path(options["baseline"] as string)) : (ctx.state.lastSnapshot ?? "");',
      '    const before = options["baseline"] ? readTextFile(ctx.path(options["baseline"] as string)) : (ctx.state.lastSnapshot ?? "");\n    const depth = intOption(options["depth"]);',
    ],
    [
      "diff snapshot bare truthiness",
      '    const depth = intOption(options["depth"]);\n    const before =',
      '    const depth = options["depth"] ? intArg(options["depth"] as string) : null;\n    const before =',
    ],
    [
      "intOption bare truthiness",
      "return value !== undefined && value !== null ? intArg(String(value)) : null;",
      "return value ? intArg(String(value)) : null;",
    ],
    [
      "cmdGet missing unknown guard",
      '  if (!GET_NO_ARG.has(what) && !GET_ONE_ARG.has(what) && !GET_TWO_ARGS.has(what)) {\n    throw new Usage(`Unknown get subcommand: ${what}`);\n  }\n',
      "",
    ],
    [
      "cmdGet need after page",
      '  if (what === "count") {\n    const frame = frameOrMain(ctx, page);',
      '  if (what === "count") {\n    need(args, 2, "get count <selector>");\n    const frame = frameOrMain(ctx, page);',
    ],
    [
      "cmdGet missing GET_NO_ARG upper bound",
      '  if (GET_NO_ARG.has(what) && args.length !== 1) throw new Usage(`Usage: ardia browse get ${what}`);\n',
      "",
    ],
    [
      "cmdIs reverted to need only",
      '  if (args.length !== 2) throw new Usage("Usage: ardia browse is visible|enabled|checked <selector>");',
      '  need(args, 2, "is visible|enabled|checked <selector>");',
    ],
    [
      "cmdVitals missing upper bound",
      '  if (args.length > 1) throw new Usage("Usage: ardia browse vitals [url]");\n',
      "",
    ],
    [
      "cmdVitals upper bound after currentOrNew",
      '  if (args.length > 1) throw new Usage("Usage: ardia browse vitals [url]");\n  const page = args.length ? await currentOrNew(ctx) : await ctx.state.page();',
      '  const page = args.length ? await currentOrNew(ctx) : await ctx.state.page();\n  if (args.length > 1) throw new Usage("Usage: ardia browse vitals [url]");',
    ],
    [
      "extra registered command in read.ts",
      'register("diff", cmdDiff);',
      'register("diff", cmdDiff);\nregister("extra", cmdExtra);',
    ],
  ];

  for (const [label, target, replacement] of readMutations) {
    assert.ok(readSource.includes(target), `missing target for ${label}`);
    const mutated = readSource.replace(target, replacement);
    assert.notEqual(mutated, readSource, label);
    assert.ok(checkReadSource(mutated).length > 0, `expected failure for ${label}`);
  }

  const mediaMutations = [
    [
      "diffScreenshot threshold inside comparison",
      '  const threshold = options["threshold"] !== undefined ? pyFloatArg(options["threshold"] as string) : 0.1;\n  const baselineFile = ctx.path(options["baseline"] as string);\n  let baseline: Uint8Array;\n  try {\n    baseline = fs.readFileSync(baselineFile);\n  } catch (error) {\n    throw osError(error, baselineFile);\n  }\n  let page = await ctx.state.page();\n  let clip: Clip | null = null;\n  if (options["selector"]) {\n    let element: Element;\n    [page, element] = await ctx.state.locate(options["selector"] as string);\n    await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId }, { session: page.sessionFor(element.frame) });\n    const [box, [ox, oy], vp] = await Promise.all([rect(page, element), frameOffset(page, element.frame), viewportOf(page)]);\n    clip = { x: num(box["x"]) + ox + num(vp["scrollX"]), y: num(box["y"]) + oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };\n  }\n  const current = await capturePng(page, Boolean(options["full"]), clip, "png", null, 1, true, true);\n  const output = options["output"] ? ctx.path(options["output"] as string) : defaultPath(ctx, "png").replaceAll("screenshot-", "diff-");\n  const result = comparison(baseline, current, threshold, output);',
      '  const baselineFile = ctx.path(options["baseline"] as string);\n  let baseline: Uint8Array;\n  try {\n    baseline = fs.readFileSync(baselineFile);\n  } catch (error) {\n    throw osError(error, baselineFile);\n  }\n  let page = await ctx.state.page();\n  let clip: Clip | null = null;\n  if (options["selector"]) {\n    let element: Element;\n    [page, element] = await ctx.state.locate(options["selector"] as string);\n    await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId }, { session: page.sessionFor(element.frame) });\n    const [box, [ox, oy], vp] = await Promise.all([rect(page, element), frameOffset(page, element.frame), viewportOf(page)]);\n    clip = { x: num(box["x"]) + ox + num(vp["scrollX"]), y: num(box["y"]) + oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };\n  }\n  const current = await capturePng(page, Boolean(options["full"]), clip, "png", null, 1, true, true);\n  const output = options["output"] ? ctx.path(options["output"] as string) : defaultPath(ctx, "png").replaceAll("screenshot-", "diff-");\n  const result = comparison(baseline, current, options["threshold"] !== undefined ? pyFloatArg(options["threshold"] as string) : 0.1, output);',
    ],
    [
      "diffScreenshot threshold after readFileSync",
      '  const threshold = options["threshold"] !== undefined ? pyFloatArg(options["threshold"] as string) : 0.1;\n  const baselineFile = ctx.path(options["baseline"] as string);\n  let baseline: Uint8Array;\n  try {\n    baseline = fs.readFileSync(baselineFile);\n  } catch (error) {\n    throw osError(error, baselineFile);\n  }',
      '  const baselineFile = ctx.path(options["baseline"] as string);\n  let baseline: Uint8Array;\n  try {\n    baseline = fs.readFileSync(baselineFile);\n  } catch (error) {\n    throw osError(error, baselineFile);\n  }\n  const threshold = options["threshold"] !== undefined ? pyFloatArg(options["threshold"] as string) : 0.1;',
    ],
    [
      "diffScreenshot bare truthiness",
      '  const threshold = options["threshold"] !== undefined ? pyFloatArg(options["threshold"] as string) : 0.1;',
      '  const threshold = options["threshold"] ? pyFloatArg(options["threshold"] as string) : 0.1;',
    ],
  ];

  for (const [label, target, replacement] of mediaMutations) {
    assert.ok(mediaSource.includes(target), `missing target for ${label}`);
    const mutated = mediaSource.replace(target, replacement);
    assert.notEqual(mutated, mediaSource, label);
    assert.ok(checkDiffScreenshotSource(mutated).length > 0, `expected failure for ${label}`);
  }
});
