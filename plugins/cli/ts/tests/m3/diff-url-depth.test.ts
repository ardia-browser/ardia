import { afterEach, expect, test } from "bun:test";
import { cmdDiff, cmdGet, cmdIs, cmdVitals } from "../../src/browse/commands/read.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";
import { cdpError, MAIN } from "./core-helpers.ts";

afterEach(cleanup);

test("diff url refuses a bad --depth before it leaves the page", async () => {
  const { browser, ctx, state } = rig((method) => (method === "Page.navigate" ? cdpError(method, "navigated") : undefined));
  state.opened.add("TARGET");
  const error = await cmdDiff(ctx, ["url", "https://a.test/", "https://b.test/", "--depth", "two"]).catch((thrown: unknown) => thrown);
  expect(browser.methods()).not.toContain("Page.navigate");
  expect(String((error as Error).message)).toContain("'two'");
});

test("diff url refuses invalid --depth values without CDP calls or tab mutation", async () => {
  const badFlags: readonly (readonly string[])[] = [
    ["--depth", "two"],
    ["-d", "two"],
    ["--depth", "1.5"],
    ["--depth=2.5"],
    ["--depth", ""],
    ["--depth="],
    ["-d", ""],
    ["--depth", "   "],
  ];
  for (const hasTab of [true, false]) {
    for (const flags of badFlags) {
      const { browser, ctx, state } = rig();
      if (hasTab) {
        state.opened.add("TARGET");
      } else {
        state.current = null;
        state.targetInfos.clear();
        state.hadTab = false;
      }
      const infosBefore = state.targetInfos.size;
      const openedBefore = state.opened.size;
      const error = await cmdDiff(ctx, ["url", "https://a.test/", "https://b.test/", ...flags]).catch((thrown: unknown) => thrown);
      expect(error).toBeInstanceOf(Error);
      expect((error as Error).name).toBe("ValueError");
      expect((error as Error).message).toContain("invalid literal for int() with base 10");
      expect(browser.sent).toEqual([]);
      expect(state.targetInfos.size).toBe(infosBefore);
      expect(state.opened.size).toBe(openedBefore);
    }
  }
});

test("diff url applies valid --depth values across both pages", async () => {
  const runWithDepth = async (depth: string) => {
    let loads = 0;
    let currentUrl = "about:blank";
    let loader = "LOADER-1";
    const { browser, ctx, state } = rig((method, params, session) => {
      if (method === "Page.navigate") {
        loads += 1;
        currentUrl = String(params["url"]);
        loader = `LOADER-${loads + 1}`;
        const nextUrl = currentUrl;
        const nextLoader = loader;
        setImmediate(() => {
          state.onEvent("Page.frameNavigated", { frame: { id: MAIN, loaderId: nextLoader, url: nextUrl } }, session);
          state.onEvent("Page.lifecycleEvent", { frameId: MAIN, loaderId: nextLoader, name: "DOMContentLoaded" }, session);
          state.onEvent("Page.lifecycleEvent", { frameId: MAIN, loaderId: nextLoader, name: "load" }, session);
        });
        return { frameId: MAIN, loaderId: nextLoader };
      }
      if (method === "Page.getFrameTree") {
        return { frameTree: { frame: { id: MAIN, loaderId: loader, url: currentUrl, securityOrigin: currentUrl, name: "" }, childFrames: [] } };
      }
      if (method === "Accessibility.getFullAXTree") {
        const label = currentUrl.includes("b.test") ? "Beta" : "Alpha";
        return {
          nodes: [
            { nodeId: "1", role: { value: "RootWebArea" }, childIds: ["2"], backendDOMNodeId: 1 },
            { nodeId: "2", parentId: "1", role: { value: "main" }, childIds: ["3"], backendDOMNodeId: 2 },
            { nodeId: "3", parentId: "2", role: { value: "button" }, name: { value: label }, childIds: [], backendDOMNodeId: 3 },
          ],
        };
      }
      if (method === "DOM.describeNode") return { node: { nodeName: "BUTTON" } };
      if (method === "Runtime.callFunctionOn") return { result: { type: "string", value: "complete" } };
      return undefined;
    });
    state.opened.add("TARGET");
    const result = await cmdDiff(ctx, ["url", "https://a.test/", "https://b.test/", "--wait-until", "load", "--depth", depth]);
    return { result, navigates: browser.methods().filter((m) => m === "Page.navigate").length };
  };

  const depth0 = await runWithDepth("0");
  expect(depth0.navigates).toBe(2);
  expect(depth0.result.text).toBe("No changes");

  const depth1 = await runWithDepth("1");
  expect(depth1.navigates).toBe(2);
  expect(depth1.result.text).toContain('-  - button "Alpha"');
  expect(depth1.result.text).toContain('+  - button "Beta"');

  const depthNeg = await runWithDepth("-1");
  expect(depthNeg.navigates).toBe(2);
  expect(depthNeg.result.text).toBe("No changes");
});

test("diff snapshot refuses bad --depth before reading --baseline or touching the page", async () => {
  const badFlags: readonly (readonly string[])[] = [
    ["--depth", "two"],
    ["--depth", "1.5"],
    ["--depth", ""],
    ["--depth="],
  ];
  for (const flags of badFlags) {
    const { browser, ctx, state } = rig();
    state.current = null;
    state.targetInfos.clear();
    state.hadTab = false;
    const error = await cmdDiff(ctx, ["snapshot", "--baseline", "missing.txt", ...flags]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Error);
    expect((error as Error).name).toBe("ValueError");
    expect((error as Error).message).toContain("invalid literal for int() with base 10");
    expect(browser.sent).toEqual([]);
  }
});

test("diff screenshot refuses bad --threshold before reading --baseline, locating, scrolling, or capturing", async () => {
  const badFlags: readonly (readonly string[])[] = [
    ["--threshold", "bad"],
    ["--threshold", ""],
    ["--threshold="],
  ];
  for (const flags of badFlags) {
    const { browser, ctx, state } = rig();
    state.current = null;
    state.targetInfos.clear();
    state.hadTab = false;
    const error = await cmdDiff(ctx, ["screenshot", "--baseline", "missing.png", "--selector", "#hero", ...flags]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Error);
    expect((error as Error).name).toBe("ValueError");
    expect((error as Error).message).toContain("could not convert string to float");
    expect(browser.sent).toEqual([]);
  }
});

test("cmdGet validates subcommand and exact arity before connect, page lookup, or resolve", async () => {
  const unknownCases: readonly (readonly string[])[] = [
    ["bogus"],
    ["bogus", "#missing"],
    ["-s", "h1"],
  ];
  const missingCases: readonly (readonly string[])[] = [
    ["count"],
    ["texts"],
    ["attrs"],
    ["attrs", "a"],
    ["values"],
    ["boxes"],
    ["text"],
    ["html"],
    ["value"],
    ["attr"],
    ["attr", "#missing"],
    ["box"],
    ["styles"],
  ];
  const extraCases: readonly (readonly string[])[] = [
    ["cdp-url", "extra"],
    ["title", "extra"],
    ["title", "-s", "h1"],
    ["url", "extra"],
    ["count", "li", "extra"],
    ["text", "h1", "extra"],
    ["attr", "h1", "href", "extra"],
    ["attrs", "a", "href", "extra"],
  ];

  const makeNoTabRig = () => {
    const built = rig();
    built.state.current = null;
    built.state.targetInfos.clear();
    built.state.hadTab = false;
    let connects = 0;
    built.state.connect = async () => {
      connects += 1;
      throw new Error("connect should not be called");
    };
    return { ...built, connects: () => connects };
  };

  for (const argv of unknownCases) {
    const { browser, ctx, connects } = makeNoTabRig();
    const error = await cmdGet(ctx, [...argv]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("Unknown get subcommand:");
    expect(browser.sent).toEqual([]);
    expect(connects()).toBe(0);
  }
  for (const argv of [...missingCases, ...extraCases]) {
    const { browser, ctx, connects } = makeNoTabRig();
    const error = await cmdGet(ctx, [...argv]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("Usage: ardia browse get ");
    expect(browser.sent).toEqual([]);
    expect(connects()).toBe(0);
  }
});

test("cmdIs refuses extra positional arguments before resolve", async () => {
  const { browser, ctx, state } = rig();
  state.current = null;
  state.targetInfos.clear();
  state.hadTab = false;
  const error = await cmdIs(ctx, ["visible", "#a", "#b"]).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect(browser.sent).toEqual([]);
});

test("cmdVitals refuses extra URL arguments before opening or navigating a tab", async () => {
  const { browser, ctx, state } = rig();
  state.current = null;
  state.targetInfos.clear();
  state.hadTab = false;
  const error = await cmdVitals(ctx, ["https://a.test/", "https://b.test/"]).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect(browser.sent).toEqual([]);
  expect(state.targetInfos.size).toBe(0);
  expect(state.opened.size).toBe(0);
});
