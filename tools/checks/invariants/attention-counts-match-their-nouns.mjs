import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const ATTENTION_FILES = [
  "apps/dashboard/pipeline/attention.py",
  "apps/dashboard/src/components/attention-board.tsx",
  "apps/dashboard/src/routes/_app/index.tsx",
  "apps/dashboard/src/server/sections/attention-signals.ts",
  "apps/dashboard/src/server/sections/attention.ts",
];
const COUNT = String.raw`(?:(?:whole|formatExact|formatCount|len)\([^{}]*\)|n|[^{}]*\.(?:length|count|people|size|cohorts)(?:\s*[-+]\s*\d+)?)`;
const FIXED_PLURAL = new RegExp(String.raw`\{${COUNT}\} (?:[\w,-]+ ){0,3}(?:[a-z]+[a-rt-z]s|PRs|people)\b`, "g");

const fixedPlurals = (source) => [...source.matchAll(FIXED_PLURAL)].map(([hit]) => hit);

test("Attention copy picks the noun from the count (#20937)", () => {
  assert.deepEqual(ATTENTION_FILES.flatMap((path) => fixedPlurals(read(path)).map((hit) => `${path}: ${hit}`)), []);
});

test("the Attention count guard rejects plurals written after a count (#20937)", () => {
  for (const sample of [
    "label=f'Review {n} outside pull requests'",
    "f'<h2>{n} open PRs</h2>'",
    "f'{n} open, non-draft pull requests from contributors'",
    "f'{len(rows)} replies'",
    "`(${whole(v.uncleanPeople)} people)`",
    "`across the ${before.length} cohorts before`",
    "`${fresh.length - 3} more new error groups`",
    "`${whole(fresh.slice(3).reduce((s, g) => s + g.count, 0))} events`",
    "`${k.d1.cohorts} cohorts, ${formatExact(k.d1.people)} people`",
    "`${formatExact(k.installs.firstLaunches.value)} first launches (update checks)`",
  ]) {
    assert.ok(fixedPlurals(sample).length > 0, sample);
  }
  for (const sample of [
    "`${formatCounted(before.length, \"cohort\")} before`",
    "f'Review {counted(n, \"outside pull request\")}'",
    "`${v.version} exits uncleanly often`",
    "`${rateA.toFixed(1)} crashes per 100 opted-in users`",
    "`${whole(a.crashes)} from ${whole(a.users)}`",
  ]) {
    assert.deepEqual(fixedPlurals(sample), [], sample);
  }
});
