import { afterEach, expect, test } from "bun:test";
import "../../src/browse/commands/all.ts";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { dispatch } from "../../src/browse/commands/index.ts";
import { installInput } from "../../src/browse/input/input.ts";
import { Page } from "../../src/browse/state/page.ts";
import { State } from "../../src/browse/state/state.ts";
import { cleanup } from "./capture-helpers.ts";

installInput();
afterEach(cleanup);

function mouseRig() {
  const state = new State({ session: "mouse", key: "", browseFd: null, noAutoDialog: false, pinTab: false }, () => Promise.reject(new Error("unused")));
  const page = new Page(state, "T1");
  page.sessionId = "S1";
  page.mainFrame = "F1";
  const buttons: unknown[][] = [];
  const counts = { mousedown: 0, mouseup: 0, pointerdown: 0, pointerup: 0 };
  page.send = (async (method: string, params: Record<string, unknown> = {}) => {
    if (method === "Page.getFrameTree") return { frameTree: { frame: { id: "F1", url: "https://example.test/", loaderId: "L1" } } };
    if (method === "Input.dispatchMouseEvent") {
      buttons.push([params["type"], params["button"]]);
      if (params["type"] === "mousePressed") counts.mousedown += 1;
      if (params["type"] === "mouseReleased") counts.mouseup += 1;
    }
    return {};
  }) as Page["send"];
  page.call = (async (fn: string) => (fn.includes("pointerdown") ? { ...counts } : false)) as Page["call"];
  page.hidden = async () => false;
  state.page = async () => page;
  return { buttons, mouse: (argv: string[]) => dispatch(new Ctx(state, { settle_only: true }, process.cwd(), {}, null, "mouse"), "mouse", argv) };
}

test("mouse down and mouse up use the button given with --button", async () => {
  const { buttons, mouse } = mouseRig();
  await mouse(["down", "--button", "right"]);
  await mouse(["up", "--button", "right"]);
  await mouse(["down", "middle"]);
  await mouse(["up", "middle"]);
  await mouse(["down"]);
  await mouse(["up"]);
  expect(buttons).toEqual([
    ["mousePressed", "right"],
    ["mouseReleased", "right"],
    ["mousePressed", "middle"],
    ["mouseReleased", "middle"],
    ["mousePressed", "left"],
    ["mouseReleased", "left"],
  ]);
});
