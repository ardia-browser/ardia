import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const PATHS_FILE = "plugins/cli/ts/src/browse/media/paths.ts";
const FLAG_KEY = "screenshot_dir";
const ENV_KEY = "AGENT_BROWSER_SCREENSHOT_DIR";
const INVERTED_MSG = "defaultPath checks AGENT_BROWSER_SCREENSHOT_DIR before screenshot_dir";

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

function stringText(node, constStrings) {
  const inner = unwrap(node);
  if (!inner) return null;
  if (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) return inner.text;
  if (ts.isIdentifier(inner) && constStrings.has(inner.text)) return constStrings.get(inner.text);
  return null;
}

function propAccess(node, constStrings) {
  const inner = unwrap(node);
  if (!inner) return null;
  if (ts.isPropertyAccessExpression(inner)) {
    return { object: unwrap(inner.expression), key: inner.name.text };
  }
  if (ts.isElementAccessExpression(inner)) {
    const key = stringText(inner.argumentExpression, constStrings);
    if (key === null) return null;
    return { object: unwrap(inner.expression), key };
  }
  return null;
}

function isFunctionNode(node) {
  return (
    ts.isFunctionDeclaration(node) ||
    ts.isFunctionExpression(node) ||
    ts.isArrowFunction(node) ||
    ts.isMethodDeclaration(node)
  );
}

function walkNoNestedFn(node, visit) {
  if (!node) return;
  visit(node);
  if (isFunctionNode(node)) return;
  ts.forEachChild(node, (child) => walkNoNestedFn(child, visit));
}

function walkBodyNoNestedFn(body, visit) {
  if (!body) return;
  ts.forEachChild(body, (child) => walkNoNestedFn(child, visit));
}

function isFallbackOp(kind) {
  return kind === ts.SyntaxKind.BarBarToken || kind === ts.SyntaxKind.QuestionQuestionToken;
}

function isEmptyCheckTarget(node) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (inner.kind === ts.SyntaxKind.NullKeyword) return true;
  if (ts.isIdentifier(inner) && inner.text === "undefined") return true;
  return ts.isStringLiteral(inner) && inner.text === "";
}

function parseCondition(node) {
  let negated = false;
  let current = unwrap(node);
  while (current && ts.isPrefixUnaryExpression(current) && current.operator === ts.SyntaxKind.ExclamationToken) {
    negated = !negated;
    current = unwrap(current.operand);
  }
  if (current && ts.isBinaryExpression(current)) {
    const op = current.operatorToken.kind;
    const isEq = op === ts.SyntaxKind.EqualsEqualsToken || op === ts.SyntaxKind.EqualsEqualsEqualsToken;
    const isNeq = op === ts.SyntaxKind.ExclamationEqualsToken || op === ts.SyntaxKind.ExclamationEqualsEqualsToken;
    if (isEq || isNeq) {
      if (isEmptyCheckTarget(current.right)) {
        return { negated: isEq ? !negated : negated, tested: unwrap(current.left) };
      }
      if (isEmptyCheckTarget(current.left)) {
        return { negated: isEq ? !negated : negated, tested: unwrap(current.right) };
      }
    }
  }
  return { negated, tested: current };
}

function flattenFallbackChain(node, visited) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr) || !isFallbackOp(expr.operatorToken.kind)) {
    return [expr];
  }
  visited.add(expr);
  return [...flattenFallbackChain(expr.left, visited), ...flattenFallbackChain(expr.right, visited)];
}

function findDefaultPath(sf) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === "defaultPath") return stmt;
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (!ts.isIdentifier(decl.name) || decl.name.text !== "defaultPath" || !decl.initializer) continue;
        const init = unwrap(decl.initializer);
        if (init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init))) return init;
      }
    }
  }
  return null;
}

function bindingKeyName(element) {
  const prop = element.propertyName ?? element.name;
  if (ts.isIdentifier(prop) || ts.isStringLiteral(prop)) return prop.text;
  return null;
}

export function precedenceProblems(source) {
  const sf = ts.createSourceFile(PATHS_FILE, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const constStrings = new Map();
  for (const stmt of sf.statements) {
    if (!ts.isVariableStatement(stmt) || (stmt.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (init && (ts.isStringLiteral(init) || ts.isNoSubstitutionTemplateLiteral(init))) {
        constStrings.set(decl.name.text, init.text);
      }
    }
  }

  const fn = findDefaultPath(sf);
  if (!fn || !fn.body) return ["defaultPath function missing"];

  const param = fn.parameters[0];
  if (!param) return ["defaultPath missing ctx parameter"];

  let ctxName = null;
  const optionsAliases = new Set();
  const envAliases = new Set();
  const flagVars = new Set();
  const envVars = new Set();
  let hasFlagRead = false;
  let hasEnvRead = false;

  const seedFromBinding = (pattern, sourceKind) => {
    for (const el of pattern.elements) {
      if (!ts.isBindingElement(el)) continue;
      const key = bindingKeyName(el);
      if (sourceKind === "ctx") {
        if (key === "options" && ts.isIdentifier(el.name)) optionsAliases.add(el.name.text);
        else if (key === "env" && ts.isIdentifier(el.name)) envAliases.add(el.name.text);
        else if (key === "options" && ts.isObjectBindingPattern(el.name)) seedFromBinding(el.name, "options");
        else if (key === "env" && ts.isObjectBindingPattern(el.name)) seedFromBinding(el.name, "env");
      } else if (sourceKind === "options" && key === FLAG_KEY) {
        hasFlagRead = true;
        if (ts.isIdentifier(el.name)) flagVars.add(el.name.text);
      } else if (sourceKind === "env" && key === ENV_KEY) {
        hasEnvRead = true;
        if (ts.isIdentifier(el.name)) envVars.add(el.name.text);
      }
    }
  };

  if (ts.isIdentifier(param.name)) {
    ctxName = param.name.text;
  } else if (ts.isObjectBindingPattern(param.name)) {
    seedFromBinding(param.name, "ctx");
  } else {
    return ["defaultPath missing ctx parameter"];
  }

  const isCtxObj = (node) => {
    const inner = unwrap(node);
    return Boolean(ctxName && inner && ts.isIdentifier(inner) && inner.text === ctxName);
  };

  const isOptionsObj = (node) => {
    const inner = unwrap(node);
    if (!inner) return false;
    if (ts.isIdentifier(inner) && optionsAliases.has(inner.text)) return true;
    const access = propAccess(inner, constStrings);
    return Boolean(access && isCtxObj(access.object) && access.key === "options");
  };

  const isEnvObj = (node) => {
    const inner = unwrap(node);
    if (!inner) return false;
    if (ts.isIdentifier(inner) && envAliases.has(inner.text)) return true;
    const access = propAccess(inner, constStrings);
    return Boolean(access && isCtxObj(access.object) && access.key === "env");
  };

  const directSourceKind = (node) => {
    const access = propAccess(node, constStrings);
    if (!access) return null;
    if (isOptionsObj(access.object) && access.key === FLAG_KEY) return "flag";
    if (isEnvObj(access.object) && access.key === ENV_KEY) return "env";
    return null;
  };

  const kindsIn = (node) => {
    const kinds = new Set();
    walkNoNestedFn(node, (cur) => {
      const direct = directSourceKind(cur);
      if (direct === "flag") {
        hasFlagRead = true;
        kinds.add("flag");
      } else if (direct === "env") {
        hasEnvRead = true;
        kinds.add("env");
      } else if (ts.isIdentifier(cur)) {
        if (flagVars.has(cur.text)) kinds.add("flag");
        if (envVars.has(cur.text)) kinds.add("env");
      }
    });
    return kinds;
  };

  walkBodyNoNestedFn(fn.body, (node) => {
    if (!ts.isVariableDeclarationList(node) || (node.flags & ts.NodeFlags.Const) === 0) return;
    for (const decl of node.declarations) {
      if (!decl.initializer) continue;
      const init = unwrap(decl.initializer);
      if (ts.isIdentifier(decl.name)) {
        if (isOptionsObj(init)) optionsAliases.add(decl.name.text);
        else if (isEnvObj(init)) envAliases.add(decl.name.text);
        else {
          const kinds = kindsIn(init);
          if (kinds.size === 1) {
            if (kinds.has("flag")) flagVars.add(decl.name.text);
            else envVars.add(decl.name.text);
          }
        }
      } else if (ts.isObjectBindingPattern(decl.name)) {
        if (isCtxObj(init)) seedFromBinding(decl.name, "ctx");
        else if (isOptionsObj(init)) seedFromBinding(decl.name, "options");
        else if (isEnvObj(init)) seedFromBinding(decl.name, "env");
      }
    }
  });

  walkBodyNoNestedFn(fn.body, (node) => {
    const direct = directSourceKind(node);
    if (direct === "flag") hasFlagRead = true;
    else if (direct === "env") hasEnvRead = true;
  });

  const problems = [];
  if (!hasFlagRead) problems.push(`defaultPath missing ${FLAG_KEY} read`);
  if (!hasEnvRead) problems.push(`defaultPath missing ${ENV_KEY} read`);
  if (problems.length > 0) return problems;

  let validFlagBeforeEnv = 0;
  const visitedFallbacks = new Set();

  walkBodyNoNestedFn(fn.body, (node) => {
    if (ts.isBinaryExpression(node) && isFallbackOp(node.operatorToken.kind) && !visitedFallbacks.has(node)) {
      const operands = flattenFallbackChain(node, visitedFallbacks);
      let firstFlag = -1;
      let firstEnv = -1;
      operands.forEach((op, index) => {
        const kinds = kindsIn(op);
        if (kinds.size !== 1) return;
        if (kinds.has("flag") && firstFlag < 0) firstFlag = index;
        if (kinds.has("env") && firstEnv < 0) firstEnv = index;
      });
      if (firstFlag >= 0 && firstEnv >= 0) {
        if (firstFlag < firstEnv) validFlagBeforeEnv += 1;
        else problems.push(INVERTED_MSG);
      }
    } else if (ts.isConditionalExpression(node)) {
      const condKinds = kindsIn(node.condition);
      const trueKinds = kindsIn(node.whenTrue);
      const falseKinds = kindsIn(node.whenFalse);
      const all = new Set([...condKinds, ...trueKinds, ...falseKinds]);
      if (all.has("flag") && all.has("env")) {
        const { negated } = parseCondition(node.condition);
        if (condKinds.has("env") && !condKinds.has("flag")) {
          problems.push(`${INVERTED_MSG} in ternary`);
        } else if (condKinds.has("flag") && !condKinds.has("env")) {
          const valid = negated
            ? falseKinds.has("flag") && trueKinds.has("env") && !falseKinds.has("env")
            : trueKinds.has("flag") && falseKinds.has("env") && !trueKinds.has("env");
          if (valid) validFlagBeforeEnv += 1;
          else problems.push(`${INVERTED_MSG} in ternary`);
        }
      }
    }
  });

  const assignedKinds = (stmt, targetName) => {
    const found = new Set();
    walkNoNestedFn(stmt, (cur) => {
      if (!ts.isBinaryExpression(cur) || cur.operatorToken.kind !== ts.SyntaxKind.EqualsToken) return;
      const target = unwrap(cur.left);
      if (ts.isIdentifier(target) && target.text === targetName) {
        for (const kind of kindsIn(cur.right)) found.add(kind);
      }
    });
    return found;
  };

  const handledElseIfs = new Set();

  const walkStmt = (stmt, letKinds) => {
    if (!stmt || isFunctionNode(stmt)) return;
    if (ts.isBlock(stmt)) {
      const local = new Map(letKinds);
      for (const inner of stmt.statements) walkStmt(inner, local);
      return;
    }
    if (ts.isVariableStatement(stmt) && (stmt.declarationList.flags & ts.NodeFlags.Const) === 0) {
      for (const decl of stmt.declarationList.declarations) {
        if (!ts.isIdentifier(decl.name) || !decl.initializer) continue;
        const kinds = kindsIn(decl.initializer);
        if (kinds.size === 1) letKinds.set(decl.name.text, kinds.has("flag") ? "flag" : "env");
        else letKinds.delete(decl.name.text);
      }
      return;
    }
    if (ts.isIfStatement(stmt)) {
      const { negated, tested } = parseCondition(stmt.expression);
      const condKinds = kindsIn(tested);
      const letName = tested && ts.isIdentifier(tested) && letKinds.has(tested.text) ? tested.text : null;
      const letInitKind = letName ? letKinds.get(letName) : null;
      const elseKinds = stmt.elseStatement ? kindsIn(stmt.elseStatement) : new Set();

      if (negated && letName) {
        const assigned = assignedKinds(stmt.thenStatement, letName);
        if (letInitKind === "flag" && assigned.has("env") && !assigned.has("flag")) {
          validFlagBeforeEnv += 1;
        } else if (letInitKind === "env" && assigned.has("flag")) {
          problems.push(INVERTED_MSG);
        }
      } else if (!negated && condKinds.has("env") && !condKinds.has("flag") && !handledElseIfs.has(stmt)) {
        problems.push(INVERTED_MSG);
      } else if (!negated && condKinds.has("flag") && !condKinds.has("env")) {
        if (stmt.elseStatement && elseKinds.has("env") && !elseKinds.has("flag")) {
          validFlagBeforeEnv += 1;
          if (ts.isIfStatement(stmt.elseStatement)) handledElseIfs.add(stmt.elseStatement);
        } else if (!stmt.elseStatement) {
          for (const [name, kind] of letKinds) {
            if (kind === "env" && assignedKinds(stmt.thenStatement, name).has("flag")) {
              validFlagBeforeEnv += 1;
            }
          }
        }
      }

      walkStmt(stmt.thenStatement, new Map(letKinds));
      if (stmt.elseStatement) walkStmt(stmt.elseStatement, new Map(letKinds));
    }
  };

  if (ts.isBlock(fn.body)) walkStmt(fn.body, new Map());

  if (problems.length === 0 && validFlagBeforeEnv === 0) {
    problems.push(`defaultPath must explicitly prefer ctx.options["${FLAG_KEY}"] over ctx.env["${ENV_KEY}"]`);
  }
  return problems;
}

test("defaultPath checks --screenshot-dir before AGENT_BROWSER_SCREENSHOT_DIR (#20673)", () => {
  assert.deepEqual(precedenceProblems(read(PATHS_FILE)), []);
});

test("the screenshot_dir precedence invariant rejects inverted or missing checks and accepts valid flag-first forms (#20673)", () => {
  const wrap = (body) => `export function defaultPath(ctx: Ctx, extension: string): string {\n${body}\n  return "";\n}`;

  const rejected = [
    ["inverted ||", wrap('const given = (ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"] as string | undefined) || (ctx.options["screenshot_dir"] as string | undefined);')],
    ["inverted ??", wrap('const given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"] ?? ctx.options["screenshot_dir"];')],
    ["aliased inverted ||", wrap('const flag = ctx.options["screenshot_dir"]; const envDir = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]; const given = envDir || flag;')],
    ["destructured inverted", wrap("const { options, env } = ctx; const given = env.AGENT_BROWSER_SCREENSHOT_DIR || options.screenshot_dir;")],
    ["inverted ternary", wrap('const given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"] ? ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"] : ctx.options["screenshot_dir"];')],
    ["let env fallback to flag", wrap('let given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]; if (!given) given = ctx.options["screenshot_dir"];')],
    ["let flag overwritten by env", wrap('let given = ctx.options["screenshot_dir"]; if (ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]) given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"];')],
    ["if env before else if flag", wrap('let given; if (ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]) given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]; else if (ctx.options["screenshot_dir"]) given = ctx.options["screenshot_dir"];')],
    ["missing flag read", wrap('const given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"];')],
    ["missing env read", wrap('const given = ctx.options["screenshot_dir"];')],
    ["missing defaultPath", "export function other(ctx: Ctx): string { return ''; }"],
  ];

  for (const [label, source] of rejected) {
    assert.ok(precedenceProblems(source).length > 0, `expected rejection for: ${label}`);
  }

  const accepted = [
    ["flag-first ||", wrap('const given = (ctx.options["screenshot_dir"] as string | undefined) || (ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"] as string | undefined);')],
    ["flag-first ??", wrap('const given = ctx.options["screenshot_dir"] ?? ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"];')],
    ["aliased env declared first", wrap('const envDir = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]; const flag = ctx.options["screenshot_dir"]; const given = flag || envDir;')],
    ["positive ternary", wrap('const given = ctx.options["screenshot_dir"] ? ctx.options["screenshot_dir"] : ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"];')],
    ["negated ternary", wrap('const given = !ctx.options["screenshot_dir"] ? ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"] : ctx.options["screenshot_dir"];')],
    ["let flag fallback to env", wrap('let given = ctx.options["screenshot_dir"]; if (!given) given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"];')],
    ["let env overridden by flag", wrap('let given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]; if (ctx.options["screenshot_dir"]) given = ctx.options["screenshot_dir"];')],
    ["if flag else if env", wrap('let given; if (ctx.options["screenshot_dir"]) given = ctx.options["screenshot_dir"]; else if (ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"]) given = ctx.env["AGENT_BROWSER_SCREENSHOT_DIR"];')],
  ];

  for (const [label, source] of accepted) {
    assert.deepEqual(precedenceProblems(source), [], `expected acceptance for: ${label}`);
  }
});
