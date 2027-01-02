import assert from "node:assert/strict";
import { test } from "node:test";
import { read, trackedFiles } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const descendants = (node) => {
  const found = [node];
  ts.forEachChild(node, (child) => {
    found.push(...descendants(child));
  });
  return found;
};

const ownField = (node) =>
  ts.isPropertyAccessExpression(node) && node.expression.kind === ts.SyntaxKind.ThisKeyword ? node.name.text : null;

const isSpawn = (node) =>
  ts.isCallExpression(node) && ts.isPropertyAccessExpression(node.expression) && node.expression.name.text === "spawn";

const assigns = (node, operator) => ts.isBinaryExpression(node) && node.operatorToken.kind === operator;

const appendsTo = (node, field) =>
  (assigns(node, ts.SyntaxKind.PlusEqualsToken) && ownField(node.left) === field) ||
  (assigns(node, ts.SyntaxKind.EqualsToken) &&
    ownField(node.left) === field &&
    descendants(node.right).some((part) => assigns(part, ts.SyntaxKind.PlusToken) && ownField(part.left) === field));

const clears = (node, field) =>
  assigns(node, ts.SyntaxKind.EqualsToken) && ownField(node.left) === field && ts.isStringLiteral(node.right) && node.right.text === "";

function keptAcrossSpawns(path, source) {
  const kept = [];
  const file = ts.createSourceFile(path, source, ts.ScriptTarget.Latest, true);
  for (const owner of descendants(file).filter(ts.isClassLike)) {
    const inside = descendants(owner);
    const spawners = owner.members.filter((member) => descendants(member).some(isSpawn));
    for (const member of owner.members) {
      if (!ts.isPropertyDeclaration(member) || !member.initializer || !ts.isStringLiteral(member.initializer)) continue;
      const field = member.name.getText(file);
      if (!inside.some((node) => appendsTo(node, field))) continue;
      for (const spawner of spawners) {
        const nodes = descendants(spawner);
        const spawnedAt = nodes.find(isSpawn).pos;
        if (!nodes.some((node) => node.pos > spawnedAt && clears(node, field))) kept.push(`${path}: ${field}`);
      }
    }
  }
  return kept;
}

test("a plugin that restarts its process starts each one with empty saved output (#20963)", () => {
  const sources = trackedFiles().filter((path) => /^plugins\/[^/]+\/src\/.*\.tsx?$/.test(path));
  assert.ok(sources.includes("plugins/pdf-viewer/src/client.ts"));
  assert.deepEqual(sources.flatMap((path) => keptAcrossSpawns(path, read(path))), []);
});

test("the saved output check rejects output kept from an earlier process", () => {
  const client = (reset, append) => `class Client {
    stderr = "";
    async start() { const { id } = await this.port.spawn("engine", []); ${reset} this.id = id; }
    hear(data: string) { ${append} }
  }`;
  const appends = ["this.stderr += data;", "this.stderr = (this.stderr + data).slice(-4096);"];
  for (const append of appends) {
    assert.deepEqual(keptAcrossSpawns("client.ts", client("", append)), ["client.ts: stderr"]);
    assert.deepEqual(keptAcrossSpawns("client.ts", client('this.stderr = "";', append)), []);
  }
});
