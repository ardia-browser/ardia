import assert from "node:assert/strict";
import { test } from "node:test";
import { readCode, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const BUILD_PATH = "plugins/cli/ts/src/scripts/build.ts";

function callArguments(source, openParen) {
  if (openParen < 0 || source[openParen] !== "(") return null;
  for (let at = openParen, depth = 0; at < source.length; at += 1) {
    if (source[at] === "(") depth += 1;
    else if (source[at] === ")" && (depth -= 1) === 0) return source.slice(openParen + 1, at);
  }
  return null;
}

function userscriptDecoderProblems(source) {
  const code = withoutComments(source, BUILD_PATH);
  const problems = [];
  let decoders = 0;
  for (const match of code.matchAll(/\bnew\s+TextDecoder\s*\(/g)) {
    decoders += 1;
    const args = callArguments(code, match.index + match[0].length - 1);
    if (args === null) {
      problems.push("unterminated TextDecoder call");
      continue;
    }
    if (/\bignoreBOM\s*:\s*(?!false(?:\s*[,}]|$))\S/.test(args)) {
      problems.push(`TextDecoder keeps UTF-8 BOM: ${args.trim()}`);
    }
    if (!/\bfatal\s*:\s*true\b/.test(args)) {
      problems.push(`TextDecoder drops fatal UTF-8 validation: ${args.trim()}`);
    }
  }
  if (decoders === 0) problems.push("no TextDecoder found in scripts/build.ts");
  return problems;
}

test("userscript source decoding in plugins/cli/ts/src/scripts/build.ts strips UTF-8 BOMs and stays fatal (#20642)", () => {
  assert.deepEqual(userscriptDecoderProblems(readCode(BUILD_PATH)), []);
});

test("the userscript BOM decoder check rejects ignoreBOM: true and non-fatal decoders", () => {
  assert.deepEqual(userscriptDecoderProblems('const STRICT_UTF8 = new TextDecoder("utf-8", { fatal: true });'), []);
  assert.deepEqual(userscriptDecoderProblems('const STRICT_UTF8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: false });'), []);
  assert.deepEqual(userscriptDecoderProblems('const STRICT_UTF8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });'), [
    'TextDecoder keeps UTF-8 BOM: "utf-8", { fatal: true, ignoreBOM: true }',
  ]);
  assert.deepEqual(userscriptDecoderProblems('const STRICT_UTF8 = new TextDecoder("utf-8", { ignoreBOM: true });'), [
    'TextDecoder keeps UTF-8 BOM: "utf-8", { ignoreBOM: true }',
    'TextDecoder drops fatal UTF-8 validation: "utf-8", { ignoreBOM: true }',
  ]);
  assert.deepEqual(userscriptDecoderProblems('const STRICT_UTF8 = new TextDecoder("utf-8");'), [
    'TextDecoder drops fatal UTF-8 validation: "utf-8"',
  ]);
  assert.deepEqual(userscriptDecoderProblems("export function readText() { return ''; }"), [
    "no TextDecoder found in scripts/build.ts",
  ]);
});
