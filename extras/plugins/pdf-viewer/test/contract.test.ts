import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { DRAW_TOOLS, isShapeTool, wireShape } from "../src/draw.ts";
import type { Edges, StrokeStyle } from "../src/draw.ts";
import { EDITS, EVERY_SKILL, FIRST_SKILLS, LOOKS, METHODS, OPTIONS, SHAPES, skillsOf } from "../src/skills.ts";
import { opsFor } from "../src/wire.ts";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path: string) => readFileSync(`${root}/${path}`, "utf8");
const sources = (readdirSync(`${root}/src`, { recursive: true }) as string[]).filter((name) => /\.tsx?$/.test(name)).map((name) => read(`src/${name}`));
const sent = (pattern: RegExp) => new Set(sources.flatMap((source) => [...source.matchAll(pattern)].map((match) => match[1])));
const arms = (source: string, from: string, to: string) => {
  const start = source.indexOf(from);
  assert.ok(start >= 0, from);
  return new Set([...source.slice(start, source.indexOf(to, start)).matchAll(/^\s*"(\w+)" =>/gm)].map((match) => match[1]));
};

test("the engine's contract file says what the viewer can send", () => {
  const contract = JSON.parse(read("engine/daemon/contract.json"));
  assert.deepEqual(contract, { methods: [...METHODS], edits: [...EDITS], shapes: [...SHAPES], looks: [...LOOKS], options: OPTIONS });
});

test("every request, tool and edit in the viewer is in the contract", () => {
  const methods = [...sent(/engine\.request\(\s*"(\w+)"/g), ...sent(/(?:callTool(?:<[^(]*>)?|toolEdit|applyToolEdit)\("(\w+)"/g)];
  assert.ok(methods.length > 40);
  for (const method of methods) assert.ok((METHODS as readonly string[]).includes(method), method);
  const edits = [...sent(/this\.edit\("(\w+)"/g), ...sent(/type: "(\w+)", page/g)];
  assert.ok(edits.length > 12);
  for (const edit of edits) assert.ok((EDITS as readonly string[]).includes(edit), edit);
  const kinds = [...sent(/kind: "(rect|circle|polygon|arrow|line|polyline|ellipse)"/g)];
  for (const kind of kinds) assert.ok((SHAPES as readonly string[]).includes(kind), kind);
});

test("the engine's source answers everything in the contract", () => {
  const main = arms(read("engine/daemon/src/main.rs"), "fn call(", "unknown method");
  for (const method of METHODS) assert.ok(main.has(method), `main.rs has no ${method}`);
  const edit = read("engine/daemon/src/edit.rs");
  const kinds = arms(edit, "fn build_op(", "unknown edit");
  for (const name of [...EDITS, ...SHAPES]) assert.ok(kinds.has(name), `edit.rs has no ${name}`);
});

test("every shape the toolbar can draw goes out as something each engine takes", () => {
  const style = { stroke: "#e5484d", fill: "#ffc9c9", width: 3, opacity: 1 };
  for (const skills of [EVERY_SKILL, FIRST_SKILLS]) {
    for (const shape of DRAW_TOOLS.filter(isShapeTool)) {
      for (const edges of ["sharp", "round"] as Edges[]) {
        for (const line of ["solid", "dashed", "dotted"] as StrokeStyle[]) {
          const ops = opsFor({ type: "shape", ...wireShape(0, { shape, from: { x: 10, y: 10 }, to: { x: 200, y: 90 }, style: { ...style, edges, line } }) }, skills);
          assert.equal(ops.length, 1);
          const [op] = ops;
          assert.ok(skills.edits.has(op.type), `${shape} ${op.type}`);
          if (op.type === "shape") assert.ok(skills.shapes.has(String(op.kind)), `${shape} ${op.kind}`);
          else assert.ok((op.strokes as unknown[][]).length > 0 && (op.strokes as unknown[][]).every((stroke) => stroke.length > 1), `${shape} ${line}`);
        }
      }
    }
  }
});

test("an engine that lists nothing is the first one, and one that can't answer is taken at its best", () => {
  assert.deepEqual(skillsOf({ ok: true, version: "1.0.0" }), FIRST_SKILLS);
  assert.deepEqual(skillsOf(null), EVERY_SKILL);
  assert.deepEqual([...skillsOf({ accepts: { methods: ["open"], edits: ["ink", 4], shapes: "rect" } }).edits], ["ink"]);
  assert.deepEqual(opsFor({ type: "deleteAnnots", page: 2, indexes: [1, 9, 4] }, FIRST_SKILLS).map((op) => op.index), [9, 4, 1], "later marks go first, so earlier ones keep their place");
});
