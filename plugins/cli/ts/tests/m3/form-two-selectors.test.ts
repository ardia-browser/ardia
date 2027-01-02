import { afterEach, expect, test } from "bun:test";
import { cmdForm, cmdQuery } from "../../src/browse/commands/extract.ts";
import { UnknownFlag } from "../../src/browse/commands/parse.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("form refuses conflicting, duplicate, and empty selectors before touching the page", async () => {
  const { browser, ctx, state } = rig();
  let pageCalls = 0;
  state.page = async () => {
    pageCalls += 1;
    throw new Error("unexpected page call");
  };

  const conflictingOrEmpty = [
    ["#billing", "-s", "#shipping"],
    ["-s", "#shipping", "#billing"],
    ["--selector", "#shipping", "#billing"],
    ["--selector=#shipping", "#billing"],
    ["#billing", "--selector=#shipping"],
    ["-s", "#shipping", "--", "#billing"],
    ["-s", "", "#billing"],
    ["--selector=", "#billing"],
    ["-s", "--", "#billing"],
    ["#billing", "#shipping"],
    ["--", "#billing", "#shipping"],
    ["-s", "#billing", "-s", "#shipping"],
    ["--selector", "#billing", "-s", "#shipping"],
    ["--selector=#billing", "--selector=#shipping"],
    ["-s", "#billing", "-s", "#shipping", "#extra"],
    [""],
    ["--", ""],
  ];
  for (const argv of conflictingOrEmpty) {
    const error = await cmdForm(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("form [<selector> | -s <selector>]");
  }

  for (const argv of [["-s", ""], ["--selector="], ["-s", "--"], ["--selector=--"]]) {
    const error = await cmdForm(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("-s/--selector needs a selector");
  }

  const missingValue = await cmdForm(ctx, ["-s"]).catch((thrown: unknown) => thrown);
  expect(missingValue).toBeInstanceOf(Usage);
  expect((missingValue as Usage).text).toContain("--selector needs a value");

  const unknown = await cmdForm(ctx, ["--bogus"]).catch((thrown: unknown) => thrown);
  expect(unknown).toBeInstanceOf(UnknownFlag);
  expect(unknown).toBeInstanceOf(Usage);

  expect(pageCalls).toBe(0);
  expect(browser.sent).toEqual([]);
});

test("form passes the expected scope for valid single-selector and no-selector calls", async () => {
  const cases: [string[], string | null][] = [
    [[], null],
    [["#billing"], "#billing"],
    [["-s", "#shipping"], "#shipping"],
    [["--selector", "#shipping"], "#shipping"],
    [["--selector=#shipping"], "#shipping"],
    [["--", "-odd"], "-odd"],
    [["--", "--"], "--"],
    [["--all", "-s", "#shipping"], "#shipping"],
    [["--all", "--no-scroll", "#billing"], "#billing"],
  ];

  for (const [argv, expectedScope] of cases) {
    const seen: (string | null)[] = [];
    const { ctx } = rig((method, params) => {
      if (method === "Runtime.callFunctionOn") {
        const fn = String(params["functionDeclaration"] ?? "");
        if (fn.includes("submitFacts")) {
          const args = Array.isArray(params["arguments"]) ? (params["arguments"] as { value?: unknown }[]) : [];
          const value = args[0]?.value;
          seen.push(typeof value === "string" ? value : null);
          return { result: { type: "object", objectId: "OBJ-EMPTY" } };
        }
      }
      if (method === "Runtime.getProperties") {
        const meta = { fieldCount: 0, stop: null, fieldFacts: [], submitFacts: [] };
        return {
          result: [{ name: "0", value: { type: "string", value: JSON.stringify(meta) } }],
        };
      }
      if (method === "Runtime.releaseObject") return {};
      return undefined;
    });
    const result = await cmdForm(ctx, argv);
    expect(seen).toEqual([expectedScope]);
    expect((result.data as { count: number }).count).toBe(0);
  }
});

test("query refuses missing or extra positionals and -s/--selector before touching the page, and accepts valid calls", async () => {
  const { browser, ctx, state } = rig();
  let pageCalls = 0;
  state.page = async () => {
    pageCalls += 1;
    throw new Error("unexpected page call");
  };

  for (const argv of [[], [".a", ".b"], ["--", ".a", ".b"]]) {
    const error = await cmdQuery(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("ardia browse query <selector>");
  }

  for (const argv of [["-s", ".a"], [".a", "-s", ".b"], ["--selector", ".a"], ["--selector=.a"]]) {
    const error = await cmdQuery(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(UnknownFlag);
    expect(error).toBeInstanceOf(Usage);
  }

  expect(pageCalls).toBe(0);
  expect(browser.sent).toEqual([]);

  const validCases: { argv: string[]; selector: string; fields: { key: string; selector: string | null; attribute: string | null }[]; limit: number }[] = [
    { argv: [".card"], selector: ".card", fields: [], limit: 50 },
    { argv: ["--", "-odd"], selector: "-odd", fields: [], limit: 50 },
    {
      argv: [".card", "--fields", "name=h2", "--field", "price=.price", "--limit", "5"],
      selector: ".card",
      fields: [
        { key: "name", selector: "h2", attribute: null },
        { key: "price", selector: ".price", attribute: null },
      ],
      limit: 5,
    },
  ];

  for (const item of validCases) {
    const calls: unknown[][] = [];
    const live = rig((method, params) => {
      if (method === "Runtime.callFunctionOn") {
        const fn = String(params["functionDeclaration"] ?? "");
        if (fn.includes("headerCache")) {
          const args = Array.isArray(params["arguments"]) ? (params["arguments"] as { value?: unknown }[]) : [];
          calls.push(args.map((entry) => entry.value));
          return { result: { value: { rows: [], more: false } } };
        }
      }
      return undefined;
    });
    const result = await cmdQuery(live.ctx, item.argv);
    expect(calls).toEqual([[item.selector, item.fields, item.limit, false, 300, 30]]);
    expect((result.data as { selector: string; count: number }).selector).toBe(item.selector);
    expect((result.data as { selector: string; count: number }).count).toBe(0);
  }
});
