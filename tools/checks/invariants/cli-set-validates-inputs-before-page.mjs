import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const SETTINGS_FILE = "plugins/cli/ts/src/browse/commands/settings.ts";
const REQUIRED_COLOR_SCHEMES = ["dark", "light", "no-preference"];
const REQUIRED_SWITCH_WORDS = ["on", "off", "true", "false", "1", "0"];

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

function numberText(node) {
  const inner = unwrap(node);
  return inner && ts.isNumericLiteral(inner) ? Number(inner.text) : null;
}

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
}

function isPropAccess(node, objName, propName) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isPropertyAccessExpression(inner) && isIdent(inner.expression, objName) && inner.name.text === propName);
}

function isPageCall(node) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner) || inner.arguments.length !== 0) return false;
  const callee = unwrap(inner.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "page") return false;
  const target = unwrap(callee.expression);
  return Boolean(target && ts.isPropertyAccessExpression(target) && isIdent(target.expression, "ctx") && target.name.text === "state");
}

function findFirstPageCall(sf, body) {
  let first = null;
  const visit = (node) => {
    if (isPageCall(node)) {
      if (first === null || node.getStart(sf) < first.getStart(sf)) first = node;
    }
    ts.forEachChild(node, visit);
  };
  visit(body);
  return first;
}

function containsUsageThrow(node) {
  let found = false;
  const visit = (current) => {
    if (found) return;
    if (ts.isThrowStatement(current)) {
      const expr = unwrap(current.expression);
      if (expr && ts.isNewExpression(expr) && isIdent(expr.expression, "Usage")) {
        found = true;
        return;
      }
    }
    ts.forEachChild(current, visit);
  };
  visit(node);
  return found;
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

function isLengthGreaterThan(node, arrayName, limit) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  if (expr.operatorToken.kind === ts.SyntaxKind.GreaterThanToken) {
    return isPropAccess(expr.left, arrayName, "length") && numberText(expr.right) === limit;
  }
  if (expr.operatorToken.kind === ts.SyntaxKind.LessThanToken) {
    return numberText(expr.left) === limit && isPropAccess(expr.right, arrayName, "length");
  }
  return false;
}

function isLengthNotEqual(node, arrayName, expected) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  if (expr.operatorToken.kind !== ts.SyntaxKind.ExclamationEqualsEqualsToken) return false;
  return (
    (isPropAccess(expr.left, arrayName, "length") && numberText(expr.right) === expected) ||
    (numberText(expr.left) === expected && isPropAccess(expr.right, arrayName, "length"))
  );
}

function isNegatedIncludesCall(node, arrayName) {
  const expr = unwrap(node);
  if (!expr || !ts.isPrefixUnaryExpression(expr) || expr.operator !== ts.SyntaxKind.ExclamationToken) return false;
  const call = unwrap(expr.operand);
  return Boolean(call && ts.isCallExpression(call) && isPropAccess(call.expression, arrayName, "includes") && call.arguments.length === 1);
}

function isEqString(node, lhsPred, value, strictOnly = false) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op !== ts.SyntaxKind.EqualsEqualsEqualsToken && (strictOnly || op !== ts.SyntaxKind.EqualsEqualsToken)) return false;
  return (lhsPred(expr.left) && stringText(expr.right) === value) || (lhsPred(expr.right) && stringText(expr.left) === value);
}

function isNotEq(node, lhsPred, rhsPred) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  if (op !== ts.SyntaxKind.ExclamationEqualsEqualsToken && op !== ts.SyntaxKind.ExclamationEqualsToken) return false;
  return (lhsPred(expr.left) && rhsPred(expr.right)) || (lhsPred(expr.right) && rhsPred(expr.left));
}

function isNotUndefined(node, identName) {
  return isNotEq(
    node,
    (candidate) => isIdent(candidate, identName),
    (candidate) => isIdent(candidate, "undefined"),
  );
}

function isNotNull(node, identName) {
  return isNotEq(
    node,
    (candidate) => isIdent(candidate, identName),
    (candidate) => {
      const inner = unwrap(candidate);
      return Boolean(inner && inner.kind === ts.SyntaxKind.NullKeyword);
    },
  );
}

function isRejectsBothStrings(node, lhsName, first, second) {
  const parts = conjuncts(node);
  const rejects = (value) => parts.some((part) => isNotEq(part, (c) => isIdent(c, lhsName), (c) => stringText(c) === value));
  return rejects(first) && rejects(second);
}

function collectTopLevelArrayElements(sf) {
  const arrays = new Map();
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (!init || !ts.isArrayLiteralExpression(init)) continue;
      const literals = new Set();
      const spreads = new Set();
      for (const elem of init.elements) {
        if (ts.isSpreadElement(elem) && ts.isIdentifier(unwrap(elem.expression))) {
          spreads.add(unwrap(elem.expression).text);
        } else {
          const text = stringText(elem);
          if (text !== null) literals.add(text);
        }
      }
      arrays.set(decl.name.text, { literals, spreads });
    }
  }
  return arrays;
}

function findTopLevelFn(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name) return stmt;
  }
  return null;
}

function containsCall(node, pred) {
  let found = false;
  const visit = (current) => {
    if (found) return;
    if (ts.isCallExpression(current) && pred(current)) {
      found = true;
      return;
    }
    ts.forEachChild(current, visit);
  };
  visit(node);
  return found;
}

function checkSwitchedOn(fn, problems) {
  if (!fn || !fn.body) {
    problems.push("missing switchedOn(args) function body");
    return;
  }
  const hasToLowerCase = containsCall(fn.body, (call) => {
    const callee = unwrap(call.expression);
    return Boolean(callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "toLowerCase");
  });
  if (!hasToLowerCase) problems.push("switchedOn must normalize its word with toLowerCase()");

  let hasLenGuard = false;
  let hasWordGuard = false;
  for (const stmt of fn.body.statements) {
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !containsUsageThrow(stmt.thenStatement)) continue;
    for (const part of disjuncts(stmt.expression)) {
      if (isLengthGreaterThan(part, "args", 2)) hasLenGuard = true;
      if (isNegatedIncludesCall(part, "SWITCH_WORDS")) hasWordGuard = true;
    }
  }
  if (!hasLenGuard) problems.push("switchedOn must reject args.length > 2 with Usage");
  if (!hasWordGuard) problems.push("switchedOn must reject words missing from SWITCH_WORDS with Usage");
}

function checkMediaFeatures(fn, problems) {
  if (!fn || !fn.body) {
    problems.push("missing mediaFeatures(args) function body");
    return;
  }
  const unknownVars = new Set();
  for (const stmt of fn.body.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const call = unwrap(decl.initializer);
      if (!call || !ts.isCallExpression(call) || call.arguments.length < 1) continue;
      const callee = unwrap(call.expression);
      if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "find") continue;
      const callback = unwrap(call.arguments[0]);
      if (!callback || !(ts.isArrowFunction(callback) || ts.isFunctionExpression(callback))) continue;
      if (containsCall(callback.body, (inner) => isPropAccess(inner.expression, "MEDIA_WORDS", "includes"))) {
        const parentIsPrefixNot = (node) => {
          let matched = false;
          const walk = (cur) => {
            if (matched) return;
            if (isNegatedIncludesCall(cur, "MEDIA_WORDS")) {
              matched = true;
              return;
            }
            ts.forEachChild(cur, walk);
          };
          walk(node);
          return matched;
        };
        if (parentIsPrefixNot(callback.body)) unknownVars.add(decl.name.text);
      }
    }
  }
  if (unknownVars.size === 0) {
    problems.push("mediaFeatures must find words not in MEDIA_WORDS via !MEDIA_WORDS.includes(...)");
    return;
  }
  const hasStrictGuard = fn.body.statements.some(
    (stmt) =>
      ts.isIfStatement(stmt) &&
      !stmt.elseStatement &&
      containsUsageThrow(stmt.thenStatement) &&
      [...unknownVars].some((name) => isNotUndefined(stmt.expression, name)),
  );
  if (!hasStrictGuard) {
    problems.push("mediaFeatures must reject unknown words with `!== undefined` and throw new Usage(...)");
  }
}

function checkMotionInstant(fn, problems) {
  if (!fn || !fn.body) {
    problems.push("missing motionInstant(args) function body");
    return;
  }
  let hasLenGuard = false;
  let hasWordGuard = false;
  for (const stmt of fn.body.statements) {
    if (!ts.isIfStatement(stmt) || stmt.elseStatement || !containsUsageThrow(stmt.thenStatement)) continue;
    for (const part of disjuncts(stmt.expression)) {
      if (isLengthGreaterThan(part, "args", 2)) hasLenGuard = true;
      if (isRejectsBothStrings(part, "raw", "instant", "normal")) hasWordGuard = true;
    }
  }
  if (!hasLenGuard) problems.push("motionInstant must reject args.length > 2 with Usage");
  if (!hasWordGuard) problems.push('motionInstant must reject values other than "instant" and "normal" with Usage');
}

function checkSiblingValidators(sf, problems) {
  const viewportFn = findTopLevelFn(sf, "viewport");
  const hasViewportCap = Boolean(
    viewportFn?.body?.statements.some(
      (stmt) =>
        ts.isIfStatement(stmt) &&
        !stmt.elseStatement &&
        containsUsageThrow(stmt.thenStatement) &&
        disjuncts(stmt.expression).some((part) => isLengthGreaterThan(part, "args", 4)),
    ),
  );
  if (!hasViewportCap) problems.push("viewport must reject args.length > 4 with Usage");

  const coordsFn = findTopLevelFn(sf, "coordinates");
  const hasCoordsCap = Boolean(
    coordsFn?.body?.statements.some(
      (stmt) =>
        ts.isIfStatement(stmt) &&
        !stmt.elseStatement &&
        containsUsageThrow(stmt.thenStatement) &&
        disjuncts(stmt.expression).some((part) => isLengthGreaterThan(part, "args", 3)),
    ),
  );
  if (!hasCoordsCap) problems.push("coordinates must reject args.length > 3 with Usage");

  const credsFn = findTopLevelFn(sf, "setCredentials");
  const credsPage = credsFn?.body ? findFirstPageCall(sf, credsFn.body) : null;
  const credsPageStart = credsPage ? credsPage.getStart(sf) : Number.POSITIVE_INFINITY;
  const hasCredsExact = Boolean(
    credsFn?.body?.statements.some(
      (stmt) =>
        stmt.getEnd() <= credsPageStart &&
        ts.isIfStatement(stmt) &&
        !stmt.elseStatement &&
        containsUsageThrow(stmt.thenStatement) &&
        isLengthNotEqual(stmt.expression, "argv", 3),
    ),
  );
  if (!hasCredsExact) problems.push("setCredentials must reject argv.length !== 3 with Usage before ctx.state.page()");
}

function isSettingTernary(node, settingName, validatorName) {
  const expr = unwrap(node);
  if (!expr || !ts.isConditionalExpression(expr)) return false;
  if (!isEqString(expr.condition, (c) => isIdent(c, "setting"), settingName, true)) return false;
  const whenFalse = unwrap(expr.whenFalse);
  if (!whenFalse || whenFalse.kind !== ts.SyntaxKind.NullKeyword) return false;
  const whenTrue = unwrap(expr.whenTrue);
  return Boolean(
    whenTrue &&
      ts.isCallExpression(whenTrue) &&
      isIdent(whenTrue.expression, validatorName) &&
      whenTrue.arguments.length === 1 &&
      isIdent(whenTrue.arguments[0], "args"),
  );
}

function isViewportTernary(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isConditionalExpression(expr)) return false;
  const parts = conjuncts(expr.condition);
  const checksViewport = parts.some((part) => isEqString(part, (c) => isIdent(c, "setting"), "viewport", true));
  const checksNotReset = parts.some((part) => {
    const inner = unwrap(part);
    return Boolean(inner && ts.isPrefixUnaryExpression(inner) && inner.operator === ts.SyntaxKind.ExclamationToken && isIdent(inner.operand, "reset"));
  });
  if (!checksViewport || !checksNotReset) return false;
  const whenFalse = unwrap(expr.whenFalse);
  if (!whenFalse || whenFalse.kind !== ts.SyntaxKind.NullKeyword) return false;
  const whenTrue = unwrap(expr.whenTrue);
  return Boolean(
    whenTrue &&
      ts.isCallExpression(whenTrue) &&
      isIdent(whenTrue.expression, "viewport") &&
      whenTrue.arguments.length === 1 &&
      isIdent(whenTrue.arguments[0], "args"),
  );
}

function isEmulationCallFor(node, cdpMethod) {
  if (!ts.isCallExpression(node)) return false;
  const callee = unwrap(node.expression);
  if (callee && ts.isIdentifier(callee) && callee.text === "overridden" && node.arguments.length >= 2) {
    return stringText(node.arguments[1]) === cdpMethod;
  }
  if (callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "send" && isIdent(callee.expression, "page") && node.arguments.length >= 1) {
    return stringText(node.arguments[0]) === cdpMethod;
  }
  return false;
}

function checkCmdSet(sf, problems) {
  const fn = findTopLevelFn(sf, "cmdSet");
  if (!fn || !fn.body) {
    problems.push("missing cmdSet function body");
    return;
  }
  const pageCall = findFirstPageCall(sf, fn.body);
  if (!pageCall) {
    problems.push("cmdSet: missing ctx.state.page() call");
    return;
  }
  const pageStart = pageCall.getStart(sf);
  const bindings = new Map();
  const expected = [
    ["geo", "coordinates"],
    ["offline", "switchedOn"],
    ["media", "mediaFeatures"],
    ["lean", "switchedOn"],
    ["motion", "motionInstant"],
  ];

  for (const stmt of fn.body.statements) {
    if (stmt.getEnd() > pageStart || !ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      if (isViewportTernary(decl.initializer)) bindings.set("viewport", decl.name.text);
      for (const [settingName, validatorName] of expected) {
        if (isSettingTernary(decl.initializer, settingName, validatorName)) {
          bindings.set(settingName, decl.name.text);
        }
      }
    }
  }

  if (!bindings.has("viewport")) {
    problems.push('cmdSet must validate "viewport" via viewport(args) before ctx.state.page()');
  }
  for (const [settingName, validatorName] of expected) {
    if (!bindings.has(settingName)) {
      problems.push(`cmdSet must validate "${settingName}" via ${validatorName}(args) before ctx.state.page()`);
    }
  }

  const offlineVar = bindings.get("offline");
  const mediaVar = bindings.get("media");
  const checkCalls = (node, enclosingIfs) => {
    if (ts.isCallExpression(node) && node.getStart(sf) >= pageStart) {
      if (isEmulationCallFor(node, "Network.emulateNetworkConditions")) {
        const guard = offlineVar ? enclosingIfs.find((ifNode) => isNotNull(ifNode.expression, offlineVar)) : undefined;
        if (!guard) {
          problems.push("Network.emulateNetworkConditions must be guarded by pre-validated offline !== null");
        } else if (
          containsCall(guard.thenStatement, (inner) => {
            const callee = unwrap(inner.expression);
            return Boolean(callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "includes");
          })
        ) {
          problems.push("offline branch must not re-parse args with inline .includes(...)");
        }
      }
      if (isEmulationCallFor(node, "Emulation.setEmulatedMedia")) {
        const guard = mediaVar ? enclosingIfs.find((ifNode) => isNotNull(ifNode.expression, mediaVar)) : undefined;
        if (!guard) {
          problems.push("Emulation.setEmulatedMedia must be guarded by pre-validated mediaFeatures !== null");
        }
      }
    }
    if (ts.isIfStatement(node)) {
      checkCalls(node.expression, enclosingIfs);
      checkCalls(node.thenStatement, [...enclosingIfs, node]);
      if (node.elseStatement) checkCalls(node.elseStatement, enclosingIfs);
      return;
    }
    ts.forEachChild(node, (child) => checkCalls(child, enclosingIfs));
  };
  checkCalls(fn.body, []);
}

function checkSetInputValidation(source) {
  const sf = ts.createSourceFile(`/${SETTINGS_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const arrays = collectTopLevelArrayElements(sf);

  const schemes = arrays.get("COLOR_SCHEMES");
  if (!schemes || !REQUIRED_COLOR_SCHEMES.every((word) => schemes.literals.has(word))) {
    problems.push("COLOR_SCHEMES must list dark, light, and no-preference");
  }
  const mediaWords = arrays.get("MEDIA_WORDS");
  const hasSchemesInMedia = Boolean(
    mediaWords && (mediaWords.spreads.has("COLOR_SCHEMES") || REQUIRED_COLOR_SCHEMES.every((word) => mediaWords.literals.has(word))),
  );
  if (!mediaWords || !hasSchemesInMedia || !mediaWords.literals.has("reduced-motion")) {
    problems.push("MEDIA_WORDS must include COLOR_SCHEMES and reduced-motion");
  }
  const switchWords = arrays.get("SWITCH_WORDS");
  if (!switchWords || !REQUIRED_SWITCH_WORDS.every((word) => switchWords.literals.has(word))) {
    problems.push("SWITCH_WORDS must list on, off, true, false, 1, and 0");
  }

  checkSwitchedOn(findTopLevelFn(sf, "switchedOn"), problems);
  checkMediaFeatures(findTopLevelFn(sf, "mediaFeatures"), problems);
  checkMotionInstant(findTopLevelFn(sf, "motionInstant"), problems);
  checkSiblingValidators(sf, problems);
  checkCmdSet(sf, problems);
  return problems;
}

test("cmdSet validates offline, media, lean, motion, viewport, geo, and credentials inputs before ctx.state.page() (#20677)", () => {
  assert.deepEqual(checkSetInputValidation(read(SETTINGS_FILE)), []);
});

test("cmdSet input invariant catches removed, weakened, or post-page validation", () => {
  const source = read(SETTINGS_FILE);
  const pageLine = "  const page = await ctx.state.page();";
  const sizeDecl = '  const size = setting === "viewport" && !reset ? viewport(args) : null;';
  const locationDecl = '  const location = setting === "geo" ? coordinates(args) : null;';
  const headersDecl = '  const headers = setting === "headers" ? headerValues(args) : null;';
  const offlineDecl = '  const offline = setting === "offline" ? switchedOn(args) : null;';
  const mediaDecl = '  const userFeatures = setting === "media" ? mediaFeatures(args) : null;';
  const leanDecl = '  const lean = setting === "lean" ? switchedOn(args) : null;';
  const motionDecl = '  const motion = setting === "motion" ? motionInstant(args) : null;';

  const mutations = [
    [
      '    if (offline !== null) {',
      '    if (setting === "offline") {\n      const offline = ["on", "true", "1"].includes((args[1] ?? "on").toLowerCase());',
    ],
    [`${sizeDecl}\n${locationDecl}\n${headersDecl}\n${offlineDecl}\n${mediaDecl}\n${leanDecl}\n${motionDecl}\n${pageLine}`, `${locationDecl}\n${headersDecl}\n${offlineDecl}\n${mediaDecl}\n${leanDecl}\n${motionDecl}\n${pageLine}\n${sizeDecl}`],
    [`${locationDecl}\n${headersDecl}\n${offlineDecl}\n${mediaDecl}\n${leanDecl}\n${motionDecl}\n${pageLine}`, `${headersDecl}\n${offlineDecl}\n${mediaDecl}\n${leanDecl}\n${motionDecl}\n${pageLine}\n${locationDecl}`],
    [`${offlineDecl}\n${mediaDecl}\n${leanDecl}\n${motionDecl}\n${pageLine}`, `${mediaDecl}\n${leanDecl}\n${motionDecl}\n${pageLine}\n${offlineDecl}`],
    ["if (args.length > 2 || !SWITCH_WORDS.includes(raw))", "if (!SWITCH_WORDS.includes(raw))"],
    ["if (args.length > 2 || !SWITCH_WORDS.includes(raw))", "if (args.length > 2)"],
    ['const SWITCH_WORDS = ["on", "off", "true", "false", "1", "0"];', 'const SWITCH_WORDS = ["on", "true", "false", "1", "0"];'],
    ["  if (unknown !== undefined) throw new Usage(`set media takes ${MEDIA_WORDS.join(\", \")}, not ${unknown}`);\n", ""],
    ["if (unknown !== undefined)", "if (unknown)"],
    [`${mediaDecl}\n${leanDecl}\n${motionDecl}\n${pageLine}`, `${leanDecl}\n${motionDecl}\n${pageLine}\n${mediaDecl}`],
    [`${leanDecl}\n${motionDecl}\n${pageLine}`, `${motionDecl}\n${pageLine}\n${leanDecl}`],
    [`${motionDecl}\n${pageLine}`, `${pageLine}\n${motionDecl}`],
    ['  if (args.length > 4) throw new Usage("Usage: ardia browse set viewport <w> <h> [scale] | reset");\n', ""],
    ['  if (args.length > 3) throw new Usage("Usage: ardia browse set geo <lat> <lng>");\n', ""],
    ["if (argv.length !== 3)", "if (argv.length < 3)"],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(source.includes(target), `expected target in ${SETTINGS_FILE}: ${target}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source);
    assert.ok(checkSetInputValidation(mutated).length > 0, `expected invariant failure for mutation: ${replacement || "<removed>"}`);
  }
});
