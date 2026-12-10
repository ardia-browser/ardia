import assert from "node:assert/strict";
import test from "node:test";
import { centeredSheetFrame, expandingSheetFrame, materialSheetLayout } from "./sheetFrame.ts";

test("the Glass search sheet uses its normal phone gutters and caps tablet width within asymmetric safe insets", () => {
  assert.deepEqual(centeredSheetFrame(400, 8, 8), { left: 8, width: 384 });
  assert.deepEqual(centeredSheetFrame(1200, 40 + 8, 8), { left: 300, width: 640 });
});

test("standalone Material search has gutters from 600 dp and stays capped on larger windows", () => {
  assert.deepEqual(materialSheetLayout(599, 0, 0, true), { docked: false, compactFrame: { left: 0, width: 599 } });
  assert.deepEqual(materialSheetLayout(600, 0, 0, true), { docked: true, compactFrame: { left: 16, width: 568 } });
  assert.deepEqual(materialSheetLayout(1200, 32, 0, true), { docked: true, compactFrame: { left: 296, width: 640 } });
});

test("other Material sheets retain their full-width expansion", () => {
  const { docked, compactFrame } = materialSheetLayout(1200, 32, 0, false);
  assert.equal(docked, false);
  assert.deepEqual(expandingSheetFrame(compactFrame, 1200, 0), { left: 296, width: 640 });
  assert.deepEqual(expandingSheetFrame(compactFrame, 1200, 0.5), { left: 148, width: 920 });
  assert.deepEqual(expandingSheetFrame(compactFrame, 1200, 1), { left: 0, width: 1200 });
});
