import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const APPTABS = "plugins/cli/ts/src/browse/state/apptabs.ts";
const TABS = "plugins/cli/ts/src/browse/commands/tabs.ts";

const parse = (src, name) => ts.createSourceFile(name, src, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
const unwrap = (node) => {
  while (node && (ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isNonNullExpression(node))) node = node.expression;
  return node;
};
const str = (node) => {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
};
const hasIdent = (node, name) => {
  let found = false;
  const walk = (n) => {
    if (!found && n && ts.isIdentifier(n) && n.text === name) found = true;
    else if (!found && n) ts.forEachChild(n, walk);
  };
  walk(node);
  return found;
};
const collect = (node, pred, out = []) => {
  if (!node) return out;
  if (pred(node)) out.push(node);
  ts.forEachChild(node, (child) => {
    collect(child, pred, out);
  });
  return out;
};
const findFn = (sf, name) => sf.statements.find((s) => ts.isFunctionDeclaration(s) && s.name?.text === name);
const isEq = (node, check) =>
  ts.isBinaryExpression(node) &&
  (node.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken || node.operatorToken.kind === ts.SyntaxKind.EqualsEqualsToken) &&
  (check(node.left, node.right) || check(node.right, node.left));
const isCodeProp = (node, errName) => {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isPropertyAccessExpression(inner)) return ts.isIdentifier(unwrap(inner.expression)) && unwrap(inner.expression).text === errName && inner.name.text === "code";
  return ts.isElementAccessExpression(inner) && ts.isIdentifier(unwrap(inner.expression)) && unwrap(inner.expression).text === errName && str(inner.argumentExpression) === "code";
};
const isTimeoutCheck = (expr, errName) => Boolean(expr && isEq(unwrap(expr), (a, b) => isCodeProp(a, errName) && str(b) === "timeout"));
const isCallTo = (node, name) => ts.isCallExpression(node) && ts.isIdentifier(unwrap(node.expression)) && unwrap(node.expression).text === name;
const hasProp = (node, name) =>
  collect(node, (n) => (ts.isPropertyAssignment(n) || ts.isShorthandPropertyAssignment(n)) && ts.isIdentifier(n.name) && n.name.text === name).length > 0;
const isAssignTo = (node, lhsPred, rhsPred) =>
  ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && lhsPred(unwrap(node.left)) && rhsPred(unwrap(node.right));

function checkTabListTimeoutWarning(appTabsSrc, tabsSrc) {
  const problems = [];
  const appSf = parse(appTabsSrc, APPTABS);
  const tabsSf = parse(tabsSrc, TABS);
  const appWindows = findFn(appSf, "appWindows");
  const onTimeoutParam = appWindows?.parameters.some((p) => ts.isIdentifier(p.name) && p.name.text === "onTimeout");
  if (!onTimeoutParam) problems.push("appWindows must accept an onTimeout parameter");
  const catchClause = appWindows ? collect(appWindows.body, ts.isCatchClause).find((c) => {
    const err = c.variableDeclaration?.name;
    return err && ts.isIdentifier(err) && collect(c.block, (n) => ts.isBinaryExpression(n) && n.operatorToken.kind === ts.SyntaxKind.InstanceOfKeyword && hasIdent(n.right, "ControlRefused")).length > 0;
  }) : null;
  if (!catchClause) problems.push("appWindows must catch ControlRefused");
  else {
    const errName = catchClause.variableDeclaration.name.text;
    const timeoutIfs = collect(catchClause.block, (n) => ts.isIfStatement(n) && isTimeoutCheck(n.expression, errName));
    const guardedCalls = new Set(timeoutIfs.flatMap((n) => collect(n.thenStatement, (c) => isCallTo(c, "onTimeout"))));
    const allCalls = collect(catchClause.block, (c) => isCallTo(c, "onTimeout"));
    if (allCalls.length === 0) problems.push("appWindows must invoke onTimeout on timeout");
    else if (allCalls.some((c) => !guardedCalls.has(c))) problems.push("appWindows must only invoke onTimeout when error.code === 'timeout'");
  }
  const appTabMap = findFn(appSf, "appTabMap");
  const forwarded = appTabMap ? collect(appTabMap.body, (n) => isCallTo(n, "appWindows") && n.arguments.length >= 3 && hasIdent(n.arguments[2], "onTimeout")).length > 0 : false;
  if (!forwarded) problems.push("appTabMap must forward onTimeout to appWindows");
  const cmdTab = findFn(tabsSf, "cmdTab");
  const listIf = cmdTab ? collect(cmdTab.body, (n) => ts.isIfStatement(n) && isEq(unwrap(n.expression), (a, b) => hasIdent(a, "action") && str(b) === "list"))[0] : null;
  if (!listIf) {
    problems.push("cmdTab must handle action === 'list'");
    return problems;
  }
  const listBody = listIf.thenStatement;
  const setsWarning = collect(listBody, (n) => isCallTo(n, "appTabMap") && n.arguments.some((arg) =>
    ts.isObjectLiteralExpression(unwrap(arg)) && unwrap(arg).properties.some((p) => {
      if (!p.name || !ts.isIdentifier(p.name) || p.name.text !== "onTimeout") return false;
      const fnBody = ts.isMethodDeclaration(p) ? p.body : ts.isPropertyAssignment(p) ? p.initializer : null;
      return fnBody && collect(fnBody, (x) => isAssignTo(x, (l) => ts.isIdentifier(l) && l.text === "warning", (r) => Boolean(str(r)))).length > 0;
    }))).length > 0;
  if (!setsWarning) problems.push("cmdTab list must pass onTimeout to appTabMap and set warning");
  const newResult = collect(listBody, (n) => ts.isNewExpression(n) && ts.isIdentifier(n.expression) && n.expression.text === "Result")[0];
  if (!newResult || !hasProp(newResult.arguments?.[0], "warning")) problems.push("cmdTab list must include warning in Result data");
  const textFallback = newResult?.arguments?.[1] ? unwrap(newResult.arguments[1]) : null;
  if (!textFallback || (ts.isBinaryExpression(textFallback) && textFallback.operatorToken.kind === ts.SyntaxKind.BarBarToken && str(textFallback.right) === "No tabs")) {
    problems.push("cmdTab list must not fall back unconditionally to 'No tabs'");
  }
  const branchesOnWarning =
    collect(listBody, (n) => ts.isConditionalExpression(n) && hasIdent(n.condition, "warning") && Boolean(str(n.whenTrue)) && str(n.whenTrue) !== "No tabs" && str(n.whenFalse) === "No tabs").length > 0 ||
    collect(listBody, (n) => ts.isIfStatement(n) && hasIdent(n.expression, "warning") && collect(n.thenStatement, (x) => Boolean(str(x)) && str(x) !== "No tabs").length > 0 && collect(n.elseStatement, (x) => str(x) === "No tabs").length > 0).length > 0;
  if (!branchesOnWarning) problems.push("cmdTab list must pick a partial-results message when warning is set");
  const setsNotice = collect(listBody, (n) => isAssignTo(n, (l) => ts.isPropertyAccessExpression(l) && l.name.text === "notice", (r) => ts.isIdentifier(r) && r.text === "warning")).length > 0;
  if (!setsNotice) problems.push("cmdTab list must assign result.notice = warning");
  return problems;
}

const APP_FIXTURE = `export async function appWindows(state: AppTabState, timeout = 6, onTimeout?: () => void): Promise<unknown[] | null> {
  try {
    return await appCall(state, "windows", null, timeout);
  } catch (error) {
    if (!(error instanceof ControlRefused)) throw error;
    if (error.code === "timeout") onTimeout?.();
    return null;
  }
}
export async function appTabMap(state: AppTabState, timeout = 6, options?: { onTimeout?: () => void }): Promise<Map<string, string>> {
  const windows = await appWindows(state, timeout, options?.onTimeout);
  return windows === null ? new Map() : new Map();
}`;
const TABS_FIXTURE = `export async function cmdTab(ctx: Ctx, argv: string[]): Promise<Result> {
  if (action === "list") {
    let warning: string | null = null;
    const apps = await appTabMap(state, undefined, {
      onTimeout() {
        warning = "Ardia's window list timed out. Tab details may be incomplete.";
      },
    });
    const tabs = state.describeTabs(apps);
    const empty = warning ? "No matching tabs in the partial results" : "No tabs";
    const result = new Result(warning ? { tabs, warning } : { tabs }, tabs.map(tabLine).join("\\n") || empty);
    result.notice = warning;
    return result;
  }
}`;

test("browse tab list warns on window lookup timeout (#20245)", () => {
  assert.deepEqual(checkTabListTimeoutWarning(read(APPTABS), read(TABS)), []);
});

test("tab list timeout warning invariant accepts equivalent form and rejects mutations", () => {
  assert.deepEqual(checkTabListTimeoutWarning(APP_FIXTURE, TABS_FIXTURE), []);
  const altApp = APP_FIXTURE.replace('if (error.code === "timeout") onTimeout?.();', 'if ("timeout" === error["code"]) onTimeout();').replace("options?.onTimeout", "options.onTimeout");
  const altTabs = TABS_FIXTURE.replace('onTimeout() {', 'onTimeout: () => {').replace(
    'const empty = warning ? "No matching tabs in the partial results" : "No tabs";',
    'let empty = "No tabs"; if (warning) { empty = "No matching tabs in the partial results"; } else { empty = "No tabs"; }',
  );
  assert.deepEqual(checkTabListTimeoutWarning(altApp, altTabs), []);
  const mutations = [
    [APP_FIXTURE.replace("if (error.code === \"timeout\") onTimeout?.();", ""), TABS_FIXTURE],
    [APP_FIXTURE.replace("if (error.code === \"timeout\") onTimeout?.();", "onTimeout?.();"), TABS_FIXTURE],
    [APP_FIXTURE.replace("appWindows(state, timeout, options?.onTimeout)", "appWindows(state, timeout)"), TABS_FIXTURE],
    [APP_FIXTURE, TABS_FIXTURE.replace(/onTimeout\(\) \{[^}]*\}/, "")],
    [APP_FIXTURE, TABS_FIXTURE.replace("result.notice = warning;", "")],
    [APP_FIXTURE, TABS_FIXTURE.replace("warning ? { tabs, warning } : { tabs }", "{ tabs }")],
    [APP_FIXTURE, TABS_FIXTURE.replace("|| empty", '|| "No tabs"')],
  ];
  for (const [appSrc, tabsSrc] of mutations) assert.ok(checkTabListTimeoutWarning(appSrc, tabsSrc).length > 0);
});
