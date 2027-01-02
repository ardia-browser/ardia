import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const DASHBOARD_MCP = "apps/dashboard/src/server/mcp-server.ts";
const EXPECTED_DASHBOARD_ENUMS = [
  "clickhouse_explain.mode",
  "clickhouse_correlate.mode",
  "clickhouse_correlate.range",
  "clickhouse_correlate.x",
  "clickhouse_correlate.y",
  "clickhouse_correlate.segment",
  "clickhouse_correlate.outcome",
  "clickhouse_correlate.left",
  "clickhouse_correlate.right",
  "ardia_insights.range",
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

function propNameText(name) {
  if (ts.isIdentifier(name) || ts.isStringLiteral(name) || ts.isNoSubstitutionTemplateLiteral(name)) return name.text;
  return null;
}

function literalText(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function findProperty(obj, key) {
  const inner = unwrap(obj);
  if (!inner || !ts.isObjectLiteralExpression(inner)) return null;
  return inner.properties.find((prop) => ts.isPropertyAssignment(prop) && propNameText(prop.name) === key) ?? null;
}

function eachNode(node, visit) {
  visit(node);
  ts.forEachChild(node, (child) => eachNode(child, visit));
}

function collectEnumProperties(sourceFile) {
  const found = [];
  eachNode(sourceFile, (node) => {
    if (!ts.isObjectLiteralExpression(node)) return;
    const schemaProp = findProperty(node, "inputSchema");
    if (!schemaProp) return;
    const toolName = literalText(findProperty(node, "name")?.initializer) ?? "<anonymous>";
    const propsProp = findProperty(schemaProp.initializer, "properties");
    const propsObj = propsProp ? unwrap(propsProp.initializer) : null;
    if (!propsObj || !ts.isObjectLiteralExpression(propsObj)) return;
    for (const prop of propsObj.properties) {
      if (!ts.isPropertyAssignment(prop)) continue;
      const key = propNameText(prop.name);
      if (!key) continue;
      const enumProp = findProperty(prop.initializer, "enum");
      if (enumProp) found.push({ toolName, propName: key, enumNode: unwrap(enumProp.initializer) });
    }
  });
  return found;
}

function isRangesExpression(node) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isIdentifier(inner) && inner.text === "RANGES") return true;
  if (ts.isArrayLiteralExpression(inner) && inner.elements.length === 1) {
    const only = inner.elements[0];
    if (ts.isSpreadElement(only) && ts.isIdentifier(unwrap(only.expression)) && unwrap(only.expression).text === "RANGES") {
      return true;
    }
  }
  return false;
}

function isMethodCheckForToolsCall(expr) {
  const inner = unwrap(expr);
  if (!inner || !ts.isBinaryExpression(inner)) return false;
  const op = inner.operatorToken.kind;
  if (op !== ts.SyntaxKind.EqualsEqualsEqualsToken && op !== ts.SyntaxKind.EqualsEqualsToken) return false;
  return literalText(inner.left) === "tools/call" || literalText(inner.right) === "tools/call";
}

function findToolsCallDispatch(sourceFile) {
  let found = null;
  eachNode(sourceFile, (node) => {
    if (found) return;
    if (ts.isIfStatement(node) && isMethodCheckForToolsCall(node.expression)) {
      found = node.thenStatement;
      return;
    }
    if (ts.isCaseClause(node) && literalText(node.expression) === "tools/call") {
      found = node;
    }
  });
  return found;
}

function collectFunctions(sourceFile) {
  const map = new Map();
  eachNode(sourceFile, (node) => {
    if (ts.isFunctionDeclaration(node) && node.name && node.body) {
      map.set(node.name.text, node.body);
    } else if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
      const init = unwrap(node.initializer);
      if (init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init))) {
        map.set(node.name.text, init.body);
      }
    } else if (ts.isMethodDeclaration(node) && node.body) {
      const name = propNameText(node.name);
      if (name) map.set(name, node.body);
    }
  });
  return map;
}

function calleeName(call) {
  const expr = unwrap(call.expression);
  if (!expr) return null;
  if (ts.isIdentifier(expr)) return expr.text;
  if (ts.isPropertyAccessExpression(expr)) return expr.name.text;
  return null;
}

function findExecutionCall(scope) {
  let first = null;
  eachNode(scope, (node) => {
    if (!ts.isCallExpression(node)) return;
    const name = calleeName(node);
    if (name !== "callTool" && name !== "runTool") return;
    if (!first || node.pos < first.pos) first = node;
  });
  return first;
}

function hasArrayIsArrayBefore(scope, limitPos) {
  let found = false;
  eachNode(scope, (node) => {
    if (found || node.pos >= limitPos || !ts.isCallExpression(node)) return;
    const expr = unwrap(node.expression);
    if (
      ts.isPropertyAccessExpression(expr) &&
      ts.isIdentifier(unwrap(expr.expression)) &&
      unwrap(expr.expression).text === "Array" &&
      expr.name.text === "isArray"
    ) {
      found = true;
    }
  });
  return found;
}

function accessesNamedProp(root, name) {
  let found = false;
  eachNode(root, (node) => {
    if (found) return;
    if (ts.isPropertyAccessExpression(node) && node.name.text === name) found = true;
    else if (ts.isElementAccessExpression(node) && literalText(node.argumentExpression) === name) found = true;
  });
  return found;
}

function hasRequiredCheck(root) {
  let found = false;
  eachNode(root, (node) => {
    if (found) return;
    if (ts.isPropertyAccessExpression(node) && node.name.text === "required") found = true;
    else if (ts.isElementAccessExpression(node) && literalText(node.argumentExpression) === "required") found = true;
    else if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.InKeyword && literalText(node.left) === "required") {
      found = true;
    }
  });
  return found;
}

function hasMembershipCall(root) {
  let found = false;
  eachNode(root, (node) => {
    if (found || !ts.isCallExpression(node)) return;
    const name = calleeName(node);
    if (name === "includes" || name === "has") found = true;
  });
  return found;
}

function isEnumMembershipCall(node) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner)) return false;
  const name = calleeName(inner);
  if (name !== "includes" && name !== "has") return false;
  const expr = unwrap(inner.expression);
  return Boolean(expr && ts.isPropertyAccessExpression(expr) && accessesNamedProp(expr.expression, "enum"));
}

function containsEnumMembershipCall(root) {
  let found = false;
  eachNode(root, (node) => {
    if (!found && isEnumMembershipCall(node)) found = true;
  });
  return found;
}

function hasDirectFailClosedExit(stmt) {
  if (!stmt) return false;
  if (ts.isThrowStatement(stmt)) return true;
  if (ts.isReturnStatement(stmt) && stmt.expression) {
    const errProp = findProperty(stmt.expression, "isError");
    return Boolean(errProp && unwrap(errProp.initializer).kind === ts.SyntaxKind.TrueKeyword);
  }
  if (ts.isBlock(stmt)) return stmt.statements.some(hasDirectFailClosedExit);
  return false;
}

function hasEarlySkip(stmt) {
  if (!stmt) return false;
  if (ts.isContinueStatement(stmt) || ts.isReturnStatement(stmt)) return true;
  if (ts.isBlock(stmt)) {
    return stmt.statements.some((inner) => ts.isContinueStatement(inner) || ts.isReturnStatement(inner));
  }
  return false;
}

function hasFollowingFailClosedExit(ifStmt) {
  const parent = ifStmt.parent;
  if (!parent || !Array.isArray(parent.statements)) return false;
  const idx = parent.statements.indexOf(ifStmt);
  if (idx < 0) return false;
  return parent.statements.slice(idx + 1).some(hasDirectFailClosedExit);
}

function isNegatedExpr(node, matcher) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isPrefixUnaryExpression(inner) && inner.operator === ts.SyntaxKind.ExclamationToken) {
    return matcher(inner.operand);
  }
  if (ts.isBinaryExpression(inner) && inner.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken) {
    if (matcher(inner.left) && unwrap(inner.right).kind === ts.SyntaxKind.FalseKeyword) return true;
    if (matcher(inner.right) && unwrap(inner.left).kind === ts.SyntaxKind.FalseKeyword) return true;
  }
  return false;
}

function isNonNullEnumMembershipCall(node) {
  const inner = unwrap(node);
  if (!isEnumMembershipCall(inner)) return false;
  const firstArg = inner.arguments?.[0] ? unwrap(inner.arguments[0]) : null;
  if (!firstArg) return false;
  if (firstArg.kind === ts.SyntaxKind.NullKeyword) return false;
  if (ts.isIdentifier(firstArg) && firstArg.text === "undefined") return false;
  return true;
}

function isRequiredMembershipCall(node, aliases) {
  const inner = unwrap(node);
  if (!inner || !ts.isCallExpression(inner)) return false;
  const name = calleeName(inner);
  if (name !== "has" && name !== "includes") return false;
  const expr = unwrap(inner.expression);
  if (!expr || !ts.isPropertyAccessExpression(expr)) return false;
  const target = unwrap(expr.expression);
  if (ts.isIdentifier(target) && aliases.has(target.text)) return true;
  return accessesNamedProp(target, "required");
}

function hasBranchWithExit(scope, matcher, invertPolarity) {
  let found = false;
  eachNode(scope, (node) => {
    if (found || !ts.isIfStatement(node)) return;
    const terms = flattenAndTerms(node.expression);
    const directMatch = invertPolarity
      ? terms.some((term) => matcher(term))
      : terms.some((term) => isNegatedExpr(term, matcher));
    if (directMatch && hasDirectFailClosedExit(node.thenStatement)) {
      found = true;
      return;
    }
    const oppositeMatch = invertPolarity
      ? terms.some((term) => isNegatedExpr(term, matcher))
      : terms.some((term) => matcher(term));
    if (oppositeMatch && (hasDirectFailClosedExit(node.elseStatement) || (hasEarlySkip(node.thenStatement) && hasFollowingFailClosedExit(node)))) {
      found = true;
    }
  });
  return found;
}

function hasEnumFailClosedBranch(scope) {
  return hasBranchWithExit(scope, isNonNullEnumMembershipCall, false);
}

function hasRequiredFailClosedBranch(scope, extraAliases = new Set()) {
  const aliases = new Set([...extraAliases, ...collectRequiredAliases(scope, Infinity)]);
  return hasBranchWithExit(scope, (term) => isRequiredMembershipCall(term, aliases), true);
}

function flattenAndTerms(node) {
  const inner = unwrap(node);
  if (!inner) return [];
  if (ts.isBinaryExpression(inner) && inner.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken) {
    return [...flattenAndTerms(inner.left), ...flattenAndTerms(inner.right)];
  }
  return [inner];
}

function isBareArgTruthiness(node) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isIdentifier(inner)) return true;
  if (ts.isElementAccessExpression(inner)) return true;
  if (ts.isPropertyAccessExpression(inner)) {
    const prop = inner.name.text;
    if (prop === "enum" || prop === "properties" || prop === "required") return false;
    return true;
  }
  return false;
}

function hasBareTruthinessGuard(root) {
  let found = false;
  eachNode(root, (node) => {
    if (found) return;
    if (ts.isIfStatement(node)) {
      const condTerms = flattenAndTerms(node.expression);
      const guardsMembership = containsEnumMembershipCall(node.thenStatement) || condTerms.some((term) => containsEnumMembershipCall(term));
      if (guardsMembership && condTerms.some(isBareArgTruthiness)) {
        found = true;
      }
    }
  });
  return found;
}

function collectRequiredAliases(scope, limitPos) {
  const aliases = new Set();
  eachNode(scope, (node) => {
    if (node.pos >= limitPos) return;
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer && hasRequiredCheck(node.initializer)) {
      aliases.add(node.name.text);
    }
  });
  return aliases;
}

function checkValidatorScope(scope, label, requiredAliases = new Set()) {
  const issues = [];
  if (!accessesNamedProp(scope, "properties")) issues.push(`${label} does not read tool.inputSchema.properties`);
  if (!accessesNamedProp(scope, "enum")) issues.push(`${label} does not read spec.enum`);
  if (!hasMembershipCall(scope) || !containsEnumMembershipCall(scope)) issues.push(`${label} does not check enum membership with includes/has`);
  if (!hasEnumFailClosedBranch(scope)) issues.push(`${label} enum-membership rejection branch does not fail closed`);
  if (!hasRequiredFailClosedBranch(scope, requiredAliases)) issues.push(`${label} missing-required rejection branch does not fail closed`);
  if (hasBareTruthinessGuard(scope)) issues.push(`${label} gates enum validation on bare truthiness, skipping empty/falsy values`);
  return issues;
}

function hasStatementBefore(scope, limitPos, predicate) {
  let found = false;
  eachNode(scope, (node) => {
    if (!found && node.pos < limitPos && predicate(node)) found = true;
  });
  return found;
}

function mcpModuleEnumChoiceViolations(entries, moduleLabel = DASHBOARD_MCP) {
  const parsed = entries.map(({ path, source }) => {
    const sourceFile = ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
    return {
      path,
      sourceFile,
      enums: collectEnumProperties(sourceFile),
      dispatch: findToolsCallDispatch(sourceFile),
      funcs: collectFunctions(sourceFile),
    };
  });
  const allEnums = parsed.flatMap((entry) => entry.enums.map((item) => ({ ...item, path: entry.path })));
  if (allEnums.length === 0) return [];
  const issues = [];
  for (const entry of allEnums) {
    if (entry.path === DASHBOARD_MCP && entry.propName === "range" && !isRangesExpression(entry.enumNode)) {
      issues.push(`${entry.toolName}.${entry.propName} must derive its enum from RANGES`);
    }
  }
  const dispatches = parsed.filter((entry) => entry.dispatch);
  if (dispatches.length === 0) {
    issues.push(`${moduleLabel} declares inputSchema enum choices without a tools/call dispatch handler`);
    return issues;
  }
  const moduleFuncs = new Map();
  for (const entry of parsed) {
    for (const [name, body] of entry.funcs) {
      if (!moduleFuncs.has(name)) moduleFuncs.set(name, body);
    }
  }
  for (const { path, dispatch, funcs } of dispatches) {
    let handlerScope = dispatch;
    let execCall = findExecutionCall(handlerScope);
    if (!execCall) {
      issues.push(`${path} tools/call dispatch does not contain a tool execution call`);
      continue;
    }
    if (calleeName(execCall) === "callTool" && funcs.has("callTool")) {
      const delegated = funcs.get("callTool");
      const nestedExec = findExecutionCall(delegated);
      if (nestedExec) {
        handlerScope = delegated;
        execCall = nestedExec;
      }
    }
    if (!hasArrayIsArrayBefore(handlerScope, execCall.pos)) {
      issues.push(`${path} tools/call must reject array arguments before tool execution`);
    }
    const calledHelpers = [];
    hasStatementBefore(handlerScope, execCall.pos, (node) => {
      if (ts.isCallExpression(node)) {
        const name = calleeName(node);
        const body = name ? (funcs.get(name) ?? moduleFuncs.get(name)) : null;
        if (name && body && name !== "callTool" && name !== "runTool") {
          calledHelpers.push({ name, body });
        }
      }
      return false;
    });
    const requiredAliases = collectRequiredAliases(handlerScope, execCall.pos);
    const helperValidator = calledHelpers.find(({ body }) => accessesNamedProp(body, "enum") && accessesNamedProp(body, "properties"));
    if (helperValidator) {
      issues.push(...checkValidatorScope(helperValidator.body, `${path} ${helperValidator.name}`, requiredAliases));
      continue;
    }
    const beforeExecNodes = [];
    eachNode(handlerScope, (node) => {
      if (node.pos < execCall.pos && (ts.isForOfStatement(node) || ts.isForStatement(node) || ts.isIfStatement(node))) {
        if (accessesNamedProp(node, "properties") && accessesNamedProp(node, "enum")) {
          beforeExecNodes.push(node);
        }
      }
    });
    if (beforeExecNodes.length > 0) {
      issues.push(...checkValidatorScope(beforeExecNodes[0], `${path} inline tools/call validator`, requiredAliases));
      continue;
    }
    issues.push(`${path} tools/call dispatches tools with enum schemas without validating choices before execution`);
  }
  return issues;
}

function mcpEnumChoiceViolations(source, filePath = DASHBOARD_MCP) {
  return mcpModuleEnumChoiceViolations([{ path: filePath, source }], filePath);
}

function repoMcpFiles(dir) {
  return files(dir, (path) => path.endsWith(".ts") && !path.endsWith(".test.ts"));
}

test("dashboard and CLI MCP servers validate every declared enum choice before tool execution (#20809)", () => {
  const dashboardSource = read(DASHBOARD_MCP);
  const parsed = ts.createSourceFile(DASHBOARD_MCP, dashboardSource, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  assert.deepEqual(
    collectEnumProperties(parsed).map((item) => `${item.toolName}.${item.propName}`),
    EXPECTED_DASHBOARD_ENUMS,
  );
  assert.deepEqual(mcpEnumChoiceViolations(dashboardSource, DASHBOARD_MCP), []);

  for (const dir of ["apps/dashboard/src/server", "plugins/cli/ts/src/mcp"]) {
    const entries = repoMcpFiles(dir).map((path) => ({ path, source: read(path) }));
    assert.deepEqual(mcpModuleEnumChoiceViolations(entries, dir), [], dir);
  }
});

test("the MCP enum choice guard accepts valid inline/helper validators and rejects unguarded mutations", () => {
  const current = read(DASHBOARD_MCP);
  assert.deepEqual(mcpEnumChoiceViolations(current, DASHBOARD_MCP), []);

  const inlineValid = `const MCP_TOOLS = [{ name: "t", inputSchema: { type: "object", properties: { mode: { type: "string", enum: ["a", "b"] } }, required: ["mode"] } }];
async function callTool(_n: string, _a: Record<string, unknown>) { return {}; }
async function dispatch(method: string, params: Record<string, unknown>) {
  if (method === "tools/call") {
    const tool = MCP_TOOLS[0]!;
    const raw = params.arguments ?? {};
    if (typeof raw !== "object" || Array.isArray(raw)) throw new Error("arguments must be an object");
    const args = raw as Record<string, unknown>;
    const required = new Set<string>(tool.inputSchema.required);
    for (const [key, spec] of Object.entries<{ enum?: readonly unknown[] }>(tool.inputSchema.properties)) {
      if (!spec.enum) continue;
      const value = Object.hasOwn(args, key) ? args[key] : undefined;
      if (value === undefined || value === null) {
        if (required.has(key)) throw new Error("missing");
        continue;
      }
      if (!spec.enum.includes(value)) throw new Error("bad");
    }
    return callTool("t", args);
  }
}`;
  assert.deepEqual(mcpEnumChoiceViolations(inlineValid, "fixture.ts"), []);

  const noEnums = `const MCP_TOOLS = [{ name: "t", inputSchema: { type: "object", properties: { sql: { type: "string" } } } }];
async function dispatch(method: string) { if (method === "tools/call") return callTool("t", {}); }`;
  assert.deepEqual(mcpEnumChoiceViolations(noEnums, "no-enum.ts"), []);

  const droppedValidator = current.replace("validateToolArguments(tool, toolArgs);", "");
  assert.notEqual(droppedValidator, current);
  assert.ok(mcpEnumChoiceViolations(droppedValidator, DASHBOARD_MCP).some((msg) => msg.includes("without validating")));

  const afterCall = current
    .replace("validateToolArguments(tool, toolArgs);\n        const payload = await callTool(toolName, toolArgs, signal);", "const payload = await callTool(toolName, toolArgs, signal);\n        validateToolArguments(tool, toolArgs);");
  assert.notEqual(afterCall, current);
  assert.ok(mcpEnumChoiceViolations(afterCall, DASHBOARD_MCP).some((msg) => msg.includes("without validating")));

  const droppedInvalidChoiceThrow = current.replace(
    'if (!spec.enum.includes(value)) {\n      throw new Error(`${key} must be one of: ${spec.enum.join(", ")}`);\n    }',
    "if (!spec.enum.includes(value)) {\n      void key;\n    }",
  );
  assert.notEqual(droppedInvalidChoiceThrow, current);
  assert.ok(mcpEnumChoiceViolations(droppedInvalidChoiceThrow, DASHBOARD_MCP).some((msg) => msg.includes("enum-membership rejection branch")));

  const droppedRequiredBranch = current.replace(
    '      if (required.has(key)) throw new Error(`${key} must be one of: ${spec.enum.join(", ")}`);\n',
    "",
  );
  assert.notEqual(droppedRequiredBranch, current);
  assert.ok(mcpEnumChoiceViolations(droppedRequiredBranch, DASHBOARD_MCP).some((msg) => msg.includes("missing-required rejection branch")));

  const nonThrowingRequiredBranch = current.replace(
    'if (required.has(key)) throw new Error(`${key} must be one of: ${spec.enum.join(", ")}`);',
    "if (required.has(key)) continue;",
  );
  assert.notEqual(nonThrowingRequiredBranch, current);
  assert.ok(mcpEnumChoiceViolations(nonThrowingRequiredBranch, DASHBOARD_MCP).some((msg) => msg.includes("missing-required rejection branch")));

  const truthyGuard = current.replace(
    "if (!spec.enum.includes(value)) {",
    "if (value && !spec.enum.includes(value)) {",
  );
  assert.notEqual(truthyGuard, current);
  assert.ok(mcpEnumChoiceViolations(truthyGuard, DASHBOARD_MCP).some((msg) => msg.includes("bare truthiness")));

  const truthyElementGuard = inlineValid.replace(
    "if (!spec.enum.includes(value)) throw new Error(\"bad\");",
    "if (spec.enum && args[key] && !spec.enum.includes(args[key])) throw new Error(\"bad\");",
  );
  assert.notEqual(truthyElementGuard, inlineValid);
  assert.ok(mcpEnumChoiceViolations(truthyElementGuard, "fixture.ts").some((msg) => msg.includes("bare truthiness")));

  const droppedArrayCheck = current.replace(
    "if (typeof rawArgs !== \"object\" || Array.isArray(rawArgs)) {",
    "if (typeof rawArgs !== \"object\") {",
  );
  assert.notEqual(droppedArrayCheck, current);
  assert.ok(mcpEnumChoiceViolations(droppedArrayCheck, DASHBOARD_MCP).some((msg) => msg.includes("array arguments")));

  const hardcodedRange = current.replace(
    'range: { type: "string", enum: [...RANGES], description: "Time window (default: 7d)." }',
    'range: { type: "string", enum: ["24h", "7d", "30d", "90d"], description: "Time window (default: 7d)." }',
  );
  assert.notEqual(hardcodedRange, current);
  assert.ok(mcpEnumChoiceViolations(hardcodedRange, DASHBOARD_MCP).some((msg) => msg.includes("RANGES")));

  const splitTools = `export const TOOLS = [{ name: "t", inputSchema: { type: "object", properties: { mode: { type: "string", enum: ["a", "b"] } }, required: ["mode"] } }];
export function validateEnumArgs(tool: { inputSchema: { properties: Record<string, { enum?: readonly unknown[] }>; required?: readonly string[] } }, args: Record<string, unknown>) {
  const required = new Set<string>(tool.inputSchema.required ?? []);
  for (const [key, spec] of Object.entries(tool.inputSchema.properties)) {
    if (!spec.enum) continue;
    const value = Object.hasOwn(args, key) ? args[key] : undefined;
    if (value === undefined || value === null) {
      if (required.has(key)) throw new Error("missing");
      continue;
    }
    if (!spec.enum.includes(value)) throw new Error("bad");
  }
}`;
  const splitServerHelper = `import { TOOLS, validateEnumArgs } from "./tools.ts";
class Server {
  dispatch(method: string, params: Record<string, unknown>) {
    switch (method) {
      case "tools/call":
        return this.callTool(params);
    }
  }
  callTool(params: Record<string, unknown>) {
    const raw = params.arguments ?? {};
    if (typeof raw !== "object" || Array.isArray(raw)) throw new Error("arguments must be an object");
    const args = raw as Record<string, unknown>;
    validateEnumArgs(TOOLS[0]!, args);
    return this.runTool("t", args);
  }
  runTool(_name: string, _args: Record<string, unknown>) { return {}; }
}`;
  assert.deepEqual(
    mcpModuleEnumChoiceViolations([
      { path: "mcp/tools.ts", source: splitTools },
      { path: "mcp/server.ts", source: splitServerHelper },
    ], "mcp"),
    [],
  );

  const splitServerInline = `import { TOOLS } from "./tools.ts";
class Server {
  dispatch(method: string, params: Record<string, unknown>) {
    switch (method) {
      case "tools/call":
        return this.callTool(params);
    }
  }
  callTool(params: Record<string, unknown>) {
    const tool = TOOLS[0]!;
    const raw = params.arguments ?? {};
    if (typeof raw !== "object" || Array.isArray(raw)) throw new Error("arguments must be an object");
    const args = raw as Record<string, unknown>;
    const required = new Set<string>(tool.inputSchema.required ?? []);
    for (const [key, spec] of Object.entries<{ enum?: readonly unknown[] }>(tool.inputSchema.properties)) {
      if (!spec.enum) continue;
      const value = Object.hasOwn(args, key) ? args[key] : undefined;
      if (value === undefined || value === null) {
        if (required.has(key)) throw new Error("missing");
        continue;
      }
      if (!spec.enum.includes(value)) throw new Error("bad");
    }
    return this.runTool("t", args);
  }
  runTool(_name: string, _args: Record<string, unknown>) { return {}; }
}`;
  assert.deepEqual(
    mcpModuleEnumChoiceViolations([
      { path: "mcp/tools.ts", source: splitTools },
      { path: "mcp/server.ts", source: splitServerInline },
    ], "mcp"),
    [],
  );

  const splitServerMissing = `class Server {
  dispatch(method: string, params: Record<string, unknown>) {
    switch (method) {
      case "tools/call":
        return this.callTool(params);
    }
  }
  callTool(params: Record<string, unknown>) {
    const raw = params.arguments ?? {};
    if (typeof raw !== "object" || Array.isArray(raw)) throw new Error("arguments must be an object");
    return this.runTool("t", raw as Record<string, unknown>);
  }
  runTool(_name: string, _args: Record<string, unknown>) { return {}; }
}`;
  assert.ok(
    mcpModuleEnumChoiceViolations([
      { path: "mcp/tools.ts", source: splitTools },
      { path: "mcp/server.ts", source: splitServerMissing },
    ], "mcp").some((msg) => msg.includes("without validating")),
  );

  const cliToolsPath = "plugins/cli/ts/src/mcp/tools.ts";
  const cliServerPath = "plugins/cli/ts/src/mcp/server.ts";
  const cliToolsSource = read(cliToolsPath);
  const mutatedCliTools = cliToolsSource.replace(
    'reset: { type: "boolean", description: "Fresh state" },',
    'reset: { type: "boolean", description: "Fresh state" },\n        mode: { type: "string", enum: ["fast", "full"] },',
  );
  assert.notEqual(mutatedCliTools, cliToolsSource);
  assert.ok(
    mcpModuleEnumChoiceViolations([
      { path: cliToolsPath, source: mutatedCliTools },
      { path: cliServerPath, source: read(cliServerPath) },
    ], "plugins/cli/ts/src/mcp").some((msg) => msg.includes("without validating")),
  );
});
