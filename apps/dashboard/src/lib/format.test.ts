import assert from "node:assert/strict";
import { test } from "node:test";
import { formatBytes, formatCompact, formatCount, formatDuration, formatMegabytes, formatMs } from "./format.ts";

const KB = 1024;
const MB = 1024 * KB;

test("a value that rounds up to the next unit is shown in that unit", () => {
  assert.equal(formatMs(999.4), "999 ms");
  assert.equal(formatMs(999.6), "1.0 s");
  assert.equal(formatMs(9940), "9.9 s");
  assert.equal(formatMs(9960), "10 s");
  assert.equal(formatMegabytes(1023.4), "1,023 MB");
  assert.equal(formatMegabytes(1023.7), "1.0 GB");
  assert.equal(formatMegabytes(1023.7, 2), "1.00 GB");
  assert.equal(formatBytes(1023), "1023 B");
  assert.equal(formatBytes(1023.7), "1 KB");
  assert.equal(formatBytes(1_048_000), "1023 KB");
  assert.equal(formatBytes(1_048_500), "1.0 MB");
  assert.equal(formatCount(9999.4), "9,999");
  assert.equal(formatCount(9999.6), "10K");
  assert.equal(formatCount(-9999.6), "-10K");
  assert.equal(formatCompact(999.94), "999.9");
  assert.equal(formatCompact(999.96), "1K");
});

test("a duration keeps seconds below an hour and carries rounded minutes into hours", () => {
  assert.equal(formatDuration(59), "59 s");
  assert.equal(formatDuration(60), "1 min");
  assert.equal(formatDuration(3599), "59 min 59 s");
  assert.equal(formatDuration(3600), "1 h");
  assert.equal(formatDuration(7169), "1 h 59 min");
  assert.equal(formatDuration(7170), "2 h");
  assert.equal(formatDuration(7199), "2 h");
  assert.equal(formatDuration(7230), "2 h 1 min");
});

test("no formatter shows a whole next unit in the smaller one", () => {
  const sweeps: { format: (n: number) => string; step: number; end: number; limits: Record<string, number> }[] = [
    { format: formatMs, step: 0.1, end: 12_000, limits: { ms: 1000 } },
    { format: formatMegabytes, step: 0.1, end: 3 * KB, limits: { MB: KB } },
    { format: formatBytes, step: 0.25, end: 2 * KB, limits: { B: KB } },
    { format: formatBytes, step: 64, end: 3 * MB, limits: { B: KB, KB } },
    { format: formatDuration, step: 1, end: 90_000, limits: { s: 60, min: 60 } },
  ];
  for (const { format, step, end, limits } of sweeps) {
    for (let i = 0; i * step <= end; i++) {
      const shown = format(i * step);
      for (const [, amount, unit] of shown.matchAll(/([\d.,]+) (\w+)/g)) {
        const limit = limits[unit!] ?? Infinity;
        assert.ok(Number(amount!.replace(/,/g, "")) < limit, `${i * step} is shown as ${shown}`);
      }
    }
  }
});
