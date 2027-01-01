import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const READ_FILE = "plugins/cli/ts/src/browse/commands/read.ts";
const MEDIA_FILE = "plugins/cli/ts/src/browse/media/commands.ts";

const maskStrings = (code) =>
  code.replace(/"(?:\\[\s\S]|[^"\\])*"|'(?:\\[\s\S]|[^'\\])*'|`(?:\\[\s\S]|[^`\\])*`/g, (lit) => lit.replace(/[^\n]/g, " "));

const balanced = (text, start, open, close) => {
  for (let at = start, depth = 0; at < text.length; at += 1) {
    if (text[at] === open) depth += 1;
    else if (text[at] === close && --depth === 0) return at;
  }
  return -1;
};

const extractFn = (source, name) => {
  const clean = maskStrings(withoutComments(source, ".ts"));
  const hit = new RegExp(`\\bfunction\\s+${name}\\s*\\(`).exec(clean);
  if (!hit) return null;
  const open = clean.indexOf("{", balanced(clean, clean.indexOf("(", hit.index), "(", ")"));
  const end = open >= 0 ? balanced(clean, open, "{", "}") : -1;
  return end > open ? clean.slice(open, end + 1) : null;
};

const enclosingBlockEnd = (body, callAt) => {
  for (let at = callAt - 1, depth = 0; at >= 0; at -= 1) {
    if (body[at] === "}") depth += 1;
    else if (body[at] === "{" && depth-- === 0) return balanced(body, at, "{", "}");
  }
  return body.length - 1;
};

function checkDiffFn(source, name) {
  const body = extractFn(source, name);
  if (body === null) return { checked: 0, problems: [`${name}: function not found`] };
  const problems = [];
  let checked = 0;
  for (const match of body.matchAll(/(?<!\.)\bparse\s*\(/g)) {
    const callAt = match.index;
    const parenOpen = body.indexOf("(", callAt);
    const parenEnd = balanced(body, parenOpen, "(", ")");
    if (parenEnd < 0) continue;
    const callArgs = body.slice(parenOpen + 1, parenEnd).trim();
    if (/^argv\.slice\(\s*0\s*,\s*1\s*\)$/.test(callArgs)) continue;
    checked += 1;
    const binding = /(?:const|let)\s*\[\s*[^,\]]*,\s*([A-Za-z_$]\w*)\s*\]\s*=\s*$/.exec(body.slice(0, callAt));
    const pos = binding?.[1];
    if (!pos || pos.startsWith("_")) {
      problems.push(`${name}: parse() discards positional args`);
      continue;
    }
    const tail = body.slice(parenEnd + 1, enclosingBlockEnd(body, callAt));
    const workAt = tail.search(/\b(?:await|readTextFile|readFileSync|navigate|take|capturePng)\b/);
    const preamble = workAt < 0 ? tail : tail.slice(0, workAt);
    const guard = new RegExp(`\\bif\\s*\\([^;{}&]*\\b${pos}\\.length\\s*(?:!==?\\s*\\d+|>=?\\s*\\d+|\\s*(?:\\|\\||\\)))[^;{}&]*\\)\\s*\\{?\\s*throw\\s+new\\s+(?:Usage|BrowseError)\\b`);
    if (!guard.test(preamble)) problems.push(`${name}: positional '${pos}' lacks an upper-bound refusal before work`);
  }
  return { checked, problems };
}

test("browse diff handlers never discard or accept excess positional arguments (#20742)", () => {
  for (const [label, fn, fixture] of [
    ["discarded", "cmdDiff", "async function cmdDiff(ctx, argv) { if (kind) { const [options] = parse(rest, {}); await ctx.state.page(); } }"],
    ["ignored", "cmdDiff", "async function cmdDiff(ctx, argv) { if (kind) { const [options, _extra] = parse(rest, {}); await ctx.state.page(); } }"],
    ["need-only", "cmdDiff", "async function cmdDiff(ctx, argv) { if (kind) { const [options, pos] = parse(rest, {}); need(pos, 2, 'u'); await currentOrNew(ctx); } }"],
    ["lower-bound", "cmdDiff", "async function cmdDiff(ctx, argv) { if (kind) { const [options, pos] = parse(rest, {}); if (pos.length < 2) throw new Usage('u'); await currentOrNew(ctx); } }"],
    ["after-await", "cmdDiff", "async function cmdDiff(ctx, argv) { if (kind) { const [options, extra] = parse(rest, {}); await ctx.state.page(); if (extra.length > 0) throw new Usage('u'); } }"],
    ["and-guard", "diffScreenshot", "async function diffScreenshot(ctx, argv) { const [options, extra] = parse(argv, {}); if (!options['b'] && extra.length > 0) throw new BrowseError('u'); }"],
  ]) {
    const res = checkDiffFn(fixture, fn);
    assert.equal(res.checked, 1, label);
    assert.equal(res.problems.length, 1, label);
  }
  for (const [label, fn, fixture] of [
    ["snapshot", "cmdDiff", "async function cmdDiff(ctx, argv) { const [, args] = parse(argv.slice(0, 1)); if (kind) { const [options, extra] = parse(rest, {}); if (extra.length > 0) throw new Usage(`not ${extra.join(' ')}`); await ctx.state.page(); } }"],
    ["screenshot", "diffScreenshot", "async function diffScreenshot(ctx, argv) { const [options, extra] = parse(argv, {}); if (!options['baseline'] || extra.length > 0) throw new BrowseError('u'); fs.readFileSync(f); }"],
    ["url", "cmdDiff", "async function cmdDiff(ctx, argv) { if (kind) { const [options, positional] = parse(rest, {}); if (positional.length !== 2) throw new Usage('u'); await currentOrNew(ctx); } }"],
  ]) {
    const res = checkDiffFn(fixture, fn);
    assert.equal(res.checked, 1, label);
    assert.deepEqual(res.problems, [], label);
  }
  const readCheck = checkDiffFn(read(READ_FILE), "cmdDiff");
  assert.ok(readCheck.checked >= 2, `${READ_FILE}: expected at least 2 diff subcommand parse() calls in cmdDiff`);
  assert.deepEqual(readCheck.problems, [], `${READ_FILE}: every cmdDiff subcommand must refuse extra positional arguments`);
  const mediaCheck = checkDiffFn(read(MEDIA_FILE), "diffScreenshot");
  assert.ok(mediaCheck.checked >= 1, `${MEDIA_FILE}: expected diffScreenshot to parse() argv`);
  assert.deepEqual(mediaCheck.problems, [], `${MEDIA_FILE}: diffScreenshot must refuse extra positional arguments`);
});
