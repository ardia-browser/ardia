import assert from "node:assert/strict";
import { test } from "node:test";
import { safeNext } from "../../../apps/dashboard/src/lib/safe-next.ts";
import { files, read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";
import { HOSTILE_VALUES, embedded } from "../security/hostile-inputs.mjs";

const ts = requirePackage("typescript");

const SIGN_IN_SCREEN = "apps/dashboard/src/components/sign-in-screen.tsx";
const SAFE_NEXT_MODULE = /(?:^|\/)lib\/safe-next(?:\.ts)?$/;
const PATH_ON_THIS_SITE = /^\/(?![/\\])/;
const ORIGIN = "http://localhost";
const staysOnSite = (path) => PATH_ON_THIS_SITE.test(path) && new URL(path, `${ORIGIN}/sign-in`).origin === ORIGIN;
const ROUTER_MOVES = new Set(["redirect", "navigate"]);

const unwrap = (node) => {
  let current = node;
  while (ts.isParenthesizedExpression(current) || ts.isNonNullExpression(current) || ts.isAsExpression(current) || ts.isSatisfiesExpression(current)) current = current.expression;
  return current;
};
const member = (node) => {
  if (ts.isPropertyAccessExpression(node)) return { of: unwrap(node.expression), name: node.name.text };
  if (ts.isElementAccessExpression(node) && ts.isStringLiteralLike(node.argumentExpression)) return { of: unwrap(node.expression), name: node.argumentExpression.text };
  return null;
};
const isLocation = (node) => (ts.isIdentifier(node) ? node.text === "location" : member(node)?.name === "location");
const propertyName = (property) => (property.name && (ts.isIdentifier(property.name) || ts.isStringLiteralLike(property.name)) ? property.name.text : null);

function redirects(path, source) {
  const file = ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true, path.endsWith("x") ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
  const guards = new Set();
  const targets = [];
  const propertyTargets = (object, name) => {
    for (const property of object.properties) {
      if (propertyName(property) !== name) continue;
      targets.push(ts.isPropertyAssignment(property) ? property.initializer : property.name);
    }
  };
  const visit = (node) => {
    if (ts.isImportDeclaration(node) && SAFE_NEXT_MODULE.test(node.moduleSpecifier.text)) {
      const named = node.importClause?.namedBindings;
      if (named && ts.isNamedImports(named)) for (const item of named.elements) if ((item.propertyName ?? item.name).text === "safeNext") guards.add(item.name.text);
    }
    if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      const left = unwrap(node.left);
      const field = member(left);
      if (isLocation(left) || (field?.name === "href" && isLocation(field.of))) targets.push(node.right);
    }
    if (ts.isCallExpression(node) && node.arguments.length) {
      const callee = unwrap(node.expression);
      const method = member(callee);
      const [first] = node.arguments;
      if (method && ["assign", "replace"].includes(method.name) && isLocation(method.of)) targets.push(first);
      if (method?.name === "redirect" && ts.isIdentifier(method.of) && method.of.text === "Response") targets.push(first);
      if (ROUTER_MOVES.has(method?.name ?? callee.text) && ts.isObjectLiteralExpression(unwrap(first))) propertyTargets(unwrap(first), "href");
    }
    if (ts.isObjectLiteralExpression(node)) propertyTargets(node, "redirectUrl");
    ts.forEachChild(node, visit);
  };
  visit(file);
  const staysHere = (target) => {
    const value = unwrap(target);
    if (ts.isStringLiteralLike(value)) return staysOnSite(value.text);
    if (ts.isConditionalExpression(value)) return staysHere(value.whenTrue) && staysHere(value.whenFalse);
    return ts.isCallExpression(value) && ts.isIdentifier(value.expression) && guards.has(value.expression.text);
  };
  return { found: targets.length, unchecked: targets.filter((target) => !staysHere(target)).map((target) => `${path}: ${target.getText(file)}`) };
}

test("the dashboard moves the page only to a fixed path or through safeNext, since a sign-in link's next can be written by anyone (#21224)", () => {
  const sources = files("apps/dashboard/src", (path) => /\.tsx?$/.test(path) && !/\.test\.tsx?$/.test(path));
  assert.ok(redirects(SIGN_IN_SCREEN, read(SIGN_IN_SCREEN)).found > 0, `${SIGN_IN_SCREEN}: the move after sign-in is seen`);
  assert.deepEqual(sources.flatMap((path) => redirects(path, read(path)).unchecked), [], "pass the address through safeNext from @/lib/safe-next");
});

test("the dashboard redirect check sees each move that can leave the site and accepts only fixed paths, safeNext and the router's own routes", () => {
  const unchecked = (code) => redirects("fixture.tsx", `import { safeNext } from "@/lib/safe-next";\n${code}`).unchecked.length;
  for (const code of [
    "window.location.replace(next);",
    "window.location.assign(next);",
    "location?.replace(next);",
    'window.location["assign"](next);',
    "window.location.href = next;",
    "document.location = next as string;",
    "location = next;",
    "throw redirect({ href: next });",
    "router.navigate({ href: next });",
    "navigate({ href });",
    "client.signOut({ redirectUrl: next });",
    "return Response.redirect(next, 302);",
    'location.assign("//evil.example");',
    'location.assign("/\\\\evil.example");',
    'location.assign("/\\t/evil.example");',
    'location.assign("/\\n/evil.example");',
    'location.assign("/\\r\\\\evil.example");',
    'location.assign("https://evil.example");',
    "location.assign(`/${next}`);",
    "location.assign(ok ? safeNext(next) : next);",
  ]) assert.equal(unchecked(code), 1, code);
  for (const code of [
    "window.location.replace(safeNext(next));",
    "window.location.href = safeNext(next);",
    'location.assign(ok ? safeNext(next) : "/");',
    'client.signOut({ redirectUrl: "/sign-in" });',
    'throw redirect({ to: "/sign-in", search: { next: safeNext(location.href) } });',
    "navigate({ to: item.to });",
    "const here = window.location.href;",
    'const text = location.href.replace("a", next);',
  ]) assert.equal(unchecked(code), 0, code);
  assert.equal(redirects("fixture.ts", "const safeNext = (next: string) => next;\nlocation.replace(safeNext(next));").unchecked.length, 1, "a local function named safeNext isn't the check");
});

test("no hostile value leaves the dashboard after sign-in, alone or around a path (#21224)", () => {
  for (const { id, value } of HOSTILE_VALUES) {
    const values = typeof value === "string" ? [...embedded(value, "/", "//evil.example"), ...embedded(value, `${ORIGIN}//`, "//evil.example")] : [value];
    for (const next of values) {
      const path = safeNext(next);
      assert.ok(staysOnSite(path), id);
      assert.equal(safeNext(path), path, `${id}: a second pass changes nothing`);
    }
  }
  assert.equal(safeNext("/people?range=30d#top"), "/people?range=30d#top");
});
