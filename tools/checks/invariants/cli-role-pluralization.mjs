import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const BROWSE_DIR = "plugins/cli/ts/src/browse";
const TREE_FILE = "plugins/cli/ts/src/browse/snapshot/tree.ts";
const FIND_FILE = "plugins/cli/ts/src/browse/commands/find.ts";
const LOCATORS_FILE = "plugins/cli/ts/src/browse/flows/locators.ts";
const RENDER_FILE = "plugins/cli/ts/src/browse/snapshot/render.ts";
const ROLE_IDENT = /(?:^|_)(?:role|shown|altRole|altShown|headerRole)$|Role$/i;
const ROLE_PROP = /^(?:role|shown|shownRole)$/i;
const PLURAL_SUFFIX = /^(?:s|es)(?![A-Za-z0-9_])/;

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

function stringLiteralText(node) {
  const inner = unwrap(node);
  return inner && (ts.isStringLiteral(inner) || ts.isNoSubstitutionTemplateLiteral(inner)) ? inner.text : null;
}

function isRoleExpr(node, aliases) {
  const expr = unwrap(node);
  if (!expr) return false;
  if (ts.isIdentifier(expr)) return aliases.has(expr.text) || ROLE_IDENT.test(expr.text);
  if (ts.isPropertyAccessExpression(expr)) return ROLE_PROP.test(expr.name.text);
  if (ts.isElementAccessExpression(expr)) {
    const target = unwrap(expr.expression);
    if (target && ts.isIdentifier(target) && target.text === "ROLE_NAMES") return true;
    return stringLiteralText(expr.argumentExpression) === "role";
  }
  if (ts.isBinaryExpression(expr)) {
    const kind = expr.operatorToken.kind;
    if (kind === ts.SyntaxKind.QuestionQuestionToken || kind === ts.SyntaxKind.BarBarToken) {
      return isRoleExpr(expr.left, aliases) || isRoleExpr(expr.right, aliases);
    }
  }
  if (ts.isCallExpression(expr)) {
    const callee = unwrap(expr.expression);
    if (callee && ts.isIdentifier(callee) && callee.text === "String" && expr.arguments.length === 1) {
      return isRoleExpr(expr.arguments[0], aliases);
    }
  }
  return false;
}

function isPluralSuffixConditional(node) {
  const expr = unwrap(node);
  if (!expr || !ts.isConditionalExpression(expr)) return false;
  const whenTrue = stringLiteralText(expr.whenTrue);
  const whenFalse = stringLiteralText(expr.whenFalse);
  if (whenTrue === null || whenFalse === null) return false;
  return (whenTrue === "" && (whenFalse === "s" || whenFalse === "es")) || (whenFalse === "" && (whenTrue === "s" || whenTrue === "es"));
}

function collectRoleAliases(sf) {
  const aliases = new Set();
  const decls = [];
  const visit = (node) => {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) decls.push(node);
    ts.forEachChild(node, visit);
  };
  visit(sf);
  let changed = true;
  while (changed) {
    changed = false;
    for (const decl of decls) {
      const name = decl.name.text;
      if (!aliases.has(name) && isRoleExpr(decl.initializer, aliases)) {
        aliases.add(name);
        changed = true;
      }
    }
  }
  return aliases;
}

function naiveRolePlurals(source, path) {
  const sf = ts.createSourceFile(`/${path}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const aliases = collectRoleAliases(sf);
  const findings = [];
  const record = (node, label) => {
    const line = sf.getLineAndCharacterOfPosition(node.getStart(sf)).line + 1;
    findings.push(`${path}:${line}: ${label}`);
  };
  const visit = (node) => {
    if (path === TREE_FILE && ts.isFunctionDeclaration(node) && node.name?.text === "plural") return;
    if (ts.isTemplateExpression(node)) {
      for (let i = 0; i < node.templateSpans.length; i++) {
        const span = node.templateSpans[i];
        if (!isRoleExpr(span.expression, aliases)) continue;
        if (PLURAL_SUFFIX.test(span.literal.text)) {
          record(span, `\${${span.expression.getText(sf)}}${span.literal.text.slice(0, 8)}`);
        } else if (span.literal.text === "" && i + 1 < node.templateSpans.length) {
          const next = node.templateSpans[i + 1];
          if (isPluralSuffixConditional(next.expression)) {
            record(span, `\${${span.expression.getText(sf)}}\${${next.expression.getText(sf)}}`);
          }
        }
      }
    } else if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.PlusToken) {
      if (isRoleExpr(node.left, aliases)) {
        const suffix = stringLiteralText(node.right);
        if ((suffix !== null && PLURAL_SUFFIX.test(suffix)) || isPluralSuffixConditional(node.right)) {
          record(node, node.getText(sf));
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return findings;
}

function pluralCalls(source, path) {
  const sf = ts.createSourceFile(`/${path}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  let count = 0;
  const visit = (node) => {
    if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      if ((ts.isIdentifier(callee) && callee.text === "plural") || (ts.isPropertyAccessExpression(callee) && callee.name.text === "plural")) {
        count++;
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(sf);
  return count;
}

test("browse TypeScript sources pluralize ARIA roles through the shared plural helper (#20798)", () => {
  const browseFiles = files(BROWSE_DIR, (path) => path.endsWith(".ts"));
  assert.ok(browseFiles.length > 50);
  assert.deepEqual(browseFiles.flatMap((path) => naiveRolePlurals(read(path), path)), []);
  assert.ok(pluralCalls(read(FIND_FILE), FIND_FILE) >= 3);
  assert.ok(pluralCalls(read(LOCATORS_FILE), LOCATORS_FILE) >= 2);
  assert.ok(pluralCalls(read(RENDER_FILE), RENDER_FILE) >= 1);
});

test("role pluralization invariant accepts valid forms and rejects naive mutations", () => {
  const accepted = [
    "const msg = `${found.length} ${plural(shown, found.length)} match`;",
    "const msg = `${exact.length} ${plural(fingerprint.role, exact.length)} are named`;",
    "const msg = `- ${off.length} disabled ${plural(row.role, off.length)}`;",
    'const msg = `${count} ${shown} element${count === 1 ? "" : "s"}`;',
    "const wait = `${formatG(timeout)}s and ${seconds}s`;",
    "const label = plural(shown, found.length); const msg = `${found.length} ${label}`;",
  ];
  for (const sample of accepted) {
    assert.deepEqual(naiveRolePlurals(sample, "sample.ts"), [], sample);
  }

  const syntheticRejected = [
    'const msg = `${shown}${count === 1 ? "" : "s"}`;',
    'const msg = shown + "s";',
    'const msg = fingerprint.role + (count > 1 ? "s" : "");',
    "const label = ROLE_NAMES[role] ?? role; const msg = `${count} ${label}s`;",
    'const msg = `${target["role"]}s`;',
  ];
  for (const sample of syntheticRejected) {
    assert.ok(naiveRolePlurals(sample, "sample.ts").length > 0, sample);
  }

  const mutations = [
    [FIND_FILE, "${plural(shown, named.length)} show the text", "${shown}s show the text"],
    [FIND_FILE, "${plural(shown, 2)} here are:", "${shown}s here are:"],
    [FIND_FILE, "${plural(shown, found.length)} ${kind}", "${shown}s ${kind}"],
    [LOCATORS_FILE, "${plural(fingerprint.role, exact.length)} are named", "${fingerprint.role}s are named"],
    [LOCATORS_FILE, "${plural(fingerprint.role, loose.length)} are named", "${fingerprint.role}s are named"],
    [RENDER_FILE, "${plural(row.role, off.length)} (${runSpan(off)})", '${row.role}${off.length > 1 ? "s" : ""} (${runSpan(off)})'],
  ];
  for (const [path, target, replacement] of mutations) {
    const source = read(path);
    assert.ok(source.includes(target), `missing target in ${path}: ${target}`);
    const mutated = source.replace(target, replacement);
    assert.notEqual(mutated, source, path);
    assert.ok(naiveRolePlurals(mutated, path).length > 0, `expected failure for ${path}: ${replacement}`);
  }
});
