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

function hasIdent(node, name) {
  let found = false;
  walk(node, (current) => {
    if (!found && ts.isIdentifier(current) && current.text === name) found = true;
  });
  return found;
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

function hasPropertyNamed(node, propName) {
  let found = false;
  walk(node, (inner) => {
    if (found) return;
    if (ts.isShorthandPropertyAssignment(inner) && inner.name.text === propName) found = true;
    else if (ts.isPropertyAssignment(inner)) {
      if (ts.isIdentifier(inner.name) && inner.name.text === propName) found = true;
      else if (stringText(inner.name) === propName) found = true;
    }
  });
  return found;
}

function dataExprIncludesWarning(expr, warnVar) {
  const inner = unwrap(expr);
  if (!inner) return false;
  if (ts.isConditionalExpression(inner)) {
    return (
      hasIdent(inner.condition, warnVar) &&
      (hasPropertyNamed(inner.whenTrue, "warning") || hasPropertyNamed(inner.whenFalse, "warning"))
    );
  }
  if (ts.isObjectLiteralExpression(inner)) {
    for (const prop of inner.properties) {
      if (ts.isSpreadAssignment(prop)) {
        const spread = unwrap(prop.expression);
        if (ts.isConditionalExpression(spread) && hasIdent(spread.condition, warnVar) && hasPropertyNamed(spread.whenTrue, "warning")) {
          return true;
        }
        if (
          ts.isBinaryExpression(spread) &&
          spread.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken &&
          hasIdent(spread.left, warnVar) &&
          hasPropertyNamed(spread.right, "warning")
        ) {
          return true;
        }
      }
      if (ts.isPropertyAssignment(prop)) {
        const propName = ts.isIdentifier(prop.name) ? prop.name.text : stringText(prop.name);
        if (propName === "warning" && hasIdent(prop.initializer, warnVar)) return true;
      }
    }
  }
  return false;
}

function dataVarAssignsWarning(scopeNode, dataVar, warnVar) {
  let found = false;
  walk(scopeNode, (node) => {
    if (found) return;
    const isWarningTarget = (left) => {
      const target = unwrap(left);
      if (ts.isPropertyAccessExpression(target)) return isIdent(target.expression, dataVar) && target.name.text === "warning";
      if (ts.isElementAccessExpression(target)) return isIdent(target.expression, dataVar) && stringText(target.argumentExpression) === "warning";
      return false;
    };
    if (ts.isIfStatement(node) && hasIdent(node.expression, warnVar)) {
      walk(node.thenStatement, (inner) => {
        if (
          ts.isBinaryExpression(inner) &&
          inner.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
          isWarningTarget(inner.left) &&
          isIdent(inner.right, warnVar)
        ) {
          found = true;
        }
      });
    }
  });
  return found;
}

function isStagedUnlink(call, stagedVar) {
  const isQuiet = isCallTo(call, "unlinkQuietly") && call.arguments.length === 2 && isIdent(call.arguments[0], stagedVar) && isIdent(call.arguments[1], "folder");
  const isAt = isCallTo(call, "unlinkAt") && call.arguments.length === 2 && isIdent(call.arguments[0], "folder") && isIdent(call.arguments[1], stagedVar);
  return { matched: isQuiet || isAt, isDirectAt: isAt };
}

function isPostCommitReported(saveFn, postTry, cleanupName) {
  if (findCalls(postTry.catchClause.block, cleanupName).length > 0) return true;
  const assignedVars = new Set();
  walk(postTry.catchClause.block, (node) => {
    if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isIdentifier(unwrap(node.left))) {
      assignedVars.add(unwrap(node.left).text);
    }
  });
  if (assignedVars.size === 0) return false;
  let guardedReport = false;
  walk(saveFn.body, (node) => {
    if (guardedReport || !ts.isIfStatement(node) || node.pos < postTry.end) return;
    const refsAssigned = [...assignedVars].some((name) => hasIdent(node.expression, name));
    if (refsAssigned && findCalls(node.thenStatement, cleanupName).length > 0) guardedReport = true;
  });
  return guardedReport;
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
    return;
  }
  const cleanupParam = saveFn.parameters[3];
  if (!cleanupParam || !ts.isIdentifier(cleanupParam.name)) {
    found.push("save must accept a fourth callback parameter for post-commit cleanup failures");
    return;
  }
  const flagName = clearParam.name.text;
  const cleanupName = cleanupParam.name.text;
  let sidecarVar = null;
  walk(saveFn.body, (node) => {
    if (sidecarVar === null && ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && isEpisodesFileCall(node.initializer)) {
      sidecarVar = node.name.text;
    }
  });
  if (!sidecarVar) {
    found.push("save must bind episodesFile to a sidecar variable");
    return;
  }
  let rollbackTry = null;
  let replaceCall = null;
  walk(saveFn.body, (node) => {
    if (rollbackTry !== null || !ts.isTryStatement(node) || !node.catchClause) return;
    const directRenames = [];
    const scanDirect = (current) => {
      if (!current || ts.isTryStatement(current)) return;
      if (isCallTo(current, "renameAt")) directRenames.push(unwrap(current));
      ts.forEachChild(current, scanDirect);
    };
    scanDirect(node.tryBlock);
    const hit = directRenames.find((call) => call.arguments.length === 3 && isIdent(call.arguments[0], "folder") && isIdent(call.arguments[1], "temp") && isIdent(call.arguments[2], "name"));
    if (hit) {
      rollbackTry = node;
      replaceCall = hit;
    }
  });
  if (!rollbackTry || !replaceCall) {
    found.push("save must replace the flow inside a rollback try/catch");
    return;
  }
  if (!findCalls(rollbackTry.catchClause.block, "unlinkAt").some((call) => call.arguments.length === 2 && isIdent(call.arguments[0], "folder") && isIdent(call.arguments[1], "temp"))) {
    found.push("save must unlink temp in a catch block on failure");
  }
  let clearIf = null;
  walk(rollbackTry.tryBlock, (node) => {
    if (clearIf === null && ts.isIfStatement(node) && isIdent(node.expression, flagName)) clearIf = node;
  });
  if (!clearIf || clearIf.pos >= replaceCall.pos) {
    found.push("save must stage sidecar with renameAt before replacing the flow");
    return;
  }
  const directUnlink = [...findCalls(clearIf.thenStatement, "unlinkQuietly"), ...findCalls(clearIf.thenStatement, "unlinkAt")].some((call) =>
    call.arguments.some((arg) => isIdent(arg, sidecarVar) || isEpisodesFileCall(arg)),
  );
  if (directUnlink) {
    found.push("save must stage sidecar with renameAt instead of unlinking before replacement");
  }
  const guardsDir = findCalls(clearIf.thenStatement, "entryInfo").some((call) => call.arguments.length === 2 && isIdent(call.arguments[0], "folder") && isIdent(call.arguments[1], sidecarVar));
  if (!guardsDir) {
    found.push("save must check entryInfo before staging the sidecar");
  }
  const stageCall = findCalls(clearIf.thenStatement, "renameAt").find((call) => call.arguments.length === 3 && isIdent(call.arguments[0], "folder") && isIdent(call.arguments[1], sidecarVar) && ts.isIdentifier(unwrap(call.arguments[2])));
  if (!stageCall || stageCall.pos >= replaceCall.pos) {
    found.push("save must stage sidecar with renameAt before replacing the flow");
    return;
  }
  const stagedVar = unwrap(stageCall.arguments[2]).text;
  const stageCatches = [];
  walk(clearIf.thenStatement, (node) => {
    if (ts.isCatchClause(node)) stageCatches.push(node);
  });
  if (stageCatches.length === 0 || stageCatches.some((clause) => {
    let checked = false;
    walk(clause.block, (node) => {
      if (ts.isIfStatement(node) && hasEnoentCheck(node.expression)) checked = true;
    });
    return !checked;
  })) {
    found.push("save sidecar staging catch must only ignore ENOENT");
  }
  const restoresSidecar = findCalls(rollbackTry.catchClause.block, "renameAt").some((call) => call.arguments.length === 3 && isIdent(call.arguments[0], "folder") && isIdent(call.arguments[1], stagedVar) && isIdent(call.arguments[2], sidecarVar));
  if (!restoresSidecar) {
    found.push("save rollback catch must restore the staged sidecar");
  }

  const postUnlinks = [...findCalls(saveFn.body, "unlinkQuietly"), ...findCalls(saveFn.body, "unlinkAt")]
    .filter((call) => call.pos >= rollbackTry.end)
    .map((call) => ({ call, ...isStagedUnlink(call, stagedVar) }))
    .filter((entry) => entry.matched);
  if (postUnlinks.length === 0) {
    found.push("save must unlink the staged sidecar after replacing the flow");
    return;
  }

  const postTries = [];
  walk(saveFn.body, (node) => {
    if (ts.isTryStatement(node) && node.pos >= rollbackTry.end && node.catchClause) postTries.push(node);
  });

  const checkedTries = new Set();
  for (const { call, isDirectAt } of postUnlinks) {
    const enclosing = postTries.find((node) => call.pos >= node.tryBlock.pos && call.end <= node.tryBlock.end);
    if (!enclosing) {
      found.push("save must guard post-commit staged sidecar unlink inside a try/catch");
      continue;
    }
    if (checkedTries.has(enclosing)) continue;
    checkedTries.add(enclosing);
    const catchBlock = enclosing.catchClause.block;
    let throwsInCatch = false;
    walk(catchBlock, (node) => {
      if (ts.isThrowStatement(node)) throwsInCatch = true;
    });
    if (throwsInCatch) found.push("save post-commit cleanup catch must not throw");
    if (findCalls(catchBlock, "renameAt").length > 0) {
      found.push("save post-commit cleanup catch must not restore the staged sidecar");
    }
    if (isDirectAt) {
      let checkedEnoent = false;
      walk(catchBlock, (node) => {
        if (ts.isIfStatement(node) && hasEnoentCheck(node.expression)) checkedEnoent = true;
      });
      if (!checkedEnoent) found.push("save post-commit unlinkAt catch must ignore ENOENT");
    }
    if (!isPostCommitReported(saveFn, enclosing, cleanupName)) {
      found.push("save post-commit cleanup catch must report failure through the cleanup callback");
    }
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

function checkSaveWarningCaller(scopeNode, label, found) {
  const calls = findCalls(scopeNode, "save");
  if (calls.length === 0) {
    found.push(`${label} must call save`);
    return;
  }
  for (const call of calls) {
    if (call.arguments[2]?.kind !== ts.SyntaxKind.TrueKeyword) {
      found.push(`${label} must pass true to save to clear stale episodes`);
      continue;
    }
    const callback = call.arguments[3] ? unwrap(call.arguments[3]) : null;
    if (!callback || (!ts.isArrowFunction(callback) && !ts.isFunctionExpression(callback))) {
      found.push(`${label} must pass a cleanup error callback to save`);
      continue;
    }
    let warnVar = null;
    walk(callback.body, (node) => {
      if (warnVar === null && ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isIdentifier(unwrap(node.left))) {
        warnVar = unwrap(node.left).text;
      }
    });
    if (!warnVar) {
      found.push(`${label} cleanup callback must assign a warning variable`);
      continue;
    }
    const newResults = [];
    walk(scopeNode, (node) => {
      if (ts.isNewExpression(node) && isIdent(node.expression, "Result")) newResults.push(node);
    });
    const hasWarningData = newResults.some((expr) => {
      const dataArg = expr.arguments?.[0] ? unwrap(expr.arguments[0]) : null;
      if (!dataArg) return false;
      if (dataExprIncludesWarning(dataArg, warnVar)) return true;
      return ts.isIdentifier(dataArg) && dataVarAssignsWarning(scopeNode, dataArg.text, warnVar);
    });
    if (!hasWarningData) {
      found.push(`${label} must include warning in Result data when cleanup fails`);
    }
    let assignsNotice = false;
    walk(scopeNode, (node) => {
      if (
        ts.isBinaryExpression(node) &&
        node.operatorToken.kind === ts.SyntaxKind.EqualsToken &&
        ts.isPropertyAccessExpression(unwrap(node.left)) &&
        unwrap(node.left).name.text === "notice" &&
        isIdent(node.right, warnVar)
      ) {
        assignsNotice = true;
      }
    });
    if (!assignsNotice) {
      found.push(`${label} must assign result.notice from the cleanup warning`);
    }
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
        checkSaveWarningCaller(node.thenStatement, "cmdFlow save", found);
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
  else checkSaveWarningCaller(recordFn.body, "recordInteractions", found);

  const flowrunSf = parseFile(flowrunSource, FLOWRUN_FILE);
  const markFn = findFn(flowrunSf, "mark");
  if (!markFn) found.push("missing mark in flowrun.ts");
  else checkSaveCalls(markFn.body, false, "flowrun mark", found);

  return found;
}

const EPISODES_FIXTURE = `export function episodesFile(name: string): string {
  return \`\${name}.episodes.json\`;
}
export function writeEpisodes(root: string, site: string, name: string): void {
  const dir = 1;
  const temp = ".tmp";
  try {
    renameAt(dir, temp, episodesFile(name));
  } catch (error) {
    try {
      unlinkAt(dir, temp);
    } catch {}
    throw error;
  }
}`;

const FLOWS_FIXTURE = `export function save(root: string, flow: Json, clearEpisodes = false, onCleanupError?: (failure: unknown) => void): string {
  const valid = checkName(flow["name"]);
  const folder = openSite(root, flow["site"], true) as number;
  const name = \`\${valid}.json\`;
  const temp = \`.\${name}.tmp\`;
  const sidecar = episodesFile(valid);
  const staged = \`.\${sidecar}.rm.tmp\`;
  let stagedEpisodes = false;
  let cleanupFailure: unknown = null;
  try {
    try {
      if (clearEpisodes) {
        try {
          if ((entryInfo(folder, sidecar).mode & 0o170000) === 0o040000) {
            throw new Error("dir");
          }
          renameAt(folder, sidecar, staged);
          stagedEpisodes = true;
        } catch (error) {
          if (codeOf(error) !== "ENOENT") throw error;
        }
      }
      renameAt(folder, temp, name);
    } catch (error) {
      if (stagedEpisodes) {
        try {
          renameAt(folder, staged, sidecar);
        } catch {}
      }
      try {
        unlinkAt(folder, temp);
      } catch {}
      throw error;
    }
    if (stagedEpisodes) {
      try {
        unlinkQuietly(staged, folder);
      } catch (error) {
        if (codeOf(error) !== "ENOENT") {
          cleanupFailure = { staged, warning: "warn", error };
        }
      }
    }
  } finally {
    closeFd(folder);
  }
  if (cleanupFailure !== null) onCleanupError?.(cleanupFailure);
  return name;
}
export function remove(root: string, site: string, name: string): boolean {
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
}
function heal(root: string, next: Json): void {
  save(root, next);
}
export function cmdFlow(action: string, root: string, flow: Json): Result {
  if (action === "save") {
    let warning: string | null = null;
    const path = save(root, flow, true, (failure) => {
      warning = failure.warning;
    });
    const result = new Result({ flow, path, ...(warning ? { warning } : {}) }, "saved");
    result.notice = warning;
    return result;
  }
  return new Result({}, "ok");
}`;

const RECORD_FIXTURE = `export async function recordInteractions(root: string, flow: Json): Promise<Result> {
  const data: Json = { flow };
  let warning: string | null = null;
  const path = save(root, flow, true, (failure) => {
    warning = failure.warning;
  });
  data["path"] = path;
  if (warning) data["warning"] = warning;
  const result = new Result(data, "saved");
  result.notice = warning;
  return result;
}`;

const FLOWRUN_FIXTURE = `function mark(root: string, flow: Json): void {
  save(root, flow);
}`;

test("flow rm, flow save, and record --save keep episode sidecars and temp files clean", () => {
  assert.deepEqual(checkFlowSidecars(read(FLOWS_FILE), read(RECORD_FILE), read(FLOWRUN_FILE), read(EPISODES_FILE)), []);
});

test("flow sidecar invariant accepts equivalent valid forms and rejects regressions", () => {
  assert.deepEqual(checkFlowSidecars(FLOWS_FIXTURE, RECORD_FIXTURE, FLOWRUN_FIXTURE, EPISODES_FIXTURE), []);

  const loopRemove = FLOWS_FIXTURE.replace(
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
  assert.notEqual(loopRemove, FLOWS_FIXTURE);
  assert.deepEqual(checkFlowSidecars(loopRemove, RECORD_FIXTURE, FLOWRUN_FIXTURE, EPISODES_FIXTURE), []);

  const directCallback = FLOWS_FIXTURE.replace(
    `      } catch (error) {
        if (codeOf(error) !== "ENOENT") {
          cleanupFailure = { staged, warning: "warn", error };
        }
      }`,
    `      } catch (error) {
        if (codeOf(error) !== "ENOENT") {
          onCleanupError?.({ staged, warning: "warn", error });
        }
      }`,
  ).replace("unlinkQuietly(staged, folder);", "unlinkAt(folder, staged);");
  assert.notEqual(directCallback, FLOWS_FIXTURE);
  assert.deepEqual(checkFlowSidecars(directCallback, RECORD_FIXTURE, FLOWRUN_FIXTURE, EPISODES_FIXTURE), []);

  const ternaryResult = FLOWS_FIXTURE.replace(
    "new Result({ flow, path, ...(warning ? { warning } : {}) }, \"saved\")",
    "new Result(warning ? { flow, path, warning } : { flow, path }, \"saved\")",
  );
  assert.notEqual(ternaryResult, FLOWS_FIXTURE);
  assert.deepEqual(checkFlowSidecars(ternaryResult, RECORD_FIXTURE, FLOWRUN_FIXTURE, EPISODES_FIXTURE), []);

  const clearBlock = `      if (clearEpisodes) {
        try {
          if ((entryInfo(folder, sidecar).mode & 0o170000) === 0o040000) {
            throw new Error("dir");
          }
          renameAt(folder, sidecar, staged);
          stagedEpisodes = true;
        } catch (error) {
          if (codeOf(error) !== "ENOENT") throw error;
        }
      }`;

  const postCommitBlock = `    if (stagedEpisodes) {
      try {
        unlinkQuietly(staged, folder);
      } catch (error) {
        if (codeOf(error) !== "ENOENT") {
          cleanupFailure = { staged, warning: "warn", error };
        }
      }
    }`;

  const cases = [
    ["drop episodes unlink", FLOWS_FIXTURE.replace("unlinkQuietly(episodesFile(valid), folder);", ""), RECORD_FIXTURE, FLOWRUN_FIXTURE, EPISODES_FIXTURE, "unlink episodesFile"],
    [
      "unlink flow before episodes",
      FLOWS_FIXTURE.replace(
        "    unlinkQuietly(episodesFile(valid), folder);\n    try {\n      unlinkAt(folder, `${valid}.json`);\n    } catch (error) {\n      if (codeOf(error) === \"ENOENT\") return false;\n      throw error;\n    }",
        "    try {\n      unlinkAt(folder, `${valid}.json`);\n    } catch (error) {\n      if (codeOf(error) === \"ENOENT\") return false;\n      throw error;\n    }\n    unlinkQuietly(episodesFile(valid), folder);",
      ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "unlink episodesFile before",
    ],
    [
      "checkName after openSite in remove",
      FLOWS_FIXTURE.replace(
        "export function remove(root: string, site: string, name: string): boolean {\n  const valid = checkName(name);\n  const folder = openSite(root, site, false);",
        "export function remove(root: string, site: string, name: string): boolean {\n  const folder = openSite(root, site, false);\n  const valid = checkName(name);",
      ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "checkName before openSite",
    ],
    [
      "blanket catch in remove",
      FLOWS_FIXTURE.replace('if (codeOf(error) === "ENOENT") return false;\n      throw error;', "return false;"),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "ENOENT",
    ],
    [
      "return true on ENOENT of flow json",
      FLOWS_FIXTURE.replace('if (codeOf(error) === "ENOENT") return false;', 'if (codeOf(error) === "ENOENT") return true;'),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "return false",
    ],
    [
      "drop clearEpisodes staging in save",
      FLOWS_FIXTURE.replace(clearBlock, ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "stage sidecar with renameAt before replacing",
    ],
    [
      "direct unlink before renameAt in save",
      FLOWS_FIXTURE.replace(clearBlock, "      if (clearEpisodes) unlinkQuietly(episodesFile(valid), folder);"),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "instead of unlinking before replacement",
    ],
    [
      "drop entryInfo directory guard in save",
      FLOWS_FIXTURE.replace(
        "          if ((entryInfo(folder, sidecar).mode & 0o170000) === 0o040000) {\n            throw new Error(\"dir\");\n          }\n",
        "",
      ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "check entryInfo before staging",
    ],
    [
      "stage sidecar after renameAt",
      FLOWS_FIXTURE.replace(
        `${clearBlock}\n      renameAt(folder, temp, name);`,
        `      renameAt(folder, temp, name);\n${clearBlock}`,
      ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "before replacing the flow",
    ],
    [
      "blanket catch staging sidecar",
      FLOWS_FIXTURE.replace('if (codeOf(error) !== "ENOENT") throw error;', ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "only ignore ENOENT",
    ],
    [
      "drop restore renameAt in save catch",
      FLOWS_FIXTURE.replace("renameAt(folder, staged, sidecar);", ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "restore the staged sidecar",
    ],
    [
      "drop cleanup callback param from save",
      FLOWS_FIXTURE.replace(", onCleanupError?: (failure: unknown) => void", ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "fourth callback parameter",
    ],
    [
      "drop post-rename staged unlink in save",
      FLOWS_FIXTURE.replace(postCommitBlock, ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "unlink the staged sidecar after replacing",
    ],
    [
      "move staged unlink inside rollback try",
      FLOWS_FIXTURE
        .replace(postCommitBlock, "")
        .replace(
          `${clearBlock}\n      renameAt(folder, temp, name);`,
          `${clearBlock}\n      if (stagedEpisodes) unlinkQuietly(staged, folder);\n      renameAt(folder, temp, name);`,
        ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "unlink the staged sidecar after replacing",
    ],
    [
      "bare post-commit unlinkQuietly",
      FLOWS_FIXTURE.replace(postCommitBlock, "    if (stagedEpisodes) unlinkQuietly(staged, folder);"),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "guard post-commit staged sidecar unlink",
    ],
    [
      "post-commit catch throws",
      FLOWS_FIXTURE.replace(
        'cleanupFailure = { staged, warning: "warn", error };',
        "throw error;",
      ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "must not throw",
    ],
    [
      "post-commit catch restores sidecar",
      FLOWS_FIXTURE.replace(
        'cleanupFailure = { staged, warning: "warn", error };',
        'renameAt(folder, staged, sidecar);\n          cleanupFailure = { staged, warning: "warn", error };',
      ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "must not restore the staged sidecar",
    ],
    [
      "post-commit catch drops callback report",
      FLOWS_FIXTURE.replace("if (cleanupFailure !== null) onCleanupError?.(cleanupFailure);", ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "report failure through the cleanup callback",
    ],
    [
      "post-commit unlinkAt without ENOENT check",
      FLOWS_FIXTURE
        .replace("unlinkQuietly(staged, folder);", "unlinkAt(folder, staged);")
        .replace(
          `        if (codeOf(error) !== "ENOENT") {\n          cleanupFailure = { staged, warning: "warn", error };\n        }`,
          '        cleanupFailure = { staged, warning: "warn", error };',
        ),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "ignore ENOENT",
    ],
    [
      "cmdFlow save without clear",
      FLOWS_FIXTURE.replace("save(root, flow, true, (failure) => {\n      warning = failure.warning;\n    })", "save(root, flow)"),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "cmdFlow save must pass true",
    ],
    [
      "cmdFlow save without cleanup callback",
      FLOWS_FIXTURE.replace("save(root, flow, true, (failure) => {\n      warning = failure.warning;\n    })", "save(root, flow, true)"),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "cmdFlow save must pass a cleanup error callback",
    ],
    [
      "cmdFlow save without warning data",
      FLOWS_FIXTURE.replace(", ...(warning ? { warning } : {})", ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "cmdFlow save must include warning",
    ],
    [
      "cmdFlow save without notice",
      FLOWS_FIXTURE.replace("    result.notice = warning;\n", ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "cmdFlow save must assign result.notice",
    ],
    [
      "record save without clear",
      FLOWS_FIXTURE,
      RECORD_FIXTURE.replace("save(root, flow, true, (failure) => {\n    warning = failure.warning;\n  })", "save(root, flow)"),
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "recordInteractions must pass true",
    ],
    [
      "record save without cleanup callback",
      FLOWS_FIXTURE,
      RECORD_FIXTURE.replace("save(root, flow, true, (failure) => {\n    warning = failure.warning;\n  })", "save(root, flow, true)"),
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "recordInteractions must pass a cleanup error callback",
    ],
    [
      "record save without warning data",
      FLOWS_FIXTURE,
      RECORD_FIXTURE.replace('  if (warning) data["warning"] = warning;\n', ""),
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "recordInteractions must include warning",
    ],
    [
      "record save without notice",
      FLOWS_FIXTURE,
      RECORD_FIXTURE.replace("  result.notice = warning;\n", ""),
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "recordInteractions must assign result.notice",
    ],
    [
      "flowrun mark clearing episodes",
      FLOWS_FIXTURE,
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE.replace("save(root, flow);", "save(root, flow, true);"),
      EPISODES_FIXTURE,
      "flowrun mark",
    ],
    [
      "save missing temp cleanup",
      FLOWS_FIXTURE.replace("unlinkAt(folder, temp);", ""),
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE,
      "save must unlink temp",
    ],
    [
      "writeEpisodes missing temp cleanup",
      FLOWS_FIXTURE,
      RECORD_FIXTURE,
      FLOWRUN_FIXTURE,
      EPISODES_FIXTURE.replace("unlinkAt(dir, temp);", ""),
      "writeEpisodes must unlink temp",
    ],
  ];

  for (const [label, f, r, fr, ep, expected] of cases) {
    assert.ok(f !== FLOWS_FIXTURE || r !== RECORD_FIXTURE || fr !== FLOWRUN_FIXTURE || ep !== EPISODES_FIXTURE, `mutation did not change fixture: ${label}`);
    const violations = checkFlowSidecars(f, r, fr, ep);
    assert.ok(violations.some((item) => item.includes(expected)), `expected ${label} to fail with ${expected}, got: ${violations.join("; ")}`);
  }
});
