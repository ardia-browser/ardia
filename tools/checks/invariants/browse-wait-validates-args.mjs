import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const WAIT_CMD = "plugins/cli/ts/src/browse/commands/wait.ts";

function tsFunctionBody(source, name) {
  const code = withoutComments(source, "file.ts");
  const match = new RegExp(`(?:export\\s+)?(?:async\\s+)?function\\s+${name}\\s*\\(`).exec(code);
  assert.ok(match, `missing function ${name}`);
  let at = match.index + match[0].length - 1;
  let parens = 0;
  let quote = null;
  for (; at < code.length; at += 1) {
    const ch = code[at];
    if (quote !== null) {
      if (ch === "\\") at += 1;
      else if (ch === quote) quote = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") quote = ch;
    else if (ch === "(") parens += 1;
    else if (ch === ")" && --parens === 0) break;
  }
  const open = code.indexOf("{", at + 1);
  assert.ok(open >= 0, `missing body for ${name}`);
  let depth = 0;
  quote = null;
  for (let cursor = open; cursor < code.length; cursor += 1) {
    const ch = code[cursor];
    if (quote !== null) {
      if (ch === "\\") cursor += 1;
      else if (ch === quote) quote = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") quote = ch;
    else if (ch === "{") depth += 1;
    else if (ch === "}" && --depth === 0) return code.slice(open, cursor + 1);
  }
  assert.fail(`unclosed body for ${name}`);
}

function listValues(code, name) {
  const match = new RegExp(`const\\s+${name}\\s*=\\s*\\[([^\\]]*)\\]`).exec(code);
  return match ? [...match[1].matchAll(/"([^"]+)"/g)].map((item) => item[1]) : [];
}

function violations(source) {
  const found = [];
  const code = withoutComments(source, "file.ts");
  const waitForms = listValues(code, "WAIT_FORMS");
  for (const key of ["text", "regex", "url", "load", "fn", "download"]) {
    if (!waitForms.includes(key)) found.push(`WAIT_FORMS must include ${key}`);
  }
  const noWordForms = listValues(code, "NO_WORD_FORMS");
  for (const key of ["url", "load", "fn"]) {
    if (!noWordForms.includes(key)) found.push(`NO_WORD_FORMS must include ${key}`);
  }
  const body = tsFunctionBody(source, "cmdWait");
  const pageCall = body.indexOf("await ctx.state.page()");
  if (pageCall < 0) return [...found, "cmdWait must call await ctx.state.page()"];
  const beforePage = body.slice(0, pageCall);

  if (!/const\s+forms\s*=\s*WAIT_FORMS\.filter\([\s\S]*?\);\s*if\s*\(\s*forms\.length\s*>\s*1\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject multiple wait forms before touching a page");
  }
  if (!/if\s*\(\s*options\["isolated"\]\s*&&\s*options\["main_world"\]\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject --isolated with --main-world before touching a page");
  }
  if (!/if\s*\(\s*\(options\["isolated"\]\s*\|\|\s*options\["main_world"\]\)\s*&&\s*options\["fn"\]\s*===\s*undefined\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject --isolated or --main-world without --fn before touching a page");
  }
  if (!/if\s*\(\s*options\["state"\]\s*!==\s*undefined\s*&&\s*forms\.length\s*>\s*0\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject --state with non-selector wait forms before touching a page");
  }
  if (!/if\s*\(\s*\(options\["text"\]\s*!==\s*undefined\s*\|\|\s*options\["regex"\]\s*!==\s*undefined\)\s*&&\s*args\.length\s*>\s*1\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject extra words with --text or --regex before touching a page");
  }
  if (!/if\s*\(\s*options\["load"\]\s*===\s*true\s*&&\s*args\.length\s*>\s*0\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject extra words with bare --load before touching a page");
  }
  if (!/if\s*\(\s*NO_WORD_FORMS\.some\([\s\S]*?\)\s*&&\s*args\.length\s*>\s*0\s*\)\s*\{[\s\S]*?throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject extra words with NO_WORD_FORMS before touching a page");
  }
  if (!/if\s*\(\s*options\["download"\]\s*&&\s*args\.length\s*>\s*1\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject extra words with --download before touching a page");
  }
  if (!/if\s*\(\s*args\.length\s*>\s*1\s*\)\s*throw\s+new\s+Usage\(/.test(beforePage)) {
    found.push("cmdWait must reject extra positional words before touching a page");
  }
  if (!/if\s*\(\s*forms\.length\s*===\s*0\s*\)\s*need\(args,\s*1,/.test(beforePage)) {
    found.push("cmdWait must require a target when no wait form is set before touching a page");
  }
  if (/args\.length\s*===\s*1\s*\?\s*unitMillis\(/.test(beforePage)) {
    found.push("cmdWait must not guard unitMillis with args.length === 1");
  }

  return found;
}

test("browse wait rejects extra positional words and conflicting flags before touching a page", () => {
  assert.deepEqual(violations(read(WAIT_CMD)), []);
});

test("the browse wait argument guard rejects dropped checks and post-page validation regressions", () => {
  const source = read(WAIT_CMD);
  const cases = [
    [source.replace('if (forms.length > 1)', 'if (false && forms.length > 1)'), "multiple wait forms"],
    [source.replace('NO_WORD_FORMS.some((key) => options[key] !== undefined) && args.length > 0', 'false'), "NO_WORD_FORMS"],
    [source.replace('if (options["load"] === true && args.length > 0)', 'if (false)'), "bare --load"],
    [source.replace('if (options["download"] && args.length > 1)', 'if (false)'), "--download"],
    [source.replace('if (args.length > 1) throw new Usage', 'if (false) throw new Usage'), "extra positional words"],
    [source.replace('if (options["state"] !== undefined && forms.length > 0)', 'if (false)'), "--state with non-selector"],
    [source.replace('if (options["isolated"] && options["main_world"])', 'if (false)'), "--isolated with --main-world"],
    [source.replace('if ((options["isolated"] || options["main_world"]) && options["fn"] === undefined)', 'if (false)'), "--isolated or --main-world without --fn"],
    [source.replace('if (forms.length === 0) need(args, 1,', 'if (false) need(args, 1,'), "require a target"],
    [
      source
        .replace('  if (args.length > 1) throw new Usage(`wait takes one selector or time, like 500ms, 30s or 2m, not ${args.join(" ")}`);\n', "")
        .replace('  const page = await ctx.state.page();\n', '  const page = await ctx.state.page();\n  if (args.length > 1) throw new Usage("late");\n'),
      "extra positional words",
    ],
    [source.replace('plainNumber(args[0] as string) ?? unitMillis(args[0])', 'plainNumber(args[0] as string) ?? (args.length === 1 ? unitMillis(args[0]) : undefined)'), "args.length === 1"],
  ];
  for (const [mutated, expected] of cases) {
    assert.ok(violations(mutated).some((item) => item.includes(expected)), expected);
  }
});
