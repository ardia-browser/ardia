import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const RECORD_FILE = "plugins/cli/ts/src/browse/capture/record.ts";
const VALID_ACTIONS = ["start", "stop", "restart"];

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

function numericValue(node) {
  const inner = unwrap(node);
  return inner && ts.isNumericLiteral(inner) ? Number(inner.text) : null;
}

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
}

function isZeroIndexAccess(node, arrayName) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isElementAccessExpression(inner) &&
      isIdent(inner.expression, arrayName) &&
      numericValue(inner.argumentExpression) === 0,
  );
}

function findTopLevelFn(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) {
      return stmt;
    }
  }
  return null;
}

function extractStringSetFromExpr(expr) {
  const inner = unwrap(expr);
  if (!inner) return null;
  let elements = null;
  if (ts.isArrayLiteralExpression(inner)) {
    elements = inner.elements;
  } else if (
    ts.isNewExpression(inner) &&
    isIdent(inner.expression, "Set") &&
    inner.arguments &&
    inner.arguments.length === 1
  ) {
    const arg = unwrap(inner.arguments[0]);
    if (arg && ts.isArrayLiteralExpression(arg)) elements = arg.elements;
  }
  if (!elements) return null;
  const values = new Set();
  for (const element of elements) {
    const text = stringText(element);
    if (text === null) return null;
    values.add(text);
  }
  return values;
}

function collectTopLevelStringCollections(sf) {
  const collections = new Map();
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt) || (stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const values = extractStringSetFromExpr(decl.initializer);
      if (values !== null) collections.set(decl.name.text, values);
    }
  }
  return collections;
}

function sameExactSet(values, expected) {
  if (!values || values.size !== expected.length) return false;
  return expected.every((item) => values.has(item));
}

function findFirstStopRecordingCall(sf, body) {
  let first = null;
  const visit = (node) => {
    if (ts.isCallExpression(node) && isIdent(node.expression, "stopRecording")) {
      if (first === null || node.getStart(sf) < first.getStart(sf)) first = node;
    }
    ts.forEachChild(node, visit);
  };
  visit(body);
  return first;
}

function findPostStopNeedCalls(sf, body, stopStart) {
  const found = [];
  const visit = (node) => {
    if (ts.isCallExpression(node) && isIdent(node.expression, "need") && node.getStart(sf) >= stopStart) {
      found.push(sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1);
    }
    ts.forEachChild(node, visit);
  };
  visit(body);
  return found;
}

function singleStatement(node) {
  if (!node) return null;
  if (ts.isBlock(node)) return node.statements.length === 1 ? node.statements[0] : null;
  return node;
}

function extractNeedCall(node) {
  const stmt = singleStatement(node);
  if (!stmt || !ts.isExpressionStatement(stmt)) return null;
  const call = unwrap(stmt.expression);
  if (!call || !ts.isCallExpression(call) || !isIdent(call.expression, "need") || call.arguments.length < 2) {
    return null;
  }
  const arrayExpr = unwrap(call.arguments[0]);
  const count = numericValue(call.arguments[1]);
  if (!arrayExpr || !ts.isIdentifier(arrayExpr) || count === null) return null;
  return { arrayName: arrayExpr.text, count };
}

function isUsageThrow(node) {
  const stmt = singleStatement(node);
  if (!stmt || !ts.isThrowStatement(stmt) || !stmt.expression) return false;
  const expr = unwrap(stmt.expression);
  return Boolean(expr && ts.isNewExpression(expr) && isIdent(expr.expression, "Usage"));
}

function flattenBinary(node, operatorKind, out = []) {
  const expr = unwrap(node);
  if (!expr) return out;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === operatorKind) {
    flattenBinary(expr.left, operatorKind, out);
    flattenBinary(expr.right, operatorKind, out);
  } else {
    out.push(expr);
  }
  return out;
}

function matchedStringComparison(node, identName, allowedOps) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr) || !allowedOps.includes(expr.operatorToken.kind)) return null;
  if (isIdent(expr.left, identName)) return stringText(expr.right);
  if (isIdent(expr.right, identName)) return stringText(expr.left);
  return null;
}

function isActionMembershipNegation(node, actionName, collections) {
  const expr = unwrap(node);
  if (!expr || !ts.isPrefixUnaryExpression(expr) || expr.operator !== ts.SyntaxKind.ExclamationToken) return false;
  const call = unwrap(expr.operand);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  if (!isIdent(call.arguments[0], actionName)) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee)) return false;
  const method = callee.name.text;
  if (method !== "has" && method !== "includes") return false;
  const target = unwrap(callee.expression);
  const inline = extractStringSetFromExpr(target);
  if (inline !== null) {
    if (method === "has" && !ts.isNewExpression(target)) return false;
    if (method === "includes" && !ts.isArrayLiteralExpression(target)) return false;
    return sameExactSet(inline, VALID_ACTIONS);
  }
  if (target && ts.isIdentifier(target)) {
    return sameExactSet(collections.get(target.text), VALID_ACTIONS);
  }
  return false;
}

function isExactActionGuardCondition(node, actionName, collections) {
  if (isActionMembershipNegation(node, actionName, collections)) return true;
  const terms = flattenBinary(node, ts.SyntaxKind.AmpersandAmpersandToken);
  if (terms.length === 0) return false;
  const rejected = new Set();
  for (const term of terms) {
    const value = matchedStringComparison(term, actionName, [
      ts.SyntaxKind.ExclamationEqualsEqualsToken,
      ts.SyntaxKind.ExclamationEqualsToken,
    ]);
    if (value === null) return false;
    rejected.add(value);
  }
  return sameExactSet(rejected, VALID_ACTIONS);
}

function findActionBinding(statements, stopStart) {
  for (const stmt of statements) {
    if (stmt.getEnd() > stopStart || !ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (ts.isIdentifier(decl.name) && decl.initializer && isZeroIndexAccess(decl.initializer, "args")) {
        return { name: decl.name.text, start: stmt.getStart() };
      }
    }
  }
  return null;
}

function pathGuardActions(expr, actionName, actionValidated) {
  const notStop = matchedStringComparison(expr, actionName, [
    ts.SyntaxKind.ExclamationEqualsEqualsToken,
    ts.SyntaxKind.ExclamationEqualsToken,
  ]);
  if (notStop === "stop") {
    return actionValidated ? ["start", "restart"] : [];
  }
  const branches = flattenBinary(expr, ts.SyntaxKind.BarBarToken);
  if (branches.length === 0) return [];
  const actions = [];
  for (const branch of branches) {
    const value = matchedStringComparison(branch, actionName, [
      ts.SyntaxKind.EqualsEqualsEqualsToken,
      ts.SyntaxKind.EqualsEqualsToken,
    ]);
    if (value !== "start" && value !== "restart") return [];
    actions.push(value);
  }
  return actions;
}

function checkRecordValidationBeforeStop(source) {
  const sf = ts.createSourceFile(`/${RECORD_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const fn = findTopLevelFn(sf, "cmdRecord");

  if (!fn || !fn.body) {
    problems.push("missing top-level cmdRecord function body");
    return problems;
  }

  const firstStop = findFirstStopRecordingCall(sf, fn.body);
  if (!firstStop) {
    problems.push("cmdRecord: missing stopRecording(...) call");
    return problems;
  }

  const stopStart = firstStop.getStart(sf);
  for (const line of findPostStopNeedCalls(sf, fn.body, stopStart)) {
    problems.push(`${RECORD_FILE}:${line}: cmdRecord must not call need(...) after stopRecording(...)`);
  }

  const collections = collectTopLevelStringCollections(sf);
  const binding = findActionBinding(fn.body.statements, stopStart);
  if (!binding) {
    problems.push("cmdRecord: missing action variable initialized from args[0] before stopRecording(...)");
    return problems;
  }

  let hasArgsNeed = false;
  let actionGuardEnd = null;
  let needsStart = false;
  let needsRestart = false;

  for (const stmt of fn.body.statements) {
    if (stmt.getEnd() > stopStart) break;
    const stmtStart = stmt.getStart(sf);
    const needCall = extractNeedCall(stmt);
    if (needCall && needCall.arrayName === "args" && needCall.count >= 1 && stmtStart < binding.start) {
      hasArgsNeed = true;
    }
    if (!ts.isIfStatement(stmt) || stmt.elseStatement) continue;
    if (
      actionGuardEnd === null &&
      stmtStart >= binding.start &&
      isUsageThrow(stmt.thenStatement) &&
      isExactActionGuardCondition(stmt.expression, binding.name, collections)
    ) {
      actionGuardEnd = stmt.getEnd();
      continue;
    }
    const innerNeed = extractNeedCall(stmt.thenStatement);
    if (innerNeed && innerNeed.arrayName === "args" && innerNeed.count >= 2 && stmtStart >= binding.start) {
      const actionValidated = actionGuardEnd !== null && actionGuardEnd <= stmtStart;
      for (const covered of pathGuardActions(stmt.expression, binding.name, actionValidated)) {
        if (covered === "start") needsStart = true;
        if (covered === "restart") needsRestart = true;
      }
    }
  }

  if (!hasArgsNeed) {
    problems.push("cmdRecord: missing unconditional need(args, 1, ...) before reading action and calling stopRecording(...)");
  }
  if (actionGuardEnd === null) {
    problems.push('cmdRecord: missing Usage guard validating action is "start", "stop", or "restart" before stopRecording(...)');
  }
  if (!needsStart) {
    problems.push('cmdRecord: missing need(args, 2, ...) guard for action === "start" before stopRecording(...)');
  }
  if (!needsRestart) {
    problems.push('cmdRecord: missing need(args, 2, ...) guard for action === "restart" before stopRecording(...)');
  }

  return problems;
}

const ACCEPTED_WORDS = { start: [2, 3], stop: [1], restart: [2, 3] };

function evaluate(node, env) {
  const expr = unwrap(node);
  if (isIdent(expr, env.actionName)) return env.action;
  if (ts.isPropertyAccessExpression(expr) && isIdent(expr.expression, "args") && expr.name.text === "length") return env.words;
  if (ts.isConditionalExpression(expr)) {
    const condition = evaluate(expr.condition, env);
    return condition === undefined ? undefined : evaluate(condition ? expr.whenTrue : expr.whenFalse, env);
  }
  if (!ts.isBinaryExpression(expr)) return stringText(expr) ?? numericValue(expr) ?? undefined;
  const left = evaluate(expr.left, env);
  const right = evaluate(expr.right, env);
  const operator = expr.operatorToken.kind;
  if (operator === ts.SyntaxKind.AmpersandAmpersandToken) return left === false || right === false ? false : left && right;
  if (operator === ts.SyntaxKind.BarBarToken) return left === true || right === true ? true : left ?? right;
  if (left === undefined || right === undefined) return undefined;
  if (operator === ts.SyntaxKind.EqualsEqualsEqualsToken) return left === right;
  if (operator === ts.SyntaxKind.ExclamationEqualsEqualsToken) return left !== right;
  if (operator === ts.SyntaxKind.GreaterThanToken) return left > right;
  if (operator === ts.SyntaxKind.GreaterThanEqualsToken) return left >= right;
  return undefined;
}

function checkRecordRefusesExtraWords(source) {
  const sf = ts.createSourceFile(`/${RECORD_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const fn = findTopLevelFn(sf, "cmdRecord");
  const firstStop = fn && findFirstStopRecordingCall(sf, fn.body);
  const binding = firstStop && findActionBinding(fn.body.statements, firstStop.getStart(sf));
  if (!binding) return ["cmdRecord: missing action variable initialized from args[0] before stopRecording(...)"];
  const refusals = fn.body.statements.filter(
    (stmt) => stmt.getEnd() <= firstStop.getStart(sf) && ts.isIfStatement(stmt) && isUsageThrow(stmt.thenStatement),
  );
  const refuses = (action, words) => refusals.some((stmt) => evaluate(stmt.expression, { actionName: binding.name, action, words }) === true);
  return Object.entries(ACCEPTED_WORDS).flatMap(([action, accepted]) => {
    const max = Math.max(...accepted);
    return [
      ...accepted.filter((words) => refuses(action, words)).map((words) => `cmdRecord: record ${action} must accept ${words} word(s)`),
      ...(refuses(action, max + 1) && refuses(action, max + 2)
        ? []
        : [`cmdRecord: record ${action} must throw Usage for more than ${max} word(s) before stopRecording(...)`]),
    ];
  });
}

test("cmdRecord refuses extra words before stopRecording (#21015)", () => {
  assert.deepEqual(checkRecordRefusesExtraWords(read(RECORD_FILE)), []);
});

test("cmdRecord validates action and requires <path.webm> before stopRecording (#20707)", () => {
  assert.deepEqual(checkRecordValidationBeforeStop(read(RECORD_FILE)), []);
});

const FIXTURE = `const VIDEO_ACTIONS = new Set(["start", "stop", "restart"]);

export async function cmdRecord(ctx: Ctx, argv: string[]): Promise<Result> {
  const [, args] = parse(argv);
  need(args, 1, "record start <path.webm> [url] | stop | restart <path.webm> [url]");
  const action = args[0] as string;
  if (action !== "start" && action !== "stop" && action !== "restart") throw new Usage(\`Unknown record action: \${action}\`);
  if (action === "start" || action === "restart") need(args, 2, \`record \${action} <path.webm> [url]\`);
  if (action === "stop" || action === "restart") {
    const stopped = await stopRecording(ctx);
    if (action === "stop") {
      if (!stopped) throw new BrowseError("No recording is running");
      return new Result({ path: stopped }, \`ok \${stopped}\`);
    }
  }
  return new Result({ path: args[1] }, "ok");
}
`;

test("cmdRecord validation invariant catches regressions and accepts equivalent refactors on fixed fixture", () => {
  assert.deepEqual(checkRecordValidationBeforeStop(FIXTURE), []);

  const argsNeed = '  need(args, 1, "record start <path.webm> [url] | stop | restart <path.webm> [url]");\n';
  const actionGuard = '  if (action !== "start" && action !== "stop" && action !== "restart") throw new Usage(`Unknown record action: ${action}`);\n';
  const pathGuard = '  if (action === "start" || action === "restart") need(args, 2, `record ${action} <path.webm> [url]`);\n';
  const stopBlock = [
    '  if (action === "stop" || action === "restart") {',
    "    const stopped = await stopRecording(ctx);",
    '    if (action === "stop") {',
    '      if (!stopped) throw new BrowseError("No recording is running");',
    "      return new Result({ path: stopped }, `ok ${stopped}`);",
    "    }",
    "  }\n",
  ].join("\n");

  const mutations = [
    [
      `${actionGuard}${pathGuard}${stopBlock}`,
      `${stopBlock}  if (action !== "start" && action !== "restart") throw new Usage(\`Unknown record action: \${action}\`);\n  need(args, 2, \`record \${action} <path.webm> [url]\`);\n`,
    ],
    [
      `${actionGuard}${pathGuard}${stopBlock}`,
      `${pathGuard}${stopBlock}  if (action !== "start" && action !== "restart") throw new Usage(\`Unknown record action: \${action}\`);\n`,
    ],
    [
      `${actionGuard}${pathGuard}${stopBlock}`,
      `${actionGuard}${stopBlock}  need(args, 2, \`record \${action} <path.webm> [url]\`);\n`,
    ],
    [
      pathGuard,
      '  if (action === "start") need(args, 2, `record ${action} <path.webm> [url]`);\n',
    ],
    [
      pathGuard,
      '  if (action === "restart") need(args, 2, `record ${action} <path.webm> [url]`);\n',
    ],
    [
      pathGuard,
      '  if (action === "start" || action === "restart") need(args, 1, `record ${action} <path.webm> [url]`);\n',
    ],
    [
      pathGuard,
      '  if ((action === "start" || action === "restart") && args.length > 1) need(args, 2, `record ${action} <path.webm> [url]`);\n',
    ],
    [pathGuard, ""],
    [actionGuard, ""],
    [
      actionGuard,
      '  if (action !== "start" || action !== "stop" || action !== "restart") throw new Usage(`Unknown record action: ${action}`);\n',
    ],
    [
      actionGuard,
      '  if (action !== "start" && action !== "restart") throw new Usage(`Unknown record action: ${action}`);\n',
    ],
    [
      actionGuard,
      '  if (action !== "start" && action !== "stop" && action !== "restart") throw new Error(`Unknown record action: ${action}`);\n',
    ],
    [argsNeed, ""],
    [
      `${actionGuard}${pathGuard}`,
      '  if (action !== "stop") need(args, 2, `record ${action} <path.webm> [url]`);\n' + actionGuard,
    ],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const mutated = FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, FIXTURE);
    assert.ok(checkRecordValidationBeforeStop(mutated).length > 0, `expected failure for mutation: ${replacement || "<removed>"}`);
  }

  const validRefactors = [
    [
      actionGuard,
      '  if (action !== "restart" && action !== "stop" && action !== "start") throw new Usage(`Unknown record action: ${action}`);\n',
    ],
    [
      actionGuard,
      "  if (!VIDEO_ACTIONS.has(action)) throw new Usage(`Unknown record action: ${action}`);\n",
    ],
    [
      `${actionGuard}${pathGuard}`,
      '  if (action !== "start" && action !== "stop" && action !== "restart") {\n    throw new Usage(`Unknown record action: ${action}`);\n  }\n  if (action === "start" || action === "restart") {\n    need(args, 2, `record ${action} <path.webm> [url]`);\n  }\n',
    ],
    [
      pathGuard,
      '  if (action !== "stop") need(args, 2, `record ${action} <path.webm> [url]`);\n',
    ],
    [
      pathGuard,
      '  if (action === "start") need(args, 2, `record ${action} <path.webm> [url]`);\n  if (action === "restart") need(args, 2, `record ${action} <path.webm> [url]`);\n',
    ],
  ];

  for (const [target, replacement] of validRefactors) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const refactored = FIXTURE.replace(target, replacement);
    assert.deepEqual(checkRecordValidationBeforeStop(refactored), [], `expected valid refactor to pass: ${replacement}`);
  }
});

test("cmdRecord extra-word invariant catches regressions and accepts equivalent refactors", () => {
  const stopBlock = '  if (action === "stop" || action === "restart") {\n';
  const guarded = (guard) => FIXTURE.replace(stopBlock, `${guard}\n${stopBlock}`);
  const refusal = "throw new Usage(usage);";

  for (const guard of [
    "",
    `if (args.length > 3) ${refusal}`,
    `if (action === "stop" && args.length > 1) ${refusal}`,
    `if (args.length > 1) ${refusal}`,
    `if (args.length > (action === "stop" ? 2 : 3)) ${refusal}`,
    `if (args.length > (action === "start" ? 3 : 1)) ${refusal}`,
    `if (args.length === (action === "stop" ? 2 : 4)) ${refusal}`,
    `if (args.length !== (action === "stop" ? 1 : 3)) ${refusal}`,
    'if (args.length > (action === "stop" ? 1 : 3)) throw new Error(usage);',
  ]) {
    assert.ok(checkRecordRefusesExtraWords(guarded(guard)).length > 0, `expected failure for guard: ${guard || "<removed>"}`);
  }
  const late = FIXTURE.replace("  return new Result({ path: args[1]", `  if (args.length > (action === "stop" ? 1 : 3)) ${refusal}\n$&`);
  assert.notEqual(late, FIXTURE);
  assert.ok(checkRecordRefusesExtraWords(late).length > 0);

  for (const guard of [
    `if (args.length > (action === "stop" ? 1 : 3)) ${refusal}`,
    `if (args.length >= (action !== "stop" ? 4 : 2)) { ${refusal} }`,
    `if (action === "stop" && args.length > 1) ${refusal}\nif (args.length > 3) ${refusal}`,
    `if ((action === "stop" && args.length > 1) || args.length > 3) ${refusal}`,
  ]) {
    assert.deepEqual(checkRecordRefusesExtraWords(guarded(guard)), [], `expected guard to pass: ${guard}`);
  }
});
