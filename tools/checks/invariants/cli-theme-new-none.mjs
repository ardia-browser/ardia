import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const THEME_CLI = "plugins/cli/ts/src/theme-cli.ts";
const WRITE_SINKS = new Set(["mkdirs", "mkdirSync", "mkdir", "writeJson", "writeText", "writeFileSync", "writeFile", "openSync", "linkSync", "renameSync"]);
const EMIT_SINKS = new Set(["complain", "say", "error"]);
const NEW_THEME_HINT = /\bardia\s+theme\s+new\b/i;

function parseSource(path, source) {
  return ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
}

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

function findFunctions(sourceFile) {
  const found = new Map();
  for (const statement of sourceFile.statements) {
    if (ts.isFunctionDeclaration(statement) && statement.name && statement.body) {
      found.set(statement.name.text, statement);
    } else if (ts.isVariableStatement(statement)) {
      for (const declaration of statement.declarationList.declarations) {
        if (!ts.isIdentifier(declaration.name) || !declaration.initializer) continue;
        const init = unwrap(declaration.initializer);
        if (init && (ts.isArrowFunction(init) || ts.isFunctionExpression(init))) {
          found.set(declaration.name.text, init);
        }
      }
    }
  }
  return found;
}

function staticString(node, constStrings) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) return expr.text;
  if (ts.isIdentifier(expr) && constStrings.has(expr.text)) return constStrings.get(expr.text);
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.PlusToken) {
    const left = staticString(expr.left, constStrings);
    const right = staticString(expr.right, constStrings);
    return left !== null && right !== null ? left + right : null;
  }
  if (ts.isTemplateExpression(expr)) {
    let text = expr.head.text;
    for (const span of expr.templateSpans) {
      const part = staticString(span.expression, constStrings);
      if (part === null) return null;
      text += part + span.literal.text;
    }
    return text;
  }
  return null;
}

function staticStringSet(node, constStrings, constSets) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isIdentifier(expr) && constSets.has(expr.text)) return constSets.get(expr.text);
  const fromArray = (array) => {
    const values = new Set();
    for (const element of array.elements) {
      const text = staticString(element, constStrings);
      if (text === null) return null;
      values.add(text);
    }
    return values;
  };
  if (ts.isArrayLiteralExpression(expr)) return fromArray(expr);
  if (ts.isNewExpression(expr) && ts.isIdentifier(unwrap(expr.expression)) && unwrap(expr.expression).text === "Set") {
    const first = expr.arguments?.[0] ? unwrap(expr.arguments[0]) : undefined;
    if (first && ts.isArrayLiteralExpression(first)) return fromArray(first);
  }
  return null;
}

function recordConstBinding(declaration, constStrings, constSets) {
  if (!ts.isIdentifier(declaration.name) || !declaration.initializer) return;
  const text = staticString(declaration.initializer, constStrings);
  if (text !== null) {
    constStrings.set(declaration.name.text, text);
    return;
  }
  const values = staticStringSet(declaration.initializer, constStrings, constSets);
  if (values !== null) constSets.set(declaration.name.text, values);
}

function collectModuleConsts(sourceFile) {
  const constStrings = new Map();
  const constSets = new Map();
  for (const statement of sourceFile.statements) {
    if (!ts.isVariableStatement(statement)) continue;
    if ((statement.declarationList.flags & ts.NodeFlags.Const) === 0) continue;
    for (const declaration of statement.declarationList.declarations) {
      recordConstBinding(declaration, constStrings, constSets);
    }
  }
  return { constStrings, constSets };
}

function isArgsNameAccess(node, argsIds, constStrings) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isPropertyAccessExpression(expr)) {
    const object = unwrap(expr.expression);
    return ts.isIdentifier(object) && argsIds.has(object.text) && expr.name.text === "name";
  }
  if (ts.isElementAccessExpression(expr)) {
    const object = unwrap(expr.expression);
    return ts.isIdentifier(object) && argsIds.has(object.text) && staticString(expr.argumentExpression, constStrings) === "name";
  }
  return false;
}

function isNameExpr(node, nameIds, argsIds, constStrings) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr) && nameIds.has(expr.text)) return true;
  return isArgsNameAccess(expr, argsIds, constStrings);
}

function evalNoneCondition(node, nameIds, argsIds, constStrings, constSets) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isPrefixUnaryExpression(expr) && expr.operator === ts.SyntaxKind.ExclamationToken) {
    const inner = evalNoneCondition(expr.operand, nameIds, argsIds, constStrings, constSets);
    return inner === null ? null : !inner;
  }
  if (ts.isBinaryExpression(expr)) {
    const kind = expr.operatorToken.kind;
    if (kind === ts.SyntaxKind.AmpersandAmpersandToken) {
      const left = evalNoneCondition(expr.left, nameIds, argsIds, constStrings, constSets);
      if (left === false) return false;
      const right = evalNoneCondition(expr.right, nameIds, argsIds, constStrings, constSets);
      if (left === true) return right;
      return right === false ? false : null;
    }
    if (kind === ts.SyntaxKind.BarBarToken) {
      const left = evalNoneCondition(expr.left, nameIds, argsIds, constStrings, constSets);
      if (left === true) return true;
      const right = evalNoneCondition(expr.right, nameIds, argsIds, constStrings, constSets);
      if (left === false) return right;
      return right === true ? true : null;
    }
    const equal = kind === ts.SyntaxKind.EqualsEqualsEqualsToken || kind === ts.SyntaxKind.EqualsEqualsToken;
    const notEqual = kind === ts.SyntaxKind.ExclamationEqualsEqualsToken || kind === ts.SyntaxKind.ExclamationEqualsToken;
    if (equal || notEqual) {
      const leftIsName = isNameExpr(expr.left, nameIds, argsIds, constStrings);
      const rightIsName = isNameExpr(expr.right, nameIds, argsIds, constStrings);
      const leftStr = leftIsName ? "none" : staticString(expr.left, constStrings);
      const rightStr = rightIsName ? "none" : staticString(expr.right, constStrings);
      if (leftIsName !== rightIsName && leftStr !== null && rightStr !== null) {
        return equal ? leftStr === rightStr : leftStr !== rightStr;
      }
    }
  }
  if (ts.isCallExpression(expr) && expr.arguments.length === 1) {
    const callee = unwrap(expr.expression);
    if (ts.isPropertyAccessExpression(callee) && (callee.name.text === "has" || callee.name.text === "includes")) {
      if (isNameExpr(expr.arguments[0], nameIds, argsIds, constStrings)) {
        const values = staticStringSet(callee.expression, constStrings, constSets);
        if (values !== null) return values.has("none");
      }
    }
  }
  return null;
}

function numericLiteralValue(node) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isNumericLiteral(expr)) return Number(expr.text);
  if (ts.isPrefixUnaryExpression(expr) && (expr.operator === ts.SyntaxKind.MinusToken || expr.operator === ts.SyntaxKind.PlusToken)) {
    const inner = unwrap(expr.operand);
    if (inner && ts.isNumericLiteral(inner)) return expr.operator === ts.SyntaxKind.MinusToken ? -Number(inner.text) : Number(inner.text);
  }
  return null;
}

function calleeName(node) {
  const expr = unwrap(node);
  if (!expr) return null;
  if (ts.isIdentifier(expr)) return expr.text;
  if (ts.isPropertyAccessExpression(expr)) return expr.name.text;
  return null;
}

function visitShallow(node, fn) {
  if (!node) return;
  fn(node);
  ts.forEachChild(node, (child) => {
    if (ts.isFunctionLike(child) || ts.isClassLike(child)) return;
    visitShallow(child, fn);
  });
}

function hasWriteInNode(node, constStrings) {
  let found = false;
  visitShallow(node, (child) => {
    if (found || !ts.isCallExpression(child)) return;
    const callee = unwrap(child.expression);
    if (!callee) return;
    if (ts.isIdentifier(callee) && WRITE_SINKS.has(callee.text)) found = true;
    else if (ts.isPropertyAccessExpression(callee) && WRITE_SINKS.has(callee.name.text)) found = true;
    else if (ts.isElementAccessExpression(callee)) {
      const key = staticString(callee.argumentExpression, constStrings);
      if (key !== null && WRITE_SINKS.has(key)) found = true;
    }
  });
  return found;
}

function bindNameAliases(declaration, nameIds, argsIds, constStrings) {
  if (ts.isIdentifier(declaration.name)) {
    if (declaration.initializer && isNameExpr(declaration.initializer, nameIds, argsIds, constStrings)) {
      nameIds.add(declaration.name.text);
    } else if (declaration.initializer) {
      nameIds.delete(declaration.name.text);
    }
  } else if (ts.isObjectBindingPattern(declaration.name) && declaration.initializer) {
    const init = unwrap(declaration.initializer);
    if (init && ts.isIdentifier(init) && argsIds.has(init.text)) {
      for (const element of declaration.name.elements) {
        const key = element.propertyName
          ? (ts.isIdentifier(element.propertyName) ? element.propertyName.text : staticString(element.propertyName, constStrings))
          : (ts.isIdentifier(element.name) ? element.name.text : null);
        if (key === "name" && ts.isIdentifier(element.name)) nameIds.add(element.name.text);
      }
    }
  }
}

function emptyOutcome() {
  return { refused: false, wroteBeforeRefusal: false, threw: false, returnedNonZero: false, returnedZero: false, broke: false };
}

function mergeSequential(acc, next) {
  if (next.wroteBeforeRefusal && !acc.refused) acc.wroteBeforeRefusal = true;
  if (acc.wroteBeforeRefusal) {
    if (next.broke) acc.broke = true;
    return acc;
  }
  if (next.threw) acc.threw = true;
  if (next.returnedNonZero) acc.returnedNonZero = true;
  if (next.returnedZero) acc.returnedZero = true;
  if (next.refused) acc.refused = true;
  if (next.broke) acc.broke = true;
  return acc;
}

function isTerminated(outcome) {
  return outcome.refused || outcome.returnedZero || outcome.broke;
}

function analyzeThemeNewBody(body, state, functions, visited) {
  const statements = ts.isBlock(body) ? body.statements : [body];
  const outcome = emptyOutcome();

  const walkCallExprs = (node) => {
    const helperCalls = [];
    visitShallow(node, (child) => {
      if (!ts.isCallExpression(child)) return;
      const callee = unwrap(child.expression);
      if (!callee || !ts.isIdentifier(callee)) return;
      if (!functions.has(callee.text) || visited.has(callee.text)) return;
      const paramIndices = [];
      for (let i = 0; i < child.arguments.length; i += 1) {
        if (isNameExpr(child.arguments[i], state.nameIds, state.argsIds, state.constStrings)) {
          paramIndices.push(i);
        }
      }
      if (paramIndices.length > 0) helperCalls.push({ name: callee.text, paramIndices });
    });
    for (const helperCall of helperCalls) {
      const fn = functions.get(helperCall.name);
      if (!fn?.body) continue;
      const helperNameIds = new Set();
      for (const idx of helperCall.paramIndices) {
        const param = fn.parameters[idx];
        if (param && ts.isIdentifier(param.name)) helperNameIds.add(param.name.text);
      }
      if (helperNameIds.size === 0) continue;
      const nextVisited = new Set(visited);
      nextVisited.add(helperCall.name);
      const helperOutcome = analyzeThemeNewBody(
        fn.body,
        {
          nameIds: helperNameIds,
          argsIds: new Set(),
          constStrings: new Map(state.moduleStrings),
          constSets: new Map(state.moduleSets),
          moduleStrings: state.moduleStrings,
          moduleSets: state.moduleSets,
        },
        functions,
        nextVisited,
      );
      mergeSequential(outcome, helperOutcome);
      if (isTerminated(outcome)) return;
    }
  };

  for (const statement of statements) {
    if (isTerminated(outcome)) break;

    if (ts.isBlock(statement)) {
      const innerState = {
        ...state,
        nameIds: new Set(state.nameIds),
        constStrings: new Map(state.constStrings),
        constSets: new Map(state.constSets),
      };
      mergeSequential(outcome, analyzeThemeNewBody(statement, innerState, functions, visited));
      continue;
    }

    if (ts.isVariableStatement(statement)) {
      const isConst = (statement.declarationList.flags & ts.NodeFlags.Const) !== 0;
      for (const declaration of statement.declarationList.declarations) {
        if (declaration.initializer) {
          if (hasWriteInNode(declaration.initializer, state.constStrings)) outcome.wroteBeforeRefusal = true;
          walkCallExprs(declaration.initializer);
          if (isTerminated(outcome)) break;
        }
        if (isConst) recordConstBinding(declaration, state.constStrings, state.constSets);
        bindNameAliases(declaration, state.nameIds, state.argsIds, state.constStrings);
      }
      continue;
    }

    if (ts.isExpressionStatement(statement)) {
      const expr = unwrap(statement.expression);
      if (expr && ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isIdentifier(expr.left)) {
        if (hasWriteInNode(expr.right, state.constStrings)) outcome.wroteBeforeRefusal = true;
        walkCallExprs(expr.right);
        if (isNameExpr(expr.right, state.nameIds, state.argsIds, state.constStrings)) state.nameIds.add(expr.left.text);
        else state.nameIds.delete(expr.left.text);
        continue;
      }
      if (hasWriteInNode(statement.expression, state.constStrings)) outcome.wroteBeforeRefusal = true;
      walkCallExprs(statement.expression);
      continue;
    }

    if (ts.isThrowStatement(statement)) {
      if (hasWriteInNode(statement.expression, state.constStrings)) outcome.wroteBeforeRefusal = true;
      else {
        walkCallExprs(statement.expression);
        if (!outcome.wroteBeforeRefusal) {
          outcome.refused = true;
          outcome.threw = true;
        }
      }
      continue;
    }

    if (ts.isReturnStatement(statement)) {
      if (statement.expression && hasWriteInNode(statement.expression, state.constStrings)) {
        outcome.wroteBeforeRefusal = true;
        continue;
      }
      if (statement.expression) {
        walkCallExprs(statement.expression);
        if (isTerminated(outcome)) continue;
      }
      const value = statement.expression ? numericLiteralValue(statement.expression) : null;
      if (value !== null && value !== 0) {
        if (!outcome.wroteBeforeRefusal) {
          outcome.refused = true;
          outcome.returnedNonZero = true;
        }
      } else {
        outcome.returnedZero = true;
      }
      continue;
    }

    if (ts.isBreakStatement(statement)) {
      outcome.broke = true;
      continue;
    }

    if (ts.isIfStatement(statement)) {
      if (hasWriteInNode(statement.expression, state.constStrings)) outcome.wroteBeforeRefusal = true;
      walkCallExprs(statement.expression);
      if (isTerminated(outcome)) continue;
      const cond = evalNoneCondition(statement.expression, state.nameIds, state.argsIds, state.constStrings, state.constSets);
      if (cond === true) {
        const branchState = {
          ...state,
          nameIds: new Set(state.nameIds),
          constStrings: new Map(state.constStrings),
          constSets: new Map(state.constSets),
        };
        mergeSequential(outcome, analyzeThemeNewBody(statement.thenStatement, branchState, functions, visited));
      } else if (cond === false) {
        if (statement.elseStatement) {
          const branchState = {
            ...state,
            nameIds: new Set(state.nameIds),
            constStrings: new Map(state.constStrings),
            constSets: new Map(state.constSets),
          };
          mergeSequential(outcome, analyzeThemeNewBody(statement.elseStatement, branchState, functions, visited));
        }
      } else {
        const thenRes = analyzeThemeNewBody(
          statement.thenStatement,
          { ...state, nameIds: new Set(state.nameIds), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
          functions,
          visited,
        );
        const elseRes = statement.elseStatement
          ? analyzeThemeNewBody(
              statement.elseStatement,
              { ...state, nameIds: new Set(state.nameIds), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
              functions,
              visited,
            )
          : emptyOutcome();
        if (thenRes.wroteBeforeRefusal || elseRes.wroteBeforeRefusal) outcome.wroteBeforeRefusal = true;
      }
      continue;
    }

    if (ts.isSwitchStatement(statement)) {
      if (hasWriteInNode(statement.expression, state.constStrings)) outcome.wroteBeforeRefusal = true;
      const clauses = statement.caseBlock.clauses;
      if (isNameExpr(statement.expression, state.nameIds, state.argsIds, state.constStrings)) {
        let start = clauses.findIndex((clause) => ts.isCaseClause(clause) && staticString(clause.expression, state.constStrings) === "none");
        if (start < 0) start = clauses.findIndex((clause) => ts.isDefaultClause(clause));
        if (start >= 0) {
          const switchState = {
            ...state,
            nameIds: new Set(state.nameIds),
            constStrings: new Map(state.constStrings),
            constSets: new Map(state.constSets),
          };
          let switchOutcome = emptyOutcome();
          for (let i = start; i < clauses.length; i += 1) {
            const clauseOutcome = analyzeThemeNewBody(ts.factory.createBlock(clauses[i].statements), switchState, functions, visited);
            mergeSequential(switchOutcome, clauseOutcome);
            if (isTerminated(switchOutcome)) break;
          }
          switchOutcome.broke = false;
          mergeSequential(outcome, switchOutcome);
        }
      } else {
        for (const clause of clauses) {
          const clauseRes = analyzeThemeNewBody(
            ts.factory.createBlock(clause.statements),
            { ...state, nameIds: new Set(state.nameIds), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
            functions,
            visited,
          );
          if (clauseRes.wroteBeforeRefusal) outcome.wroteBeforeRefusal = true;
        }
      }
      continue;
    }

    if (ts.isTryStatement(statement)) {
      const tryRes = analyzeThemeNewBody(
        statement.tryBlock,
        { ...state, nameIds: new Set(state.nameIds), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
        functions,
        visited,
      );
      if (tryRes.wroteBeforeRefusal) {
        outcome.wroteBeforeRefusal = true;
      } else if (statement.catchClause) {
        const catchRes = analyzeThemeNewBody(
          statement.catchClause.block,
          { ...state, nameIds: new Set(state.nameIds), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
          functions,
          visited,
        );
        if (tryRes.returnedNonZero) {
          outcome.refused = true;
          outcome.returnedNonZero = true;
        } else if (tryRes.threw) {
          if (catchRes.wroteBeforeRefusal) outcome.wroteBeforeRefusal = true;
          else if (catchRes.refused) {
            outcome.refused = true;
            outcome.threw = catchRes.threw;
            outcome.returnedNonZero = catchRes.returnedNonZero;
          }
        } else if (catchRes.wroteBeforeRefusal) {
          outcome.wroteBeforeRefusal = true;
        }
      } else {
        mergeSequential(outcome, tryRes);
      }
      if (statement.finallyBlock) {
        const finallyRes = analyzeThemeNewBody(
          statement.finallyBlock,
          { ...state, nameIds: new Set(state.nameIds), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
          functions,
          visited,
        );
        if (finallyRes.wroteBeforeRefusal) outcome.wroteBeforeRefusal = true;
        else if (finallyRes.returnedZero) {
          outcome.refused = false;
          outcome.threw = false;
          outcome.returnedNonZero = false;
          outcome.returnedZero = true;
        } else if (finallyRes.refused) {
          outcome.refused = true;
          outcome.threw = finallyRes.threw;
          outcome.returnedNonZero = finallyRes.returnedNonZero;
        }
      }
      continue;
    }

    if (hasWriteInNode(statement, state.constStrings)) outcome.wroteBeforeRefusal = true;
  }

  return outcome;
}

export function checkThemeNew(source) {
  const sourceFile = parseSource(THEME_CLI, source);
  const functions = findFunctions(sourceFile);
  const fn = functions.get("themeNew");
  if (!fn || !fn.body) return ["themeNew not found"];
  const { constStrings, constSets } = collectModuleConsts(sourceFile);
  const argsParam = fn.parameters.find((param) => ts.isIdentifier(param.name) && param.name.text === "args") ?? fn.parameters[0];
  const argsIds = new Set();
  if (argsParam && ts.isIdentifier(argsParam.name)) argsIds.add(argsParam.name.text);
  const outcome = analyzeThemeNewBody(
    fn.body,
    {
      nameIds: new Set(),
      argsIds,
      constStrings: new Map(constStrings),
      constSets: new Map(constSets),
      moduleStrings: constStrings,
      moduleSets: constSets,
    },
    functions,
    new Set(["themeNew"]),
  );
  const problems = [];
  if (outcome.wroteBeforeRefusal) problems.push("themeNew writes or creates files before refusing 'none'");
  if (!outcome.refused) problems.push("themeNew does not refuse 'none'");
  return problems;
}

function reachableText(node, state, functions, visited) {
  const expr = unwrap(node);
  if (!expr) return "\0";
  if (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) return expr.text;
  if (ts.isIdentifier(expr)) {
    if (state.strEnv.has(expr.text)) return state.strEnv.get(expr.text);
    if (state.constStrings.has(expr.text)) return state.constStrings.get(expr.text);
    return "\0";
  }
  if (ts.isTemplateExpression(expr)) {
    let text = expr.head.text;
    for (const span of expr.templateSpans) {
      text += reachableText(span.expression, state, functions, visited) + span.literal.text;
    }
    return text;
  }
  if (ts.isBinaryExpression(expr)) {
    const kind = expr.operatorToken.kind;
    if (kind === ts.SyntaxKind.PlusToken) {
      return reachableText(expr.left, state, functions, visited) + reachableText(expr.right, state, functions, visited);
    }
    if (kind === ts.SyntaxKind.AmpersandAmpersandToken) {
      const cond = evalNoneCondition(expr.left, state.nameIds, new Set(), state.constStrings, state.constSets);
      if (cond === false) return "";
      if (cond === true) return reachableText(expr.right, state, functions, visited);
      return `${reachableText(expr.left, state, functions, visited)}\0${reachableText(expr.right, state, functions, visited)}`;
    }
    if (kind === ts.SyntaxKind.BarBarToken) {
      const cond = evalNoneCondition(expr.left, state.nameIds, new Set(), state.constStrings, state.constSets);
      if (cond === true) return reachableText(expr.left, state, functions, visited);
      if (cond === false) return reachableText(expr.right, state, functions, visited);
      return `${reachableText(expr.left, state, functions, visited)}\0${reachableText(expr.right, state, functions, visited)}`;
    }
    if (kind === ts.SyntaxKind.QuestionQuestionToken) {
      return `${reachableText(expr.left, state, functions, visited)}\0${reachableText(expr.right, state, functions, visited)}`;
    }
  }
  if (ts.isConditionalExpression(expr)) {
    const cond = evalNoneCondition(expr.condition, state.nameIds, new Set(), state.constStrings, state.constSets);
    if (cond === true) return reachableText(expr.whenTrue, state, functions, visited);
    if (cond === false) return reachableText(expr.whenFalse, state, functions, visited);
    return `${reachableText(expr.whenTrue, state, functions, visited)}\0${reachableText(expr.whenFalse, state, functions, visited)}`;
  }
  if (ts.isNewExpression(expr)) {
    return (expr.arguments ?? []).map((arg) => reachableText(arg, state, functions, visited)).join("\0");
  }
  if (ts.isCallExpression(expr)) {
    const parts = expr.arguments.map((arg) => reachableText(arg, state, functions, visited));
    const callee = unwrap(expr.expression);
    if (callee && ts.isIdentifier(callee) && functions.has(callee.text) && !visited.has(callee.text)) {
      const fn = functions.get(callee.text);
      if (fn?.body) {
        const helperNameIds = new Set();
        const helperStrEnv = new Map();
        for (let i = 0; i < expr.arguments.length; i += 1) {
          const param = fn.parameters[i];
          if (!param || !ts.isIdentifier(param.name)) continue;
          if (isNameExpr(expr.arguments[i], state.nameIds, new Set(), state.constStrings)) helperNameIds.add(param.name.text);
          else helperStrEnv.set(param.name.text, parts[i]);
        }
        const nextVisited = new Set(visited);
        nextVisited.add(callee.text);
        const collected = collectExistingThemeTexts(
          fn.body,
          {
            nameIds: helperNameIds,
            strEnv: helperStrEnv,
            constStrings: new Map(state.moduleStrings),
            constSets: new Map(state.moduleSets),
            moduleStrings: state.moduleStrings,
            moduleSets: state.moduleSets,
          },
          functions,
          nextVisited,
        );
        parts.push(...collected.returned);
        parts.push(...collected.emitted);
      }
    }
    return parts.join("\0");
  }
  return "\0";
}

function mergeStrEnvs(base, a, b) {
  const merged = new Map(base);
  const keys = new Set([...a.keys(), ...b.keys()]);
  for (const key of keys) {
    const left = a.get(key);
    const right = b.get(key);
    if (left === undefined) merged.set(key, right);
    else if (right === undefined) merged.set(key, left);
    else if (left === right) merged.set(key, left);
    else merged.set(key, `${left}\0${right}`);
  }
  return merged;
}

function collectExistingThemeTexts(body, state, functions, visited) {
  const statements = ts.isBlock(body) ? body.statements : [body];
  const emitted = [];
  const returned = [];
  let terminated = false;

  const checkEmitsInExpr = (node) => {
    visitShallow(node, (child) => {
      if (!ts.isCallExpression(child)) return;
      const name = calleeName(child.expression);
      if (name && EMIT_SINKS.has(name)) {
        for (const arg of child.arguments) emitted.push(reachableText(arg, state, functions, visited));
      } else {
        const callee = unwrap(child.expression);
        if (callee && ts.isIdentifier(callee) && functions.has(callee.text) && !visited.has(callee.text)) {
          const text = reachableText(child, state, functions, visited);
          if (NEW_THEME_HINT.test(text)) emitted.push(text);
        }
      }
    });
  };

  for (const statement of statements) {
    if (terminated) break;

    if (ts.isBlock(statement)) {
      const inner = collectExistingThemeTexts(
        statement,
        {
          ...state,
          nameIds: new Set(state.nameIds),
          strEnv: new Map(state.strEnv),
          constStrings: new Map(state.constStrings),
          constSets: new Map(state.constSets),
        },
        functions,
        visited,
      );
      emitted.push(...inner.emitted);
      returned.push(...inner.returned);
      terminated = inner.terminated;
      continue;
    }

    if (ts.isVariableStatement(statement)) {
      const isConst = (statement.declarationList.flags & ts.NodeFlags.Const) !== 0;
      for (const declaration of statement.declarationList.declarations) {
        if (declaration.initializer) {
          checkEmitsInExpr(declaration.initializer);
          if (ts.isIdentifier(declaration.name)) {
            state.strEnv.set(declaration.name.text, reachableText(declaration.initializer, state, functions, visited));
          }
        }
        if (isConst) recordConstBinding(declaration, state.constStrings, state.constSets);
        bindNameAliases(declaration, state.nameIds, new Set(), state.constStrings);
      }
      continue;
    }

    if (ts.isExpressionStatement(statement)) {
      const expr = unwrap(statement.expression);
      if (expr && ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isIdentifier(expr.left)) {
        checkEmitsInExpr(expr.right);
        state.strEnv.set(expr.left.text, reachableText(expr.right, state, functions, visited));
        if (isNameExpr(expr.right, state.nameIds, new Set(), state.constStrings)) state.nameIds.add(expr.left.text);
        else state.nameIds.delete(expr.left.text);
      } else {
        checkEmitsInExpr(statement.expression);
      }
      continue;
    }

    if (ts.isThrowStatement(statement)) {
      emitted.push(reachableText(statement.expression, state, functions, visited));
      terminated = true;
      continue;
    }

    if (ts.isReturnStatement(statement)) {
      if (statement.expression) {
        checkEmitsInExpr(statement.expression);
        returned.push(reachableText(statement.expression, state, functions, visited));
      }
      terminated = true;
      continue;
    }

    if (ts.isIfStatement(statement)) {
      checkEmitsInExpr(statement.expression);
      const cond = evalNoneCondition(statement.expression, state.nameIds, new Set(), state.constStrings, state.constSets);
      if (cond === true) {
        const branchState = {
          ...state,
          nameIds: new Set(state.nameIds),
          strEnv: new Map(state.strEnv),
          constStrings: new Map(state.constStrings),
          constSets: new Map(state.constSets),
        };
        const branch = collectExistingThemeTexts(statement.thenStatement, branchState, functions, visited);
        emitted.push(...branch.emitted);
        returned.push(...branch.returned);
        if (branch.terminated) terminated = true;
        else state.strEnv = branchState.strEnv;
      } else if (cond === false) {
        if (statement.elseStatement) {
          const branchState = {
            ...state,
            nameIds: new Set(state.nameIds),
            strEnv: new Map(state.strEnv),
            constStrings: new Map(state.constStrings),
            constSets: new Map(state.constSets),
          };
          const branch = collectExistingThemeTexts(statement.elseStatement, branchState, functions, visited);
          emitted.push(...branch.emitted);
          returned.push(...branch.returned);
          if (branch.terminated) terminated = true;
          else state.strEnv = branchState.strEnv;
        }
      } else {
        const thenState = {
          ...state,
          nameIds: new Set(state.nameIds),
          strEnv: new Map(state.strEnv),
          constStrings: new Map(state.constStrings),
          constSets: new Map(state.constSets),
        };
        const thenRes = collectExistingThemeTexts(statement.thenStatement, thenState, functions, visited);
        emitted.push(...thenRes.emitted);
        returned.push(...thenRes.returned);
        const elseState = {
          ...state,
          nameIds: new Set(state.nameIds),
          strEnv: new Map(state.strEnv),
          constStrings: new Map(state.constStrings),
          constSets: new Map(state.constSets),
        };
        const elseRes = statement.elseStatement
          ? collectExistingThemeTexts(statement.elseStatement, elseState, functions, visited)
          : { emitted: [], returned: [], terminated: false };
        emitted.push(...elseRes.emitted);
        returned.push(...elseRes.returned);
        if (thenRes.terminated && elseRes.terminated) terminated = true;
        else if (thenRes.terminated) state.strEnv = elseState.strEnv;
        else if (elseRes.terminated) state.strEnv = thenState.strEnv;
        else state.strEnv = mergeStrEnvs(state.strEnv, thenState.strEnv, elseState.strEnv);
      }
      continue;
    }

    if (ts.isTryStatement(statement)) {
      const tryRes = collectExistingThemeTexts(
        statement.tryBlock,
        { ...state, nameIds: new Set(state.nameIds), strEnv: new Map(state.strEnv), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
        functions,
        visited,
      );
      emitted.push(...tryRes.emitted);
      returned.push(...tryRes.returned);
      if (statement.catchClause) {
        const catchRes = collectExistingThemeTexts(
          statement.catchClause.block,
          { ...state, nameIds: new Set(state.nameIds), strEnv: new Map(state.strEnv), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
          functions,
          visited,
        );
        emitted.push(...catchRes.emitted);
        returned.push(...catchRes.returned);
      }
      if (statement.finallyBlock) {
        const finallyRes = collectExistingThemeTexts(
          statement.finallyBlock,
          { ...state, nameIds: new Set(state.nameIds), strEnv: new Map(state.strEnv), constStrings: new Map(state.constStrings), constSets: new Map(state.constSets) },
          functions,
          visited,
        );
        emitted.push(...finallyRes.emitted);
        returned.push(...finallyRes.returned);
        if (finallyRes.terminated) terminated = true;
      }
      continue;
    }

    checkEmitsInExpr(statement);
  }

  return { emitted, returned, terminated };
}

export function checkExistingTheme(source) {
  const sourceFile = parseSource(THEME_CLI, source);
  const functions = findFunctions(sourceFile);
  const fn = functions.get("existingTheme");
  if (!fn || !fn.body) return ["existingTheme not found"];
  const { constStrings, constSets } = collectModuleConsts(sourceFile);
  const nameParam = fn.parameters.find((param) => ts.isIdentifier(param.name) && param.name.text === "name") ?? fn.parameters[1];
  const nameIds = new Set();
  if (nameParam && ts.isIdentifier(nameParam.name)) nameIds.add(nameParam.name.text);
  const { emitted } = collectExistingThemeTexts(
    fn.body,
    {
      nameIds,
      strEnv: new Map(),
      constStrings: new Map(constStrings),
      constSets: new Map(constSets),
      moduleStrings: constStrings,
      moduleSets: constSets,
    },
    functions,
    new Set(["existingTheme"]),
  );
  return emitted.some((text) => NEW_THEME_HINT.test(text))
    ? ["existingTheme emits 'ardia theme new' when name === 'none'"]
    : [];
}

test("themeNew refuses none before writing and existingTheme omits theme new suggestion for none (#20680)", () => {
  const source = read(THEME_CLI);
  assert.deepEqual(checkThemeNew(source), []);
  assert.deepEqual(checkExistingTheme(source), []);
});

test("the theme-named-none invariant catches broken fixtures and accepts valid guards (#20680)", () => {
  const wrapThemeNew = (body, extra = "") => `
${extra}
function themeNew(args: Args, where: Places, io: Io): number {
  const name = args["name"] as string;
  files.checkThemeName(name);
${body}
  return 0;
}
`;

  const wrapExistingTheme = (body, extra = "") => `
${extra}
function existingTheme(where: Places, name: string): string {
  files.checkThemeName(name);
  const path = where.theme(name);
${body}
  return path;
}
`;

  const rejectedThemeNew = [
    ["missing guard", "mkdirs(where.themes, true, true); files.writeJson(where.theme(name), {}, false);"],
    ["guard after mkdirs", 'mkdirs(where.themes, true, true); if (name === "none") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);'],
    ["guard after writeJson", 'files.writeJson(where.theme(name), {}, false); if (name === "none") throw new ConfigError("bad");'],
    ["inverted !==", 'if (name !== "none") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);'],
    ["wrong literal", 'if (name === "default") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);'],
    ["&& gated guard", 'const sourceName = args["source"] as string | undefined; if (name === "none" && sourceName !== undefined) throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);'],
    ["complain without exit", 'if (name === "none") io.complain("bad"); files.writeJson(where.theme(name), {}, false);'],
    ["return 0", 'if (name === "none") return 0; files.writeJson(where.theme(name), {}, false);'],
    ["wrong variable", 'const sourceName = args["source"] as string | undefined; if (sourceName === "none") throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);'],
    ["guard only inside catch", 'try { files.readObject(where.theme(name), name); } catch { if (name === "none") throw new ConfigError("bad"); } files.writeJson(where.theme(name), {}, false);'],
    ["guard thrown inside try swallowed by catch", 'try { if (name === "none") throw new ConfigError("bad"); } catch { io.complain("ignored"); } files.writeJson(where.theme(name), {}, false);'],
    ["missing themeNew", "function other(): number { return 0; }"],
  ];

  for (const [label, fixture] of rejectedThemeNew) {
    const source = label === "missing themeNew" ? fixture : wrapThemeNew(fixture);
    assert.ok(checkThemeNew(source).length > 0, `expected checkThemeNew rejection for: ${label}`);
  }

  const acceptedThemeNew = [
    ["baseline guard", wrapThemeNew('if (name === "none") throw new ConfigError("bad"); mkdirs(where.themes, true, true); files.writeJson(where.theme(name), {}, false);')],
    ["reversed literal", wrapThemeNew('if ("none" === name) throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["return 1", wrapThemeNew('if (name === "none") return 1; files.writeJson(where.theme(name), {}, false);')],
    ["else throw", wrapThemeNew('if (name !== "none") { files.writeJson(where.theme(name), {}, false); } else { throw new ConfigError("bad"); }')],
    ["Set.has", wrapThemeNew('const RESERVED = new Set(["none"]); if (RESERVED.has(name)) throw new ConfigError("bad"); files.writeJson(where.theme(name), {}, false);')],
    ["local helper", wrapThemeNew('refuseReserved(name); files.writeJson(where.theme(name), {}, false);', 'function refuseReserved(themeName: string): void { if (themeName === "none") throw new ConfigError("bad"); }')],
    ["switch case", wrapThemeNew('switch (name) { case "none": throw new ConfigError("bad"); } files.writeJson(where.theme(name), {}, false);')],
  ];

  for (const [label, source] of acceptedThemeNew) {
    assert.deepEqual(checkThemeNew(source), [], `expected checkThemeNew acceptance for: ${label}`);
  }

  const rejectedExistingTheme = [
    ["unconditional hint", 'if (!exists(path)) throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`);'],
    ["inverted === ternary", 'if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "none" ? ` (ardia theme new ${name} makes one)` : ""}`);'],
    ["inverted !== ternary", 'if (!exists(path)) throw new ConfigError(`no theme named ${name}${name !== "none" ? "" : ` (ardia theme new ${name} makes one)`}`);'],
    ["wrong name in ternary", 'if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "default" ? "" : ` (ardia theme new ${name} makes one)`}`);'],
    ["unrelated condition in ternary", 'if (!exists(path)) throw new ConfigError(`no theme named ${name}${exists(path) ? "" : ` (ardia theme new ${name} makes one)`}`);'],
    ["unconditional const hint", 'const hint = ` (ardia theme new ${name} makes one)`; if (!exists(path)) throw new ConfigError(`no theme named ${name}${hint}`);'],
    ["split + concatenation", 'if (!exists(path)) throw new ConfigError("no theme named " + name + " (ardia theme " + "new " + name + " makes one)");'],
    ["non-terminating if", 'if (name === "none") { where.show(path); } if (!exists(path)) throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`);'],
    ["&& gated hint", 'if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "none" && ` (ardia theme new ${name} makes one)`}`);'],
    ["missing existingTheme", "function other(): string { return ''; }"],
  ];

  for (const [label, fixture] of rejectedExistingTheme) {
    const source = label === "missing existingTheme" ? fixture : wrapExistingTheme(fixture);
    assert.ok(checkExistingTheme(source).length > 0, `expected checkExistingTheme rejection for: ${label}`);
  }

  const acceptedExistingTheme = [
    ["baseline === ternary", wrapExistingTheme('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name === "none" ? "" : ` (ardia theme new ${name} makes one)`}`);')],
    ["!== ternary", wrapExistingTheme('if (!exists(path)) throw new ConfigError(`no theme named ${name}${name !== "none" ? ` (ardia theme new ${name} makes one)` : ""}`);')],
    ["const ternary hint", wrapExistingTheme('const hint = name === "none" ? "" : ` (ardia theme new ${name} makes one)`; if (!exists(path)) throw new ConfigError(`no theme named ${name}${hint}`);')],
    ["let assigned when not none", wrapExistingTheme('let hint = ""; if (name !== "none") hint = ` (ardia theme new ${name} makes one)`; if (!exists(path)) throw new ConfigError(`no theme named ${name}${hint}`);')],
    ["early throw for none", wrapExistingTheme('if (!exists(path)) { if (name === "none") throw new ConfigError(`no theme named ${name}`); throw new ConfigError(`no theme named ${name} (ardia theme new ${name} makes one)`); }')],
    ["const only used when not none", wrapExistingTheme('if (!exists(path)) { if (name === "none") throw new ConfigError(`no theme named ${name}`); throw new ConfigError(`no theme named ${name}${NEW_HINT}`); }', 'const NEW_HINT = " (ardia theme new NAME makes one)";')],
  ];

  for (const [label, source] of acceptedExistingTheme) {
    assert.deepEqual(checkExistingTheme(source), [], `expected checkExistingTheme acceptance for: ${label}`);
  }
});
