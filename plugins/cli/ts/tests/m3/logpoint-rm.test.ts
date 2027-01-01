import { afterEach, expect, test } from "bun:test";
import { cmdLogpoint } from "../../src/browse/capture/logpoints.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("logpoint rm takes the same id twice and removes every logpoint named", async () => {
  const { browser, ctx, state } = rig((method, params) => (method === "Debugger.setBreakpointByUrl" ? { breakpointId: `B${String(params["lineNumber"])}` } : undefined));
  state.created.add("TARGET");
  for (const line of [1, 2, 3]) await cmdLogpoint(ctx, ["add", `http://127.0.0.1/a.js:${line}`, "1"]);
  const removed = await cmdLogpoint(ctx, ["rm", "lp1", "lp1", "lp2"]);
  expect(removed.text).toBe("✓ Removed lp1, lp2");
  expect(browser.sent.filter((entry) => entry.method === "Debugger.removeBreakpoint").map((entry) => entry.params["breakpointId"])).toEqual(["B0", "B1"]);
  expect((await cmdLogpoint(ctx, ["list"])).text).toBe("lp3  http://127.0.0.1/a.js:3  1");
});
