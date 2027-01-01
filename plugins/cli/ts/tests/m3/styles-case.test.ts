import { expect, test } from "bun:test";
import { cascade, wantedProperties } from "../../src/browse/capture/devtools.ts";

test("styles --property finds a property in any case and keeps the case of custom ones", () => {
  expect(wantedProperties("Color, MARGIN-Top, --Brand")).toEqual(new Set(["color", "margin-top", "--Brand"]));
});

test("styles reads a declaration written in any case as the same property", () => {
  const style = { cssProperties: [{ name: "Color", value: "red" }, { name: "color", value: "blue" }, { name: "--Brand", value: "1" }] };
  const { winners } = cascade({ inlineStyle: style });
  expect([...winners].map(([name, { value }]) => [name, value])).toEqual([["color", "blue"], ["--Brand", "1"]]);
});
