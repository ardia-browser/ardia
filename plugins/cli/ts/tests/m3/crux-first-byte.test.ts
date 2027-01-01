import { expect, test } from "bun:test";
import { cruxLines } from "../../src/browse/capture/perf.ts";

test("field data from the web includes the time to first byte", () => {
  const metrics = {
    first_contentful_paint: { percentiles: { p75: 1200 } },
    experimental_time_to_first_byte: { percentiles: { p75: 2500 } },
  };
  expect(cruxLines({ record: { metrics } })).toEqual(["field data (28 days, real users): FCP p75 1,200 ms (good)  TTFB p75 2,500 ms (poor)"]);
});
