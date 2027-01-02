import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { read, root } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const SRC_DIR = "plugins/cloud-vault/src";
const EDITOR_FILE = `${SRC_DIR}/editor.ts`;
const PANEL_FILE = `${SRC_DIR}/panel.tsx`;

function parseSource(path, source) {
  const kind = path.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  return ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, kind);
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

function visit(node, fn) {
  fn(node);
  ts.forEachChild(node, (child) => visit(child, fn));
}

function staticString(node) {
  const expr = unwrap(node);
  return expr && (ts.isStringLiteral(expr) || ts.isNoSubstitutionTemplateLiteral(expr)) ? expr.text : null;
}

function isCallTo(node, name) {
  const expr = unwrap(node);
  if (!expr || !ts.isCallExpression(expr)) return false;
  const callee = unwrap(expr.expression);
  return Boolean(callee && ts.isIdentifier(callee) && callee.text === name);
}

function containsHostLabel(node, hostVars) {
  let found = false;
  visit(node, (child) => {
    if (isCallTo(child, "hostLabel")) found = true;
    else if (ts.isIdentifier(child) && hostVars.has(child.text)) found = true;
  });
  return found;
}

function isSchemeConcat(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isBinaryExpression(expr) || expr.operatorToken.kind !== ts.SyntaxKind.PlusToken) return false;
  const leftText = staticString(expr.left);
  return leftText !== null && /https?:\/\/$/i.test(leftText);
}

function isSchemeTemplate(node) {
  return ts.isTemplateExpression(node) && (/^https?:\/\//i.test(node.head.text) || /https?:\/\/$/i.test(node.head.text));
}

function collectHostLabelVars(sf) {
  const vars = new Set();
  visit(sf, (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer && isCallTo(node.initializer, "hostLabel")) {
      vars.add(node.name.text);
    }
  });
  return vars;
}

function checkNewDraft(source) {
  const sf = parseSource(EDITOR_FILE, source);
  let found = null;
  for (const stmt of sf.statements) {
    if (ts.isFunctionDeclaration(stmt) && stmt.name?.text === "newDraft") {
      const exported = stmt.modifiers?.some((mod) => mod.kind === ts.SyntaxKind.ExportKeyword);
      if (exported && stmt.body) found = stmt;
    }
  }
  if (!found) return [`${EDITOR_FILE}: missing exported newDraft function`];
  const issues = [];
  let callsParseOrigin = false;
  let readsOrigin = false;
  visit(found.body, (node) => {
    if (isCallTo(node, "parseOrigin")) callsParseOrigin = true;
    if (ts.isPropertyAccessExpression(node) && node.name.text === "origin") readsOrigin = true;
    if (isCallTo(node, "hostLabel")) issues.push(`${EDITOR_FILE}: newDraft must not call hostLabel`);
    if (isSchemeTemplate(node)) issues.push(`${EDITOR_FILE}: newDraft must not interpolate a URL template`);
    if (isSchemeConcat(node)) issues.push(`${EDITOR_FILE}: newDraft must not concatenate an http(s) URL string`);
  });
  if (!callsParseOrigin) issues.push(`${EDITOR_FILE}: newDraft must derive the draft URL via parseOrigin`);
  if (!readsOrigin) issues.push(`${EDITOR_FILE}: newDraft must read .origin from parseOrigin`);
  return issues;
}

function jsxAttrMap(node) {
  const attrs = new Map();
  for (const prop of node.attributes.properties) {
    if (ts.isJsxAttribute(prop) && ts.isIdentifier(prop.name)) attrs.set(prop.name.text, prop.initializer ?? null);
  }
  return attrs;
}

function attrString(init) {
  if (!init) return null;
  if (ts.isStringLiteral(init)) return init.text;
  if (ts.isJsxExpression(init) && init.expression) return staticString(init.expression);
  return null;
}

function checkPanelNewLogin(source) {
  const sf = parseSource(PANEL_FILE, source);
  const buttons = [];
  visit(sf, (node) => {
    if (!ts.isJsxSelfClosingElement(node) && !ts.isJsxOpeningElement(node)) return;
    if (!ts.isIdentifier(node.tagName) || node.tagName.text !== "Button") return;
    const attrs = jsxAttrMap(node);
    if (attrString(attrs.get("label")) === "New Login") buttons.push(attrs);
  });
  if (buttons.length === 0) return [`${PANEL_FILE}: missing <Button label="New Login" />`];
  const issues = [];
  for (const attrs of buttons) {
    const onClick = attrs.get("onClick");
    if (!onClick || !ts.isJsxExpression(onClick) || !onClick.expression) {
      issues.push(`${PANEL_FILE}: New Login button must define an onClick handler`);
      continue;
    }
    let delegatesToNewDraft = false;
    visit(onClick.expression, (node) => {
      if (ts.isCallExpression(node)) {
        const callee = unwrap(node.expression);
        if (callee && ts.isPropertyAccessExpression(callee) && callee.name.text === "open" && node.arguments.length >= 1 && isCallTo(node.arguments[0], "newDraft")) {
          delegatesToNewDraft = true;
        }
      }
      if (ts.isIdentifier(node) && (node.text === "hostLabel" || node.text === "EMPTY_DRAFT")) {
        issues.push(`${PANEL_FILE}: New Login onClick must not reference ${node.text}`);
      }
      if (isSchemeTemplate(node)) issues.push(`${PANEL_FILE}: New Login onClick must not interpolate a URL template`);
      if (isSchemeConcat(node)) issues.push(`${PANEL_FILE}: New Login onClick must not concatenate an http(s) URL string`);
    });
    if (!delegatesToNewDraft) issues.push(`${PANEL_FILE}: New Login onClick must call *.open(newDraft(...))`);
  }
  return issues;
}

function findHostLabelUrlInterpolations(source, path) {
  const sf = parseSource(path, source);
  const hostVars = collectHostLabelVars(sf);
  const hits = [];
  visit(sf, (node) => {
    if (ts.isTemplateExpression(node)) {
      const startsWithScheme = /^https?:\/\//i.test(node.head.text);
      const endsWithScheme = /https?:\/\/$/i.test(node.head.text);
      const interpolatesHost = node.templateSpans.some((span) => containsHostLabel(span.expression, hostVars));
      if (startsWithScheme || (endsWithScheme && interpolatesHost)) {
        hits.push(`${path}: interpolated http(s) URL template`);
      }
    } else if (isSchemeConcat(node) && containsHostLabel(node.right, hostVars)) {
      hits.push(`${path}: concatenated http(s) URL with hostLabel`);
    }
  });
  return hits;
}

test("cloud-vault new login drafts derive their origin from parseOrigin (#20620)", () => {
  const oldPanel = 'function Vault() { const site = hostLabel(tab?.url); return <Button label="New Login" primary onClick={() => state.open({ ...EMPTY_DRAFT, url: tab?.url && /^https:/.test(tab.url) ? `https://${site}` : "" })} />; }';
  const concatPanel = 'function Vault() { return <Button label="New Login" primary onClick={() => state.open({ ...EMPTY_DRAFT, url: "https://" + hostLabel(tab?.url) })} />; }';
  const rawUrlPanel = 'function Vault() { return <Button label="New Login" primary onClick={() => state.open({ ...EMPTY_DRAFT, url: tab?.url ?? "" })} />; }';
  assert.ok(checkPanelNewLogin(oldPanel).length > 0);
  assert.ok(checkPanelNewLogin(concatPanel).length > 0);
  assert.ok(checkPanelNewLogin(rawUrlPanel).length > 0);

  const hostLabelNewDraft = "export function newDraft(url: string | null | undefined): Draft { return { ...EMPTY_DRAFT, url: url && /^https:/.test(url) ? `https://${hostLabel(url)}` : \"\" }; }";
  const hostOnlyNewDraft = "export function newDraft(url: string | null | undefined): Draft { const page = url ? parseOrigin(url) : null; return { ...EMPTY_DRAFT, url: page?.scheme === \"https\" ? `https://${page.host}` : \"\" }; }";
  const noParseOriginNewDraft = "export function newDraft(url: string | null | undefined): Draft { return { ...EMPTY_DRAFT, url: url ? url.origin : \"\" }; }";
  assert.ok(checkNewDraft(hostLabelNewDraft).length > 0);
  assert.ok(checkNewDraft(hostOnlyNewDraft).length > 0);
  assert.ok(checkNewDraft(noParseOriginNewDraft).length > 0);

  assert.equal(findHostLabelUrlInterpolations("const site = hostLabel(u); const a = `https://${site}`;", "sample.ts").length, 1);
  assert.equal(findHostLabelUrlInterpolations('const a = "https://" + hostLabel(u);', "sample.ts").length, 1);
  assert.deepEqual(findHostLabelUrlInterpolations('const site = hostLabel(u); const label = `${n} saved for ${site}`; const DEFAULT_SERVER = "https://vault.ardia.dev";', "sample.ts"), []);

  assert.deepEqual(checkNewDraft(read(EDITOR_FILE)), []);
  assert.deepEqual(checkPanelNewLogin(read(PANEL_FILE)), []);

  const srcFiles = readdirSync(join(root, SRC_DIR))
    .filter((name) => /\.(?:ts|tsx)$/.test(name) && name !== "matching.ts")
    .sort();
  assert.ok(srcFiles.includes("editor.ts"));
  assert.ok(srcFiles.includes("panel.tsx"));
  const interpolations = srcFiles.flatMap((name) => {
    const path = `${SRC_DIR}/${name}`;
    return findHostLabelUrlInterpolations(read(path), path);
  });
  assert.deepEqual(interpolations, []);
});
