import { expect, test } from "bun:test";
import { setValue } from "../../src/browse/act/fields.ts";
import { BrowseError } from "../../src/browse/daemon-errors.ts";
import { normalize } from "../../src/browse/fields.ts";
import { Element, type Page } from "../../src/browse/state/page.ts";

const SLIDER_NUMBER = /^-?(?:\d+(?:\.\d+)?|\.\d+)(?:[eE][+-]?\d+)?$/u;
const STRICT_TIME_FRACTION = /^\d\d:\d\d:\d\d\.\d{1,3}$/;
const STRICT_DATETIME_FRACTION = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{1,3}$/;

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

test("normalize emits canonical HTML floating-point text for every accepted range form", async () => {
  const cases: [string, string][] = [
    ["+3", "3"],
    ["  +3.25  ", "3.25"],
    ["+0", "0"],
    ["5.", "5"],
    ["-5.", "-5"],
    [".5", "0.5"],
    ["+.5", "0.5"],
    ["-.5", "-0.5"],
    ["1_0", "10"],
    ["1_000", "1000"],
    ["1_0.5_0", "10.5"],
    ["1_0.5e1", "105"],
    ["-0", "0"],
    ["-0\n", "0"],
    ["-0.0", "0"],
    [" \t -0 \r\n ", "0"],
    [" 1e3 ", "1000"],
    ["1E-2", "0.01"],
    ["+2.5e+2", "250"],
    ["1e-7", "1e-7"],
    ["1e+21", "1e+21"],
    ["٣", "3"],
    ["٢.٥", "2.5"],
    ["-٣", "-3"],
    ["١_٠", "10"],
    ["3", "3"],
    ["-4", "-4"],
    ["2.5", "2.5"],
    ["0", "0"],
    ["", ""],
    ["   ", ""],
  ];
  const sent: string[] = [];
  const page = {
    focusElement: async () => {},
    call: async (_script: string, [, value]: [unknown, string]) => {
      sent.push(value);
      return { set: true, stored: value === "" ? "" : SLIDER_NUMBER.test(value) ? value : "0" };
    },
  } as unknown as Page;
  const element = new Element("F", "O", 8, "#r");
  for (const [text, expected] of cases) {
    const normalized = normalize("range", text);
    expect([text, normalized]).toEqual([text, expected]);
    if (normalized !== "") expect(SLIDER_NUMBER.test(normalized)).toBe(true);
    expect([text, await setValue(page, element, "range", text)]).toEqual([text, expected]);
  }
  expect(sent).toEqual(cases.map(([, expected]) => expected));
});

test("out-of-range formatted range values clamp to slider bounds instead of resetting to default", async () => {
  const sent: string[] = [];
  const page = {
    focusElement: async () => {},
    call: async (_script: string, [, value]: [unknown, string]) => {
      sent.push(value);
      if (!SLIDER_NUMBER.test(value)) return { set: true, stored: "0" };
      const clamped = Math.min(10, Math.max(-10, Number(value)));
      return { set: true, stored: String(clamped) };
    },
  } as unknown as Page;
  const fill = (text: string) => setValue(page, new Element("F", "O", 9, "#r"), "range", text);
  expect(await fill("+50")).toBe("10");
  expect(await fill("-50.")).toBe("-10");
  expect(await fill("1_00")).toBe("10");
  expect(await fill("-1e3")).toBe("-10");
  expect(sent).toEqual(["50", "-50", "100", "-1000"]);
});

test("invalid and non-finite range values are refused before focusing or calling the page", async () => {
  let focused = 0;
  let called = 0;
  const page = {
    focusElement: async () => {
      focused += 1;
    },
    call: async () => {
      called += 1;
      return { set: true, stored: "0" };
    },
  } as unknown as Page;
  const element = new Element("F", "O", 10, "#r");
  const badValues = ["NaN", "Infinity", "-Infinity", "1e309", "-1e309", "abc", "1__0", "_1", "1_", "+", "-", ".", "1e", "٣\u0000"];
  for (const bad of badValues) {
    let caught: unknown;
    try {
      normalize("range", bad);
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(BrowseError);
    expect((caught as BrowseError).code).toBe("bad_value");
    expect((caught as BrowseError).data).toEqual({ type: "range" });
    await expect(setValue(page, element, "range", bad)).rejects.toBeInstanceOf(BrowseError);
  }
  expect(focused).toBe(0);
  expect(called).toBe(0);
});

test("time and datetime-local normalize Unicode fractional seconds to ASCII", async () => {
  expect(normalize("time", "14:30:15.٥")).toBe("14:30:15.5");
  expect(normalize("time", "١٤:٣٠:١٥.٥٠٠")).toBe("14:30:15.500");
  expect(normalize("time", "2:30:15.５ PM")).toBe("14:30:15.5");
  expect(normalize("datetime-local", "2026-11-09T14:30:15.٥")).toBe("2026-11-09T14:30:15.5");
  expect(normalize("datetime-local", "٢٠٢٦-١١-٠٩ ١٤:٣٠:١٥.٢٥٠")).toBe("2026-11-09T14:30:15.250");

  const sent: [string, string][] = [];
  const makePage = (kind: string, pattern: RegExp) =>
    ({
      focusElement: async () => {},
      call: async (_script: string, [, value]: [unknown, string]) => {
        sent.push([kind, value]);
        const ok = pattern.test(value);
        return { set: ok, stored: ok ? value : "" };
      },
    }) as unknown as Page;

  expect(await setValue(makePage("time", STRICT_TIME_FRACTION), new Element("F", "O", 11, "#t"), "time", "14:30:15.٥")).toBe("14:30:15.5");
  expect(await setValue(makePage("datetime-local", STRICT_DATETIME_FRACTION), new Element("F", "O", 12, "#dt"), "datetime-local", "2026-11-09T14:30:15.٥")).toBe("2026-11-09T14:30:15.5");
  expect(sent).toEqual([
    ["time", "14:30:15.5"],
    ["datetime-local", "2026-11-09T14:30:15.5"],
  ]);
});

test("number inputs remain outside direct normalize()", () => {
  expect(() => normalize("number", "+3")).toThrow("number inputs aren't set directly");
});
