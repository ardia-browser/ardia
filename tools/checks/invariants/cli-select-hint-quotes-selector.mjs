import assert from "node:assert/strict";
import { test } from "node:test";
import { files, readCode, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const BROWSE_DIR = "plugins/cli/ts/src/browse";
const REQUIRED_FILES = ["plugins/cli/ts/src/browse/act/fields.ts", "plugins/cli/ts/src/browse/commands/act.ts"];
const HINT_CMD = /(?:ardia\s+browse\s+select|\\`select|read\s+-s)(?=\s)/g;
const IMPORT_QUOTE = /\bimport\s*\{[^}]*\b(?:quoteShellWord|joinShellWords)\b[^}]*\}\s*from\s*["'][^"']*shell-words\.ts["']/;

function balancedEnd(text, start, open, close) {
  for (let i = start, depth = 0; i < text.length; i += 1) {
    const ch = text[i];
    if (ch === "'" || ch === '"') {
      for (i += 1; i < text.length && text[i] !== ch; i += 1) if (text[i] === "\\") i += 1;
    } else if (ch === open) depth += 1;
    else if (ch === close && (depth -= 1) === 0) return i;
  }
  return -1;
}

function isQuotedExpr(expr) {
  const match = /^(?:quoteShellWord|joinShellWords)\(/.exec(expr);
  return match !== null && balancedEnd(expr, match[0].length - 1, "(", ")") === expr.length - 1;
}

function skipLiteralArg(code, start) {
  let i = start;
  while (i < code.length) {
    const ch = code[i];
    if (ch === " " || ch === "\t" || ch === "\n" || ch === "\r" || ch === "`" || ch === ";" || ch === ")") break;
    if (ch === "\\" && (code[i + 1] === "`" || code[i + 1] === "n" || code[i + 1] === "r")) break;
    if (code.startsWith("${", i)) break;
    if (ch === "'" || ch === '"') {
      let j = i + 1;
      while (j < code.length && code[j] !== ch) {
        if (code[j] === "\n" || code[j] === "\r" || code[j] === "`" || code.startsWith("${", j)) return -1;
        if (code[j] === "\\" && (code[j + 1] === "`" || code[j + 1] === "n" || code[j + 1] === "r")) return -1;
        if (code[j] === "\\" && (ch === '"' || code[j + 1] === "\\")) j += 1;
        j += 1;
      }
      if (j >= code.length || code[j] !== ch) return -1;
      i = j + 1;
    } else if (ch === "\\") {
      if (i + 1 >= code.length) return -1;
      i += 2;
    } else i += 1;
  }
  return i > start ? i : -1;
}

function hintQuotingProblems(path, source) {
  const code = withoutComments(source, path);
  const problems = [];
  let checked = 0;
  for (const match of code.matchAll(HINT_CMD)) {
    let at = match.index + match[0].length;
    while (at < code.length) {
      while (code[at] === " " || code[at] === "\t") at += 1;
      if (code.startsWith("${", at)) {
        const close = balancedEnd(code, at + 1, "{", "}");
        if (close < 0) {
          problems.push(`${path}: unterminated interpolation after ${match[0]}`);
          break;
        }
        const expr = code.slice(at + 2, close).trim();
        checked += 1;
        if (!isQuotedExpr(expr)) problems.push(`${path}: unquoted ${match[0]} argument: ${expr}`);
        at = close + 1;
      } else if (code[at] === "<") {
        const close = code.indexOf(">", at + 1);
        if (close < 0 || /[\n\r`;)]/.test(code.slice(at + 1, close))) break;
        at = close + 1;
      } else {
        const next = skipLiteralArg(code, at);
        if (next < 0) break;
        at = next;
      }
    }
  }
  if (checked > 0 && !IMPORT_QUOTE.test(code)) problems.push(`${path}: missing shell-words import`);
  return { checked, problems };
}

test("browse select and read -s command hints shell-quote interpolated arguments (#20744)", () => {
  const checkedFiles = new Set();
  const problems = [];
  for (const path of files(BROWSE_DIR, (file) => file.endsWith(".ts"))) {
    const result = hintQuotingProblems(path, readCode(path));
    if (result.checked > 0) checkedFiles.add(path);
    problems.push(...result.problems);
  }
  for (const path of REQUIRED_FILES) assert.ok(checkedFiles.has(path), `expected select hint in ${path}`);
  assert.deepEqual(problems, []);
});

test("the select-hint quoting invariant catches unquoted selectors and options and accepts quoted ones", () => {
  const imp = 'import { quoteShellWord } from "../../util/shell-words.ts";\n';
  const ok = (body) => assert.deepEqual(hintQuotingProblems("a.ts", imp + body).problems, []);
  const bad = (src, expected) => assert.deepEqual(hintQuotingProblems("a.ts", src).problems, expected);
  ok('const s = `To pick one: ardia browse select ${quoteShellWord(selector)} ${quoteShellWord(best)}`;');
  ok('const s = `pick from it with \\`select ${quoteShellWord(element.label.trim())} <option>\\``;');
  ok('const s = `more: read -s ${quoteShellWord(where)}`;');
  ok('const s = `pick from it with \\`select @e4 <option>\\`; then ${other}`;');
  ok('const s = `(ardia browse select ${quoteShellWord(selector)}) ${other}`;');
  ok('const s = `ardia browse select ${quoteShellWord(selector)}\\n${other}`;');
  ok('const s = `ardia browse select \'unclosed ${other}`;');
  bad(imp + 'const s = `To pick one: ardia browse select @e4 ${best}`;', ["a.ts: unquoted ardia browse select argument: best"]);
  bad(imp + 'const s = `To pick one: ardia browse select ${quoteShellWord(selector)} Paris ${best}`;', ["a.ts: unquoted ardia browse select argument: best"]);
  bad(imp + 'const s = `To pick one: ardia browse select \'#city input\' ${best}`;', ["a.ts: unquoted ardia browse select argument: best"]);
  bad(imp + 'const s = `To pick one: ardia browse select ${selector} ${quoteShellWord(best)}`;', ["a.ts: unquoted ardia browse select argument: selector"]);
  bad(imp + 'const s = `To pick one: ardia browse select ${quoteShellWord(selector)} ${best}`;', ["a.ts: unquoted ardia browse select argument: best"]);
  bad(imp + 'const s = `pick from it with \\`select ${element.label} <option>\\``;', ["a.ts: unquoted \\`select argument: element.label"]);
  bad(imp + 'const s = `more: read -s ${where}`;', ["a.ts: unquoted read -s argument: where"]);
  bad(imp + 'const s = `To pick one: ardia browse select ${quoteShellWord(selector) + extra} ${quoteShellWord(best)}`;', ["a.ts: unquoted ardia browse select argument: quoteShellWord(selector) + extra"]);
  bad('const s = `To pick one: ardia browse select ${quoteShellWord(selector)}`;', ["a.ts: missing shell-words import"]);
});
