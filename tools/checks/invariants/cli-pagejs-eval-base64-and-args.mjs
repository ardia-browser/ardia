import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const PAGEJS_FILE = "plugins/cli/ts/src/browse/commands/pagejs.ts";
const EXPECTED_HANDLERS = ["cmdAddInitScript", "cmdClipboard", "cmdEval", "cmdRemoveInitScript"];
const WORK_CALLS = new Set(["addInitScript", "allow", "evaluateIsolated", "evaluateMain", "page", "raceDialog", "refuseIfDialog", "refuseOnBorrowed", "send"]);
const REQUIRED_EVAL_FLAGS = ["--base64", "--isolated", "--main-world", "--stdin", "--timeout"];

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

function strVal(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function numVal(node) {
  const inner = unwrap(node);
  return inner && ts.isNumericLiteral(inner) ? Number(inner.text) : null;
}

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && inner.text === name);
}

function isProp(node, objName, propName) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (ts.isPropertyAccessExpression(inner)) return isIdent(inner.expression, objName) && inner.name.text === propName;
  if (ts.isElementAccessExpression(inner)) return isIdent(inner.expression, objName) && strVal(inner.argumentExpression) === propName;
  return false;
}

function isOptionsKey(node, key) {
  return isProp(node, "options", key);
}

function isArgsLength(node) {
  return isProp(node, "args", "length");
}

function isBinary(node, kind, lhsPred, rhsPred) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr) || expr.operatorToken.kind !== kind) return false;
  return (lhsPred(expr.left) && rhsPred(expr.right)) || (lhsPred(expr.right) && rhsPred(expr.left));
}

function isOrderedBinary(node, kind, lhsPred, rhsPred) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr) || expr.operatorToken.kind !== kind) return false;
  return lhsPred(expr.left) && rhsPred(expr.right);
}

function isArgsCmp(node, kind, value) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  if (expr.operatorToken.kind === kind && isArgsLength(expr.left) && numVal(expr.right) === value) return true;
  const reverse = {
    [ts.SyntaxKind.GreaterThanToken]: ts.SyntaxKind.LessThanToken,
    [ts.SyntaxKind.LessThanToken]: ts.SyntaxKind.GreaterThanToken,
    [ts.SyntaxKind.ExclamationEqualsEqualsToken]: ts.SyntaxKind.ExclamationEqualsEqualsToken,
    [ts.SyntaxKind.EqualsEqualsEqualsToken]: ts.SyntaxKind.EqualsEqualsEqualsToken,
  }[kind];
  return Boolean(reverse && expr.operatorToken.kind === reverse && numVal(expr.left) === value && isArgsLength(expr.right));
}

function isCall(node, name) {
  const expr = unwrap(node);
  return Boolean(expr && ts.isCallExpression(expr) && isIdent(expr.expression, name));
}

function singleStmt(node) {
  if (!node) return null;
  if (ts.isBlock(node)) return node.statements.length === 1 ? node.statements[0] : null;
  return node;
}

function throwsUsage(node) {
  const stmt = singleStmt(node);
  if (!stmt || !ts.isThrowStatement(stmt)) return false;
  const expr = unwrap(stmt.expression);
  return Boolean(expr && ts.isNewExpression(expr) && isIdent(expr.expression, "Usage"));
}

function throwsTypedError(node, typeName) {
  let found = false;
  const visit = (cur) => {
    if (found) return;
    if (ts.isThrowStatement(cur)) {
      const expr = unwrap(cur.expression);
      if (expr && ts.isNewExpression(expr) && isIdent(expr.expression, "TypedError") && strVal(expr.arguments?.[0]) === typeName) {
        found = true;
        return;
      }
    }
    ts.forEachChild(cur, visit);
  };
  visit(node);
  return found;
}

function isNeedCall(node, count) {
  const stmt = singleStmt(node);
  if (!stmt || !ts.isExpressionStatement(stmt)) return false;
  const call = unwrap(stmt.expression);
  return Boolean(
    isCall(call, "need") &&
      call.arguments.length >= 2 &&
      isIdent(call.arguments[0], "args") &&
      numVal(call.arguments[1]) === count,
  );
}

function findFn(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name) return stmt;
  }
  return null;
}

function findRegistered(sf) {
  const registered = [];
  for (const stmt of sf.statements) {
    if (!ts.isExpressionStatement(stmt)) continue;
    const call = unwrap(stmt.expression);
    if (!isCall(call, "register") || call.arguments.length !== 2) continue;
    const handler = unwrap(call.arguments[1]);
    if (handler && ts.isIdentifier(handler)) registered.push(handler.text);
  }
  return registered.sort();
}

function firstWorkPos(sf, body) {
  let first = Number.POSITIVE_INFINITY;
  const note = (node) => {
    const start = node.getStart(sf);
    if (start < first) first = start;
  };
  const visit = (node) => {
    if (ts.isAwaitExpression(node)) note(node);
    if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      if (callee && ts.isIdentifier(callee) && WORK_CALLS.has(callee.text)) note(node);
      if (callee && ts.isPropertyAccessExpression(callee) && WORK_CALLS.has(callee.name.text)) note(node);
    }
    ts.forEachChild(node, visit);
  };
  visit(body);
  return first;
}

function hasGuardBefore(sf, body, workAt, pred) {
  let ok = false;
  const visit = (node) => {
    if (ok || node.getStart(sf) >= workAt) return;
    if (ts.isIfStatement(node) && !node.elseStatement && node.getEnd() <= workAt && throwsUsage(node.thenStatement) && pred(node.expression)) {
      ok = true;
      return;
    }
    ts.forEachChild(node, visit);
  };
  visit(body);
  return ok;
}

function isDecodeBase64Assign(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr) || expr.operatorToken.kind !== ts.SyntaxKind.EqualsToken) return false;
  if (!isIdent(expr.left, "script")) return false;
  const rhs = unwrap(expr.right);
  return Boolean(isCall(rhs, "decodeBase64") && rhs.arguments.length === 1 && isIdent(rhs.arguments[0], "script"));
}

function isGatedBase64Decode(stmt) {
  if (!stmt) return false;
  if (ts.isIfStatement(stmt) && !stmt.elseStatement && isOptionsKey(stmt.expression, "base64")) {
    const inner = singleStmt(stmt.thenStatement);
    return Boolean(inner && ts.isExpressionStatement(inner) && isDecodeBase64Assign(inner.expression));
  }
  if (ts.isExpressionStatement(stmt)) {
    const expr = unwrap(stmt.expression);
    if (!expr || !ts.isBinaryExpression(expr) || expr.operatorToken.kind !== ts.SyntaxKind.EqualsToken || !isIdent(expr.left, "script")) return false;
    const rhs = unwrap(expr.right);
    return Boolean(
      rhs &&
        ts.isConditionalExpression(rhs) &&
        isOptionsKey(rhs.condition, "base64") &&
        isCall(rhs.whenTrue, "decodeBase64") &&
        rhs.whenTrue.arguments.length === 1 &&
        isIdent(rhs.whenTrue.arguments[0], "script") &&
        isIdent(rhs.whenFalse, "script"),
    );
  }
  return false;
}

function countDecodeCalls(node) {
  let count = 0;
  const visit = (cur) => {
    if (isCall(cur, "decodeBase64")) count += 1;
    ts.forEachChild(cur, visit);
  };
  visit(node);
  return count;
}

function reassignsScript(node) {
  let found = false;
  const visit = (cur) => {
    if (found) return;
    if (ts.isBinaryExpression(cur) && cur.operatorToken.kind === ts.SyntaxKind.EqualsToken && isIdent(cur.left, "script")) {
      found = true;
      return;
    }
    ts.forEachChild(cur, visit);
  };
  visit(node);
  return found;
}

function blockContainsGatedDecodeLast(node) {
  const stmts = ts.isBlock(node) ? node.statements : [node];
  const at = stmts.findIndex((stmt) => isGatedBase64Decode(stmt));
  if (at < 0) return false;
  return !stmts.slice(at + 1).some((stmt) => reassignsScript(stmt));
}

function isStdinSourceIf(stmt) {
  if (!ts.isIfStatement(stmt) || !stmt.elseStatement) return false;
  const cond = unwrap(stmt.expression);
  let hasStdin = false;
  let readsCtxStdin = false;
  let readsArgsJoin = false;
  const scanCond = (node) => {
    if (isOptionsKey(node, "stdin")) hasStdin = true;
    ts.forEachChild(node, scanCond);
  };
  const scanThen = (node) => {
    if (isProp(node, "ctx", "stdin")) readsCtxStdin = true;
    ts.forEachChild(node, scanThen);
  };
  const scanElse = (node) => {
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(unwrap(node.expression))) {
      const callee = unwrap(node.expression);
      if (isIdent(callee.expression, "args") && callee.name.text === "join") readsArgsJoin = true;
    }
    ts.forEachChild(node, scanElse);
  };
  scanCond(cond);
  scanThen(stmt.thenStatement);
  scanElse(stmt.elseStatement);
  return hasStdin && readsCtxStdin && readsArgsJoin;
}

function hasObjectKeys(node, expected) {
  const obj = unwrap(node);
  if (!obj || !ts.isObjectLiteralExpression(obj)) return false;
  const keys = new Set();
  for (const prop of obj.properties) {
    if (!ts.isPropertyAssignment(prop)) continue;
    const key = ts.isIdentifier(prop.name) ? prop.name.text : strVal(prop.name);
    if (key !== null) keys.add(key);
  }
  return expected.every((name) => keys.has(name));
}

function checkCmdEval(sf, fn, found) {
  const body = fn.body;
  const workAt = firstWorkPos(sf, body);
  if (!Number.isFinite(workAt)) {
    found.push("cmdEval must call ctx.state.page() after validation");
    return;
  }
  let parseOk = false;
  let timeoutStrict = false;
  let unconditionalDecode = false;
  const visit = (node) => {
    if (node.getStart(sf) >= workAt) return;
    if (isCall(node, "parse") && node.arguments.length >= 3 && isIdent(node.arguments[0], "argv")) {
      const aliases = unwrap(node.arguments[2]);
      let bAlias = false;
      if (aliases && ts.isObjectLiteralExpression(aliases)) {
        for (const prop of aliases.properties) {
          if (!ts.isPropertyAssignment(prop)) continue;
          const key = ts.isIdentifier(prop.name) ? prop.name.text : strVal(prop.name);
          if (key === "-b" && strVal(prop.initializer) === "--base64") bAlias = true;
        }
      }
      if (hasObjectKeys(node.arguments[1], REQUIRED_EVAL_FLAGS) && bAlias) parseOk = true;
    }
    if (ts.isConditionalExpression(node) && isCall(node.whenTrue, "parseTimeout")) {
      if (isBinary(node.condition, ts.SyntaxKind.ExclamationEqualsEqualsToken, (n) => isOptionsKey(n, "timeout"), (n) => isIdent(n, "undefined"))) {
        timeoutStrict = true;
      }
    }
    if (isCall(node, "decodeBase64")) {
      const parentStmt = (() => {
        let cur = node.parent;
        while (cur && !ts.isStatement(cur)) cur = cur.parent;
        return cur;
      })();
      if (parentStmt && !isGatedBase64Decode(parentStmt)) {
        const outer = parentStmt.parent && ts.isBlock(parentStmt.parent) ? parentStmt.parent.parent : parentStmt.parent;
        if (!(outer && ts.isIfStatement(outer) && !outer.elseStatement && isOptionsKey(outer.expression, "base64"))) {
          unconditionalDecode = true;
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(body);

  if (!parseOk) found.push("cmdEval parse() must declare --base64 (-b), --stdin, --timeout, --main-world, and --isolated");
  if (!hasGuardBefore(sf, body, workAt, (expr) => isBinary(expr, ts.SyntaxKind.AmpersandAmpersandToken, (n) => isOptionsKey(n, "isolated"), (n) => isOptionsKey(n, "main_world")))) {
    found.push("cmdEval must reject --isolated with --main-world before page access");
  }
  if (!hasGuardBefore(sf, body, workAt, (expr) => isBinary(expr, ts.SyntaxKind.AmpersandAmpersandToken, (n) => isOptionsKey(n, "stdin"), (n) => isArgsCmp(n, ts.SyntaxKind.GreaterThanToken, 0)))) {
    found.push("cmdEval must reject --stdin with positional args before page access");
  }
  if (!timeoutStrict) found.push('cmdEval must check options["timeout"] !== undefined before parseTimeout()');
  if (unconditionalDecode) found.push('cmdEval must gate decodeBase64() on options["base64"]');

  const topStmts = body.statements.filter((stmt) => stmt.getEnd() <= workAt);
  const srcIndex = topStmts.findIndex((stmt) => isStdinSourceIf(stmt));
  if (srcIndex < 0) {
    found.push("cmdEval must select script from stdin or positional args before page access");
    return;
  }
  const srcIf = topStmts[srcIndex];
  const beforeDecodes = topStmts.slice(0, srcIndex).reduce((sum, stmt) => sum + countDecodeCalls(stmt), 0);
  const thenDecodes = countDecodeCalls(srcIf.thenStatement);
  const elseDecodes = countDecodeCalls(srcIf.elseStatement);
  const afterStmts = topStmts.slice(srcIndex + 1);
  const afterDecodes = afterStmts.reduce((sum, stmt) => sum + countDecodeCalls(stmt), 0);
  const postAt = afterStmts.findIndex((stmt) => isGatedBase64Decode(stmt));
  const postOk =
    beforeDecodes === 0 &&
    thenDecodes === 0 &&
    elseDecodes === 0 &&
    afterDecodes === 1 &&
    postAt >= 0 &&
    !afterStmts.slice(postAt + 1).some((stmt) => reassignsScript(stmt));
  const bothBranchesOk =
    beforeDecodes === 0 &&
    thenDecodes === 1 &&
    elseDecodes === 1 &&
    afterDecodes === 0 &&
    blockContainsGatedDecodeLast(srcIf.thenStatement) &&
    blockContainsGatedDecodeLast(srcIf.elseStatement) &&
    !afterStmts.some((stmt) => reassignsScript(stmt));
  if (beforeDecodes > 0 || ((thenDecodes > 0 || elseDecodes > 0) && afterDecodes > 0) || thenDecodes > 1 || elseDecodes > 1 || afterDecodes > 1) {
    found.push("cmdEval must not decode base64 more than once on any path");
  }
  if (!postOk && !bothBranchesOk) {
    found.push("cmdEval must decode base64 for both stdin and positional scripts before page access");
  }
}

function checkDecodeBase64(fn, found) {
  const body = fn.body;
  let stripsWhitespace = false;
  let stripsNonBase64 = false;
  let checksBadChars = false;
  let checksAfterPadding = false;
  let checksModOne = false;
  let checksExactPadding = false;
  let checksUtf8 = false;
  const visit = (node) => {
    if (ts.isCallExpression(node) && ts.isPropertyAccessExpression(unwrap(node.expression))) {
      const callee = unwrap(node.expression);
      const arg0 = unwrap(node.arguments[0]);
      if (callee.name.text === "replace" && arg0 && ts.isRegularExpressionLiteral(arg0)) {
        if (arg0.text === "/\\s+/gu" || arg0.text === "/\\s+/g") stripsWhitespace = true;
        if (arg0.text.includes("[^A-Za-z0-9+/]")) stripsNonBase64 = true;
      }
      if (callee.name.text === "test" && ts.isRegularExpressionLiteral(callee.expression)) {
        const parentIf = (() => {
          let cur = node.parent;
          while (cur && !ts.isIfStatement(cur)) cur = cur.parent;
          return cur;
        })();
        if (callee.expression.text === "/[^A-Za-z0-9+/=]/u" && parentIf && throwsTypedError(parentIf.thenStatement, "Error")) {
          checksBadChars = true;
        }
        if (callee.expression.text === "/^=+$/u" && parentIf && throwsTypedError(parentIf.thenStatement, "Error")) {
          checksAfterPadding = true;
        }
      }
    }
    if (ts.isIfStatement(node) && throwsTypedError(node.thenStatement, "Error")) {
      const cond = unwrap(node.expression);
      if (
        isOrderedBinary(
          cond,
          ts.SyntaxKind.EqualsEqualsEqualsToken,
          (n) => isOrderedBinary(n, ts.SyntaxKind.PercentToken, (m) => isProp(m, "data", "length"), (m) => numVal(m) === 4),
          (n) => numVal(n) === 1,
        )
      ) {
        checksModOne = true;
      }
      if (isBinary(cond, ts.SyntaxKind.ExclamationEqualsEqualsToken, (n) => isIdent(n, "padding"), (n) => isIdent(n, "needed"))) {
        checksExactPadding = true;
      }
    }
    if (ts.isTryStatement(node) && node.catchClause && throwsTypedError(node.catchClause.block, "UnicodeDecodeError")) {
      let hasFatalUtf8 = false;
      const scanTry = (cur) => {
        if (ts.isNewExpression(cur) && isIdent(cur.expression, "TextDecoder") && strVal(cur.arguments?.[0]) === "utf-8") {
          const opts = unwrap(cur.arguments?.[1]);
          if (opts && ts.isObjectLiteralExpression(opts)) {
            for (const prop of opts.properties) {
              if (ts.isPropertyAssignment(prop)) {
                const key = ts.isIdentifier(prop.name) ? prop.name.text : strVal(prop.name);
                if (key === "fatal" && unwrap(prop.initializer)?.kind === ts.SyntaxKind.TrueKeyword) hasFatalUtf8 = true;
              }
            }
          }
        }
        ts.forEachChild(cur, scanTry);
      };
      scanTry(node.tryBlock);
      if (hasFatalUtf8) checksUtf8 = true;
    }
    ts.forEachChild(node, visit);
  };
  visit(body);

  if (!stripsWhitespace || stripsNonBase64) found.push("decodeBase64 must strip only whitespace, not arbitrary non-base64 characters");
  if (!checksBadChars) found.push("decodeBase64 must reject non-base64 characters with TypedError");
  if (!checksAfterPadding) found.push("decodeBase64 must reject data after padding with TypedError");
  if (!checksModOne) found.push("decodeBase64 must reject data.length % 4 === 1 with TypedError");
  if (!checksExactPadding) found.push("decodeBase64 must enforce padding !== needed");
  if (!checksUtf8) found.push("decodeBase64 must decode UTF-8 fatally and throw UnicodeDecodeError");
}

function checkCmdAddInitScript(sf, fn, found) {
  const workAt = firstWorkPos(sf, fn.body);
  if (!hasGuardBefore(sf, fn.body, workAt, (expr) => isBinary(expr, ts.SyntaxKind.AmpersandAmpersandToken, (n) => isOptionsKey(n, "stdin"), (n) => isArgsCmp(n, ts.SyntaxKind.GreaterThanToken, 0)))) {
    found.push("cmdAddInitScript must reject --stdin with positional args before page access");
  }
  if (!hasGuardBefore(sf, fn.body, workAt, (expr) => {
    const inner = unwrap(expr);
    return Boolean(inner && ts.isPrefixUnaryExpression(inner) && inner.operator === ts.SyntaxKind.ExclamationToken && isIdent(inner.operand, "source"));
  })) {
    found.push("cmdAddInitScript must reject empty source before page access");
  }
}

function checkCmdRemoveInitScript(sf, fn, found) {
  const workAt = firstWorkPos(sf, fn.body);
  const exact = hasGuardBefore(sf, fn.body, workAt, (expr) => isArgsCmp(expr, ts.SyntaxKind.ExclamationEqualsEqualsToken, 1));
  let hasNeedOne = false;
  const visit = (node) => {
    if (node.getStart(sf) >= workAt) return;
    if (isNeedCall(node, 1)) hasNeedOne = true;
    ts.forEachChild(node, visit);
  };
  visit(fn.body);
  const split = hasNeedOne && hasGuardBefore(sf, fn.body, workAt, (expr) => isArgsCmp(expr, ts.SyntaxKind.GreaterThanToken, 1));
  if (!exact && !split) found.push("cmdRemoveInitScript must enforce exactly 1 arg before page access");
}

function checkActionOr(node, names) {
  const seen = new Set();
  const collect = (cur) => {
    const expr = unwrap(cur);
    if (!expr) return false;
    if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
      return collect(expr.left) && collect(expr.right);
    }
    if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken) {
      const value = isIdent(expr.left, "action") ? strVal(expr.right) : isIdent(expr.right, "action") ? strVal(expr.left) : null;
      if (value !== null) {
        seen.add(value);
        return true;
      }
    }
    return false;
  };
  return collect(node) && names.every((name) => seen.has(name));
}

function checkCmdClipboard(sf, fn, found) {
  const workAt = firstWorkPos(sf, fn.body);
  let hasNeedOne = false;
  let hasWriteNeedTwo = false;
  const visit = (node) => {
    if (node.getStart(sf) >= workAt) return;
    if (isNeedCall(node, 1)) hasNeedOne = true;
    if (
      ts.isIfStatement(node) &&
      !node.elseStatement &&
      node.getEnd() <= workAt &&
      isBinary(node.expression, ts.SyntaxKind.EqualsEqualsEqualsToken, (n) => isIdent(n, "action"), (n) => strVal(n) === "write") &&
      isNeedCall(node.thenStatement, 2)
    ) {
      hasWriteNeedTwo = true;
    }
    ts.forEachChild(node, visit);
  };
  visit(fn.body);
  if (!hasNeedOne) found.push("cmdClipboard must require at least 1 arg before page access");
  if (!hasGuardBefore(sf, fn.body, workAt, (expr) => isBinary(expr, ts.SyntaxKind.AmpersandAmpersandToken, (n) => checkActionOr(n, ["read", "copy", "paste"]), (n) => isArgsCmp(n, ts.SyntaxKind.GreaterThanToken, 1)))) {
    found.push("cmdClipboard must reject extra args for read, copy, and paste before page access");
  }
  if (!hasWriteNeedTwo) found.push("cmdClipboard must require write text before page access");
}

function checkPageJs(source) {
  const sf = ts.createSourceFile("pagejs.ts", source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const found = [];
  const registered = findRegistered(sf);
  if (registered.length !== EXPECTED_HANDLERS.length || registered.some((name, idx) => name !== EXPECTED_HANDLERS[idx])) {
    found.push(`unexpected registered handlers: ${registered.join(", ")}`);
  }
  const cmdEval = findFn(sf, "cmdEval");
  const decodeBase64 = findFn(sf, "decodeBase64");
  const cmdAddInitScript = findFn(sf, "cmdAddInitScript");
  const cmdRemoveInitScript = findFn(sf, "cmdRemoveInitScript");
  const cmdClipboard = findFn(sf, "cmdClipboard");
  if (!cmdEval) found.push("missing cmdEval");
  else checkCmdEval(sf, cmdEval, found);
  if (!decodeBase64) found.push("missing decodeBase64");
  else checkDecodeBase64(decodeBase64, found);
  if (!cmdAddInitScript) found.push("missing cmdAddInitScript");
  else checkCmdAddInitScript(sf, cmdAddInitScript, found);
  if (!cmdRemoveInitScript) found.push("missing cmdRemoveInitScript");
  else checkCmdRemoveInitScript(sf, cmdRemoveInitScript, found);
  if (!cmdClipboard) found.push("missing cmdClipboard");
  else checkCmdClipboard(sf, cmdClipboard, found);
  return found;
}

const FIXTURE = `
export async function cmdEval(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--base64": "bool", "--stdin": "bool", "--timeout": "value", "--main-world": "bool", "--isolated": "bool" }, { "-b": "--base64" });
  if (options["isolated"] && options["main_world"]) throw new Usage("give --isolated or --main-world, not both");
  if (options["stdin"] && args.length > 0) throw new Usage("give eval code as an argument or with --stdin, not both");
  const limit = options["timeout"] !== undefined ? parseTimeout(options["timeout"] as string) : EVAL_TIMEOUT;
  let script: string;
  if (options["stdin"] || (args.length === 0 && ctx.stdin)) script = ctx.stdin || "";
  else {
    need(args, 1, "eval <js>");
    script = args.join(" ");
  }
  if (options["base64"]) script = decodeBase64(script);
  const page = await ctx.state.page();
  return new Result({ origin: originOf(page), result: limit }, script, true);
}

function decodeBase64(text: string): string {
  const clean = text.replace(/\\s+/gu, "");
  if (/[^A-Za-z0-9+/=]/u.test(clean)) throw new TypedError("Error", "Non-base64 digit found");
  const padAt = clean.indexOf("=");
  if (padAt >= 0 && !/^=+$/u.test(clean.slice(padAt))) throw new TypedError("Error", "Excess data after padding");
  const data = padAt < 0 ? clean : clean.slice(0, padAt);
  const padding = padAt < 0 ? 0 : clean.length - padAt;
  if (data.length % 4 === 1) throw new TypedError("Error", "Invalid base64-encoded string");
  const needed = (4 - (data.length % 4)) % 4;
  if (padding !== needed) throw new TypedError("Error", "Incorrect padding");
  const bytes = Buffer.from(data, "base64");
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    throw new TypedError("UnicodeDecodeError", "invalid UTF-8");
  }
}

export async function cmdAddInitScript(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, { "--stdin": "bool" });
  if (options["stdin"] && args.length > 0) throw new Usage("not both");
  const source = options["stdin"] ? ctx.stdin : args.join(" ");
  if (!source) throw new Usage("usage");
  const page = await ctx.state.page();
  return new Result({ identifier: "1" }, String(page));
}

export async function cmdRemoveInitScript(ctx: Ctx, argv: string[]): Promise<Result> {
  const [, args] = parse(argv);
  if (args.length !== 1) throw new Usage("usage");
  const page = await ctx.state.page();
  return new Result({ removed: args[0] }, String(page));
}

export async function cmdClipboard(ctx: Ctx, argv: string[]): Promise<Result> {
  const [, args] = parse(argv);
  need(args, 1, "clipboard");
  const action = args[0] as string;
  if ((action === "read" || action === "copy" || action === "paste") && args.length > 1) throw new Usage("usage");
  if (action === "write") need(args, 2, "clipboard write");
  const page = await ctx.state.page();
  return new Result({ action }, String(page));
}

register("eval", cmdEval);
register("addinitscript", cmdAddInitScript);
register("removeinitscript", cmdRemoveInitScript);
register("clipboard", cmdClipboard);
`;

test("pagejs decodes base64 for stdin and positional eval and validates args before page access", () => {
  assert.deepEqual(checkPageJs(read(PAGEJS_FILE)), []);
});

test("the pagejs AST invariant accepts the fixture and equivalent valid forms", () => {
  assert.deepEqual(checkPageJs(FIXTURE), []);
  assert.deepEqual(
    checkPageJs(FIXTURE.replace('if (options["base64"]) script = decodeBase64(script);', 'script = options["base64"] ? decodeBase64(script) : script;')),
    [],
  );
  const splitFixture = FIXTURE
    .replace('  if (options["base64"]) script = decodeBase64(script);\n', "")
    .replace('script = ctx.stdin || "";', '{ script = ctx.stdin || ""; if (options["base64"]) script = decodeBase64(script); }')
    .replace('script = args.join(" ");', 'script = args.join(" ");\n    if (options["base64"]) script = decodeBase64(script);');
  assert.deepEqual(checkPageJs(splitFixture), []);
  assert.deepEqual(
    checkPageJs(FIXTURE.replace('if (args.length !== 1) throw new Usage("usage");', 'need(args, 1, "usage");\n  if (args.length > 1) throw new Usage("usage");')),
    [],
  );
});

test("the pagejs AST invariant rejects regressions across eval, base64 decoding, and sibling commands", () => {
  const mutations = [
    [
      "decodeBase64 only in else branch",
      '  else {\n    need(args, 1, "eval <js>");\n    script = args.join(" ");\n  }\n  if (options["base64"]) script = decodeBase64(script);',
      '  else {\n    need(args, 1, "eval <js>");\n    script = args.join(" ");\n    if (options["base64"]) script = decodeBase64(script);\n  }',
    ],
    [
      "decodeBase64 only in then branch",
      '  if (options["stdin"] || (args.length === 0 && ctx.stdin)) script = ctx.stdin || "";\n  else {\n    need(args, 1, "eval <js>");\n    script = args.join(" ");\n  }\n  if (options["base64"]) script = decodeBase64(script);',
      '  if (options["stdin"] || (args.length === 0 && ctx.stdin)) { script = ctx.stdin || ""; if (options["base64"]) script = decodeBase64(script); }\n  else {\n    need(args, 1, "eval <js>");\n    script = args.join(" ");\n  }',
    ],
    ["decodeBase64 removed", '  if (options["base64"]) script = decodeBase64(script);\n', ""],
    [
      "decodeBase64 after page()",
      '  if (options["base64"]) script = decodeBase64(script);\n  const page = await ctx.state.page();',
      '  const page = await ctx.state.page();\n  if (options["base64"]) script = decodeBase64(script);',
    ],
    [
      "decodeBase64 unconditional",
      'if (options["base64"]) script = decodeBase64(script);',
      "script = decodeBase64(script);",
    ],
    [
      "decodeBase64 dead false gate",
      'if (options["base64"]) script = decodeBase64(script);',
      'if (false && options["base64"]) script = decodeBase64(script);',
    ],
    [
      "double-decode stdin (then branch plus shared decode)",
      '  if (options["stdin"] || (args.length === 0 && ctx.stdin)) script = ctx.stdin || "";',
      '  if (options["stdin"] || (args.length === 0 && ctx.stdin)) { script = ctx.stdin || ""; if (options["base64"]) script = decodeBase64(script); }',
    ],
    [
      "double-decode positional (else branch plus shared decode)",
      '    script = args.join(" ");',
      '    script = args.join(" ");\n    if (options["base64"]) script = decodeBase64(script);',
    ],
    [
      "double-decode shared twice",
      '  if (options["base64"]) script = decodeBase64(script);',
      '  if (options["base64"]) script = decodeBase64(script);\n  if (options["base64"]) script = decodeBase64(script);',
    ],
    [
      "cmdEval missing stdin/positional conflict guard",
      '  if (options["stdin"] && args.length > 0) throw new Usage("give eval code as an argument or with --stdin, not both");\n',
      "",
    ],
    [
      "cmdEval missing isolated/main-world conflict guard",
      '  if (options["isolated"] && options["main_world"]) throw new Usage("give --isolated or --main-world, not both");\n',
      "",
    ],
    [
      "cmdEval bare truthiness on timeout",
      'options["timeout"] !== undefined ? parseTimeout(options["timeout"] as string) : EVAL_TIMEOUT',
      'options["timeout"] ? parseTimeout(options["timeout"] as string) : EVAL_TIMEOUT',
    ],
    [
      "decodeBase64 strips arbitrary non-base64 chars",
      'const clean = text.replace(/\\s+/gu, "");',
      'const clean = text.replace(/[^A-Za-z0-9+/]/gu, "");',
    ],
    [
      "decodeBase64 missing excess-padding check",
      'if (padding !== needed) throw new TypedError("Error", "Incorrect padding");',
      'if (needed > 0 && padding < needed) throw new TypedError("Error", "Incorrect padding");',
    ],
    [
      "decodeBase64 missing data-after-padding check",
      '  if (padAt >= 0 && !/^=+$/u.test(clean.slice(padAt))) throw new TypedError("Error", "Excess data after padding");\n',
      "",
    ],
    [
      "cmdAddInitScript missing stdin/positional conflict guard",
      '  if (options["stdin"] && args.length > 0) throw new Usage("not both");\n',
      "",
    ],
    [
      "cmdRemoveInitScript need(args, 1) only",
      'if (args.length !== 1) throw new Usage("usage");',
      'need(args, 1, "usage");',
    ],
    [
      "cmdRemoveInitScript guard after page()",
      '  if (args.length !== 1) throw new Usage("usage");\n  const page = await ctx.state.page();',
      '  const page = await ctx.state.page();\n  if (args.length !== 1) throw new Usage("usage");',
    ],
    [
      "cmdClipboard write need(args, 2) after page()",
      '  if (action === "write") need(args, 2, "clipboard write");\n  const page = await ctx.state.page();',
      '  const page = await ctx.state.page();\n  if (action === "write") need(args, 2, "clipboard write");',
    ],
    [
      "cmdClipboard missing extra-arg guard",
      '  if ((action === "read" || action === "copy" || action === "paste") && args.length > 1) throw new Usage("usage");\n',
      "",
    ],
    [
      "extra registered command",
      'register("clipboard", cmdClipboard);',
      'register("clipboard", cmdClipboard);\nregister("addscript", cmdAddScript);',
    ],
  ];
  for (const [label, target, replacement] of mutations) {
    assert.ok(FIXTURE.includes(target), `missing target for ${label}`);
    const mutated = FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, FIXTURE, label);
    assert.ok(checkPageJs(mutated).length > 0, `expected failure for ${label}`);
  }
});
