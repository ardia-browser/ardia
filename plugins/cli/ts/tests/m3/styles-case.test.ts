import { expect, test } from "bun:test";
import { cascade, cmdStyles, wantedProperties } from "../../src/browse/capture/devtools.ts";
import type { Ctx } from "../../src/browse/commands/ctx.ts";
import type { Page } from "../../src/browse/state/page.ts";
import type { Listener } from "../../src/browse/state/state.ts";

test("wantedProperties folds standard ASCII names to lowercase and preserves custom property case", () => {
  expect(wantedProperties("Color, MARGIN-Top, -WebKit-Font-Smoothing, --Brand, --brand")).toEqual(
    new Set(["color", "margin-top", "-webkit-font-smoothing", "--Brand", "--brand"]),
  );
  expect(wantedProperties("Color, COLOR, color")).toEqual(new Set(["color"]));
  expect(wantedProperties("--Color, -Color")).toEqual(new Set(["--Color", "-color"]));
  expect(wantedProperties("col\u0130r")).toEqual(new Set(["col\u0130r"]));
  expect(wantedProperties(" , ")).toBeNull();
  expect(wantedProperties("")).toBeNull();
  expect(wantedProperties(undefined)).toBeNull();
});

test("cascade merges mixed-case standard declarations and keeps custom properties case-sensitive", () => {
  const inline = {
    cssProperties: [
      { name: "Color", value: "red" },
      { name: "color", value: "blue" },
      { name: "--Brand", value: "1" },
      { name: "--brand", value: "2" },
    ],
  };
  const sameBlock = cascade({ inlineStyle: inline });
  expect([...sameBlock.winners].map(([name, { value }]) => [name, value])).toEqual([
    ["color", "blue"],
    ["--Brand", "1"],
    ["--brand", "2"],
  ]);

  const importantBlock = cascade({
    inlineStyle: {
      cssProperties: [
        { name: "Color", value: "red !important", important: true },
        { name: "COLOR", value: "blue" },
      ],
    },
  });
  expect(importantBlock.winners.get("color")).toMatchObject({ value: "red", important: true });

  const acrossRules = cascade({
    matchedCSSRules: [
      {
        rule: {
          selectorList: { text: ".a" },
          origin: "regular",
          style: { cssProperties: [{ name: "Color", value: "green" }, { name: "--Accent", value: "#111" }] },
        },
      },
      {
        rule: {
          selectorList: { text: "#b" },
          origin: "regular",
          style: { cssProperties: [{ name: "COLOR", value: "blue" }, { name: "--accent", value: "#222" }] },
        },
      },
    ],
    inlineStyle: { cssProperties: [{ name: "color", value: "red" }] },
  });
  expect(acrossRules.winners.get("color")?.value).toBe("red");
  expect(acrossRules.losers.get("color")?.map((decl) => decl.value)).toEqual(["green", "blue"]);
  expect(acrossRules.winners.get("--Accent")?.value).toBe("#111");
  expect(acrossRules.winners.get("--accent")?.value).toBe("#222");
  expect(acrossRules.losers.get("--Accent")).toBeUndefined();
});

test("cmdStyles matches mixed-case standard properties and preserves custom property case", async () => {
  const listeners: Listener[] = [];
  const element = { frame: "main", objectId: "obj-1", backendId: 7, label: "#hero" };
  const page = {
    targetId: "t-1",
    mainFrame: "main",
    session: "sess-1",
    sessionFor: () => null,
    call: async () => null,
    send: async (method: string) => {
      if (method === "DOM.requestNode") return { nodeId: 1 };
      if (method === "CSS.getMatchedStylesForNode") {
        return {
          inlineStyle: {
            cssProperties: [
              { name: "color", value: "red" },
              { name: "--Brand", value: "navy" },
            ],
          },
        };
      }
      if (method === "CSS.getComputedStyleForNode") {
        return {
          computedStyle: [
            { name: "Color", value: "rgb(255, 0, 0)" },
            { name: "--Brand", value: "navy" },
            { name: "MARGIN-Top", value: "8px" },
          ],
        };
      }
      return {};
    },
  } as unknown as Page;
  const ctx = {
    state: {
      listeners,
      endpoint: null,
      appTabOf: () => null,
      claims: { has: () => true, add: () => {}, delete: () => {} },
      config: { browseFd: null, key: "k" },
      page: async () => page,
      locate: async () => [page, element],
    },
    options: {},
    env: {},
  } as unknown as Ctx;

  const styled = await cmdStyles(ctx, ["#hero", "--property", "Color,MARGIN-Top,--Brand,--brand"]);
  expect(styled.text).toContain("color: red  ← style attribute  [computed rgb(255, 0, 0)]");
  expect(styled.text).toContain("margin-top: 8px  ← no rule on #hero sets it");
  expect(styled.text).toContain("--Brand: navy  ← style attribute");
  expect(styled.text).toContain("--brand: (none)  ← no rule on #hero sets it");
  expect(styled.text).not.toContain("Color: (none)");
});
