import assert from "node:assert/strict";
import { test } from "node:test";
import { readCode } from "../../../scripts/lib/gpui-source.mjs";

const SEARCH_PATH = /[`'"]\/search\//;

function skipString(text, start) {
  const quote = text[start];
  let i = start + 1;
  while (i < text.length) {
    const ch = text[i];
    if (ch === "\\") {
      i += 2;
      continue;
    }
    if (quote === "`" && ch === "$" && text[i + 1] === "{") {
      i = skipBalanced(text, i + 1, "{", "}");
      continue;
    }
    if (ch === quote) return i + 1;
    i += 1;
  }
  return text.length;
}

function skipBalanced(text, openIndex, openChar, closeChar) {
  let depth = 0;
  let i = openIndex;
  while (i < text.length) {
    const ch = text[i];
    if (ch === "'" || ch === '"' || ch === "`") {
      i = skipString(text, i);
      continue;
    }
    if (ch === openChar) depth += 1;
    else if (ch === closeChar) {
      depth -= 1;
      if (depth === 0) return i + 1;
    }
    i += 1;
  }
  return text.length;
}

function splitTopLevel(text, delimiter) {
  const parts = [];
  let paren = 0;
  let bracket = 0;
  let brace = 0;
  let start = 0;
  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    if (ch === "'" || ch === '"' || ch === "`") {
      i = skipString(text, i);
      continue;
    }
    if (paren === 0 && bracket === 0 && brace === 0 && text.startsWith(delimiter, i)) {
      parts.push(text.slice(start, i));
      i += delimiter.length;
      start = i;
      continue;
    }
    if (ch === "(") paren += 1;
    else if (ch === ")") paren -= 1;
    else if (ch === "[") bracket += 1;
    else if (ch === "]") bracket -= 1;
    else if (ch === "{") brace += 1;
    else if (ch === "}") brace -= 1;
    i += 1;
  }
  parts.push(text.slice(start));
  return parts;
}

function propertyValue(obj, key) {
  for (const raw of splitTopLevel(obj, ",")) {
    const entry = raw.trim();
    if (!entry) continue;
    if (entry === key) return key;
    const match = /^([A-Za-z_$][\w$]*)\s*:\s*([\s\S]+)$/.exec(entry);
    if (match?.[1] === key) return match[2].trim();
  }
  return null;
}

function stripOuter(expr) {
  let current = expr.trim();
  while (current.length > 0) {
    if (current.startsWith("(") && skipBalanced(current, 0, "(", ")") === current.length) {
      current = current.slice(1, -1).trim();
      continue;
    }
    const boolCall = /^Boolean\s*\(/.exec(current);
    if (boolCall && skipBalanced(current, boolCall[0].length - 1, "(", ")") === current.length) {
      current = current.slice(boolCall[0].length, -1).trim();
      continue;
    }
    break;
  }
  return current;
}

function isIncompleteFlag(term) {
  return /^(?:[A-Za-z_$][\w$]*\.)?incomplete_results$/.test(stripOuter(term));
}

function isTotalCountOverflow(term) {
  const inner = stripOuter(term);
  return /^(?:[A-Za-z_$][\w$]*\.)?total_count\s*>\s*(?:[A-Za-z_$][\w$]*\.)?items\.length$/.test(inner) ||
    /^(?:[A-Za-z_$][\w$]*\.)?items\.length\s*<\s*(?:[A-Za-z_$][\w$]*\.)?total_count$/.test(inner);
}

function hasCompleteCheck(expr) {
  if (!expr) return false;
  const terms = splitTopLevel(stripOuter(expr), "||");
  return terms.some(isIncompleteFlag) && terms.some(isTotalCountOverflow);
}

function searchToolsIn(code) {
  const found = [];
  for (const match of code.matchAll(/\b(\w+)\s*:\s*tool\s*\(\s*\{/g)) {
    const open = match.index + match[0].length - 1;
    const end = skipBalanced(code, open, "{", "}");
    const body = code.slice(open + 1, end - 1);
    if (SEARCH_PATH.test(body)) found.push({ name: match[1], body });
  }
  return found;
}

function nonErrorReturns(body) {
  let scope = body;
  let smallest = Infinity;
  for (const match of body.matchAll(/\basync\s*\([^)]*\)\s*=>\s*\{/g)) {
    const open = match.index + match[0].length - 1;
    const end = skipBalanced(body, open, "{", "}");
    const inner = body.slice(open + 1, end - 1);
    if (SEARCH_PATH.test(inner) && end - open < smallest) {
      smallest = end - open;
      scope = inner;
    }
  }
  const returns = [];
  let i = 0;
  while (i < scope.length) {
    const ch = scope[i];
    if (ch === "'" || ch === '"' || ch === "`") {
      i = skipString(scope, i);
      continue;
    }
    if (ch === "(") {
      i = skipBalanced(scope, i, "(", ")");
      continue;
    }
    if (scope.startsWith("return", i) && !/[\w$.]/.test(scope[i - 1] ?? "") && !/[\w$]/.test(scope[i + 6] ?? "")) {
      const rest = /^return\s*\{/.exec(scope.slice(i));
      if (rest) {
        const open = i + rest[0].length - 1;
        const end = skipBalanced(scope, open, "{", "}");
        const obj = scope.slice(open + 1, end - 1);
        if (propertyValue(obj, "error") === null) returns.push(obj);
        i = end;
        continue;
      }
    }
    i += 1;
  }
  return returns;
}

function resolveIncomplete(body, obj) {
  const value = propertyValue(obj, "incomplete");
  if (value === null) return null;
  if (/^[A-Za-z_$][\w$]*$/.test(value)) {
    const declaration = new RegExp(`\\b(?:const|let)\\s+${value}\\s*=\\s*`).exec(body);
    if (declaration) {
      const start = declaration.index + declaration[0].length;
      const rhs = splitTopLevel(body.slice(start), ";")[0];
      return rhs.trim();
    }
  }
  return value;
}

function missingMoreResultsCheck(code) {
  return searchToolsIn(code)
    .filter(({ body }) => {
      const returns = nonErrorReturns(body);
      return returns.length === 0 || returns.some((obj) => !hasCompleteCheck(resolveIncomplete(body, obj)));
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
  const code = readCode("apps/bot/src/github.ts");
  assert.ok(searchToolsIn(code).map((entry) => entry.name).includes("search_github"));
  assert.deepEqual(
    missingMoreResultsCheck(code),
    [],
    "GitHub search returns only one page, so incomplete must check incomplete_results || total_count > items.length",
  );
});
