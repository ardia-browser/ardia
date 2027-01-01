import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const LOGPOINTS_PATH = "plugins/cli/ts/src/browse/capture/logpoints.ts";

function maskStrings(code) {
  let out = "";
  const skipQuoted = (from, quote) => {
    let at = from + 1;
    out += " ";
    while (at < code.length) {
      const ch = code[at];
      if (ch === "\\") {
        out += at + 1 < code.length ? (code[at + 1] === "\n" ? " \n" : "  ") : " ";
        at += 2;
        continue;
      }
      out += ch === "\n" ? "\n" : " ";
      at += 1;
      if (ch === quote) break;
    }
    return at;
  };
  const scanCode = (from, stopAtBrace) => {
    let at = from;
    let depth = 0;
    while (at < code.length) {
      const ch = code[at];
      if (ch === '"' || ch === "'") {
        at = skipQuoted(at, ch);
        continue;
      }
      if (ch === "`") {
        at = scanTemplate(at + 1);
        continue;
      }
      if (stopAtBrace && ch === "}") {
        if (depth === 0) {
          out += " ";
          return at + 1;
        }
        depth -= 1;
      } else if (stopAtBrace && ch === "{") {
        depth += 1;
      }
      out += ch;
      at += 1;
    }
    return at;
  };
  const scanTemplate = (from) => {
    let at = from;
    out += " ";
    while (at < code.length) {
      const ch = code[at];
      if (ch === "\\") {
        out += at + 1 < code.length ? (code[at + 1] === "\n" ? " \n" : "  ") : " ";
        at += 2;
        continue;
      }
      if (ch === "`") {
        out += " ";
        return at + 1;
      }
      if (ch === "$" && code[at + 1] === "{") {
        out += "  ";
        at = scanCode(at + 2, true);
        continue;
      }
      out += ch === "\n" ? "\n" : " ";
      at += 1;
    }
    return at;
  };
  scanCode(0, false);
  return out;
}

function braceBlock(source, open) {
  if (open < 0 || source[open] !== "{") return null;
  for (let at = open, depth = 0; at < source.length; at += 1) {
    if (source[at] === "{") depth += 1;
    else if (source[at] === "}" && (depth -= 1) === 0) return source.slice(open, at + 1);
  }
  return null;
}

function extractFunctionTs(source, name) {
  const code = maskStrings(withoutComments(source, LOGPOINTS_PATH));
  const match = new RegExp(`\\bfunction\\s+${name}\\s*\\(`).exec(code);
  if (!match) return null;
  const paramsOpen = match.index + match[0].length - 1;
  let at = paramsOpen;
  for (let depth = 0; at < code.length; at += 1) {
    if (code[at] === "(") depth += 1;
    else if (code[at] === ")" && (depth -= 1) === 0) break;
  }
  const params = code.slice(paramsOpen + 1, at);
  const open = code.indexOf("{", at + 1);
  const body = braceBlock(code, open);
  if (!body) return null;
  return { params, body };
}

function removePointsProblems(source) {
  const fn = extractFunctionTs(source, "removePoints");
  if (!fn) return ["removePoints function missing"];
  const parts = fn.params.split(",").map((part) => part.trim()).filter(Boolean);
  const third = parts[2];
  const idsParam = third ? /^([A-Za-z_$][\w$]*)/.exec(third)?.[1] : undefined;
  if (!idsParam) return ["removePoints third parameter (ids) missing"];

  const problems = [];
  const dedupPattern = new RegExp(
    `\\b(?:const|let)\\s+([A-Za-z_$][\\w$]*)\\s*=\\s*(?:\\[\\s*\\.\\.\\.\\s*new\\s+Set\\(\\s*${idsParam}\\s*\\)\\s*\\]|Array\\.from\\(\\s*new\\s+Set\\(\\s*${idsParam}\\s*\\)\\s*\\)|new\\s+Set\\(\\s*${idsParam}\\s*\\))`,
  );
  const dedupMatch = dedupPattern.exec(fn.body);
  if (!dedupMatch) {
    problems.push(`removePoints must deduplicate ${idsParam} with new Set(${idsParam})`);
  } else {
    const firstLoop = /\bfor\s*\(/.exec(fn.body);
    const firstSplice = /\.splice\s*\(/.exec(fn.body);
    if (firstLoop && dedupMatch.index > firstLoop.index) {
      problems.push("removePoints must deduplicate ids before the first loop");
    }
    if (firstSplice && dedupMatch.index > firstSplice.index) {
      problems.push("removePoints must deduplicate ids before splicing");
    }
  }

  const dedupVar = dedupMatch?.[1];
  for (const loopMatch of fn.body.matchAll(/\bfor\s*\(\s*(?:const|let)\s+[^)]*?\bof\s+([A-Za-z_$][\w$]*)\s*\)/g)) {
    const iter = loopMatch[1];
    if (iter === idsParam) {
      problems.push(`removePoints loop iterates raw ${idsParam} instead of deduplicated ids`);
    } else if (dedupVar && iter !== dedupVar) {
      problems.push(`removePoints loop iterates ${iter} instead of ${dedupVar}`);
    }
  }

  if (/\.splice\s*\([^,)]*\.indexOf\s*\(/.test(fn.body)) {
    problems.push("removePoints must check indexOf result before calling splice");
  }
  return problems;
}

test("removePoints deduplicates ids before validating or removing and guards splice index (#20664)", () => {
  const vulnerableRawIds = `async function removePoints(ctx: Ctx, page: Page, ids: readonly string[]): Promise<Result> {
    const points = pointsOf(page);
    for (const id of ids) if (!points.some((point) => point.id === id)) throw new BrowseError(\`No logpoint \${id}\`, { id }, "not_found");
    const removed: string[] = [];
    for (const id of ids) {
      const point = points.find((candidate) => candidate.id === id) as Logpoint;
      await removeOne(ctx, page, point);
      points.splice(points.indexOf(point), 1);
      removed.push(id);
    }
    return new Result({ removed }, removed.join(", "));
  }`;
  assert.ok(removePointsProblems(vulnerableRawIds).length > 0);

  const vulnerablePartialDedup = `async function removePoints(ctx: Ctx, page: Page, ids: readonly string[]): Promise<Result> {
    const uniqueIds = [...new Set(ids)];
    const points = pointsOf(page);
    for (const id of uniqueIds) if (!points.some((point) => point.id === id)) throw new BrowseError(\`No logpoint \${id}\`, { id }, "not_found");
    const removed: string[] = [];
    for (const id of ids) {
      const point = points.find((candidate) => candidate.id === id);
      if (point === undefined) continue;
      await removeOne(ctx, page, point);
      const at = points.indexOf(point);
      if (at >= 0) points.splice(at, 1);
      removed.push(id);
    }
    return new Result({ removed }, removed.join(", "));
  }`;
  assert.ok(removePointsProblems(vulnerablePartialDedup).length > 0);

  const vulnerableUncheckedSplice = `async function removePoints(ctx: Ctx, page: Page, ids: readonly string[]): Promise<Result> {
    const uniqueIds = [...new Set(ids)];
    const points = pointsOf(page);
    for (const id of uniqueIds) if (!points.some((point) => point.id === id)) throw new BrowseError(\`No logpoint \${id}\`, { id }, "not_found");
    const removed: string[] = [];
    for (const id of uniqueIds) {
      const point = points.find((candidate) => candidate.id === id);
      if (point === undefined) continue;
      await removeOne(ctx, page, point);
      points.splice(points.indexOf(point), 1);
      removed.push(id);
    }
    return new Result({ removed }, removed.join(", "));
  }`;
  assert.ok(removePointsProblems(vulnerableUncheckedSplice).length > 0);

  const fixedSample = `export async function removePoints(ctx: Ctx, page: Page, ids: readonly string[]): Promise<Result> {
    const uniqueIds = [...new Set(ids)];
    const points = pointsOf(page);
    for (const id of uniqueIds) if (!points.some((point) => point.id === id)) throw new BrowseError(\`No logpoint \${id}\`, { id }, "not_found");
    const removed: string[] = [];
    for (const id of uniqueIds) {
      const point = points.find((candidate) => candidate.id === id);
      if (point === undefined) continue;
      await removeOne(ctx, page, point);
      const at = points.indexOf(point);
      if (at >= 0) points.splice(at, 1);
      removed.push(id);
    }
    return new Result({ removed }, removed.join(", "));
  }`;
  assert.deepEqual(removePointsProblems(fixedSample), []);

  assert.deepEqual(removePointsProblems(read(LOGPOINTS_PATH)), []);
});
