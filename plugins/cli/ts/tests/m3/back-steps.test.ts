import { afterEach, expect, test } from "bun:test";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { cmdHistory } from "../../src/browse/commands/nav.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("back and forward refuse a number of steps and stay on the page", async () => {
  for (const command of ["back", "forward"]) {
    const { browser, state } = rig();
    const error = await cmdHistory(new Ctx(state, {}, "/", {}, null, command), ["2"]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain(`${command} goes one step`);
    expect(browser.sent).toEqual([]);
  }
});
