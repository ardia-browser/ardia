import { afterEach, expect, test } from "bun:test";
import { cmdIssues, cmdStyles } from "../../src/browse/capture/devtools.ts";
import { UnknownFlag } from "../../src/browse/commands/parse.ts";
import { cmdSnapshot } from "../../src/browse/commands/snapshot.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { Element } from "../../src/browse/state/page.ts";
import { cleanup, rig } from "./capture-helpers.ts";
import { MAIN } from "./core-helpers.ts";

afterEach(cleanup);

test("snapshot refuses conflicting, duplicate, and empty selectors before touching the page", async () => {
  const { browser, ctx, state } = rig();
  let pageCalls = 0;
  state.page = async () => {
    pageCalls += 1;
    throw new Error("unexpected page call");
  };

  const conflictingOrEmpty = [
    ["#a", "-s", "#b"],
    ["-s", "#b", "#a"],
    ["--selector", "#b", "#a"],
    ["--selector=#b", "#a"],
    ["#a", "--selector=#b"],
    ["-s", "#b", "--", "#a"],
    ["-s", "", "#a"],
    ["--selector=", "#a"],
    ["-s", "--", "#a"],
    ["#a", "#b"],
    ["--", "#a", "#b"],
    ["-s", "#a", "-s", "#b"],
    ["--selector", "#a", "-s", "#b"],
    ["--selector=#a", "--selector=#b"],
    ["-s", "#a", "-s", "#b", "#c"],
    [""],
    ["--", ""],
  ];
  for (const argv of conflictingOrEmpty) {
    const error = await cmdSnapshot(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("snapshot [<selector> | -s <selector>]");
  }

  for (const argv of [["-s", ""], ["--selector="], ["-s", "--"], ["--selector=--"], ["-s", "--", "-i"]]) {
    const error = await cmdSnapshot(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("-s/--selector needs a selector");
  }

  const missingValue = await cmdSnapshot(ctx, ["-s"]).catch((thrown: unknown) => thrown);
  expect(missingValue).toBeInstanceOf(Usage);
  expect((missingValue as Usage).text).toContain("--selector needs a value");

  const unknown = await cmdSnapshot(ctx, ["--bogus"]).catch((thrown: unknown) => thrown);
  expect(unknown).toBeInstanceOf(UnknownFlag);
  expect(unknown).toBeInstanceOf(Usage);

  for (const argv of [["find", "Save", "-s", "#a", "-s", "#b"], ["find", "Save", "--selector=#a", "--selector=#b"], ["find"]]) {
    const error = await cmdSnapshot(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("snapshot find <query>");
  }

  for (const argv of [["find", "Save", "-s", ""], ["find", "Save", "--selector="], ["find", "Save", "-s", "--"], ["find", "Save", "--selector=--"]]) {
    const error = await cmdSnapshot(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("-s/--selector needs a selector");
  }

  expect(pageCalls).toBe(0);
  expect(browser.sent).toEqual([]);
});

test("snapshot passes the expected selector for valid single-selector, no-selector, and find calls", async () => {
  const cases: [string[], string | null][] = [
    [[], null],
    [["-i"], null],
    [["#main"], "#main"],
    [["-s", "#panel"], "#panel"],
    [["--selector", "#panel"], "#panel"],
    [["--selector=#panel"], "#panel"],
    [["--", "-odd"], "-odd"],
    [["--", "--"], "--"],
    [["--", "find"], "find"],
    [["-i", "-s", "#panel"], "#panel"],
    [["-i", "#main"], "#main"],
    [["find", "Save"], null],
    [["find", "Save", "-s", "#panel"], "#panel"],
    [["find", "Save", "--selector=#panel"], "#panel"],
  ];

  for (const [argv, expectedSelector] of cases) {
    const seen: string[] = [];
    const { ctx } = rig((method, params) => {
      if (method === "Runtime.callFunctionOn") {
        const fn = String(params["functionDeclaration"] ?? "");
        if (fn.includes("ardiaBrowse.queryAll")) {
          const args = Array.isArray(params["arguments"]) ? (params["arguments"] as { value?: unknown }[]) : [];
          seen.push(String(args[0]?.value));
          return { result: { type: "object", objectId: "SCOPE-ARR" } };
        }
        return { result: { value: null } };
      }
      if (method === "Runtime.getProperties" && params["objectId"] === "SCOPE-ARR") {
        return { result: [{ name: "0", value: { type: "object", objectId: "SCOPE-EL" } }] };
      }
      if (method === "DOM.describeNode") {
        return { node: { backendNodeId: 2, nodeName: "MAIN" } };
      }
      if (method === "Accessibility.getFullAXTree") {
        return {
          nodes: [
            { nodeId: "1", role: { value: "RootWebArea" }, childIds: ["2"], backendDOMNodeId: 1 },
            { nodeId: "2", parentId: "1", role: { value: "main" }, childIds: ["3"], backendDOMNodeId: 2 },
            { nodeId: "3", parentId: "2", role: { value: "button" }, name: { value: "Save" }, childIds: [], backendDOMNodeId: 3 },
          ],
        };
      }
      return undefined;
    });
    const result = await cmdSnapshot(ctx, argv);
    expect(seen).toEqual(expectedSelector === null ? [] : [expectedSelector]);
    expect(result.text).toContain('button "Save"');
  }
});

test("styles refuses missing, conflicting, duplicate, and empty selectors before touching the page", async () => {
  const { browser, ctx, state } = rig();
  let pageCalls = 0;
  let locateCalls = 0;
  state.page = async () => {
    pageCalls += 1;
    throw new Error("unexpected page call");
  };
  state.locate = async () => {
    locateCalls += 1;
    throw new Error("unexpected locate call");
  };

  const missingOrConflicting = [
    [],
    ["--all"],
    ["#a", "-s", "#b"],
    ["-s", "#b", "#a"],
    ["--selector", "#b", "#a"],
    ["--selector=#b", "#a"],
    ["#a", "--selector=#b"],
    ["-s", "#b", "--", "#a"],
    ["-s", "", "#a"],
    ["--selector=", "#a"],
    ["-s", "--", "#a"],
    ["#a", "#b"],
    ["--", "#a", "#b"],
    ["-s", "#a", "-s", "#b"],
    ["--selector", "#a", "-s", "#b"],
    ["--selector=#a", "--selector=#b"],
    ["-s", "#a", "-s", "#b", "#c"],
    [""],
    ["--", ""],
  ];
  for (const argv of missingOrConflicting) {
    const error = await cmdStyles(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("styles (<sel> | -s <sel>)");
  }

  for (const argv of [["-s", ""], ["--selector="], ["-s", "--"], ["--selector=--"]]) {
    const error = await cmdStyles(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("-s/--selector needs a selector");
  }

  const missingValue = await cmdStyles(ctx, ["-s"]).catch((thrown: unknown) => thrown);
  expect(missingValue).toBeInstanceOf(Usage);
  expect((missingValue as Usage).text).toContain("--selector needs a value");

  const unknown = await cmdStyles(ctx, ["--bogus", "#a"]).catch((thrown: unknown) => thrown);
  expect(unknown).toBeInstanceOf(UnknownFlag);
  expect(unknown).toBeInstanceOf(Usage);

  const issuesExtra = await cmdIssues(ctx, ["extra"]).catch((thrown: unknown) => thrown);
  expect(issuesExtra).toBeInstanceOf(Usage);

  const issuesSelector = await cmdIssues(ctx, ["-s", "#a"]).catch((thrown: unknown) => thrown);
  expect(issuesSelector).toBeInstanceOf(UnknownFlag);
  expect(issuesSelector).toBeInstanceOf(Usage);

  expect(pageCalls).toBe(0);
  expect(locateCalls).toBe(0);
  expect(browser.sent).toEqual([]);
});

test("styles passes the expected selector for valid single-selector calls", async () => {
  const cases: [string[], string][] = [
    [["#hero"], "#hero"],
    [["-s", "#hero"], "#hero"],
    [["--selector", "#hero"], "#hero"],
    [["--selector=#hero"], "#hero"],
    [["--", "-odd"], "-odd"],
    [["--", "--"], "--"],
    [["--all", "--property", "color", "-s", "#hero"], "#hero"],
    [["--all", "--property", "color", "#hero"], "#hero"],
  ];

  for (const [argv, expectedSelector] of cases) {
    const seen: string[] = [];
    const { ctx, state } = rig((method) => {
      if (method === "DOM.requestNode") return { nodeId: 1 };
      if (method === "CSS.getMatchedStylesForNode") {
        return { inlineStyle: { cssProperties: [{ name: "color", value: "red" }] } };
      }
      if (method === "CSS.getComputedStyleForNode") {
        return { computedStyle: [{ name: "color", value: "rgb(255, 0, 0)" }] };
      }
      if (method === "Runtime.callFunctionOn") return { result: { value: null } };
      return undefined;
    });
    state.locate = async (selector) => {
      seen.push(selector);
      const page = await state.page();
      return [page, new Element(MAIN, "EL-1", 7, selector)];
    };
    const result = await cmdStyles(ctx, argv);
    expect(seen).toEqual([expectedSelector]);
    expect(result.text).toContain("color: red");
  }
});
