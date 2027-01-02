import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";
import { requirePackage } from "../../../scripts/lib/packages.cjs";

const ts = requirePackage("typescript");

const WHEN_PATH = "plugins/cli/ts/src/app-manifest/pluginWhen.ts";
const LEFTOVER = "has ${JSON.stringify(this.tokens[this.at]!.value)} out of place";

function leftoverProblems(source) {
  const sf = ts.createSourceFile(`/${WHEN_PATH}`, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  const parser = sf.statements.find((node) => ts.isClassDeclaration(node) && node.name?.text === "Parser");
  if (!parser) return ["missing class Parser"];
  const problems = [];
  let leftovers = 0;
  const visit = (node) => {
    if (ts.isTemplateExpression(node)) {
      if (node.getText(sf) === `\`${LEFTOVER}\``) leftovers += 1;
      for (const span of node.templateSpans) {
        if (/\bthis\.at\b/.test(span.expression.getText(sf).replace(/\bthis\.tokens\[this\.at\]/g, ""))) {
          problems.push(`a message shows a token index: ${node.getText(sf)}`);
        }
      }
    }
    if (ts.isThrowStatement(node) && node.getText(sf).includes("has a ( without its )")) {
      const guard = ts.isBlock(node.parent) ? node.parent.parent : node.parent;
      if (!ts.isIfStatement(guard) || guard.expression.getText(sf) !== "this.at >= this.tokens.length") {
        problems.push("a missing ) is reported while parts remain");
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(parser);
  if (leftovers !== 1) problems.push("the leftover part is not named in one place");
  return problems;
}

test("plugin when conditions name the leftover part instead of a token index (#20990)", () => {
  assert.deepEqual(leftoverProblems(read(WHEN_PATH)), []);
});

test("the plugin when leftover check rejects token indexes and a false missing )", () => {
  const source = read(WHEN_PATH);
  const index = "a message shows a token index";
  const unnamed = "the leftover part is not named in one place";
  const missing = "a missing ) is reported while parts remain";
  const mutations = [
    [LEFTOVER, "has something unexpected after position ${this.at}", [index, unnamed]],
    [LEFTOVER, "has something unexpected after position ${this.at + 1}", [index, unnamed]],
    ["if (this.at >= this.tokens.length) throw new Error(\"has a ( without its )\")", "if (!this.peekOp(\")\")) throw new Error(\"has a ( without its )\")", [missing]],
  ];
  for (const [target, replacement, expected] of mutations) {
    assert.ok(source.includes(target), target);
    const found = leftoverProblems(source.replace(target, () => replacement));
    assert.deepEqual(found.map((problem) => problem.split(":")[0]), expected, replacement);
  }
});
