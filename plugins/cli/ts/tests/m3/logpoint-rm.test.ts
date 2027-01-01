import { afterEach, expect, test } from "bun:test";
import { cmdLogpoint, removePoints } from "../../src/browse/capture/logpoints.ts";
import { BrowseError, Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";
import type { Sent } from "./core-helpers.ts";

afterEach(cleanup);

async function setupThree() {
  const harness = rig((method, params) => (method === "Debugger.setBreakpointByUrl" ? { breakpointId: `B${String(params["lineNumber"])}` } : undefined));
  harness.state.created.add("TARGET");
  for (const line of [1, 2, 3]) await cmdLogpoint(harness.ctx, ["add", `http://127.0.0.1/a.js:${line}`, "1"]);
  return harness;
}

function removedBreakpoints(sent: readonly Sent[]): unknown[] {
  return sent.filter((entry) => entry.method === "Debugger.removeBreakpoint").map((entry) => entry.params["breakpointId"]);
}

test("logpoint rm accepts repeated ids and removes each named logpoint once", async () => {
  const { browser, ctx } = await setupThree();
  const removed = await cmdLogpoint(ctx, ["rm", "lp1", "lp1", "lp2"]);
  expect(removed.text).toBe("✓ Removed lp1, lp2");
  expect(removed.data).toEqual({ removed: ["lp1", "lp2"] });
  expect(removedBreakpoints(browser.sent)).toEqual(["B0", "B1"]);
  expect((await cmdLogpoint(ctx, ["list"])).text).toBe("lp3  http://127.0.0.1/a.js:3  1");
});

test("logpoint rm rejects repeated valid id combined with an unknown id without removing anything", async () => {
  const { browser, ctx, state } = await setupThree();
  let caught: unknown;
  try {
    await cmdLogpoint(ctx, ["rm", "lp1", "lp1", "lp99"]);
  } catch (error) {
    caught = error;
  }
  expect(caught).toBeInstanceOf(BrowseError);
  expect(caught).toMatchObject({ code: "not_found" });
  expect((caught as Error).message).toContain("No logpoint lp99");
  expect(removedBreakpoints(browser.sent)).toEqual([]);
  expect((await cmdLogpoint(ctx, ["list"])).text).toBe(
    "lp1  http://127.0.0.1/a.js:1  1\nlp2  http://127.0.0.1/a.js:2  1\nlp3  http://127.0.0.1/a.js:3  1",
  );
  expect(state.leases.has("logpoint")).toBe(true);
});

test("logpoint rm with no ids throws Usage", async () => {
  const { ctx } = await setupThree();
  await expect(cmdLogpoint(ctx, ["rm"])).rejects.toBeInstanceOf(Usage);
});

test("removePoints deduplicates ids in first-seen order and rejects unknown ids before mutating", async () => {
  const { browser, ctx, state } = await setupThree();
  const page = await state.page();
  let caught: unknown;
  try {
    await removePoints(ctx, page, ["lp2", "lp2", "lp99"]);
  } catch (error) {
    caught = error;
  }
  expect(caught).toBeInstanceOf(BrowseError);
  expect(caught).toMatchObject({ code: "not_found" });
  expect(removedBreakpoints(browser.sent)).toEqual([]);
  expect((await cmdLogpoint(ctx, ["list"])).text).toBe(
    "lp1  http://127.0.0.1/a.js:1  1\nlp2  http://127.0.0.1/a.js:2  1\nlp3  http://127.0.0.1/a.js:3  1",
  );

  const removed = await removePoints(ctx, page, ["lp2", "lp1", "lp2"]);
  expect(removed.text).toBe("✓ Removed lp2, lp1");
  expect(removed.data).toEqual({ removed: ["lp2", "lp1"] });
  expect(removedBreakpoints(browser.sent)).toEqual(["B1", "B0"]);
  expect((await cmdLogpoint(ctx, ["list"])).text).toBe("lp3  http://127.0.0.1/a.js:3  1");

  const last = await removePoints(ctx, page, ["lp3", "lp3"]);
  expect(last.text).toBe("✓ Removed lp3");
  expect(browser.methods()).toContain("Debugger.disable");
  expect(state.leases.has("logpoint")).toBe(false);
});
