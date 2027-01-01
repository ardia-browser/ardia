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

function mouseFixture({
  flags = '{ "--no-humanize": "bool", "--button": "value", "--count": "value", "--delay": "value" }',
  buttonLine = 'const button = mouseButton((options["button"] as string | undefined) ?? args[1]);',
  runLine = 'const run = action === "down" ? () => mouse.down(button) : () => mouse.up(button);',
  validateAfterOver = false,
} = {}) {
  const preamble = validateAfterOver
    ? `${runLine}\n    const [x, y] = mouse.position;\n    const over = await overFrame(page, x, y);\n    ${buttonLine}`
    : `${buttonLine}\n    ${runLine}\n    const [x, y] = mouse.position;\n    const over = await overFrame(page, x, y);`;
  return `async function cmdMouse(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options, args] = parse(argv, ${flags});
  const action = args[0];
  if (action === "down" || action === "up") {
    ${preamble}
    await expectInput(page, page.mainFrame, () => input.gesture(\`mouse \${action}\`, run, { keepHeld: true }), over ? {} : { mousedown: 1 }, \`The mouse \${action}\`);
    return new Result({ [action]: true });
  }
  throw new Usage(\`Unknown mouse action: \${action}\`);
}`;
}

test("mouse down/up button invariant accepts equivalent form and rejects regressions", () => {
  assert.deepEqual(checkMouseDownUpButton(mouseFixture()), []);
  assert.deepEqual(
    checkMouseDownUpButton(
      mouseFixture({
        buttonLine: "const button = mouseButton(options.button ?? (args.length > 1 ? args[1] : null));",
      }),
    ),
    [],
  );

  const cases = [
    ["reverted positional ternary", { buttonLine: "const button = mouseButton(args.length > 1 ? args[1] : null);" }],
    ["positional only", { buttonLine: "const button = mouseButton(args[1]);" }],
    ["reversed precedence", { buttonLine: 'const button = mouseButton(args[1] ?? (options["button"] as string | undefined));' }],
    ["dropped positional fallback", { buttonLine: 'const button = mouseButton((options["button"] as string | undefined) ?? "left");' }],
    ["wrong option key", { buttonLine: 'const button = mouseButton((options["btn"] as string | undefined) ?? args[1]);' }],
    ["wrong positional index", { buttonLine: 'const button = mouseButton((options["button"] as string | undefined) ?? args[2]);' }],
    ["logical OR instead of nullish coalescing", { buttonLine: 'const button = mouseButton((options["button"] as string | undefined) || args[1]);' }],
    ["missing mouseButton validation", { buttonLine: 'const button = (options["button"] as string | undefined) ?? args[1] ?? "left";' }],
    ["validation after overFrame", { validateAfterOver: true }],
    ["hardcoded mouse.down button", { runLine: 'const run = action === "down" ? () => mouse.down("left") : () => mouse.up(button);' }],
    ["missing --button parse flag", { flags: '{ "--no-humanize": "bool", "--count": "value", "--delay": "value" }' }],
  ];

  for (const [label, overrides] of cases) {
    assert.ok(
      checkMouseDownUpButton(mouseFixture(overrides)).length > 0,
      `expected invariant failure for case: ${label}`,
    );
  }
});
