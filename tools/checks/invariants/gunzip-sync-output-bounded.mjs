import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { closingBrace, topLevelArgs } from "../../../scripts/lib/rust-structure.mjs";

const SCOPES = ["apps", "plugins", "infra"];
const EXPECTED_FILES = [
  "apps/site/astro.config.mjs",
  "infra/telemetry/collector/fetch-geoip.mjs",
  "plugins/cli/ts/scripts/update-cua-driver.ts",
  "plugins/cli/ts/src/cua-skill.ts",
  "plugins/cli/ts/src/tar.ts",
];
const SOURCE_FILE = /\.[cm]?[jt]sx?$/;
const TEST_FILE = /(?:^|\/)(?:tests?|__tests__|fixtures)\/|\.(?:test|spec)\.[cm]?[jt]sx?$/;
const CALL = /\bgunzipSync\s*\(/g;
const REGEX_AFTER_WORDS = new Set([
  "return",
  "typeof",
  "case",
  "do",
  "else",
  "in",
  "of",
  "new",
  "delete",
  "void",
  "throw",
  "instanceof",
  "yield",
  "await",
]);
const UNBOUNDED_VALUE = /^(?:Infinity|\+Infinity|Number\.POSITIVE_INFINITY|undefined|null|void\s+0)$/;

function closesJsxTag(src, slash) {
  let before = slash - 1;
  while (before >= 0 && /\s/.test(src[before])) before -= 1;
  return src[before] === "<";
}

function maskJsNonCode(src) {
  const n = src.length;
  let out = "";
  let i = 0;
  let regexOk = true;
  const blank = (text) => {
    out += text.replace(/[^\n]/g, " ");
  };
  const lineComment = () => {
    const start = i;
    while (i < n && src[i] !== "\n") i += 1;
    blank(src.slice(start, i));
  };
  const blockComment = () => {
    const start = i;
    const end = src.indexOf("*/", i + 2);
    i = end < 0 ? n : end + 2;
    const text = src.slice(start, i);
    blank(text);
    return /[\r\n\u2028\u2029]/.test(text);
  };
  const quoted = (quote) => {
    const start = i;
    i += 1;
    while (i < n && src[i] !== quote && src[i] !== "\n") i += src[i] === "\\" ? Math.min(2, n - i) : 1;
    if (i < n && src[i] === quote) i += 1;
    blank(src.slice(start, i));
  };
  const regex = () => {
    const start = i;
    i += 1;
    let inClass = false;
    while (i < n && src[i] !== "\n") {
      const c = src[i];
      if (c === "\\") {
        i += Math.min(2, n - i);
        continue;
      }
      i += 1;
      if (c === "[") inClass = true;
      else if (c === "]") inClass = false;
      else if (c === "/" && !inClass) break;
    }
    while (i < n && /[a-z]/.test(src[i])) i += 1;
    blank(src.slice(start, i));
  };
  const template = () => {
    blank("`");
    i += 1;
    while (i < n && src[i] !== "`") {
      if (src[i] === "\\") {
        const step = Math.min(2, n - i);
        blank(src.slice(i, i + step));
        i += step;
      } else if (src[i] === "$" && src[i + 1] === "{") {
        out += "${";
        i += 2;
        regexOk = true;
        scan("}");
        if (i < n && src[i] === "}") {
          out += "}";
          i += 1;
        }
      } else {
        blank(src[i]);
        i += 1;
      }
    }
    if (i < n && src[i] === "`") {
      blank("`");
      i += 1;
    }
  };
  const scan = (closer) => {
    let depth = 0;
    let lineBreak = false;
    while (i < n) {
      const ch = src[i];
      const next = src[i + 1];
      if (/\s/.test(ch)) {
        if (/[\r\n\u2028\u2029]/.test(ch)) lineBreak = true;
        out += ch;
        i += 1;
        continue;
      }
      if (ch === "/" && next === "/") {
        lineComment();
        continue;
      }
      if (ch === "/" && next === "*") {
        const hadBreak = blockComment();
        lineBreak ||= hadBreak;
        continue;
      }
      if ((ch === "+" || ch === "-") && next === ch) {
        regexOk ||= lineBreak;
        lineBreak = false;
        out += src.slice(i, i + 2);
        i += 2;
        continue;
      }
      lineBreak = false;
      if (ch === "'" || ch === '"') {
        quoted(ch);
        regexOk = false;
        continue;
      }
      if (ch === "`") {
        template();
        regexOk = false;
        continue;
      }
      if (ch === "/") {
        if (regexOk && !closesJsxTag(src, i)) {
          regex();
          regexOk = false;
        } else {
          out += "/";
          i += 1;
          regexOk = true;
        }
        continue;
      }
      if (/[\w$]/.test(ch)) {
        const start = i;
        while (i < n && /[\w$]/.test(src[i])) i += 1;
        const word = src.slice(start, i);
        out += word;
        regexOk = REGEX_AFTER_WORDS.has(word);
        continue;
      }
      if (closer && depth === 0 && ch === closer) return;
      out += ch;
      if (ch === "(" || ch === "[" || ch === "{") depth += 1;
      else if (ch === ")" || ch === "]" || ch === "}") depth -= 1;
      regexOk = !(ch === ")" || ch === "]" || ch === "}" || (ch === ">" && src[i - 1] !== "="));
      i += 1;
    }
  };
  scan(null);
  return out;
}

function closingParen(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at += 1) {
    if (text[at] === "(") depth += 1;
    else if (text[at] === ")" && --depth === 0) return at;
  }
  return -1;
}

function stripOuterParens(value) {
  let current = value;
  while (current.startsWith("(") && closingParen(current, 0) === current.length - 1) {
    current = current.slice(1, -1).trim();
  }
  return current;
}

function hasBoundedMaxOutputLength(options) {
  const trimmed = options.trim();
  if (!trimmed.startsWith("{") || closingBrace(trimmed, 0) !== trimmed.length - 1) return false;
  let bounded = false;
  for (const entry of topLevelArgs(trimmed)) {
    if (entry === "") continue;
    if (entry === "maxOutputLength") {
      bounded = true;
      continue;
    }
    const match = /^maxOutputLength\s*:\s*([\s\S]+)$/.exec(entry);
    if (!match) continue;
    const value = stripOuterParens(match[1].trim());
    bounded = value.length > 0 && !UNBOUNDED_VALUE.test(value);
  }
  return bounded;
}

function unboundedGunzipSync(path, source) {
  if (!/\bgunzipSync\s*\(/.test(source)) return [];
  const code = maskJsNonCode(source);
  const hits = [];
  for (const match of code.matchAll(CALL)) {
    const before = code.slice(Math.max(0, match.index - 16), match.index);
    if (/\bfunction\s*$/.test(before)) continue;
    const open = match.index + match[0].length - 1;
    const close = closingParen(code, open);
    if (close < 0) {
      hits.push(`${path}:${source.slice(0, match.index).split("\n").length}`);
      continue;
    }
    const args = topLevelArgs(code.slice(open, close + 1));
    if (!hasBoundedMaxOutputLength(args[1] ?? "")) {
      hits.push(`${path}:${source.slice(0, match.index).split("\n").length}`);
    }
  }
  return hits;
}

test("every non-test gunzipSync call under apps, plugins and infra bounds maxOutputLength (#20482)", () => {
  for (const bad of [
    "gunzipSync(gz)",
    "zlib.gunzipSync(readFileSync(file))",
    "gunzipSync(buf, {})",
    "gunzipSync(slice(buf, maxOutputLength))",
    "gunzipSync(buf, { maxOutput: maxOutputLength })",
    "gunzipSync(buf, { nested: { maxOutputLength: 64 } })",
    "gunzipSync(buf, { maxOutputLength: Infinity })",
    "gunzipSync(buf, { maxOutputLength: undefined })",
    "gunzipSync(buf, { maxOutputLength: null })",
    "`x ${gunzipSync(buf)}`",
    "const quote = /'/; gunzipSync(buf);",
    'const quote = /"/; gunzipSync(buf);',
    "const slash = /\\/\\//; gunzipSync(buf);",
    "const x = a / b; gunzipSync(buf);",
    "const chars = /['\"]/g; gunzipSync(buf);",
    "const a = 1;\n/* block */\ngunzipSync(buf);",
  ]) {
    assert.equal(unboundedGunzipSync("a.mjs", bad).length, 1, bad);
  }
  for (const good of [
    "gunzipSync(archive, { maxOutputLength })",
    "gunzipSync(gz, { maxOutputLength: MAX_DEMO_WASM_BYTES })",
    "gunzipSync(Buffer.from(raw), {\n  maxOutputLength: 64 * 1024,\n})",
    "gunzipSync(buf, { finishFlush: 0, maxOutputLength: 64 * 1024 })",
    'const s = "gunzipSync(gz)";',
    "const re = /gunzipSync(buf)/;",
    'import { gunzipSync } from "node:zlib";',
  ]) {
    assert.deepEqual(unboundedGunzipSync("a.mjs", good), [], good);
  }
  const listed = execFileSync(
    "git",
    ["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", ...SCOPES],
    { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 },
  ).split("\0").filter(Boolean);
  const files = [...new Set(listed)].filter(
    (path) => SOURCE_FILE.test(path) && !TEST_FILE.test(path) && existsSync(join(root, path)),
  );
  for (const path of EXPECTED_FILES) {
    assert.ok(files.includes(path), path);
    assert.match(read(path), /\bgunzipSync\s*\(/, `${path} no longer calls gunzipSync`);
  }
  assert.deepEqual(
    files.flatMap((path) => unboundedGunzipSync(path, read(path))),
    [],
    "pass { maxOutputLength } to every non-test gunzipSync call under apps/, plugins/ and infra/",
  );
});
