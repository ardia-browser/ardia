import { expect, test } from "bun:test";
import { SET_VALUE } from "../../src/browse/fields.ts";

test("a datetime-local input that stores a shorter form of the time took the value", () => {
  const fill = new Function(`return ${SET_VALUE}`)() as (el: unknown, value: string) => unknown;
  const html = "http://www.w3.org/1999/xhtml";
  const input = (type: string, limit = ""): Record<string, unknown> => {
    let held = "";
    return {
      type,
      namespaceURI: html,
      get value() {
        return held;
      },
      set value(text: string) {
        const valid = /^\d{4}-\d\d-\d\dT\d\d:\d\d(:\d\d(\.\d{1,3})?)?$/.test(text);
        held = this.type !== "datetime-local" ? text : valid ? limit || text.replace(/(\.\d*?)0+$/, "$1").replace(/\.$/, "").replace(/(T\d\d:\d\d):00$/, "$1") : "";
      },
      ownerDocument: { createElementNS: (namespace: string) => (namespace === html ? input("text") : {}) },
      dispatchEvent: () => true,
    };
  };
  expect(fill(input("datetime-local"), "2026-11-09T14:30:00")).toEqual({ set: true, stored: "2026-11-09T14:30" });
  expect(fill(input("datetime-local"), "2026-11-09T14:30:15.500")).toEqual({ set: true, stored: "2026-11-09T14:30:15.5" });
  expect(fill(input("datetime-local"), "2026-11-09T14:30")).toEqual({ set: true, stored: "2026-11-09T14:30" });
  expect(fill(input("datetime-local"), "not a date")).toEqual({ set: false, stored: "" });
  expect(fill(input("datetime-local", "2026-01-01T00:00"), "2026-11-09T14:30:00")).toEqual({ set: false, stored: "2026-01-01T00:00" });
});
