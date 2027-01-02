import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const EDITOR_FILE = "plugins/cloud-vault/src/editor.ts";
const KEPT_AS_TYPED = new Set(["username", "password"]);

function isTrimmed(field) {
  const method = field.parent;
  return ts.isPropertyAccessExpression(method) && method.expression === field && method.name.text === "trim" && ts.isCallExpression(method.parent) && method.parent.expression === method;
}

function draftFieldIssues(source) {
  const file = ts.createSourceFile(EDITOR_FILE, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const build = file.statements.find((node) => ts.isFunctionDeclaration(node) && node.name?.text === "loginFromDraft");
  const param = build?.parameters[0]?.name;
  if (!build?.body || !param || !ts.isIdentifier(param)) return ["loginFromDraft(draft, …) is missing"];
  const issues = [];
  const seen = new Set();
  const visit = (node) => {
    if (ts.isIdentifier(node) && node.text === param.text) {
      const field = node.parent;
      if (!ts.isPropertyAccessExpression(field) || field.expression !== node) {
        issues.push("read each draft field by name");
      } else {
        const name = field.name.text;
        seen.add(name);
        if (KEPT_AS_TYPED.has(name) === isTrimmed(field)) issues.push(KEPT_AS_TYPED.has(name) ? `${name} must keep its spaces` : `${name} must be trimmed`);
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(build.body);
  for (const name of ["title", "url", "totp", ...KEPT_AS_TYPED]) if (!seen.has(name)) issues.push(`${name} is never read`);
  return issues;
}

test("cloud-vault login drafts trim every field but the username and password (#20967)", () => {
  const sample = ({ title = "draft.title.trim()", username = "draft.username", totp = "draft.totp.trim()", extra = "" } = {}) =>
    `export function loginFromDraft(draft: Draft) { const url = draft.url.trim(); return { title: ${title} || "Login", username: ${username}, password: draft.password, urls: [url], totp: ${totp} || undefined, ${extra} }; }`;
  assert.deepEqual(draftFieldIssues(sample()), []);
  assert.deepEqual(draftFieldIssues(sample({ title: "draft.title" })), ["title must be trimmed"]);
  assert.deepEqual(draftFieldIssues(sample({ totp: "draft.totp" })), ["totp must be trimmed"]);
  assert.deepEqual(draftFieldIssues(sample({ totp: "draft.totp.trim" })), ["totp must be trimmed"]);
  assert.deepEqual(draftFieldIssues(sample({ username: "draft.username.trim()" })), ["username must keep its spaces"]);
  assert.deepEqual(draftFieldIssues(sample({ extra: "notes: draft.notes" })), ["notes must be trimmed"]);
  assert.deepEqual(draftFieldIssues(sample({ extra: "...draft" })), ["read each draft field by name"]);
  assert.deepEqual(draftFieldIssues(sample({ totp: "undefined" })), ["totp is never read"]);
  assert.deepEqual(draftFieldIssues(""), ["loginFromDraft(draft, …) is missing"]);

  assert.deepEqual(draftFieldIssues(read(EDITOR_FILE)), []);
});
