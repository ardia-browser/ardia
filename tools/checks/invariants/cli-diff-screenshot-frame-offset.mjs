import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const MEDIA_COMMANDS_FILE = "plugins/cli/ts/src/browse/media/commands.ts";
const FRAME_OFFSET_MODULES = new Set(["../state/offsets.ts", "../state/frames.ts"]);
const NUMERIC_WRAPPERS = new Set(["rawFloat", "num", "Number"]);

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

function isMemberAccess(node, objectName, propName) {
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

function isIndexAccess(node, tupleVars, index) {
  const inner = unwrap(node);
  return Boolean(
    inner &&
      ts.isElementAccessExpression(inner) &&
      ts.isIdentifier(unwrap(inner.expression)) &&
      tupleVars.has(unwrap(inner.expression).text) &&
      numberValue(inner.argumentExpression) === index,
  );
}

function walk(node, visit) {
  if (!node) return;
  visit(node);
  ts.forEachChild(node, (child) => walk(child, visit));
}

function findFunction(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) {
      return stmt;
    }
  }
  return null;
}

function resolveFrameOffsetImport(sf) {
  const locals = new Set();
  for (const stmt of sf.statements) {
    if (!ts.isImportDeclaration(stmt) || stmt.importClause?.isTypeOnly) continue;
    const mod = stringText(stmt.moduleSpecifier);
    if (!mod || !FRAME_OFFSET_MODULES.has(mod)) continue;
    const bindings = stmt.importClause?.namedBindings;
    if (!bindings || !ts.isNamedImports(bindings)) continue;
    for (const el of bindings.elements) {
      if (el.isTypeOnly) continue;
      const imported = el.propertyName ? el.propertyName.text : el.name.text;
      if (imported === "frameOffset") locals.add(el.name.text);
    }
  }
  return locals;
}

function collectTopLevelShadowedNames(sf, names) {
  const shadowed = new Set();
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name && names.has(stmt.name.text)) {
      shadowed.add(stmt.name.text);
    }
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (ts.isIdentifier(decl.name) && names.has(decl.name.text)) shadowed.add(decl.name.text);
      }
    }
  }
  return shadowed;
}

function patternContainsIdent(pattern, identName) {
  if (!pattern) return false;
  if (ts.isIdentifier(pattern)) return pattern.text === identName;
  if (ts.isArrayBindingPattern(pattern)) {
    return pattern.elements.some((el) => ts.isBindingElement(el) && patternContainsIdent(el.name, identName));
  }
  if (ts.isObjectBindingPattern(pattern)) {
    return pattern.elements.some((el) => patternContainsIdent(el.name, identName));
  }
  if (ts.isArrayLiteralExpression(pattern)) {
    return pattern.elements.some((el) => patternContainsIdent(unwrap(el), identName));
  }
  if (ts.isObjectLiteralExpression(pattern)) {
    return pattern.properties.some((prop) => {
      if (ts.isShorthandPropertyAssignment(prop)) return prop.name.text === identName;
      if (ts.isPropertyAssignment(prop)) return patternContainsIdent(unwrap(prop.initializer), identName);
      if (ts.isSpreadAssignment(prop)) return patternContainsIdent(unwrap(prop.expression), identName);
      return false;
    });
  }
  if (ts.isSpreadElement(pattern)) return patternContainsIdent(unwrap(pattern.expression), identName);
  return false;
}

function isAssignedTo(rootNode, identName) {
  let assigned = false;
  walk(rootNode, (node) => {
    if (assigned) return;
    if (
      ts.isBinaryExpression(node) &&
      node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment &&
      node.operatorToken.kind <= ts.SyntaxKind.LastAssignment &&
      patternContainsIdent(unwrap(node.left), identName)
    ) {
      assigned = true;
    } else if (
      ts.isPrefixUnaryExpression(node) &&
      (node.operator === ts.SyntaxKind.PlusPlusToken || node.operator === ts.SyntaxKind.MinusMinusToken) &&
      isIdent(node.operand, identName)
    ) {
      assigned = true;
    } else if (ts.isPostfixUnaryExpression(node) && isIdent(node.operand, identName)) {
      assigned = true;
    }
  });
  return assigned;
}

function isLocalShadowedInFn(fnBody, names) {
  const shadowed = new Set();
  walk(fnBody, (node) => {
    if (ts.isFunctionDeclaration(node) && node.name && names.has(node.name.text)) {
      shadowed.add(node.name.text);
    }
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && names.has(node.name.text)) {
      shadowed.add(node.name.text);
    }
  });
  return shadowed;
}

function isPromiseAllCall(node) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  return isMemberAccess(call.expression, "Promise", "all");
}

function isAwaitedCall(node) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isAwaitExpression(inner));
}

function isSelectorRead(node, optionsName, selectorLocals) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (isMemberAccess(expr, optionsName, "selector")) return true;
  if (ts.isIdentifier(expr) && selectorLocals.has(expr.text)) return true;
  return false;
}

function parseOptionsName(fnBody) {
  for (const stmt of fnBody.statements) {
    if (!ts.isVariableStatement(stmt)) continue;
    for (const decl of stmt.declarationList.declarations) {
      const init = unwrap(decl.initializer);
      if (!init || !ts.isCallExpression(init) || !isIdent(init.expression, "parse")) continue;
      if (ts.isArrayBindingPattern(decl.name) && decl.name.elements.length >= 1) {
        const first = decl.name.elements[0];
        if (ts.isBindingElement(first) && ts.isIdentifier(first.name)) return first.name.text;
      }
    }
  }
  return "options";
}

function statementsOf(node) {
  if (!node) return [];
  return ts.isBlock(node) ? [...node.statements] : [node];
}

function isFrameExpr(node, elementVar, frameLocals) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (elementVar && isMemberAccess(inner, elementVar, "frame")) return true;
  if (ts.isIdentifier(inner) && frameLocals.has(inner.text)) return true;
  return false;
}

function isFrameOffsetCall(node, frameOffsetNames, pageVar, elementVar, frameLocals) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 2) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isIdentifier(callee) || !frameOffsetNames.has(callee.text)) return false;
  if (!pageVar || !elementVar) return false;
  return isIdent(call.arguments[0], pageVar) && isFrameExpr(call.arguments[1], elementVar, frameLocals);
}

function isRectCall(node, pageVar, elementVar) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 2) return false;
  if (!isIdent(call.expression, "rect")) return false;
  if (!pageVar || !elementVar) return false;
  return isIdent(call.arguments[0], pageVar) && isIdent(call.arguments[1], elementVar);
}

function isLocateCall(node) {
  const inner = unwrap(node);
  if (!inner || !ts.isAwaitExpression(inner)) return false;
  const call = unwrap(inner.expression);
  if (!call || !ts.isCallExpression(call) || call.arguments.length < 1) return false;
  const callee = unwrap(call.expression);
  if (!callee || !ts.isPropertyAccessExpression(callee) || callee.name.text !== "locate") return false;
  const receiver = unwrap(callee.expression);
  return Boolean(receiver && ts.isPropertyAccessExpression(receiver) && receiver.name.text === "state");
}

function isSessionForCall(node, pageVar, elementVar, frameLocals) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length !== 1) return false;
  if (!pageVar || !elementVar) return false;
  if (!isMemberAccess(call.expression, pageVar, "sessionFor")) return false;
  return isFrameExpr(call.arguments[0], elementVar, frameLocals);
}

function isSessionExpr(node, pageVar, elementVar, frameLocals, sessionLocals) {
  const inner = unwrap(node);
  if (!inner) return false;
  if (isSessionForCall(inner, pageVar, elementVar, frameLocals)) return true;
  return ts.isIdentifier(inner) && sessionLocals.has(inner.text);
}

function isScrollIntoViewSendCall(node, pageVar) {
  const call = unwrap(node);
  if (!call || !ts.isCallExpression(call) || call.arguments.length < 1) return false;
  if (!pageVar || !isMemberAccess(call.expression, pageVar, "send")) return false;
  return stringText(call.arguments[0]) === "DOM.scrollIntoViewIfNeeded";
}

function checkScrollIntoViewCall(call, awaited, state, problems) {
  if (!awaited) {
    problems.push("diffScreenshot must await DOM.scrollIntoViewIfNeeded");
    return;
  }
  if (state.measured || state.frameOffsetBound || state.clipAssigned) {
    problems.push("diffScreenshot must scroll element into view before measuring rect, frameOffset, or clip");
  }
  if (call.arguments.length < 2) {
    problems.push("DOM.scrollIntoViewIfNeeded must pass { backendNodeId: element.backendId }");
    return;
  }
  const paramsArg = unwrap(call.arguments[1]);
  if (!paramsArg || !ts.isObjectLiteralExpression(paramsArg)) {
    problems.push("DOM.scrollIntoViewIfNeeded must pass an object literal with backendNodeId");
    return;
  }
  const paramsProps = objectProps(paramsArg);
  const backendExpr = paramsProps.get("backendNodeId");
  if (!backendExpr || !state.elementVar || !isMemberAccess(backendExpr, state.elementVar, "backendId")) {
    problems.push("DOM.scrollIntoViewIfNeeded must pass element.backendId as backendNodeId");
    return;
  }
  if (call.arguments.length < 3) {
    problems.push("DOM.scrollIntoViewIfNeeded must pass { session: page.sessionFor(element.frame) }");
    return;
  }
  const optionsArg = unwrap(call.arguments[2]);
  if (!optionsArg || !ts.isObjectLiteralExpression(optionsArg)) {
    problems.push("DOM.scrollIntoViewIfNeeded must pass an options object with session");
    return;
  }
  const sessionExpr = objectProps(optionsArg).get("session");
  if (!sessionExpr || !isSessionExpr(sessionExpr, state.pageVar, state.elementVar, state.frameLocals, state.sessionLocals)) {
    problems.push("DOM.scrollIntoViewIfNeeded must use page.sessionFor(element.frame) as session");
    return;
  }
  if (!state.measured && !state.frameOffsetBound && !state.clipAssigned) {
    state.scrolledIntoView = true;
  }
}

function pairNamesFromPattern(pattern) {
  if (ts.isArrayBindingPattern(pattern)) {
    if (pattern.elements.length < 2) return null;
    const first = pattern.elements[0];
    const second = pattern.elements[1];
    if (!ts.isBindingElement(first) || first.dotDotDotToken || !ts.isIdentifier(first.name)) return null;
    if (!ts.isBindingElement(second) || second.dotDotDotToken || !ts.isIdentifier(second.name)) return null;
    return [first.name.text, second.name.text];
  }
  if (ts.isArrayLiteralExpression(pattern)) {
    if (pattern.elements.length < 2) return null;
    const first = unwrap(pattern.elements[0]);
    const second = unwrap(pattern.elements[1]);
    if (!ts.isIdentifier(first) || !ts.isIdentifier(second)) return null;
    return [first.text, second.text];
  }
  return null;
}

function recordOffsetBinding(pattern, fnBody, state, problems) {
  const pair = pairNamesFromPattern(pattern);
  if (pair) {
    const [oxName, oyName] = pair;
    if (isAssignedTo(fnBody, oxName)) problems.push(`frame offset x variable "${oxName}" must not be reassigned`);
    else state.oxVars.add(oxName);
    if (isAssignedTo(fnBody, oyName)) problems.push(`frame offset y variable "${oyName}" must not be reassigned`);
    else state.oyVars.add(oyName);
    state.frameOffsetBound = true;
    return;
  }
  if (ts.isIdentifier(pattern)) {
    const name = pattern.text;
    if (isAssignedTo(fnBody, name)) problems.push(`frame offset variable "${name}" must not be reassigned`);
    else state.offsetTupleVars.add(name);
    state.frameOffsetBound = true;
  }
}

function bindingElementsWithoutLeadingSpread(pattern) {
  if (ts.isArrayBindingPattern(pattern)) return pattern.elements;
  if (ts.isArrayLiteralExpression(pattern)) return pattern.elements;
  return null;
}

function isSpreadOrRest(el) {
  if (ts.isBindingElement(el)) return Boolean(el.dotDotDotToken);
  return ts.isSpreadElement(el);
}

function targetOfBindingElement(el) {
  if (ts.isOmittedExpression(el)) return null;
  if (ts.isBindingElement(el)) return el.name;
  return unwrap(el);
}

function unwrapNumeric(node) {
  let current = unwrap(node);
  while (current) {
    if (
      ts.isCallExpression(current) &&
      current.arguments.length === 1 &&
      ts.isIdentifier(unwrap(current.expression)) &&
      NUMERIC_WRAPPERS.has(unwrap(current.expression).text)
    ) {
      current = unwrap(current.arguments[0]);
      continue;
    }
    break;
  }
  return current;
}

function isOffsetAxisRef(node, axis, state) {
  const inner = unwrapNumeric(node);
  if (!inner) return false;
  if (axis === "x") {
    if (ts.isIdentifier(inner) && state.oxVars.has(inner.text)) return true;
    return isIndexAccess(inner, state.offsetTupleVars, 0);
  }
  if (ts.isIdentifier(inner) && state.oyVars.has(inner.text)) return true;
  return isIndexAccess(inner, state.offsetTupleVars, 1);
}

function positiveAdditiveTerms(node, scalarLocals, visited = new Set()) {
  const inner = unwrapNumeric(node);
  if (!inner) return [];
  if (ts.isIdentifier(inner) && scalarLocals.has(inner.text) && !visited.has(inner.text)) {
    const next = new Set(visited);
    next.add(inner.text);
    return positiveAdditiveTerms(scalarLocals.get(inner.text), scalarLocals, next);
  }
  if (ts.isPrefixUnaryExpression(inner) && inner.operator === ts.SyntaxKind.PlusToken) {
    return positiveAdditiveTerms(inner.operand, scalarLocals, visited);
  }
  if (ts.isBinaryExpression(inner)) {
    if (inner.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      return [
        ...positiveAdditiveTerms(inner.left, scalarLocals, visited),
        ...positiveAdditiveTerms(inner.right, scalarLocals, visited),
      ];
    }
    if (inner.operatorToken.kind === ts.SyntaxKind.MinusToken) {
      return positiveAdditiveTerms(inner.left, scalarLocals, visited);
    }
    return [];
  }
  return [inner];
}

function containsOffsetRef(node, axis, state, scalarLocals, visited = new Set()) {
  let found = false;
  const visit = (cur) => {
    if (!cur || found) return;
    const inner = unwrap(cur);
    if (!inner) return;
    if (isOffsetAxisRef(inner, axis, state)) {
      found = true;
      return;
    }
    if (ts.isIdentifier(inner) && scalarLocals.has(inner.text) && !visited.has(inner.text)) {
      visited.add(inner.text);
      visit(scalarLocals.get(inner.text));
      visited.delete(inner.text);
      return;
    }
    ts.forEachChild(inner, visit);
  };
  visit(node);
  return found;
}

function hasNegativeOffsetRef(node, axis, state, scalarLocals, sign = 1, visited = new Set()) {
  const inner = unwrapNumeric(node);
  if (!inner) return false;
  if (isOffsetAxisRef(inner, axis, state)) return sign === -1;
  if (ts.isIdentifier(inner) && scalarLocals.has(inner.text) && !visited.has(inner.text)) {
    const next = new Set(visited);
    next.add(inner.text);
    return hasNegativeOffsetRef(scalarLocals.get(inner.text), axis, state, scalarLocals, sign, next);
  }
  if (ts.isPrefixUnaryExpression(inner)) {
    if (inner.operator === ts.SyntaxKind.PlusToken) return hasNegativeOffsetRef(inner.operand, axis, state, scalarLocals, sign, visited);
    if (inner.operator === ts.SyntaxKind.MinusToken) return hasNegativeOffsetRef(inner.operand, axis, state, scalarLocals, sign === null ? null : -sign, visited);
    return false;
  }
  if (ts.isBinaryExpression(inner)) {
    if (inner.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      return (
        hasNegativeOffsetRef(inner.left, axis, state, scalarLocals, sign, visited) ||
        hasNegativeOffsetRef(inner.right, axis, state, scalarLocals, sign, visited)
      );
    }
    if (inner.operatorToken.kind === ts.SyntaxKind.MinusToken) {
      return (
        hasNegativeOffsetRef(inner.left, axis, state, scalarLocals, sign, visited) ||
        hasNegativeOffsetRef(inner.right, axis, state, scalarLocals, sign === null ? null : -sign, visited)
      );
    }
  }
  let nested = false;
  ts.forEachChild(inner, (child) => {
    if (!nested && hasNegativeOffsetRef(child, axis, state, scalarLocals, null, visited)) nested = true;
  });
  return nested;
}

function objectProps(obj) {
  const out = new Map();
  for (const prop of obj.properties) {
    if (ts.isShorthandPropertyAssignment(prop)) {
      out.set(prop.name.text, prop.name);
    } else if (ts.isPropertyAssignment(prop)) {
      const key = ts.isIdentifier(prop.name) ? prop.name.text : stringText(prop.name);
      if (key) out.set(key, prop.initializer);
    }
  }
  return out;
}

function findSelectorBlock(fnBody, optionsName) {
  const selectorLocals = new Set();
  for (const stmt of fnBody.statements) {
    if (ts.isVariableStatement(stmt)) {
      for (const decl of stmt.declarationList.declarations) {
        if (
          ts.isIdentifier(decl.name) &&
          decl.initializer &&
          (stmt.declarationList.flags & ts.NodeFlags.Const) !== 0 &&
          isMemberAccess(decl.initializer, optionsName, "selector") &&
          !isAssignedTo(fnBody, decl.name.text)
        ) {
          selectorLocals.add(decl.name.text);
        }
      }
    }
    if (!ts.isIfStatement(stmt)) continue;
    if (!isSelectorRead(stmt.expression, optionsName, selectorLocals)) continue;
    const body = statementsOf(stmt.thenStatement);
    let hasClip = false;
    walk(stmt.thenStatement, (node) => {
      if (
        ts.isBinaryExpression(node) &&
        node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        isIdent(node.left, "clip") &&
        ts.isObjectLiteralExpression(unwrap(node.right))
      ) {
        hasClip = true;
      }
      if (
        ts.isVariableDeclaration(node) &&
        isIdent(node.name, "clip") &&
        node.initializer &&
        ts.isObjectLiteralExpression(unwrap(node.initializer))
      ) {
        hasClip = true;
      }
    });
    if (hasClip) return body;
  }
  return null;
}

function inspectBinding(pattern, init, fnBody, frameOffsetNames, state, problems) {
  if (!init) return;
  if (isLocateCall(init)) {
    const pair = pairNamesFromPattern(pattern);
    if (pair) {
      state.pageVar = pair[0];
      state.elementVar = pair[1];
    }
    return;
  }
  if (isScrollIntoViewSendCall(init, state.pageVar)) {
    checkScrollIntoViewCall(unwrap(init), false, state, problems);
    return;
  }
  if (isFrameOffsetCall(init, frameOffsetNames, state.pageVar, state.elementVar, state.frameLocals)) {
    state.measured = true;
    problems.push("frameOffset(page, element.frame) must be awaited");
    return;
  }
  if (isAwaitedCall(init)) {
    const awaited = unwrap(init.expression);
    if (isScrollIntoViewSendCall(awaited, state.pageVar)) {
      checkScrollIntoViewCall(awaited, true, state, problems);
      return;
    }
    if (isFrameOffsetCall(awaited, frameOffsetNames, state.pageVar, state.elementVar, state.frameLocals)) {
      state.measured = true;
      recordOffsetBinding(pattern, fnBody, state, problems);
      return;
    }
    if (isPromiseAllCall(awaited)) {
      const arrayArg = unwrap(awaited.arguments[0]);
      if (!arrayArg || !ts.isArrayLiteralExpression(arrayArg)) return;
      const targets = bindingElementsWithoutLeadingSpread(pattern);
      for (let idx = 0; idx < arrayArg.elements.length; idx += 1) {
        const elem = unwrap(arrayArg.elements[idx]);
        if (isSpreadOrRest(arrayArg.elements[idx])) break;
        if (isRectCall(elem, state.pageVar, state.elementVar)) {
          state.rectCalled = true;
          state.measured = true;
        }
        if (isFrameOffsetCall(elem, frameOffsetNames, state.pageVar, state.elementVar, state.frameLocals)) {
          state.measured = true;
          if (!targets || idx >= targets.length) {
            problems.push("Promise.all result destructuring omits the frameOffset element");
            return;
          }
          let spreadBefore = false;
          for (let j = 0; j <= idx; j += 1) {
            if (isSpreadOrRest(targets[j])) spreadBefore = true;
          }
          if (spreadBefore) {
            problems.push("Promise.all destructuring for frameOffset must not use spread/rest before it");
            return;
          }
          const target = targetOfBindingElement(targets[idx]);
          if (!target) {
            problems.push("Promise.all result destructuring skips the frameOffset element");
            return;
          }
          recordOffsetBinding(target, fnBody, state, problems);
        }
      }
      return;
    }
  }
  if (ts.isIdentifier(unwrap(init)) && state.offsetTupleVars.has(unwrap(init).text)) {
    const pair = pairNamesFromPattern(pattern);
    if (pair) {
      const [oxName, oyName] = pair;
      if (isAssignedTo(fnBody, oxName)) problems.push(`frame offset x variable "${oxName}" must not be reassigned`);
      else state.oxVars.add(oxName);
      if (isAssignedTo(fnBody, oyName)) problems.push(`frame offset y variable "${oyName}" must not be reassigned`);
      else state.oyVars.add(oyName);
    }
  }
  if (ts.isIdentifier(pattern)) {
    if (isIndexAccess(init, state.offsetTupleVars, 0)) {
      if (isAssignedTo(fnBody, pattern.text)) problems.push(`frame offset x variable "${pattern.text}" must not be reassigned`);
      else state.oxVars.add(pattern.text);
    } else if (isIndexAccess(init, state.offsetTupleVars, 1)) {
      if (isAssignedTo(fnBody, pattern.text)) problems.push(`frame offset y variable "${pattern.text}" must not be reassigned`);
      else state.oyVars.add(pattern.text);
    }
  }
  if (isRectCall(init, state.pageVar, state.elementVar) || (isAwaitedCall(init) && isRectCall(unwrap(init.expression), state.pageVar, state.elementVar))) {
    state.rectCalled = true;
    state.measured = true;
  }
}

function checkClipObject(obj, state, problems) {
  state.clipAssigned = true;
  if (!state.frameOffsetBound) {
    problems.push("diffScreenshot must await frameOffset(page, element.frame) before constructing clip");
    return;
  }
  const props = objectProps(obj);
  const xExpr = props.get("x");
  const yExpr = props.get("y");
  if (!xExpr || !yExpr) {
    problems.push("diffScreenshot clip must define both x and y");
    return;
  }
  const xTerms = positiveAdditiveTerms(xExpr, state.scalarLocals);
  const yTerms = positiveAdditiveTerms(yExpr, state.scalarLocals);
  if (!xTerms.some((term) => isOffsetAxisRef(term, "x", state))) {
    problems.push("diffScreenshot clip.x must add the x component of frameOffset(page, element.frame)");
  }
  if (containsOffsetRef(xExpr, "y", state, state.scalarLocals)) {
    problems.push("diffScreenshot clip.x must not reference the y component of frameOffset");
  }
  if (hasNegativeOffsetRef(xExpr, "x", state, state.scalarLocals)) {
    problems.push("diffScreenshot clip.x must not subtract or negate the x component of frameOffset");
  }
  if (!yTerms.some((term) => isOffsetAxisRef(term, "y", state))) {
    problems.push("diffScreenshot clip.y must add the y component of frameOffset(page, element.frame)");
  }
  if (containsOffsetRef(yExpr, "x", state, state.scalarLocals)) {
    problems.push("diffScreenshot clip.y must not reference the x component of frameOffset");
  }
  if (hasNegativeOffsetRef(yExpr, "y", state, state.scalarLocals)) {
    problems.push("diffScreenshot clip.y must not subtract or negate the y component of frameOffset");
  }
}

function checkDiffScreenshotFrameOffset(source) {
  const sf = ts.createSourceFile(`/${MEDIA_COMMANDS_FILE}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const importedNames = resolveFrameOffsetImport(sf);
  if (importedNames.size === 0) {
    return ["missing frameOffset import from ../state/offsets.ts or ../state/frames.ts"];
  }
  const topShadowed = collectTopLevelShadowedNames(sf, importedNames);
  const usableImports = new Set([...importedNames].filter((name) => !topShadowed.has(name)));
  if (usableImports.size === 0) {
    return ["imported frameOffset is shadowed at module scope"];
  }
  const fn = findFunction(sf, "diffScreenshot");
  if (!fn) return ["missing top-level diffScreenshot function"];
  const fnShadowed = isLocalShadowedInFn(fn.body, usableImports);
  const frameOffsetNames = new Set([...usableImports].filter((name) => !fnShadowed.has(name)));
  if (frameOffsetNames.size === 0) {
    return ["imported frameOffset is shadowed inside diffScreenshot"];
  }
  const optionsName = parseOptionsName(fn.body);
  const selectorStmts = findSelectorBlock(fn.body, optionsName);
  if (!selectorStmts) return ["missing options.selector branch constructing clip in diffScreenshot"];
  let callsCapturePng = false;
  walk(fn.body, (node) => {
    if (ts.isCallExpression(node) && isIdent(node.expression, "capturePng")) callsCapturePng = true;
  });
  const problems = [];
  if (!callsCapturePng) problems.push("diffScreenshot must call capturePng");
  const state = {
    pageVar: null,
    elementVar: null,
    frameLocals: new Set(),
    sessionLocals: new Set(),
    oxVars: new Set(),
    oyVars: new Set(),
    offsetTupleVars: new Set(),
    scalarLocals: new Map(),
    scrolledIntoView: false,
    measured: false,
    frameOffsetBound: false,
    rectCalled: false,
    clipAssigned: false,
  };
  for (const stmt of selectorStmts) {
    if (ts.isVariableStatement(stmt)) {
      const isConst = (stmt.declarationList.flags & ts.NodeFlags.Const) !== 0;
      for (const decl of stmt.declarationList.declarations) {
        if (isConst && ts.isIdentifier(decl.name) && decl.initializer) {
          if (state.elementVar && isMemberAccess(decl.initializer, state.elementVar, "frame") && !isAssignedTo(fn.body, decl.name.text)) {
            state.frameLocals.add(decl.name.text);
          }
          if (isSessionForCall(decl.initializer, state.pageVar, state.elementVar, state.frameLocals) && !isAssignedTo(fn.body, decl.name.text)) {
            state.sessionLocals.add(decl.name.text);
          }
          if (!isAssignedTo(fn.body, decl.name.text)) {
            state.scalarLocals.set(decl.name.text, decl.initializer);
          }
        }
        inspectBinding(decl.name, decl.initializer, fn.body, frameOffsetNames, state, problems);
        if (isIdent(decl.name, "clip") && decl.initializer && ts.isObjectLiteralExpression(unwrap(decl.initializer))) {
          checkClipObject(unwrap(decl.initializer), state, problems);
        }
      }
      continue;
    }
    if (ts.isExpressionStatement(stmt)) {
      const expr = unwrap(stmt.expression);
      if (isAwaitedCall(expr) && isScrollIntoViewSendCall(unwrap(expr.expression), state.pageVar)) {
        checkScrollIntoViewCall(unwrap(expr.expression), true, state, problems);
      } else if (isScrollIntoViewSendCall(expr, state.pageVar)) {
        checkScrollIntoViewCall(expr, false, state, problems);
      } else if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
        const left = unwrap(expr.left);
        const right = unwrap(expr.right);
        inspectBinding(left, right, fn.body, frameOffsetNames, state, problems);
        if (isIdent(left, "clip") && ts.isObjectLiteralExpression(right)) {
          checkClipObject(right, state, problems);
        }
      } else if (isRectCall(expr, state.pageVar, state.elementVar)) {
        state.rectCalled = true;
        state.measured = true;
      }
    }
  }
  if (!state.pageVar || !state.elementVar) {
    problems.push("diffScreenshot selector branch must locate [page, element] via state.locate");
  }
  if (!state.scrolledIntoView) {
    problems.push("diffScreenshot selector branch must await DOM.scrollIntoViewIfNeeded before measuring");
  }
  if (!state.rectCalled) {
    problems.push("diffScreenshot selector branch must read rect(page, element)");
  }
  if (!state.clipAssigned) {
    problems.push("diffScreenshot selector branch must assign clip");
  }
  return problems;
}

test("diffScreenshot adds frameOffset(page, element.frame) to clip.x and clip.y (#20681)", () => {
  assert.deepEqual(checkDiffScreenshotFrameOffset(read(MEDIA_COMMANDS_FILE)), []);
});

const FIXTURE = `import { frameOffset } from "../state/offsets.ts";

export async function diffScreenshot(ctx: Ctx, argv: string[]): Promise<Result> {
  const [options] = parse(argv, { "--baseline": "value", "--selector": "value" });
  let page = await ctx.state.page();
  let clip: Clip | null = null;
  if (options["selector"]) {
    let element: Element;
    [page, element] = await ctx.state.locate(options["selector"] as string);
    await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId }, { session: page.sessionFor(element.frame) });
    const [box, [ox, oy], vp] = await Promise.all([rect(page, element), frameOffset(page, element.frame), viewportOf(page)]);
    clip = { x: num(box["x"]) + ox + num(vp["scrollX"]), y: num(box["y"]) + oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };
  }
  const current = await capturePng(page, Boolean(options["full"]), clip, "png", null, 1, true, true);
  return new Result({}, String(current.length));
}
`;

test("diffScreenshot frameOffset invariant rejects regressions and accepts valid refactors", () => {
  assert.deepEqual(checkDiffScreenshotFrameOffset(FIXTURE), []);

  const importLine = 'import { frameOffset } from "../state/offsets.ts";';
  const scrollLine = 'await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId }, { session: page.sessionFor(element.frame) });';
  const fetchLine = "const [box, [ox, oy], vp] = await Promise.all([rect(page, element), frameOffset(page, element.frame), viewportOf(page)]);";
  const clipLine = 'clip = { x: num(box["x"]) + ox + num(vp["scrollX"]), y: num(box["y"]) + oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };';

  const mutations = [
    ["original missing frameOffset", FIXTURE.replace(fetchLine, "const [box, vp] = await Promise.all([rect(page, element), viewportOf(page)]);").replace(clipLine, 'clip = { x: num(box["x"]) + num(vp["scrollX"]), y: num(box["y"]) + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["ox omitted from clip.x", FIXTURE.replace(clipLine, 'clip = { x: num(box["x"]) + num(vp["scrollX"]), y: num(box["y"]) + oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["oy omitted from clip.y", FIXTURE.replace(clipLine, 'clip = { x: num(box["x"]) + ox + num(vp["scrollX"]), y: num(box["y"]) + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["swapped ox and oy", FIXTURE.replace(clipLine, 'clip = { x: num(box["x"]) + oy + num(vp["scrollX"]), y: num(box["y"]) + ox + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["subtracted ox", FIXTURE.replace(clipLine, 'clip = { x: num(box["x"]) - ox + num(vp["scrollX"]), y: num(box["y"]) + oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["subtracted oy", FIXTURE.replace(clipLine, 'clip = { x: num(box["x"]) + ox + num(vp["scrollX"]), y: num(box["y"]) - oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["unary negated ox", FIXTURE.replace(clipLine, 'clip = { x: num(box["x"]) + -ox + num(vp["scrollX"]), y: num(box["y"]) + oy + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["wrong frame arg mainFrame", FIXTURE.replace("frameOffset(page, element.frame)", "frameOffset(page, page.mainFrame)")],
    ["localRootOffset instead of frameOffset", FIXTURE.replace(importLine, 'import { localRootOffset } from "../state/frames.ts";').replace("frameOffset(page, element.frame)", "localRootOffset(page, element.frame)")],
    ["mismatched Promise.all destructuring order", FIXTURE.replace("const [box, [ox, oy], vp] =", "const [[ox, oy], box, vp] =")],
    ["frameOffset called after clip", FIXTURE.replace(`${fetchLine}\n    ${clipLine}`, `const [box, vp] = await Promise.all([rect(page, element), viewportOf(page)]);\n    ${clipLine}\n    const [ox, oy] = await frameOffset(page, element.frame);`)],
    ["missing await on frameOffset", FIXTURE.replace(fetchLine, "const [box, vp] = await Promise.all([rect(page, element), viewportOf(page)]);\n    const [ox, oy] = frameOffset(page, element.frame);")],
    ["ox reassigned before clip", FIXTURE.replace(`${fetchLine}\n    ${clipLine}`, `${fetchLine}\n    ox = 0;\n    ${clipLine}`)],
    ["missing scrollIntoViewIfNeeded", FIXTURE.replace(`${scrollLine}\n    `, "")],
    ["scrollIntoViewIfNeeded after Promise.all", FIXTURE.replace(`${scrollLine}\n    ${fetchLine}`, `${fetchLine}\n    ${scrollLine}`)],
    ["missing await on scrollIntoViewIfNeeded", FIXTURE.replace(scrollLine, 'page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId }, { session: page.sessionFor(element.frame) });')],
    ["scrollIntoViewIfNeeded without session option", FIXTURE.replace(scrollLine, 'await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId });')],
    ["scrollIntoViewIfNeeded with mainFrame session", FIXTURE.replace(scrollLine, 'await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId }, { session: page.sessionFor(page.mainFrame) });')],
    ["scrollIntoViewIfNeeded with wrong backendNodeId", FIXTURE.replace(scrollLine, 'await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: 1 }, { session: page.sessionFor(element.frame) });')],
    ["missing frameOffset import", FIXTURE.replace(importLine, "")],
    ["missing diffScreenshot function", FIXTURE.replace("export async function diffScreenshot", "export async function otherFn")],
  ];

  for (const [label, mutated] of mutations) {
    assert.notEqual(mutated, FIXTURE, `mutation did not change fixture: ${label}`);
    assert.ok(checkDiffScreenshotFrameOffset(mutated).length > 0, `expected invariant failure for: ${label}`);
  }

  const validRefactors = [
    ["sequential await frameOffset", FIXTURE.replace(fetchLine, "const [box, vp] = await Promise.all([rect(page, element), viewportOf(page)]);\n    const [ox, oy] = await frameOffset(page, element.frame);")],
    ["tuple indexing", FIXTURE.replace(fetchLine, "const [box, offset, vp] = await Promise.all([rect(page, element), frameOffset(page, element.frame), viewportOf(page)]);").replace(clipLine, 'clip = { x: num(box["x"]) + offset[0] + num(vp["scrollX"]), y: num(box["y"]) + offset[1] + num(vp["scrollY"]), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["reordered plus terms with rawFloat", FIXTURE.replace(clipLine, 'clip = { x: rawFloat(ox + num(vp["scrollX"]) + num(box["x"])), y: rawFloat(num(vp["scrollY"]) + oy + num(box["y"])), width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["frame local variable", FIXTURE.replace(fetchLine, "const frame = element.frame;\n    const [box, [ox, oy], vp] = await Promise.all([rect(page, element), frameOffset(page, frame), viewportOf(page)]);")],
    ["session local variable", FIXTURE.replace(scrollLine, 'const session = page.sessionFor(element.frame);\n    await page.send("DOM.scrollIntoViewIfNeeded", { backendNodeId: element.backendId }, { session });')],
    ["shorthand x and y locals", FIXTURE.replace(clipLine, 'const x = num(box["x"]) + ox + num(vp["scrollX"]);\n    const y = num(box["y"]) + oy + num(vp["scrollY"]);\n    clip = { x, y, width: num(box["width"]), height: num(box["height"]), scale: 1 };')],
    ["import from frames.ts", FIXTURE.replace(importLine, 'import { frameOffset } from "../state/frames.ts";')],
    ["aliased frameOffset import", FIXTURE.replace(importLine, 'import { frameOffset as getFrameOffset } from "../state/offsets.ts";').replace("frameOffset(page, element.frame)", "getFrameOffset(page, element.frame)")],
  ];

  for (const [label, refactored] of validRefactors) {
    assert.deepEqual(checkDiffScreenshotFrameOffset(refactored), [], `expected valid refactor to pass: ${label}`);
  }
});
