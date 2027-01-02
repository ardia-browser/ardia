import assert from "node:assert/strict";
import { test } from "node:test";
import { files, read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const RANGE_FILE = "apps/dashboard/src/lib/range.ts";
const ARGS = String.raw`(?:[^()\n;]|\([^()\n;]*\))*`;
const FACTOR = String.raw`(?:\([^()\n;]+\)|[\w$]+(?:\s*\*\s*[\w$]+)*)`;
const ROUNDED_UP_CEIL = new RegExp(
  `Math\\.ceil\\s*\\(${ARGS}\\/(${ARGS})\\)\\s*\\*\\s*(${FACTOR})|(${FACTOR})\\s*\\*\\s*Math\\.ceil\\s*\\(${ARGS}\\/(${ARGS})\\)`,
  "g",
);
const TIME_UNIT =
  /\b(?:QUANTUM|MINUTE|MINUTES|HOUR|HOURS|DAY|DAYS|WEEK|WEEKS|WINDOW|BUCKET|INTERVAL|quantum|minute|minutes|hour|hours|day|days|week|weeks|window|bucket|interval|stepMs|bucketMs|quantumMs|intervalMs|windowMs|60_?000|300_?000|3_?600_?000|86_?400_?000)\b|(?:_MS|Ms)\b/;

function roundedUpQuantums(code) {
  return [...code.matchAll(ROUNDED_UP_CEIL)]
    .filter((match) => TIME_UNIT.test(match[1] ?? match[4] ?? "") || TIME_UNIT.test(match[2] ?? match[3] ?? ""))
    .map(([hit]) => hit);
}

function extractWindowForBody(code) {
  const match = /export function windowFor\b[^{]*\{/.exec(code);
  if (!match) return null;
  const open = match.index + match[0].length - 1;
  let depth = 0;
  for (let at = open; at < code.length; at++) {
    if (code[at] === "{") depth++;
    else if (code[at] === "}" && --depth === 0) return code.slice(open, at + 1);
  }
  return null;
}

function windowForIssues(code) {
  const body = extractWindowForBody(code);
  if (!body) return ["missing windowFor"];
  const issues = [];
  for (const hit of roundedUpQuantums(body)) issues.push(`rounds window boundary up: ${hit}`);
  const upper = /\bconst\s+(\w+)\s*=\s*\(Math\.floor\(at\s*\/\s*QUANTUM\)\s*\+\s*1\)\s*\*\s*QUANTUM\s*;/.exec(body);
  if (!upper) {
    issues.push("missing exclusive upper quantum boundary");
    return issues;
  }
  const upperName = upper[1];
  const endVar = new RegExp(`\\bconst\\s+(\\w+)\\s*=\\s*${upperName}\\s*-\\s*1\\s*;`).exec(body);
  if (!endVar) {
    issues.push("window end does not subtract 1 ms from the next quantum");
    return issues;
  }
  const endName = endVar[1];
  if (!new RegExp(`\\bstartOfHour\\(${endName},\\s*zone\\)`).test(body)) issues.push("startOfHour does not use inclusive window end");
  if (!new RegExp(`\\bstartOfDay\\(${endName},\\s*zone\\)`).test(body)) issues.push("startOfDay does not use inclusive window end");
  const ends = body.match(new RegExp(`\\bend:\\s*${endName}\\b`, "g")) ?? [];
  if (ends.length !== 2) issues.push(`expected 2 end: ${endName} returns, got ${ends.length}`);
  const prevSpans = body.match(new RegExp(`\\b${upperName}\\s*-\\s*start\\b`, "g")) ?? [];
  if (prevSpans.length !== 2) issues.push(`expected 2 prevStart spans using ${upperName} - start, got ${prevSpans.length}`);
  if (new RegExp(`\\b${endName}\\s*-\\s*start\\b`).test(body)) issues.push("prevStart subtracts inclusive end instead of exclusive boundary");
  return issues;
}

test("dashboard chart windows end 1 ms before the next quantum so the last minutes stay in the current period (#20786)", () => {
  const sources = files("apps/dashboard/src", (path) => /\.tsx?$/.test(path) && !path.endsWith(".test.ts"));
  assert.ok(sources.includes(RANGE_FILE), `${RANGE_FILE} must be scanned`);
  const offenders = sources.flatMap((path) => roundedUpQuantums(withoutComments(read(path), path)).map((hit) => `${path}: ${hit}`));
  assert.deepEqual(offenders, []);
  const rangeCode = withoutComments(read(RANGE_FILE), RANGE_FILE);
  assert.deepEqual(windowForIssues(rangeCode), []);
});

test("the dashboard window end guard rejects rounded-up boundaries and truncated previous periods (#20786)", () => {
  const oldMain = `export function windowFor(range: RangeKey, zone = UTC, at = Date.now()): Window {
  const now = Math.ceil(at / QUANTUM) * QUANTUM;
  const buckets: number[] = [];
  if (range === "24h") {
    const start = startOfHour(now, zone) - 23 * HOUR;
    for (let t = start; t <= now; t += HOUR) buckets.push(t);
    return { range, step: "hour", start, end: now, prevStart: start - (now - start), buckets, zone };
  }
  const days = range === "7d" ? 7 : range === "30d" ? 30 : 90;
  const start = range === "all" ? startOfDay(DATA_START_MS, zone) : addDays(startOfDay(now, zone), -(days - 1), zone);
  for (let t = start; t <= now; t = addDays(t, 1, zone)) buckets.push(t);
  return { range, step: "day", start, end: now, prevStart: range === "all" ? null : start - (now - start), buckets, zone };
}`;
  assert.equal(roundedUpQuantums(oldMain).length, 1);
  assert.ok(windowForIssues(oldMain).length > 0);

  const midnightUnderflow = oldMain.replace("Math.ceil(at / QUANTUM) * QUANTUM;", "Math.ceil(at / QUANTUM) * QUANTUM - 1;");
  assert.equal(roundedUpQuantums(midnightUnderflow).length, 1);
  assert.ok(windowForIssues(midnightUnderflow).length > 0);

  assert.equal(roundedUpQuantums("const end = QUANTUM * Math.ceil((at - offset) / QUANTUM);").length, 1);
  assert.equal(roundedUpQuantums("const end = Math.ceil(at / (5 * 60_000)) * (5 * 60_000);").length, 1);
  assert.equal(roundedUpQuantums("const end = Math.ceil(ms / STEP_MS) * STEP_MS;").length, 1);

  const fixed = `export function windowFor(range: RangeKey, zone = UTC, at = Date.now()): Window {
  const next = (Math.floor(at / QUANTUM) + 1) * QUANTUM;
  const now = next - 1;
  const buckets: number[] = [];
  if (range === "24h") {
    const start = startOfHour(now, zone) - 23 * HOUR;
    for (let t = start; t <= now; t += HOUR) buckets.push(t);
    return { range, step: "hour", start, end: now, prevStart: start - (next - start), buckets, zone };
  }
  const days = range === "7d" ? 7 : range === "30d" ? 30 : 90;
  const start = range === "all" ? startOfDay(DATA_START_MS, zone) : addDays(startOfDay(now, zone), -(days - 1), zone);
  for (let t = start; t <= now; t = addDays(t, 1, zone)) buckets.push(t);
  return { range, step: "day", start, end: now, prevStart: range === "all" ? null : start - (next - start), buckets, zone };
}`;
  assert.deepEqual(windowForIssues(fixed), []);

  const missingMinusOne = fixed.replace("const now = next - 1;", "const now = next;");
  assert.ok(windowForIssues(missingMinusOne).some((msg) => msg.includes("subtract 1 ms")));

  const badHourlyPrev = fixed.replace("start - (next - start)", "start - (now - start)");
  assert.ok(windowForIssues(badHourlyPrev).some((msg) => msg.includes("prevStart")));

  const badDailyPrev = fixed.replace("range === \"all\" ? null : start - (next - start)", "range === \"all\" ? null : start - (now - start)");
  assert.ok(windowForIssues(badDailyPrev).some((msg) => msg.includes("prevStart")));

  assert.deepEqual(roundedUpQuantums("const pageCount = Math.ceil(total / PAGE_SIZE);"), []);
  assert.deepEqual(roundedUpQuantums("const limit = Math.ceil(total / PAGE_SIZE) * PAGE_SIZE;"), []);
  assert.deepEqual(roundedUpQuantums("const top = Math.ceil(value / step) * step;"), []);
  assert.deepEqual(roundedUpQuantums("const max = step * Math.ceil(value / step);"), []);
  assert.deepEqual(roundedUpQuantums("const padded = Math.ceil(width / TILE) * TILE;"), []);
  assert.deepEqual(roundedUpQuantums("const daysLeft = Math.ceil((watchUntil - now) / 86_400_000);"), []);
  assert.deepEqual(roundedUpQuantums("for (let e = 0; e <= Math.ceil(Math.log10(hi / unit)); e++) out.push(e);"), []);
});
