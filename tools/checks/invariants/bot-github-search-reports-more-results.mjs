import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const GITHUB_TOOLS = "apps/bot/src/github.ts";

function parseSource(source) {
  return ts.createSourceFile(GITHUB_TOOLS, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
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

function unwrapBoolean(node) {
  let current = unwrap(node);
  while (current && ts.isCallExpression(current)) {
    const callee = unwrap(current.expression);
    if (!callee || !ts.isIdentifier(callee) || callee.text !== "Boolean" || current.arguments.length !== 1) break;
    current = unwrap(current.arguments[0]);
  }
  return current;
}

function visit(node, fn) {
  fn(node);
  ts.forEachChild(node, (child) => visit(child, fn));
}

function visitShallow(node, fn) {
  fn(node);
  ts.forEachChild(node, (child) => {
    if (ts.isFunctionLike(child) || ts.isClassLike(child)) return;
    visitShallow(child, fn);
  });
}

function containsSearchPath(node) {
  let found = false;
  visit(node, (child) => {
    if (
      (ts.isStringLiteral(child) ||
        ts.isNoSubstitutionTemplateLiteral(child) ||
        ts.isTemplateHead(child) ||
        ts.isTemplateMiddle(child) ||
        ts.isTemplateTail(child)) &&
      child.text.includes("/search/")
    ) {
      found = true;
    }
  });
  return found;
}

function bindingHasName(binding, name) {
  if (ts.isIdentifier(binding)) return binding.text === name;
  if (ts.isObjectBindingPattern(binding) || ts.isArrayBindingPattern(binding)) {
    return binding.elements.some((element) => ts.isBindingElement(element) && bindingHasName(element.name, name));
  }
  return false;
}

function resolveEnclosingConst(refNode, name, boundary) {
  let current = refNode;
  while (current && current !== boundary) {
    const parent = current.parent;
    if (!parent) break;
    if (ts.isBlock(parent) || ts.isCaseClause(parent) || ts.isDefaultClause(parent)) {
      let found = null;
      for (const stmt of parent.statements) {
        if (stmt === current) break;
        if ((ts.isFunctionDeclaration(stmt) || ts.isClassDeclaration(stmt)) && stmt.name?.text === name) {
          found = "shadowed";
          continue;
        }
        if (!ts.isVariableStatement(stmt)) continue;
        const isConst = (stmt.declarationList.flags & ts.NodeFlags.Const) !== 0;
        for (const decl of stmt.declarationList.declarations) {
          if (!bindingHasName(decl.name, name)) continue;
          found = isConst && ts.isIdentifier(decl.name) && decl.initializer ? decl : "shadowed";
        }
      }
      if (found === "shadowed") return null;
      if (found) return found;
    } else if (ts.isCatchClause(parent) && parent.variableDeclaration && bindingHasName(parent.variableDeclaration.name, name)) {
      return null;
    } else if (
      (ts.isForStatement(parent) || ts.isForInStatement(parent) || ts.isForOfStatement(parent)) &&
      parent.initializer &&
      ts.isVariableDeclarationList(parent.initializer) &&
      parent.initializer.declarations.some((decl) => bindingHasName(decl.name, name))
    ) {
      return null;
    }
    current = parent;
  }
  return null;
}

function isNonReferenceIdentifier(node, boundary) {
  const parent = node.parent;
  if (!parent) return false;
  if (ts.isPropertyAccessExpression(parent) && parent.name === node) return true;
  if (
    (ts.isPropertyAssignment(parent) ||
      ts.isMethodDeclaration(parent) ||
      ts.isGetAccessorDeclaration(parent) ||
      ts.isSetAccessorDeclaration(parent)) &&
    parent.name === node
  ) {
    return true;
  }
  if (ts.isBindingElement(parent) && parent.propertyName === node) return true;
  for (let current = parent; current && current !== boundary; current = current.parent) {
    if (ts.isTypeReferenceNode(current) || ts.isTypeQueryNode(current) || ts.isQualifiedName(current)) return true;
  }
  return false;
}

function isUnmutatedReturnAlias(decl, name, boundary) {
  if (!boundary.body) return false;
  let valid = true;
  visit(boundary.body, (node) => {
    if (!valid || !ts.isIdentifier(node) || node.text !== name || node === decl.name) return;
    if (isNonReferenceIdentifier(node, boundary)) return;
    let climbed = node;
    while (
      climbed.parent &&
      (ts.isParenthesizedExpression(climbed.parent) ||
        ts.isAsExpression(climbed.parent) ||
        ts.isNonNullExpression(climbed.parent) ||
        ts.isSatisfiesExpression?.(climbed.parent) ||
        ts.isTypeAssertionExpression?.(climbed.parent))
    ) {
      climbed = climbed.parent;
    }
    if (!climbed.parent || !ts.isReturnStatement(climbed.parent) || climbed.parent.expression !== climbed) {
      valid = false;
    }
  });
  return valid;
}

function isIncompleteFlag(node) {
  const target = unwrapBoolean(node);
  if (!target) return false;
  if (ts.isIdentifier(target)) return target.text === "incomplete_results";
  return (
    ts.isPropertyAccessExpression(target) &&
    ts.isIdentifier(unwrap(target.expression)) &&
    target.name.text === "incomplete_results"
  );
}

function isTotalCount(node) {
  const target = unwrap(node);
  if (!target) return false;
  if (ts.isIdentifier(target)) return target.text === "total_count";
  return (
    ts.isPropertyAccessExpression(target) &&
    ts.isIdentifier(unwrap(target.expression)) &&
    target.name.text === "total_count"
  );
}

function isItemsLength(node) {
  const target = unwrap(node);
  if (!target || !ts.isPropertyAccessExpression(target) || target.name.text !== "length") return false;
  const owner = unwrap(target.expression);
  if (!owner) return false;
  if (ts.isIdentifier(owner)) return owner.text === "items";
  return (
    ts.isPropertyAccessExpression(owner) &&
    ts.isIdentifier(unwrap(owner.expression)) &&
    owner.name.text === "items"
  );
}

function isTotalCountOverflow(node) {
  const target = unwrapBoolean(node);
  if (!target || !ts.isBinaryExpression(target)) return false;
  const kind = target.operatorToken.kind;
  return (
    (kind === ts.SyntaxKind.GreaterThanToken && isTotalCount(target.left) && isItemsLength(target.right)) ||
    (kind === ts.SyntaxKind.LessThanToken && isItemsLength(target.left) && isTotalCount(target.right))
  );
}

function collectOrTerms(node, scopeRef, boundary, depth, out) {
  const expr = unwrapBoolean(node);
  if (!expr) return;
  if (ts.isBinaryExpression(expr) && expr.operatorToken.kind === ts.SyntaxKind.BarBarToken) {
    collectOrTerms(expr.left, scopeRef, boundary, depth, out);
    collectOrTerms(expr.right, scopeRef, boundary, depth, out);
    return;
  }
  if (ts.isIdentifier(expr) && expr.text !== "incomplete_results" && depth < 4) {
    const decl = resolveEnclosingConst(scopeRef, expr.text, boundary);
    if (decl) {
      collectOrTerms(decl.initializer, decl, boundary, depth + 1, out);
      return;
    }
  }
  out.push(expr);
}

function hasCompleteCheck(node, scopeRef, boundary) {
  const terms = [];
  collectOrTerms(node, scopeRef, boundary, 0, terms);
  return terms.some(isIncompleteFlag) && terms.some(isTotalCountOverflow);
}

function propName(prop) {
  if (
    ts.isPropertyAssignment(prop) ||
    ts.isShorthandPropertyAssignment(prop) ||
    ts.isMethodDeclaration(prop) ||
    ts.isGetAccessorDeclaration(prop) ||
    ts.isSetAccessorDeclaration(prop)
  ) {
    if (ts.isIdentifier(prop.name) || ts.isStringLiteral(prop.name)) return prop.name.text;
  }
  return null;
}

function classifyReturnExpr(expr, scopeRef, boundary) {
  const target = unwrap(expr);
  if (!target) return "invalid";
  let obj = null;
  if (ts.isObjectLiteralExpression(target)) {
    obj = target;
  } else if (ts.isIdentifier(target)) {
    const decl = resolveEnclosingConst(scopeRef, target.text, boundary);
    if (!decl || !isUnmutatedReturnAlias(decl, target.text, boundary)) return "invalid";
    const init = unwrap(decl.initializer);
    if (!init || !ts.isObjectLiteralExpression(init)) return "invalid";
    obj = init;
  } else {
    return "invalid";
  }

  let hasError = false;
  let hasResults = false;
  let hasSpreadOrComputed = false;
  let incompleteProp = null;
  let unverifiedAfterIncomplete = false;

  for (const prop of obj.properties) {
    if (ts.isSpreadAssignment(prop)) {
      hasSpreadOrComputed = true;
      if (incompleteProp) unverifiedAfterIncomplete = true;
      continue;
    }
    const name = propName(prop);
    if (name === null) {
      hasSpreadOrComputed = true;
      if (incompleteProp) unverifiedAfterIncomplete = true;
      continue;
    }
    if (name === "error") hasError = true;
    else if (name === "results") hasResults = true;
    else if (name === "incomplete") {
      incompleteProp = prop;
      unverifiedAfterIncomplete = false;
    }
  }

  if (hasError && !hasResults && !incompleteProp && !hasSpreadOrComputed) return "error";
  if (!incompleteProp || unverifiedAfterIncomplete) return "invalid";
  if (ts.isPropertyAssignment(incompleteProp)) {
    return hasCompleteCheck(incompleteProp.initializer, incompleteProp, boundary) ? "valid" : "invalid";
  }
  if (ts.isShorthandPropertyAssignment(incompleteProp)) {
    return hasCompleteCheck(incompleteProp.name, incompleteProp, boundary) ? "valid" : "invalid";
  }
  return "invalid";
}

function searchToolsIn(sf) {
  const found = [];
  visit(sf, (node) => {
    if (!ts.isPropertyAssignment(node) || !ts.isIdentifier(node.name)) return;
    const init = unwrap(node.initializer);
    if (!init || !ts.isCallExpression(init)) return;
    const callee = unwrap(init.expression);
    if (!callee || !ts.isIdentifier(callee) || callee.text !== "tool" || init.arguments.length === 0) return;
    const config = unwrap(init.arguments[0]);
    if (!config || !ts.isObjectLiteralExpression(config) || !containsSearchPath(config)) return;
    found.push({ name: node.name.text, config });
  });
  return found;
}

function innermostSearchHandler(config) {
  let handler = null;
  let smallest = Infinity;
  visit(config, (node) => {
    if (!ts.isFunctionLike(node) || !node.body || !containsSearchPath(node.body)) return;
    const span = node.end - node.pos;
    if (span < smallest) {
      smallest = span;
      handler = node;
    }
  });
  return handler;
}

function missingMoreResultsCheck(source) {
  const sf = parseSource(source);
  return searchToolsIn(sf)
    .filter(({ config }) => {
      const handler = innermostSearchHandler(config);
      if (!handler || !handler.body) return true;
      if (!ts.isBlock(handler.body)) return classifyReturnExpr(handler.body, handler, handler) !== "valid";
      const returns = [];
      visitShallow(handler.body, (node) => {
        if (ts.isReturnStatement(node)) returns.push(node);
      });
      if (returns.length === 0) return true;
      const verdicts = returns.map((ret) => (ret.expression ? classifyReturnExpr(ret.expression, ret, handler) : "invalid"));
      return verdicts.includes("invalid") || !verdicts.includes("valid");
    })
    .map(({ name }) => name);
}

test("the GitHub search guard accepts both flags with || and rejects missing or broken checks", () => {
  const fixture = (body, extra = "") => `export function createTools() {
    return {
      search_github: tool({
        execute: ({ query }) => lookup("search_github", async () => {
          ${body}
        }),
      }),
      read_github: tool({
        execute: ({ number }) => lookup("read_github", async () => {
          const item = await github(\`/repos/org/repo/issues/\${number}\`);
          return { item };
        }),
      }),
      ${extra}
    };
  }`;
  const validBodies = [
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: incomplete_results || total_count > items.length };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: total_count > items.length || incomplete_results };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: Boolean(incomplete_results) || items.length < total_count };`,
    `const data = await github(\`/search/issues?\${p}\`);
     return { results: data.items, incomplete: data.incomplete_results || data.total_count > data.items.length };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     const incomplete = incomplete_results || total_count > items.length;
     return { results: items, incomplete };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     const incomplete = incomplete_results || total_count > items.length;
     if (items.length) {
       return { results: items, incomplete };
     }
     return { results: [], incomplete };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return ({ results: items, incomplete: incomplete_results || total_count > items.length });`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     const result = { results: items, incomplete: incomplete_results || total_count > items.length };
     return result;`,
    `if (!await canSearch()) return { error: "unavailable" };
     const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: incomplete_results || total_count > items.length };`,
  ];
  for (const body of validBodies) {
    assert.deepEqual(missingMoreResultsCheck(fixture(body)), [], body);
  }
  const invalidBodies = [
    `const { items, incomplete_results } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: incomplete_results };`,
    `const { items, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: total_count > items.length };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: incomplete_results && total_count > items.length };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: incomplete_results || total_count >= items.length };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     return { results: items, incomplete: incomplete_results || total_count < items.length };`,
    `const { items } = await github(\`/search/issues?\${p}\`);
     return { results: items };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     const result = buildResult(items);
     if (items.length) return result;
     return { results: items, incomplete: incomplete_results || total_count > items.length };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     if (items.length) return ({ results: items, incomplete: false });
     return { results: items, incomplete: incomplete_results || total_count > items.length };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     const result = { results: items, incomplete: incomplete_results || total_count > items.length };
     result.incomplete = false;
     return result;`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     let incomplete = incomplete_results || total_count > items.length;
     incomplete = false;
     return { results: items, incomplete };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     var incomplete = incomplete_results || total_count > items.length;
     return { results: items, incomplete };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     if (items.length) {
       const incomplete = incomplete_results || total_count > items.length;
     }
     return { results: items, incomplete };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     if (items.length) return { results: items, incomplete };
     const incomplete = incomplete_results || total_count > items.length;
     return { results: items, incomplete };`,
    `const { items, incomplete_results, total_count } = await github(\`/search/issues?\${p}\`);
     const incomplete = incomplete_results || total_count > items.length;
     if (items.length) {
       let incomplete = false;
       return { results: items, incomplete };
     }
     return { results: items, incomplete };`,
  ];
  for (const body of invalidBodies) {
    assert.deepEqual(missingMoreResultsCheck(fixture(body)), ["search_github"], body);
  }
  const sibling = `search_code: tool({
    execute: ({ query }) => lookup("search_code", async () => {
      const { items, incomplete_results } = await github(\`/search/code?\${params}\`);
      return { results: items, incomplete: incomplete_results };
    }),
  }),`;
  assert.deepEqual(missingMoreResultsCheck(fixture(validBodies[0], sibling)), ["search_code"]);
});

test("every GitHub search tool in apps/bot/src/github.ts sets incomplete when total_count exceeds items.length or incomplete_results is true (#20805)", () => {
  const source = read(GITHUB_TOOLS);
  const sf = parseSource(source);
  assert.ok(searchToolsIn(sf).map((entry) => entry.name).includes("search_github"));
  assert.deepEqual(
    missingMoreResultsCheck(source),
    [],
    "GitHub search returns only one page, so incomplete must check incomplete_results || total_count > items.length",
  );
});
