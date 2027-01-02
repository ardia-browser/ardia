import assert from "node:assert/strict";
import { test } from "node:test";
import { formatMetricValue, formatSlope } from "./correlations.ts";

test("a value that rounds up to the next unit is shown in that unit", () => {
  assert.equal(formatMetricValue(999.6, "ms"), "1.00 s");
  assert.equal(formatMetricValue(1023.7, "mb"), "1.0 GB");
  assert.equal(formatMetricValue(59.8, "minutes"), "1.0 h");
  assert.equal(formatSlope(-1023.7, "mb"), "−1.0 GB");
});

test("a value that rounds down keeps its unit", () => {
  assert.equal(formatMetricValue(999.4, "ms"), "999 ms");
  assert.equal(formatMetricValue(1023.4, "mb"), "1023 MB");
  assert.equal(formatMetricValue(59.4, "minutes"), "59 m");
});
