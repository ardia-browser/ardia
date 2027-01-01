import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const ACT_PATH = "plugins/cli/ts/src/browse/commands/act.ts";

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

function isElementIndex(node, objectName, index) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isElementAccessExpression(inner) &&
      isIdent(inner.expression, objectName) &&
      numberValue(inner.argumentExpression) === index,
  );
}

function isNullOrUndefined(node) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      (inner.kind === ts.SyntaxKind.NullKeyword || isIdent(inner, "undefined")),
  );
}

function isArgsLengthAtLeastTwo(node, argsName) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  const op = expr.operatorToken.kind;
  const isLength = (candidate) => isPropertyAccess(candidate, argsName, "length");
  if (op === ts.SyntaxKind.GreaterThanToken) {
    return isLength(expr.left) && numberValue(expr.right) === 1;
  }
  if (op === ts.SyntaxKind.LessThanToken) {
    return numberValue(expr.left) === 1 && isLength(expr.right);
  }
  if (op === ts.SyntaxKind.GreaterThanEqualsToken) {
    return isLength(expr.left) && numberValue(expr.right) === 2;
  }
  if (op === ts.SyntaxKind.LessThanEqualsToken) {
    return numberValue(expr.left) === 2 && isLength(expr.right);
  }
  return false;
}

function isPositionalButtonFallback(node, argsName) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (isElementIndex(expr, argsName, 1)) return true;
  if (ts.isConditionalExpression(expr)) {
    return (
      isArgsLengthAtLeastTwo(expr.condition, argsName) &&
      isElementIndex(expr.whenTrue, argsName, 1) &&
      isNullOrUndefined(expr.whenFalse)
    );
  }
  return false;
}

function isOptionButtonThenPositional(node, optionsName, argsName) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return false;
  if (expr.operatorToken.kind !== ts.SyntaxKind.QuestionQuestionToken) return false;
  return (
    isPropertyAccess(expr.left, optionsName, "button") &&
    isPositionalButtonFallback(expr.right, argsName)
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

function statementsOf(node) {
  if (!node) return [];
  return ts.isBlock(node) ? [...node.statements] : [node];
}

function parseBinding(fnBody) {
  for (const stmt of fnBody.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      const init = unwrap(decl.initializer);
      if (!init || !ts.isCallExpression(init) || !isIdent(init.expression, "parse")) continue;
      if (!ts.isArrayBindingPattern(decl.name) || decl.name.elements.length < 2) continue;
      const optionsEl = decl.name.elements[0];
      const argsEl = decl.name.elements[1];
      if (!ts.isBindingElement(optionsEl) || !ts.isIdentifier(optionsEl.name)) continue;
      if (!ts.isBindingElement(argsEl) || !ts.isIdentifier(argsEl.name)) continue;
      const flagsArg = unwrap(init.arguments[1]);
      let declaresButtonValue = false;
      if (flagsArg && ts.isObjectLiteralExpression(flagsArg)) {
        for (const prop of flagsArg.properties) {
          if (!ts.isPropertyAssignment(prop)) continue;
          const key = ts.isIdentifier(prop.name) ? prop.name.text : stringText(prop.name);
          if (key === "--button" && stringText(prop.initializer) === "value") {
            declaresButtonValue = true;
          }
        }
      }
      return {
        optionsName: optionsEl.name.text,
        argsName: argsEl.name.text,
        declaresButtonValue,
      };
    }
  }
  return null;
}

function collectActionChecks(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr)) return null;
  const op = expr.operatorToken.kind;
  if (op === ts.SyntaxKind.BarBarToken) {
    const left = collectActionChecks(expr.left);
    const right = collectActionChecks(expr.right);
    if (!left || !right) return null;
    return new Set([...left, ...right]);
  }
  if (op === ts.SyntaxKind.EqualsEqualsEqualsToken) {
    const leftText = stringText(expr.left);
    const rightText = stringText(expr.right);
    if (isIdent(expr.left, "action") && (rightText === "down" || rightText === "up")) {
      return new Set([rightText]);
    }
    if (isIdent(expr.right, "action") && (leftText === "down" || leftText === "up")) {
      return new Set([leftText]);
    }
  }
  return null;
}

function collectMouseActionBranches(statements) {
  const branches = [];
  for (const stmt of statements) {
    let current = stmt;
    while (current && ts.isIfStatement(current)) {
      const actions = collectActionChecks(current.expression);
      if (actions && actions.size > 0) {
        branches.push({ actions, stmts: statementsOf(current.thenStatement) });
      }
      current = current.elseStatement;
    }
  }
  return branches;
}

function isDisallowedBeforeValidation(callee) {
  const expr = unwrap(callee);
  if (!expr) return false;
  if (isIdent(expr, "overFrame") || isIdent(expr, "expectInput")) return true;
  if (isPropertyAccess(expr, "input", "gesture")) return true;
  if (isPropertyAccess(expr, "mouse", "down") || isPropertyAccess(expr, "mouse", "up")) return true;
  return false;
}

function findCallBefore(stmts, predicate) {
  let found = false;
  const visit = (node) => {
    if (found) return;
    if (ts.isCallExpression(node) && predicate(node)) {
      found = true;
      return;
    }
    ts.forEachChild(node, visit);
  };
  for (const stmt of stmts) visit(stmt);
  return found;
}

function findButtonValidation(stmts, optionsName, argsName) {
  for (let i = 0; i < stmts.length; i += 1) {
    const stmt = stmts[i];
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      if (!ts.isIdentifier(decl.name)) continue;
      const init = unwrap(decl.initializer);
      if (
        !init ||
        !ts.isCallExpression(init) ||
        !isIdent(init.expression, "mouseButton") ||
        init.arguments.length !== 1
      ) {
        continue;
      }
      if (isOptionButtonThenPositional(init.arguments[0], optionsName, argsName)) {
        return { index: i, buttonVar: decl.name.text };
      }
    }
  }
  return null;
}

function mouseCallTarget(callee) {
  if (isPropertyAccess(callee, "mouse", "down")) return "down";
  if (isPropertyAccess(callee, "mouse", "up")) return "up";
  return null;
}

function checkMouseDownUpButton(source) {
  const sf = ts.createSourceFile(`/${ACT_PATH}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const problems = [];
  const cmdMouse = findFunction(sf, "cmdMouse");
  if (!cmdMouse || !cmdMouse.body) {
    return ["missing cmdMouse function body"];
  }
  const binding = parseBinding(cmdMouse.body);
  if (!binding) {
    return ["cmdMouse: missing parse(...) destructuring [options, args]"];
  }
  if (!binding.declaresButtonValue) {
    problems.push('cmdMouse: parse(...) flags must include "--button": "value"');
  }
  const branches = collectMouseActionBranches(cmdMouse.body.statements);
  const covered = new Set();
  for (const branch of branches) {
    for (const action of branch.actions) covered.add(action);
    const label = [...branch.actions].sort().join("/");
    const validation = findButtonValidation(branch.stmts, binding.optionsName, binding.argsName);
    if (!validation) {
      problems.push(
        `cmdMouse (${label}): must validate mouseButton(options["button"] ?? args[1]) before dispatching`,
      );
      continue;
    }
    const priorStmts = branch.stmts.slice(0, validation.index);
    if (findCallBefore(priorStmts, (call) => isDisallowedBeforeValidation(call.expression))) {
      problems.push(
        `cmdMouse (${label}): must validate button with mouseButton(...) before overFrame/expectInput/input.gesture/mouse.down/mouse.up`,
      );
    }
    const seenActions = new Set();
    const visit = (node) => {
      if (ts.isCallExpression(node)) {
        const target = mouseCallTarget(node.expression);
        if (target !== null) {
          seenActions.add(target);
          if (node.arguments.length !== 1 || !isIdent(node.arguments[0], validation.buttonVar)) {
            problems.push(
              `cmdMouse (${label}): mouse.${target}(...) must pass only validated ${validation.buttonVar}`,
            );
          }
        }
      }
      ts.forEachChild(node, visit);
    };
    for (const stmt of branch.stmts) visit(stmt);
    for (const action of branch.actions) {
      if (!seenActions.has(action)) {
        problems.push(`cmdMouse (${label}): missing mouse.${action}(${validation.buttonVar}) call`);
      }
    }
  }
  for (const action of ["down", "up"]) {
    if (!covered.has(action)) {
      problems.push(`cmdMouse: missing action === "${action}" branch`);
    }
  }
  return problems;
}

test("cmdMouse down and up honor --button before positional args and validate before dispatching (#20622)", () => {
  assert.deepEqual(checkMouseDownUpButton(read(ACT_PATH)), []);
});

test("mouse down/up button invariant accepts equivalent form and rejects regressions", () => {
  const source = read(ACT_PATH);
  const currentLine = '    const button = mouseButton((options["button"] as string | undefined) ?? args[1]);';
  const parseFlags = '{ "--no-humanize": "bool", "--button": "value", "--count": "value", "--delay": "value" }';
  const overLine = "    const over = await overFrame(page, x, y);";
  const runLine = '    const run = action === "down" ? () => mouse.down(button) : () => mouse.up(button);';
  const posLine = "    const [x, y] = mouse.position;";

  assert.ok(source.includes(currentLine));
  assert.ok(source.includes(parseFlags));
  assert.ok(source.includes(overLine));
  assert.ok(source.includes(runLine));
  assert.ok(source.includes(posLine));

  const equivalent = source.replace(
    currentLine,
    "    const button = mouseButton(options.button ?? (args.length > 1 ? args[1] : null));",
  );
  assert.notEqual(equivalent, source);
  assert.deepEqual(checkMouseDownUpButton(equivalent), []);

  const mutations = [
    [currentLine, "    const button = mouseButton(args.length > 1 ? args[1] : null);"],
    [currentLine, "    const button = mouseButton(args[1]);"],
    [currentLine, '    const button = mouseButton(args[1] ?? (options["button"] as string | undefined));'],
    [currentLine, '    const button = mouseButton((options["button"] as string | undefined) ?? "left");'],
    [currentLine, '    const button = mouseButton((options["btn"] as string | undefined) ?? args[1]);'],
    [currentLine, '    const button = mouseButton((options["button"] as string | undefined) ?? args[2]);'],
    [currentLine, '    const button = mouseButton((options["button"] as string | undefined) || args[1]);'],
    [currentLine, '    const button = (options["button"] as string | undefined) ?? args[1] ?? "left";'],
    [
      `${currentLine}\n${runLine}\n${posLine}\n${overLine}`,
      `${runLine}\n${posLine}\n${overLine}\n${currentLine}`,
    ],
    [runLine, '    const run = action === "down" ? () => mouse.down("left") : () => mouse.up(button);'],
    [parseFlags, '{ "--no-humanize": "bool", "--count": "value", "--delay": "value" }'],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(source.includes(target), `expected target in ${ACT_PATH}: ${target}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source);
    assert.ok(
      checkMouseDownUpButton(mutated).length > 0,
      `expected invariant failure for mutation: ${replacement}`,
    );
  }
});
