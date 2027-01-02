import { expect, test } from "bun:test";
import { cruxLines } from "../../src/browse/capture/perf.ts";

test("cruxLines includes TTFB alongside LCP, INP, CLS, and FCP", () => {
  const metrics = {
    largest_contentful_paint: { percentiles: { p75: 2100 } },
    interaction_to_next_paint: { percentiles: { p75: 250 } },
    cumulative_layout_shift: { percentiles: { p75: "0.08" } },
    first_contentful_paint: { percentiles: { p75: 1200 } },
    experimental_time_to_first_byte: { percentiles: { p75: 2500 } },
  };
  expect(cruxLines({ record: { metrics } })).toEqual([
    "field data (28 days, real users): LCP p75 2,100 ms (good)  INP p75 250 ms (needs improvement)  CLS p75 0.08 (good)  FCP p75 1,200 ms (good)  TTFB p75 2,500 ms (poor)",
  ]);
});

test("cruxLines rates TTFB across good, needs improvement, and poor thresholds", () => {
  const cases: readonly (readonly [number | string, string])[] = [
    [800, "field data (28 days, real users): TTFB p75 800 ms (good)"],
    [801, "field data (28 days, real users): TTFB p75 801 ms (needs improvement)"],
    [1800, "field data (28 days, real users): TTFB p75 1,800 ms (needs improvement)"],
    ["1801", "field data (28 days, real users): TTFB p75 1,801 ms (poor)"],
  ];
  for (const [p75, expected] of cases) {
    expect(cruxLines({ record: { metrics: { experimental_time_to_first_byte: { percentiles: { p75 } } } } })).toEqual([expected]);
  }
  expect(
    cruxLines({
      record: {
        metrics: {
          first_contentful_paint: { percentiles: { p75: 1200 } },
          experimental_time_to_first_byte: { percentiles: { p75: 2500 } },
        },
      },
    }),
  ).toEqual(["field data (28 days, real users): FCP p75 1,200 ms (good)  TTFB p75 2,500 ms (poor)"]);
});

test("cruxLines skips missing or non-finite TTFB percentiles", () => {
  expect(cruxLines({ record: { metrics: { experimental_time_to_first_byte: { percentiles: { p75: null } } } } })).toEqual(["field data: none for this origin"]);
  expect(cruxLines({ record: { metrics: { experimental_time_to_first_byte: { percentiles: { p75: "not-a-number" } } } } })).toEqual(["field data: none for this origin"]);
});
