import { afterEach, expect, test } from "bun:test";
import "../../src/browse/commands/all.ts";
import { notEditableMessage } from "../../src/browse/act/fields.ts";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { dispatch } from "../../src/browse/commands/index.ts";
import { installInput } from "../../src/browse/input/input.ts";
import { Element, Page } from "../../src/browse/state/page.ts";
import { State } from "../../src/browse/state/state.ts";
import { cleanup } from "./capture-helpers.ts";

installInput();
afterEach(cleanup);

function comboRig(label: string) {
  const state = new State({ session: "fill", key: "", browseFd: null, noAutoDialog: false, pinTab: false }, () => Promise.reject(new Error("unused")));
  const page = new Page(state, "T1");
  page.sessionId = "S1";
  page.mainFrame = "F1";
  const element = new Element("F1", "OBJ", 7, label);
  const counts = { beforeinput: 0, input: 0, keydown: 0, keyup: 0 };
  page.send = (async (method: string, params: Record<string, unknown> = {}) => {
    if (method === "Page.getFrameTree") return { frameTree: { frame: { id: "F1", url: "https://example.test/", loaderId: "L1" } } };
    if (method === "Input.insertText") counts.input += 1;
    if (params["type"] === "keyDown") counts.keydown += 1;
    if (params["type"] === "keyUp") counts.keyup += 1;
    return {};
  }) as Page["send"];
  page.call = (async (fn: string) => {
    if (fn.includes('getAttribute("aria-haspopup")')) return { role: "combobox", name: "City", combo: "button" };
    if (fn.includes("ardiaBrowse.filterField")) return { tag: "input", type: "text", kind: "typeahead", editable: true };
    if (fn.includes("holdsFocus = false")) return { connected: true, holdsFocus: true, counts: { ...counts } };
    if (fn.includes("maxLength")) return { tag: "input", type: "text", value: "Par", length: 3, combo: "typeahead" };
    if (fn.includes("suggestionState")) return { busy: false, changed: 2, since: 1, now: 9000 };
    if (fn.includes("ardiaBrowseSuggestions")) return [{ text: "Paris, France" }, { text: "Parma, Italy" }];
    if (fn.includes("pointerdown")) return { ...counts };
    return fn.includes("activeElement") ? true : null;
  }) as Page["call"];
  page.elementsFrom = async () => [element, element];
  page.focusElement = async () => {};
  page.hidden = async () => false;
  state.page = async () => page;
  state.locate = async () => [page, element];
  return { page, element, fill: (argv: string[]) => dispatch(new Ctx(state, { settle_only: true }, process.cwd(), {}, null, "fill"), "fill", argv) };
}

test("fill quotes the selector in the select command it suggests", async () => {
  const cases = [
    ["#city input", "'#city input'"],
    ["[name=city]", "'[name=city]'"],
    ["[aria-label='City']", `'[aria-label='"'"'City'"'"']'`],
    ["@e4", "@e4"],
  ] as const;
  for (const [selector, shown] of cases) {
    const { page, element, fill } = comboRig(selector);
    expect((await fill([selector, "Par"])).text).toContain(`To pick one: ardia browse select ${shown} 'Paris, France'`);
    expect(await notEditableMessage(page, element)).toContain(`pick from it with \`select ${shown} <option>\``);
  }
});
