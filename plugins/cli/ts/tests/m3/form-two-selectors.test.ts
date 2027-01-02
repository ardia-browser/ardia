import { afterEach, expect, test } from "bun:test";
import { cmdForm } from "../../src/browse/commands/extract.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("form refuses a selector word next to -s", async () => {
  const { browser, ctx } = rig();
  const error = await cmdForm(ctx, ["#billing", "-s", "#shipping"]).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect((error as Usage).text).toContain("form [<selector> | -s <selector>]");
  expect(browser.sent).toEqual([]);
});
