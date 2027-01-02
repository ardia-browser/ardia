import { afterEach, describe, expect, test } from "bun:test";
import { cmdLogpoint } from "../../src/browse/capture/logpoints.ts";
import { matchingSource, sourceMatches } from "../../src/browse/capture/sourcemaps.ts";
import { cleanup, emit, rig } from "./capture-helpers.ts";

afterEach(cleanup);

async function placeMappedLogpoints(sources: readonly string[], files: readonly string[]): Promise<unknown[]> {
  const mappings = sources.map((_, index) => (index === 0 ? "AAAA" : "ACAA")).join(";");
  const map = JSON.stringify({ version: 3, sources, names: [], mappings });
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
  for (const file of files) await cmdLogpoint(ctx, ["add", `${file}:1`, "1"]);
  return browser.sent.filter((entry) => entry.method === "Debugger.setBreakpointByUrl").map((entry) => entry.params["lineNumber"]);
}

describe("sourceMatches and matchingSource keep the first folder after triple-slash schemes", () => {
  test("webpack:/// keeps src and lib distinct", () => {
    expect(sourceMatches("webpack:///src/index.js", "lib/index.js")).toBe(false);
    expect(sourceMatches("webpack:///src/index.js", "webpack:///lib/index.js")).toBe(false);
    expect(sourceMatches("webpack:///src/index.js", "src/index.js")).toBe(true);
    expect(sourceMatches("webpack:///src/index.js", "webpack:///src/index.js")).toBe(true);
    expect(sourceMatches("webpack:///lib/index.js", "lib/index.js")).toBe(true);
    expect(sourceMatches("webpack:///lib/index.js", "webpack:///lib/index.js")).toBe(true);
    expect(matchingSource(["webpack:///src/index.js", "webpack:///lib/index.js"], "lib/index.js")).toBe(1);
    expect(matchingSource(["webpack:///src/index.js", "webpack:///lib/index.js"], "webpack:///lib/index.js")).toBe(1);
    expect(matchingSource(["webpack:///src/index.js", "webpack:///lib/index.js"], "src/index.js")).toBe(0);
    expect(matchingSource(["webpack:///src/index.js", "webpack:///lib/index.js"], "webpack:///src/index.js")).toBe(0);
    expect(matchingSource(["webpack:///src/index.js", "webpack:///lib/index.js"], "other/index.js")).toBe(-1);
  });

  test("webpack://app/ strips only the scheme and host", () => {
    expect(sourceMatches("webpack://app/src/index.js", "src/index.js")).toBe(true);
    expect(sourceMatches("webpack://app/src/index.js", "lib/index.js")).toBe(false);
    expect(sourceMatches("webpack://app/src/index.js", "webpack://app/lib/index.js")).toBe(false);
    expect(matchingSource(["webpack://app/src/index.js", "webpack://app/lib/index.js"], "lib/index.js")).toBe(1);
    expect(matchingSource(["webpack://app/src/index.js", "webpack://app/lib/index.js"], "webpack://app/lib/index.js")).toBe(1);
    expect(matchingSource(["webpack://app/src/index.js", "webpack://app/lib/index.js"], "src/index.js")).toBe(0);
    expect(matchingSource(["webpack://app/src/index.js", "webpack://app/lib/index.js"], "webpack://app/src/index.js")).toBe(0);
  });

  test("webpack:///./ keeps the first folder after dot-slash", () => {
    expect(sourceMatches("webpack:///./src/index.js", "src/index.js")).toBe(true);
    expect(sourceMatches("webpack:///./src/index.js", "lib/index.js")).toBe(false);
    expect(sourceMatches("webpack:///./src/index.js", "webpack:///./lib/index.js")).toBe(false);
    expect(matchingSource(["webpack:///./src/index.js", "webpack:///./lib/index.js"], "lib/index.js")).toBe(1);
    expect(matchingSource(["webpack:///./src/index.js", "webpack:///./lib/index.js"], "webpack:///./lib/index.js")).toBe(1);
    expect(matchingSource(["webpack:///./src/index.js", "webpack:///./lib/index.js"], "src/index.js")).toBe(0);
    expect(matchingSource(["webpack:///./src/index.js", "webpack:///./lib/index.js"], "webpack:///./src/index.js")).toBe(0);
  });

  test("vite:/// keeps src and lib distinct", () => {
    expect(sourceMatches("vite:///src/index.js", "src/index.js")).toBe(true);
    expect(sourceMatches("vite:///src/index.js", "lib/index.js")).toBe(false);
    expect(sourceMatches("vite:///src/index.js", "vite:///lib/index.js")).toBe(false);
    expect(matchingSource(["vite:///src/index.js", "vite:///lib/index.js"], "lib/index.js")).toBe(1);
    expect(matchingSource(["vite:///src/index.js", "vite:///lib/index.js"], "vite:///lib/index.js")).toBe(1);
    expect(matchingSource(["vite:///src/index.js", "vite:///lib/index.js"], "src/index.js")).toBe(0);
    expect(matchingSource(["vite:///src/index.js", "vite:///lib/index.js"], "vite:///src/index.js")).toBe(0);
  });

  test("file:/// keeps the leading directory segment", () => {
    expect(sourceMatches("file:///Users/me/src/index.js", "Users/me/src/index.js")).toBe(true);
    expect(sourceMatches("file:///Users/me/src/index.js", "/Users/me/src/index.js")).toBe(true);
    expect(sourceMatches("file:///Users/me/src/index.js", "src/index.js")).toBe(true);
    expect(sourceMatches("file:///Users/me/src/index.js", "Other/me/src/index.js")).toBe(false);
    expect(sourceMatches("file:///Users/me/src/index.js", "file:///Other/me/src/index.js")).toBe(false);
    expect(matchingSource(["file:///Users/me/src/index.js", "file:///Other/me/src/index.js"], "Other/me/src/index.js")).toBe(1);
    expect(matchingSource(["file:///Users/me/src/index.js", "file:///Other/me/src/index.js"], "file:///Other/me/src/index.js")).toBe(1);
    expect(matchingSource(["file:///Users/me/src/index.js", "file:///Other/me/src/index.js"], "Users/me/src/index.js")).toBe(0);
    expect(matchingSource(["file:///Users/me/src/index.js", "file:///Other/me/src/index.js"], "file:///Users/me/src/index.js")).toBe(0);
  });

  test("query strings are stripped without losing the first folder", () => {
    expect(sourceMatches("webpack:///src/index.js?v=1", "src/index.js")).toBe(true);
    expect(sourceMatches("webpack:///src/index.js?v=1", "lib/index.js")).toBe(false);
  });
});

describe("cmdLogpoint resolves source folders across source map schemes and direct scripts", () => {
  test("webpack:/// chooses the requested folder", async () => {
    const lines = await placeMappedLogpoints(
      ["webpack:///src/index.js", "webpack:///lib/index.js"],
      ["lib/index.js", "webpack:///lib/index.js", "src/index.js", "webpack:///src/index.js"],
    );
    expect(lines).toEqual([1, 1, 0, 0]);
  });

  test("webpack://app/ chooses the requested folder", async () => {
    const lines = await placeMappedLogpoints(
      ["webpack://app/src/index.js", "webpack://app/lib/index.js"],
      ["lib/index.js", "webpack://app/lib/index.js", "src/index.js", "webpack://app/src/index.js"],
    );
    expect(lines).toEqual([1, 1, 0, 0]);
  });

  test("webpack:///./ chooses the requested folder", async () => {
    const lines = await placeMappedLogpoints(
      ["webpack:///./src/index.js", "webpack:///./lib/index.js"],
      ["lib/index.js", "webpack:///./lib/index.js", "src/index.js", "webpack:///./src/index.js"],
    );
    expect(lines).toEqual([1, 1, 0, 0]);
  });

  test("vite:/// chooses the requested folder", async () => {
    const lines = await placeMappedLogpoints(
      ["vite:///src/index.js", "vite:///lib/index.js"],
      ["lib/index.js", "vite:///lib/index.js", "src/index.js", "vite:///src/index.js"],
    );
    expect(lines).toEqual([1, 1, 0, 0]);
  });

  test("file:/// source map entries choose the requested folder", async () => {
    const lines = await placeMappedLogpoints(
      ["file:///Users/me/src/index.js", "file:///Other/me/src/index.js"],
      ["Other/me/src/index.js", "file:///Other/me/src/index.js", "Users/me/src/index.js", "file:///Users/me/src/index.js"],
    );
    expect(lines).toEqual([1, 1, 0, 0]);
  });

  test("direct file:/// scripts match by leading directory segment", async () => {
    const { browser, ctx, state } = rig((method, _params, session) => {
      if (method !== "Debugger.enable") return undefined;
      const page = [...state.pages.values()].find((one) => one.sessionId === session);
      if (page !== undefined) {
        emit(state, page, "Debugger.scriptParsed", { scriptId: "1", url: "file:///Users/me/src/index.js" });
        emit(state, page, "Debugger.scriptParsed", { scriptId: "2", url: "file:///Other/me/src/index.js" });
      }
      return {};
    });
    state.created.add("TARGET");
    await cmdLogpoint(ctx, ["add", "Other/me/src/index.js:1", "1"]);
    await cmdLogpoint(ctx, ["add", "Users/me/src/index.js:1", "1"]);
    const urls = browser.sent.filter((entry) => entry.method === "Debugger.setBreakpointByUrl").map((entry) => entry.params["url"]);
    expect(urls).toEqual(["file:///Other/me/src/index.js", "file:///Users/me/src/index.js"]);
  });
});
