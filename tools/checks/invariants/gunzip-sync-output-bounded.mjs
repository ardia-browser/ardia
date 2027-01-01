import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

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
const UNBOUNDED_IDS = new Set(["undefined", "Infinity", "NaN"]);
const NUMBER_UNBOUNDED = new Set(["POSITIVE_INFINITY", "NEGATIVE_INFINITY", "NaN"]);

function scriptKind(path) {
  if (/\.tsx$/.test(path)) return ts.ScriptKind.TSX;
  if (/\.jsx$/.test(path)) return ts.ScriptKind.JSX;
  if (/\.[cm]?js$/.test(path)) return ts.ScriptKind.JS;
  return ts.ScriptKind.TS;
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

function stringText(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function propertyNameText(name) {
  if (!name) return null;
  if (ts.isIdentifier(name) || ts.isStringLiteral(name) || ts.isNoSubstitutionTemplateLiteral(name)) return name.text;
  if (ts.isComputedPropertyName(name)) return stringText(name.expression);
  return null;
}

function isGunzipSyncCallee(expression) {
  const callee = unwrap(expression);
  if (!callee) return false;
  if (ts.isIdentifier(callee)) return callee.text === "gunzipSync";
  if (ts.isPropertyAccessExpression(callee)) return callee.name.text === "gunzipSync";
  if (ts.isElementAccessExpression(callee)) return stringText(callee.argumentExpression) === "gunzipSync";
  return false;
}

function isUnboundedExpr(node) {
  const expr = unwrap(node);
  if (!expr) return true;
  if (expr.kind === ts.SyntaxKind.NullKeyword || ts.isVoidExpression(expr)) return true;
  if (ts.isIdentifier(expr)) return UNBOUNDED_IDS.has(expr.text);
  if (ts.isPrefixUnaryExpression(expr) && (expr.operator === ts.SyntaxKind.PlusToken || expr.operator === ts.SyntaxKind.MinusToken)) {
    const operand = unwrap(expr.operand);
    if (operand && ts.isIdentifier(operand) && (operand.text === "Infinity" || operand.text === "NaN")) return true;
    if (
      operand &&
      ts.isPropertyAccessExpression(operand) &&
      ts.isIdentifier(unwrap(operand.expression)) &&
      unwrap(operand.expression).text === "Number" &&
      NUMBER_UNBOUNDED.has(operand.name.text)
    ) {
      return true;
    }
    return false;
  }
  if (ts.isPropertyAccessExpression(expr)) {
    const target = unwrap(expr.expression);
    if (target && ts.isIdentifier(target)) {
      if (target.text === "Number" && NUMBER_UNBOUNDED.has(expr.name.text)) return true;
      if (target.text === "globalThis" && UNBOUNDED_IDS.has(expr.name.text)) return true;
    }
  }
  return false;
}

function hasBoundedMaxOutputLength(args) {
  if (args.length < 2 || ts.isSpreadElement(args[0]) || ts.isSpreadElement(args[1])) return false;
  const opts = unwrap(args[1]);
  if (!opts || !ts.isObjectLiteralExpression(opts)) return false;
  let bounded = false;
  for (const prop of opts.properties) {
    if (ts.isSpreadAssignment(prop)) {
      bounded = false;
      continue;
    }
    if (ts.isShorthandPropertyAssignment(prop)) {
      if (prop.name.text === "maxOutputLength") bounded = true;
      continue;
    }
    if (ts.isPropertyAssignment(prop)) {
      if (propertyNameText(prop.name) === "maxOutputLength") bounded = !isUnboundedExpr(prop.initializer);
      continue;
    }
    if (
      (ts.isGetAccessorDeclaration(prop) || ts.isSetAccessorDeclaration(prop) || ts.isMethodDeclaration(prop)) &&
      propertyNameText(prop.name) === "maxOutputLength"
    ) {
      bounded = false;
    }
  }
  return bounded;
}

function unboundedGunzipSync(path, source) {
  if (!/\bgunzipSync\b/.test(source)) return [];
  const sf = ts.createSourceFile(`/${path}`, source, ts.ScriptTarget.Latest, true, scriptKind(path));
  const hits = [];
  const visit = (node) => {
    if (ts.isCallExpression(node) && isGunzipSyncCallee(node.expression) && !hasBoundedMaxOutputLength(node.arguments)) {
      const line = sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1;
      hits.push(`${path}:${line}`);
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return hits;
}

test("every non-test gunzipSync call under apps, plugins and infra bounds maxOutputLength (#20482)", () => {
  for (const bad of [
    "gunzipSync(gz)",
    "zlib.gunzipSync(readFileSync(file))",
    'zlib["gunzipSync"](gz)',
    "gunzipSync(buf, {})",
    "gunzipSync(slice(buf, maxOutputLength))",
    "gunzipSync(buf, { maxOutput: maxOutputLength })",
    "gunzipSync(buf, { nested: { maxOutputLength: 64 } })",
    "gunzipSync(buf, { maxOutputLength: Infinity })",
    "gunzipSync(buf, { maxOutputLength: undefined })",
    "gunzipSync(buf, { maxOutputLength: null })",
    "gunzipSync(buf, { maxOutputLength: NaN })",
    "gunzipSync(buf, { maxOutputLength: void 0 })",
    "gunzipSync(buf, { maxOutputLength: Number.POSITIVE_INFINITY })",
    "gunzipSync(buf, { maxOutputLength: 64, ...{ maxOutputLength: undefined } })",
    "gunzipSync(buf, { maxOutputLength: 64, ...extra })",
    "`x ${gunzipSync(buf)}`",
    "const quote = /'/; gunzipSync(buf);",
    'const quote = /"/; gunzipSync(buf);',
    "const slash = /\\/\\//; gunzipSync(buf);",
    "const x = a / b; gunzipSync(buf);",
    "const of = 4; const x = of / 2; gunzipSync(buf);",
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
    "gunzipSync(buf, ({ maxOutputLength: 64 }))",
    "gunzipSync(buf, { ...extra, maxOutputLength: 64 })",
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
