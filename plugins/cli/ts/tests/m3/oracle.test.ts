import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "bun:test";
import { type FrozenFunctions, frozenFunctionReports, oracle } from "../oracle-fixtures.ts";

const ORACLE = path.join(path.dirname(fileURLToPath(import.meta.url)), "oracle.ts");

test("every ported pure function answers exactly as its Python original did on the frozen cases", async () => {
  const frozen = oracle<FrozenFunctions>("m3-pure");
  if (process.platform === "linux") Object.assign(frozen.functions, oracle<FrozenFunctions>("m3-pure-linux").functions);
  const snapshotTake = frozen.functions["snapshot.take"];
  assert.ok(snapshotTake !== undefined, "m3-pure is missing snapshot.take");
  const updated = snapshotTake.expected.replaceAll("disabled checkboxs", "disabled checkboxes");
  assert.notEqual(updated, snapshotTake.expected, "snapshot.take oracle no longer contains Python's disabled checkboxs typo");
  snapshotTake.expected = updated;
  const fieldsNormalize = frozen.functions["fields.normalize"];
  assert.ok(fieldsNormalize !== undefined, "m3-pure is missing fields.normalize");
  const fieldCases = JSON.parse(fieldsNormalize.cases) as [string, string][];
  const fieldExpected = JSON.parse(fieldsNormalize.expected) as Record<string, unknown>[];
  const rangeCanonical = new Map<string, string>([
    ["\u0663", "3"],
    ["-0", "0"],
    ["1e3", "1000"],
  ]);
  let updatedRangeCases = 0;
  for (let index = 0; index < fieldCases.length; index += 1) {
    const expected = fieldExpected[index];
    if (fieldCases[index]?.[0] !== "range" || expected === undefined || typeof expected["ok"] !== "string") continue;
    const canonical = rangeCanonical.get(expected["ok"]);
    if (canonical !== undefined) {
      expected["ok"] = canonical;
      updatedRangeCases += 1;
    }
  }
  assert.equal(updatedRangeCases, 5, "fields.normalize oracle no longer contains Python's 5 raw range cases");
  fieldsNormalize.expected = JSON.stringify(fieldExpected);
  const { reports, functions, cases } = await frozenFunctionReports(frozen, ORACLE);
  assert.equal(reports.join("\n\n"), "");
  assert.ok(functions >= 100, `only ${functions} functions frozen`);
  assert.ok(cases >= 100 * frozen.count, `only ${cases} cases frozen`);
}, 300_000);
