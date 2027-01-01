import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root, withoutComments } from "../../../scripts/lib/gpui-source.mjs";
import { topLevelArgs } from "../../../scripts/lib/rust-structure.mjs";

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
const MAX_OUTPUT = /\bmaxOutputLength\b/;
const UNBOUNDED_MAX_OUTPUT = /\bmaxOutputLength\s*:\s*(?:Infinity|undefined)\b/;

function maskJsStrings(code) {
  let out = "";
  const templateBraces = [];
  let i = 0;
  const pushBlank = (text) => {
    out += text.replace(/[^\n]/g, " ");
  };
  const consumeTemplateBody = () => {
    while (i < code.length) {
      const c = code[i];
      if (c === "\\") {
        pushBlank(code.slice(i, i + 2));
        i += 2;
        continue;
      }
      if (c === "$" && code[i + 1] === "{") {
        out += "${";
        i += 2;
        templateBraces.push(1);
        return;
      }
      out += c === "\n" ? "\n" : " ";
      i += 1;
      if (c === "`") return;
    }
  };
  while (i < code.length) {
    const ch = code[i];
    if (ch === "'" || ch === '"') {
      const quote = ch;
      out += " ";
      i += 1;
      while (i < code.length) {
        const c = code[i];
        if (c === "\\") {
          pushBlank(code.slice(i, i + 2));
          i += 2;
          continue;
        }
        out += c === "\n" ? "\n" : " ";
        i += 1;
        if (c === quote) break;
      }
      continue;
    }
    if (ch === "`") {
      out += " ";
      i += 1;
      consumeTemplateBody();
      continue;
    }
    if (templateBraces.length > 0) {
      if (ch === "{") templateBraces[templateBraces.length - 1] += 1;
      else if (ch === "}") {
        templateBraces[templateBraces.length - 1] -= 1;
        if (templateBraces[templateBraces.length - 1] === 0) {
          templateBraces.pop();
          out += "}";
          i += 1;
          consumeTemplateBody();
          continue;
        }
      }
    }
    out += ch;
    i += 1;
  }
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

function unboundedGunzipSync(path, source) {
  const code = maskJsStrings(withoutComments(source, path));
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
    const options = args[1] ?? "";
    if (!MAX_OUTPUT.test(options) || UNBOUNDED_MAX_OUTPUT.test(options)) {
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
    "gunzipSync(buf, { maxOutputLength: Infinity })",
    "gunzipSync(buf, { maxOutputLength: undefined })",
    "`x ${gunzipSync(buf)}`",
  ]) {
    assert.equal(unboundedGunzipSync("a.mjs", bad).length, 1, bad);
  }
  for (const good of [
    "gunzipSync(archive, { maxOutputLength })",
    "gunzipSync(gz, { maxOutputLength: MAX_DEMO_WASM_BYTES })",
    "gunzipSync(Buffer.from(raw), {\n  maxOutputLength: 64 * 1024,\n})",
    'const s = "gunzipSync(gz)";',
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
