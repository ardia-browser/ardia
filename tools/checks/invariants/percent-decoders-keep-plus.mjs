import assert from "node:assert/strict";
import { test } from "node:test";
import { read, trackedFiles } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");
const VAULT = "plugins/cloud-vault/src/";
const QUERY_READER = "queryOf";
const PLUS = /^(?:\\\+|\[\\?\+\]|\\x2b|\\u002b)\+?$/i;

const literal = (node) => (node && ts.isStringLiteralLike(node) ? node.text : null);
const isPlus = (node) =>
  literal(node) === "+" || Boolean(node && ts.isRegularExpressionLiteral(node) && PLUS.test(node.text.slice(1, node.text.lastIndexOf("/"))));
const isSpace = (node) => literal(node) === " " || literal(node) === "%20";
const foldsPlus = (node) =>
  ts.isCallExpression(node) &&
  ts.isPropertyAccessExpression(node.expression) &&
  /^replace(?:All)?$/.test(node.expression.name.text) &&
  isPlus(node.arguments[0]) &&
  isSpace(node.arguments[1]);
const isDecode = (node) => ts.isCallExpression(node) && ts.isIdentifier(node.expression) && /^decodeURI(?:Component)?$/.test(node.expression.text);

function plusFolds(path, source) {
  const file = ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true);
  const found = [];
  const walk = (node, owner, decoding) => {
    const name = ts.isFunctionLike(node) ? (node.name ?? node.parent?.name)?.getText(file) ?? owner : owner;
    const inside = decoding || isDecode(node);
    if (foldsPlus(node)) {
      const at = `${path}:${file.getLineAndCharacterOfPosition(node.getStart(file)).line + 1}`;
      if (inside) found.push(`${at}: a percent-decoder turns + into a space; do that to the query string before splitting it`);
      else if (path.startsWith(VAULT) && name !== QUERY_READER) found.push(`${at}: only ${QUERY_READER} may turn + into a space`);
    }
    ts.forEachChild(node, (child) => walk(child, name, inside));
  };
  walk(file, "", false);
  return found;
}

test("the plus check catches a decoder that eats plus signs", () => {
  const vault = `${VAULT}totp.ts`;
  const count = (source, path = vault) => plusFolds(path, source).length;
  for (const fold of ['replace(/\\+/g, " ")', 'replaceAll("+", " ")', 'replace(/[+]/g, "%20")', "replace(/\\x2B/g, ' ')"]) {
    assert.equal(count(`function decode(text) { return decodeURIComponent(text.${fold}); }`), 1, fold);
    assert.equal(count(`function queryOf(text) { return decodeURIComponent(text.${fold}); }`, "plugins/other/src/a.ts"), 1, fold);
    assert.equal(count(`const decode = (text) => { const spaced = text.${fold}; return decodeURIComponent(spaced); };`), 1, fold);
    assert.equal(count(`function queryOf(text) { return text.${fold}.split("&").map((pair) => decodeURIComponent(pair)); }`), 0, fold);
  }
  assert.equal(count("function decode(text) { return decodeURIComponent(text); }"), 0);
  assert.equal(count('function base64Url(text) { return text.replace(/\\+/g, "-"); }'), 0);
});

test("a percent-decoder shared with URL paths keeps plus signs", () => {
  const sources = trackedFiles().filter(
    (path) => /^(?:plugins|apps)\/.*\.[cm]?[jt]sx?$/.test(path) && !/(?:^|\/)(?:vendor|node_modules|dist)\/|\.min\.js$/.test(path),
  );
  assert.ok(sources.includes(`${VAULT}totp.ts`));
  const candidates = sources.filter((path) => /\breplace(?:All)?\(/.test(read(path)) && /decodeURI/.test(read(path)) || path.startsWith(VAULT));
  assert.deepEqual(candidates.flatMap((path) => plusFolds(path, read(path))), []);
});
