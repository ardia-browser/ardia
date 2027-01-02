import { afterEach, expect, test } from "bun:test";
import { cmdTab, cmdWindow } from "../../src/browse/commands/tabs.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("tab and window refuse extra words before they act", async () => {
  const { browser, ctx } = rig();
  let connected = 0;
  ctx.state.connect = async () => {
    connected += 1;
    throw new Error("connected");
  };
  for (const words of ["clone t2", "close t1 t2", "focus t1 t2", "new a.test b.test", "active t2", "list t2", "t1 t2"]) {
    await expect(cmdTab(ctx, words.split(" "))).rejects.toBeInstanceOf(Usage);
  }
  await expect(cmdWindow(ctx, ["new", "a.test", "b.test"])).rejects.toBeInstanceOf(Usage);
  expect(connected).toBe(0);
  expect(browser.methods()).toEqual([]);
});
