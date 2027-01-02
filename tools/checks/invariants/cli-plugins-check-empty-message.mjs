import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const PLUGINS_CLI = "plugins/cli/ts/src/plugins-cli.ts";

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

function isPropertyAccess(node, objectName, propName) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isPropertyAccessExpression(inner)) {
    return isIdent(inner.expression, objectName) && inner.name.text === propName;
  }
  if (ts.isElementAccessExpression(inner)) {
    return isIdent(inner.expression, objectName) && stringText(inner.argumentExpression) === propName;
  }
  return false;
}

function isArgsJson(node) {
  return isPropertyAccess(node, "args", "json");
}

function isPluginsFolderCall(node) {
  const call = unwrap(node);
  return Boolean(
    call &&
      ts.isCallExpression(call) &&
      isIdent(call.expression, "pluginsFolder") &&
      call.arguments.length === 1 &&
      isIdent(call.arguments[0], "args"),
  );
}

function isNoPluginsMessage(node) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isTemplateExpression(expr)) {
    return (
      expr.head.text === "No plugins in " &&
      expr.templateSpans.length === 1 &&
      isPluginsFolderCall(expr.templateSpans[0].expression) &&
      expr.templateSpans[0].literal.text === ""
    );
  }
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    return stringText(expr.left) === "No plugins in " && isPluginsFolderCall(expr.right);
  }
  return false;
}

function singleStatement(node) {
  if (!node) return null;
  if (ts.isBlock(node)) return node.statements.length === 1 ? node.statements[0] : null;
  return node;
}

function statementsOf(node) {
  if (!node) return [];
  return ts.isBlock(node) ? [...node.statements] : [node];
}

function isSanitizedNoPluginsSay(stmt) {
  const single = singleStatement(stmt);
  if (!single || !ts.isExpressionStatement(single)) return false;
  const sayCall = unwrap(single.expression);
  if (
    !sayCall ||
    !ts.isCallExpression(sayCall) ||
    !isPropertyAccess(sayCall.expression, "io", "say") ||
    sayCall.arguments.length !== 1
  ) {
    return false;
  }
  const shownCall = unwrap(sayCall.arguments[0]);
  if (
    !shownCall ||
    !ts.isCallExpression(shownCall) ||
    !isIdent(shownCall.expression, "shown") ||
    shownCall.arguments.length !== 1
  ) {
    return false;
  }
  return isNoPluginsMessage(shownCall.arguments[0]);
}

function isEmptyReportCheck(node) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    return isPropertyAccess(expr.operand, "report", "length");
  }
  if (
    ts.isBinaryExpression(expr) &&
    (expr.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken ||
      expr.operatorToken.kind === ts.SyntaxKind.EqualsEqualsToken)
  ) {
    return (
      (isPropertyAccess(expr.left, "report", "length") && numberValue(expr.right) === 0) ||
      (numberValue(expr.left) === 0 && isPropertyAccess(expr.right, "report", "length"))
    );
  }
  return false;
}

function isNotTruthyPlugins(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isPrefixUnaryExpression(expr) || expr.operator !== ts.SyntaxKind.ExclamationToken) {
    return false;
  }
  const call = unwrap(expr.operand);
  return Boolean(
    call &&
      ts.isCallExpression(call) &&
      isIdent(call.expression, "truthy") &&
      call.arguments.length === 1 &&
      isIdent(call.arguments[0], "plugins"),
  );
}

function findFunction(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) {
      return stmt;
    }
  }
  return null;
}

function containsReturn(node) {
  let found = false;
  const visit = (current) => {
    if (found) return;
    if (ts.isReturnStatement(current)) {
      found = true;
      return;
    }
    if (ts.isFunctionLike(current)) return;
    ts.forEachChild(current, visit);
  };
  visit(node);
  return found;
}

function checkPluginsEmptyState(source) {
  const sf = ts.createSourceFile(`/${PLUGINS_CLI}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];

  const cmdCheck = findFunction(sf, "cmdCheck");
  if (!cmdCheck || !cmdCheck.body) {
    problems.push("missing cmdCheck function body");
  } else {
    const jsonIf = cmdCheck.body.statements.find(
      (stmt) => ts.isIfStatement(stmt) && isArgsJson(stmt.expression) && stmt.elseStatement,
    );
    if (!jsonIf || !jsonIf.elseStatement) {
      problems.push('cmdCheck: missing if (args["json"]) { ... } else { ... } branch');
    } else {
      const elseStmts = statementsOf(jsonIf.elseStatement);
      const hasEmptyMsg = elseStmts.some(
        (stmt) =>
          ts.isIfStatement(stmt) &&
          !stmt.elseStatement &&
          isEmptyReportCheck(stmt.expression) &&
          isSanitizedNoPluginsSay(stmt.thenStatement),
      );
      const hasReportLoop = elseStmts.some(
        (stmt) => ts.isForOfStatement(stmt) && isIdent(stmt.expression, "report"),
      );
      if (!hasEmptyMsg) {
        problems.push(
          "cmdCheck: non-JSON branch must print io.say(shown(`No plugins in ${pluginsFolder(args)}`)) when report.length === 0",
        );
      }
      if (!hasReportLoop) {
        problems.push("cmdCheck: non-JSON branch missing top-level for (const entry of report) loop");
      }
    }
  }

  const cmdList = findFunction(sf, "cmdList");
  if (!cmdList || !cmdList.body) {
    problems.push("missing cmdList function body");
  } else {
    const jsonIdx = cmdList.body.statements.findIndex(
      (stmt) => ts.isIfStatement(stmt) && isArgsJson(stmt.expression) && containsReturn(stmt.thenStatement),
    );
    if (jsonIdx < 0) {
      problems.push('cmdList: missing early-returning if (args["json"]) branch');
    } else {
      const hasEmptyMsg = cmdList.body.statements
        .slice(jsonIdx + 1)
        .some(
          (stmt) =>
            ts.isIfStatement(stmt) &&
            !stmt.elseStatement &&
            isNotTruthyPlugins(stmt.expression) &&
            isSanitizedNoPluginsSay(stmt.thenStatement),
        );
      if (!hasEmptyMsg) {
        problems.push(
          "cmdList: non-JSON branch must print io.say(shown(`No plugins in ${pluginsFolder(args)}`)) when !truthy(plugins)",
        );
      }
    }
  }

  return problems;
}

test("plugins check and list emit a sanitized empty-state message in non-JSON mode (#20669)", () => {
  assert.deepEqual(checkPluginsEmptyState(read(PLUGINS_CLI)), []);
});

test("plugins empty-state invariant rejects missing, misplaced, weakened, or unsanitized empty-state lines", () => {
  const source = read(PLUGINS_CLI);
  const checkLine = "    if (report.length === 0) io.say(shown(`No plugins in ${pluginsFolder(args)}`));";
  const checkLoop = "    for (const entry of report) {";
  const listLine = "  if (!truthy(plugins)) io.say(shown(`No plugins in ${pluginsFolder(args)}`));";

  const mutations = [
    [`${checkLine}\n`, ""],
    [checkLine, "    if (report.length === 0) io.say(`No plugins in ${pluginsFolder(args)}`);"],
    [checkLine, "    if (report.length > 0) io.say(shown(`No plugins in ${pluginsFolder(args)}`));"],
    [checkLine, "    if (report.length === 1) io.say(shown(`No plugins in ${pluginsFolder(args)}`));"],
    [`${checkLine}\n${checkLoop}`, `${checkLoop}\n  ${checkLine}`],
    [listLine, "  if (!truthy(plugins)) io.say(`No plugins in ${pluginsFolder(args)}`);"],
    [`${listLine}\n`, ""],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(source.includes(target), `expected target in ${PLUGINS_CLI}: ${target}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source);
    assert.ok(
      checkPluginsEmptyState(mutated).length > 0,
      `expected invariant failure for mutation: ${replacement || "<removed>"}`,
    );
  }
});
