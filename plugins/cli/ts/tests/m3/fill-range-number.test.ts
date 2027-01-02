import { expect, test } from "bun:test";
import { setValue } from "../../src/browse/act/fields.ts";
import { Element, type Page } from "../../src/browse/state/page.ts";

const SLIDER_NUMBER = /^-?(?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?$/u;

test("a range input gets every accepted number in the form browsers read", async () => {
  const sent: string[] = [];
  const page = {
    focusElement: async () => {},
    call: async (_script: string, [, value]: [unknown, string]) => {
      sent.push(value);
      return { set: true, stored: SLIDER_NUMBER.test(value) ? value : "0" };
    },
  } as unknown as Page;
  const fill = (text: string) => setValue(page, new Element("F", "O", 7, "@e5"), "range", text);
  const cases: [string, string][] = [["+3", "3"], ["1_000", "1000"], ["5.", "5"], ["٣", "3"], ["-4", "-4"], ["2.5", "2.5"]];
  for (const [text, stored] of cases) expect([text, await fill(text)]).toEqual([text, stored]);
  await fill("");
  expect(sent).toEqual(["3", "1000", "5", "3", "-4", "2.5", ""]);
});
