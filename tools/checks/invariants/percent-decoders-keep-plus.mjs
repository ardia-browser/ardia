import assert from "node:assert/strict";
import { test } from "node:test";
import { read, readCode, trackedFiles } from "../../../scripts/lib/gpui-source.mjs";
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

const ANDROID = "mobile/shared/android/src/main/java/com/ardia";
const PHONE_DECODERS = [
  "apps/android/app/src/main/kotlin/com/ardia/android/browse/PageTranslation.kt#queryItems",
  "apps/android/app/src/main/kotlin/com/ardia/android/browse/PageTranslation.kt#queryItems",
  "apps/ios/ArdiaUI/Sources/ArdiaShell/Core/SearchHistoryQuery.swift#decode",
  `${ANDROID}/browser/BrowserUrl.kt#percentDecoded`,
  `${ANDROID}/chatgpt/ChatGPTAuth.kt#decoded`,
  `${ANDROID}/phone/PageTranslation.kt#decoded`,
  `${ANDROID}/research/ResearchSearch.kt#queryValue`,
];
const PHONE_FOLD =
  /^import java\.net\.(?:\*|URLDecoder as \w+)|(?<!^import java\.net\.)\bURLDecoder\b|\.(?:replace(?:All)?|replacingOccurrences|replacing)\(\s*(?:of:\s*)?(?:Regex\()?["'](?:(?:\\\\)?\+|\[\+\])["'](?:\.toRegex\(\)|\))?,\s*(?:with:\s*)?["'](?: |%20)["']/gm;
const ENCODED = /URLEncoder\.encode\((?:[^()]|\([^()]*\))*\)\s*$/;

function phoneFolds(path, source) {
  return [...source.matchAll(PHONE_FOLD)]
    .filter(({ index }) => !ENCODED.test(source.slice(0, index)))
    .map(({ index }) => `${path}#${[...source.slice(0, index).matchAll(/\bfunc?\s+(?:<[^>]*>\s*)?(?:[\w<>?]+\.)*(\w+)/g)].at(-1)?.[1] ?? ""}`);
}

test("the phone plus check catches a decoder that eats plus signs", () => {
  const owners = (source) => phoneFolds("A.kt", source);
  assert.deepEqual(owners('import java.net.URLDecoder\nfun link(value: String) = URLDecoder.decode(value, "UTF-8")'), ["A.kt#link"]);
  assert.deepEqual(owners('fun link(value: String) = java.net.URLDecoder.decode(value, "UTF-8")'), ["A.kt#link"]);
  assert.deepEqual(owners("import java.net.URLDecoder as Decoder"), ["A.kt#"]);
  assert.deepEqual(owners("import java.net.*"), ["A.kt#"]);
  assert.deepEqual(owners("fun link(value: String) = Uri.decode(value.replace('+', ' '))"), ["A.kt#link"]);
  for (const fold of ['replaceAll("\\\\+", " ")', 'replaceAll("[+]", "%20")', 'replace(Regex("\\\\+"), " ")', 'replace("\\\\+".toRegex(), " ")']) {
    assert.deepEqual(owners(`fun link(value: String) = Uri.decode(value.${fold})`), ["A.kt#link"], fold);
  }
  assert.deepEqual(owners("fun link(value: String) = URLDecoder.decode(value)\nval extra = URLDecoder.decode(raw)"), ["A.kt#link", "A.kt#link"]);
  assert.deepEqual(owners("fun link() = 1\nfun <T> T.other(value: String) = URLDecoder.decode(value)"), ["A.kt#other"]);
  assert.deepEqual(owners('func link(_ text: String) { text.replacingOccurrences(of: "+", with: " ") }'), ["A.kt#link"]);
  assert.deepEqual(owners('func link(_ text: String) { text.replacing("+", with: " ") }'), ["A.kt#link"]);
  assert.deepEqual(owners('fun encoded(value: String) = URLEncoder.encode(value, "UTF-8").replace("+", "%20")'), []);
  assert.deepEqual(owners('fun encoded(value: String) = URLEncoder.encode(value, Charsets.UTF_8.name()).replace("+", "%20")'), []);
  assert.deepEqual(owners('fun encoded(value: String) = URLEncoder.encode(\n  value,\n  "UTF-8",\n)\n  .replace("+", "%20")'), []);
  assert.deepEqual(owners('fun link(a: String, b: String) = URLEncoder.encode(a, "UTF-8") + Uri.decode(b.trim().replace("+", " "))'), ["A.kt#link"]);
  assert.deepEqual(owners('fun link(a: String, b: String) = URLEncoder.encode(a, "UTF-8") + b.trim().replace("+", "%20")'), ["A.kt#link"]);
  assert.deepEqual(owners("fun link(value: String) = BrowserUrl.percentDecoded(value)"), []);
});

test("phone code turns + into a space only in query strings", () => {
  const sources = trackedFiles().filter((path) => /^(?:apps|mobile)\/.*\.(?:kt|java|swift)$/.test(path) && !/\/(?:test|androidTest|Tests)\//.test(path));
  for (const suffix of [".kt", ".swift"]) assert.ok(sources.some((path) => path.endsWith(suffix)));
  assert.deepEqual(
    sources.flatMap((path) => phoneFolds(path, readCode(path))).sort(),
    [...PHONE_DECODERS].sort(),
    "decode with BrowserUrl.percentDecoded or removingPercentEncoding, or list a function that reads a query string",
  );
});
