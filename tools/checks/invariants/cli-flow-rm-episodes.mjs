import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const FLOWS_FILE = "plugins/cli/ts/src/browse/flows/flows.ts";
const RECORD_FILE = "plugins/cli/ts/src/browse/commands/record.ts";
const FLOWRUN_FILE = "plugins/cli/ts/src/browse/flows/flowrun.ts";
const EPISODES_FILE = "plugins/cli/ts/src/browse/flows/episodes.ts";

function parseFile(source, name) {
  return ts.createSourceFile(name, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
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

function isIdent(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isIdentifier(inner) && (name === undefined || inner.text === name));
}

function stringText(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function isEpisodesFileCall(node) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isCallExpression(inner) && isIdent(inner.expression, "episodesFile"));
}

function isJsonTemplate(node) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isTemplateExpression(inner) && inner.templateSpans.at(-1)?.literal.text === ".json");
}

function isCallTo(node, name) {
  const inner = unwrap(node);
  return Boolean(inner && ts.isCallExpression(inner) && isIdent(inner.expression, name));
}

function walk(node, visit) {
  if (!node) return;
  visit(node);
  ts.forEachChild(node, (child) => walk(child, visit));
}

function findFn(sf, name) {
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === name && stmt.body) return stmt;
  }
  return null;
}

function findCalls(node, name) {
  const out = [];
  walk(node, (current) => {
    if (isCallTo(current, name)) out.push(unwrap(current));
  });
  return out;
}

function hasTempCleanup(fnNode, dirIdent, tempIdent) {
  let found = false;
  walk(fnNode.body, (node) => {
    if (!ts.isTryStatement(node) || !node.catchClause) return;
    for (const call of findCalls(node.catchClause.block, "unlinkAt")) {
      if (call.arguments.length === 2 && isIdent(call.arguments[0], dirIdent) && isIdent(call.arguments[1], tempIdent)) {
        found = true;
      }
    }
  });
  return found;
}

function hasEnoentCheck(expr) {
  const inner = unwrap(expr);
  if (!inner) return false;
  if (ts.isBinaryExpression(inner)) {
    const op = inner.operatorToken.kind;
    if (op === ts.SyntaxKind.EqualsEqualsEqualsToken || op === ts.SyntaxKind.ExclamationEqualsEqualsToken) {
      return (
        (isCallTo(inner.left, "codeOf") && stringText(inner.right) === "ENOENT") ||
        (stringText(inner.left) === "ENOENT" && isCallTo(inner.right, "codeOf"))
      );
    }
    return hasEnoentCheck(inner.left) || hasEnoentCheck(inner.right);
  }
  return false;
}

function checkRemove(removeFn, found) {
  const checkCall = findCalls(removeFn.body, "checkName")[0];
  const openCall = findCalls(removeFn.body, "openSite")[0];
  if (!checkCall || !openCall || checkCall.pos >= openCall.pos) {
    found.push("remove must call checkName before openSite");
  }

  const catches = [];
  walk(removeFn.body, (node) => {
    if (ts.isCatchClause(node)) catches.push(node);
  });
  for (const clause of catches) {
    let checked = false;
    walk(clause.block, (node) => {
      if (ts.isIfStatement(node) && hasEnoentCheck(node.expression)) checked = true;
    });
    if (!checked) found.push("remove catch blocks must only ignore ENOENT");
  }

  const quietUnlinks = findCalls(removeFn.body, "unlinkQuietly").filter((call) => isEpisodesFileCall(call.arguments[0]));
  const flowUnlinks = findCalls(removeFn.body, "unlinkAt").filter((call) => isJsonTemplate(call.arguments[1]));
  const directOrderOk = quietUnlinks.length > 0 && flowUnlinks.length > 0 && quietUnlinks[0].pos < flowUnlinks[0].pos;

  let loopOrderOk = false;
  walk(removeFn.body, (node) => {
    if (!ts.isForOfStatement(node)) return;
    const expr = unwrap(node.expression);
    if (!expr || !ts.isArrayLiteralExpression(expr) || expr.elements.length !== 2) return;
    const [first, second] = expr.elements;
    if (!isEpisodesFileCall(first) || !isJsonTemplate(second)) return;
    const unlinks = findCalls(node.statement, "unlinkAt");
    if (unlinks.length === 0) return;
    const returnsTrueUnchecked = [];
    walk(node.statement, (inner) => {
      if (ts.isBinaryExpression(inner) && inner.operatorToken.kind === ts.SyntaxKind.EqualsToken && inner.right.kind === ts.SyntaxKind.TrueKeyword) {
        returnsTrueUnchecked.push(inner);
      }
      if (ts.isReturnStatement(inner) && inner.expression?.kind === ts.SyntaxKind.TrueKeyword) {
        returnsTrueUnchecked.push(inner);
      }
    });
    let checksFlowFile = false;
    walk(node.statement, (inner) => {
      if (
        ts.isBinaryExpression(inner) &&
        inner.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken &&
        (isJsonTemplate(inner.left) || isJsonTemplate(inner.right))
      ) {
        checksFlowFile = true;
      }
    });
    if (returnsTrueUnchecked.length === 0 && checksFlowFile) loopOrderOk = true;
  });

  if (!directOrderOk && !loopOrderOk) {
    found.push("remove must unlink episodesFile before the flow .json file");
  }

  if (directOrderOk) {
    for (const clause of catches) {
      walk(clause.block, (node) => {
        if (ts.isIfStatement(node) && hasEnoentCheck(node.expression)) {
          walk(node.thenStatement, (inner) => {
            if (ts.isReturnStatement(inner) && inner.expression?.kind === ts.SyntaxKind.TrueKeyword) {
              found.push("remove must return false when only the episodes file existed");
            }
          });
        }
      });
    }
  }
}

function checkSave(saveFn, found) {
  const checkCall = findCalls(saveFn.body, "checkName")[0];
  const openCall = findCalls(saveFn.body, "openSite")[0];
  if (!checkCall || !openCall || checkCall.pos >= openCall.pos) {
    found.push("save must call checkName before openSite");
  }
  const clearParam = saveFn.parameters[2];
  if (!clearParam || !ts.isIdentifier(clearParam.name) || clearParam.initializer?.kind !== ts.SyntaxKind.FalseKeyword) {
    found.push("save must take a third boolean flag defaulting to false");
  } else {
    const flagName = clearParam.name.text;
    const renameCall = findCalls(saveFn.body, "renameAt")[0];
    let clearsBeforeRename = false;
    walk(saveFn.body, (node) => {
      if (!ts.isIfStatement(node) || !isIdent(node.expression, flagName)) return;
      const unlinkCall = findCalls(node.thenStatement, "unlinkQuietly").find((call) => isEpisodesFileCall(call.arguments[0]));
      if (unlinkCall && renameCall && unlinkCall.pos < renameCall.pos) clearsBeforeRename = true;
    });
    if (!clearsBeforeRename) found.push("save must unlink episodesFile before renameAt when its clear flag is true");
  }
  if (!hasTempCleanup(saveFn, "folder", "temp")) {
    found.push("save must unlink temp in a catch block on failure");
  }
}

function checkSaveCalls(node, expectedClear, label, found) {
  for (const call of findCalls(node, "save")) {
    const third = call.arguments[2];
    const isTrue = third?.kind === ts.SyntaxKind.TrueKeyword;
    if (expectedClear && !isTrue) found.push(`${label} must pass true to save to clear stale episodes`);
    if (!expectedClear && isTrue) found.push(`${label} must not clear episodes when updating a flow`);
  }
}

function checkFlowSidecars(flowsSource, recordSource, flowrunSource, episodesSource) {
  const found = [];
  const episodesSf = parseFile(episodesSource, EPISODES_FILE);
  const episodesFileFn = findFn(episodesSf, "episodesFile");
  let returnsEpisodesJson = false;
  if (episodesFileFn) {
    walk(episodesFileFn.body, (node) => {
      if (ts.isReturnStatement(node) && node.expression && ts.isTemplateExpression(node.expression)) {
        if (node.expression.templateSpans.at(-1)?.literal.text === ".episodes.json") returnsEpisodesJson = true;
      }
    });
  }
  if (!returnsEpisodesJson) found.push("episodesFile must return a .episodes.json filename");

  const writeEpisodesFn = findFn(episodesSf, "writeEpisodes");
  if (!writeEpisodesFn || !hasTempCleanup(writeEpisodesFn, "dir", "temp")) {
    found.push("writeEpisodes must unlink temp in a catch block on failure");
  }

  const flowsSf = parseFile(flowsSource, FLOWS_FILE);
  const removeFn = findFn(flowsSf, "remove");
  if (!removeFn) found.push("missing remove in flows.ts");
  else checkRemove(removeFn, found);

  const saveFn = findFn(flowsSf, "save");
  if (!saveFn) found.push("missing save in flows.ts");
  else checkSave(saveFn, found);

  const cmdFlowFn = findFn(flowsSf, "cmdFlow");
  let checkedCmdSave = false;
  if (cmdFlowFn) {
    walk(cmdFlowFn.body, (node) => {
      if (
        ts.isIfStatement(node) &&
        ts.isBinaryExpression(node.expression) &&
        isIdent(node.expression.left, "action") &&
        stringText(node.expression.right) === "save"
      ) {
        checkedCmdSave = true;
        checkSaveCalls(node.thenStatement, true, "cmdFlow save", found);
      }
    });
  }
  if (!checkedCmdSave) found.push("missing action === \"save\" branch in cmdFlow");

  const healFn = findFn(flowsSf, "heal");
  if (!healFn) found.push("missing heal in flows.ts");
  else checkSaveCalls(healFn.body, false, "heal", found);

  const recordSf = parseFile(recordSource, RECORD_FILE);
  const recordFn = findFn(recordSf, "recordInteractions");
  if (!recordFn) found.push("missing recordInteractions in record.ts");
  else checkSaveCalls(recordFn.body, true, "recordInteractions", found);

  const flowrunSf = parseFile(flowrunSource, FLOWRUN_FILE);
  const markFn = findFn(flowrunSf, "mark");
  if (!markFn) found.push("missing mark in flowrun.ts");
  else checkSaveCalls(markFn.body, false, "flowrun mark", found);

  return found;
}

test("flow rm, flow save, and record --save keep episode sidecars and temp files clean", () => {
  assert.deepEqual(checkFlowSidecars(read(FLOWS_FILE), read(RECORD_FILE), read(FLOWRUN_FILE), read(EPISODES_FILE)), []);
});

test("flow sidecar invariant catches stale episodes, ordering, error handling, and temp-file regressions", () => {
  const flows = read(FLOWS_FILE);
  const record = read(RECORD_FILE);
  const flowrun = read(FLOWRUN_FILE);
  const episodes = read(EPISODES_FILE);

  const cases = [
    ["drop episodes unlink", flows.replace("unlinkQuietly(episodesFile(valid), folder);", ""), record, flowrun, episodes, "unlink episodesFile"],
    [
      "unlink flow before episodes",
      flows.replace(
        "    unlinkQuietly(episodesFile(valid), folder);\n    try {\n      unlinkAt(folder, `${valid}.json`);\n    } catch (error) {\n      if (codeOf(error) === \"ENOENT\") return false;\n      throw error;\n    }",
        "    try {\n      unlinkAt(folder, `${valid}.json`);\n    } catch (error) {\n      if (codeOf(error) === \"ENOENT\") return false;\n      throw error;\n    }\n    unlinkQuietly(episodesFile(valid), folder);",
      ),
      record,
      flowrun,
      episodes,
      "unlink episodesFile before",
    ],
    [
      "checkName after openSite in remove",
      flows.replace(
        "export function remove(root: string, site: string, name: string): boolean {\n  const valid = checkName(name);\n  const folder = openSite(root, site, false);",
        "export function remove(root: string, site: string, name: string): boolean {\n  const folder = openSite(root, site, false);\n  const valid = checkName(name);",
      ),
      record,
      flowrun,
      episodes,
      "checkName before openSite",
    ],
    [
      "blanket catch in remove",
      flows.replace(
        'if (codeOf(error) === "ENOENT") return false;\n      throw error;',
        "return false;",
      ),
      record,
      flowrun,
      episodes,
      "ENOENT",
    ],
    [
      "return true on ENOENT of flow json",
      flows.replace('if (codeOf(error) === "ENOENT") return false;', 'if (codeOf(error) === "ENOENT") return true;'),
      record,
      flowrun,
      episodes,
      "return false",
    ],
    [
      "drop clearEpisodes unlink in save",
      flows.replace("if (clearEpisodes) unlinkQuietly(episodesFile(valid), folder);", ""),
      record,
      flowrun,
      episodes,
      "unlink episodesFile before renameAt",
    ],
    [
      "clearEpisodes after renameAt",
      flows.replace(
        "if (clearEpisodes) unlinkQuietly(episodesFile(valid), folder);\n      renameAt(folder, temp, name);",
        "renameAt(folder, temp, name);\n      if (clearEpisodes) unlinkQuietly(episodesFile(valid), folder);",
      ),
      record,
      flowrun,
      episodes,
      "before renameAt",
    ],
    ["cmdFlow save without clear", flows.replace("const path = save(root, flow, true);", "const path = save(root, flow);"), record, flowrun, episodes, "cmdFlow save"],
    ["record save without clear", flows, record.replace("const path = save(root, flow, true);", "const path = save(root, flow);"), flowrun, episodes, "recordInteractions"],
    ["flowrun mark clearing episodes", flows, record, flowrun.replace("save(root, flow);", "save(root, flow, true);"), episodes, "flowrun mark"],
    ["save missing temp cleanup", flows.replace("unlinkAt(folder, temp);", ""), record, flowrun, episodes, "save must unlink temp"],
    ["writeEpisodes missing temp cleanup", flows, record, flowrun, episodes.replace("unlinkAt(dir, temp);", ""), "writeEpisodes must unlink temp"],
  ];

  for (const [label, f, r, fr, ep, expected] of cases) {
    const violations = checkFlowSidecars(f, r, fr, ep);
    assert.ok(violations.some((item) => item.includes(expected)), `expected ${label} to fail with ${expected}, got: ${violations.join("; ")}`);
  }

  const loopRemove = flows.replace(
    `export function remove(root: string, site: string, name: string): boolean {
  const valid = checkName(name);
  const folder = openSite(root, site, false);
  if (folder === null) return false;
  try {
    unlinkQuietly(episodesFile(valid), folder);
    try {
      unlinkAt(folder, \`\${valid}.json\`);
    } catch (error) {
      if (codeOf(error) === "ENOENT") return false;
      throw error;
    }
    return true;
  } finally {
    closeFd(folder);
  }
}`,
    `export function remove(root: string, site: string, name: string): boolean {
  const valid = checkName(name);
  const folder = openSite(root, site, false);
  if (folder === null) return false;
  try {
    let removed = false;
    for (const file of [episodesFile(valid), \`\${valid}.json\`]) {
      try {
        unlinkAt(folder, file);
        removed = file === \`\${valid}.json\`;
      } catch (error) {
        if (codeOf(error) !== "ENOENT") throw error;
      }
    }
    return removed;
  } finally {
    closeFd(folder);
  }
}`,
  );
  assert.notEqual(loopRemove, flows);
  assert.deepEqual(checkFlowSidecars(loopRemove, record, flowrun, episodes), []);
});
