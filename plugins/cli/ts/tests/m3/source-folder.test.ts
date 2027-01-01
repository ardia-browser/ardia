import { afterEach, expect, test } from "bun:test";
import { cmdLogpoint } from "../../src/browse/capture/logpoints.ts";
import { cleanup, emit, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("logpoint add picks the source file in the folder it was given", async () => {
  const map = JSON.stringify({ version: 3, sources: ["webpack:///src/index.js", "webpack:///lib/index.js"], names: [], mappings: "AAAA;ACAA" });
  const { browser, ctx, state } = rig((method, _params, session) => {
    if (method !== "Debugger.enable") return undefined;
    const page = [...state.pages.values()].find((one) => one.sessionId === session);
    if (page !== undefined) {
      emit(state, page, "Debugger.scriptParsed", {
        scriptId: "1",
        url: "http://127.0.0.1/bundle.js",
        sourceMapURL: `data:application/json;base64,${Buffer.from(map).toString("base64")}`,
      });
    }
    return {};
  });
  state.created.add("TARGET");
  for (const file of ["lib/index.js", "webpack:///lib/index.js", "src/index.js"]) await cmdLogpoint(ctx, ["add", `${file}:1`, "1"]);
  const lines = browser.sent.filter((entry) => entry.method === "Debugger.setBreakpointByUrl").map((entry) => entry.params["lineNumber"]);
  expect(lines).toEqual([1, 1, 0]);
});
