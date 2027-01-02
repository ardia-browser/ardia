import { afterEach, expect, test } from "bun:test";
import { cmdDiff } from "../../src/browse/commands/read.ts";
import { cleanup, rig } from "./capture-helpers.ts";
import { cdpError } from "./core-helpers.ts";

afterEach(cleanup);

test("diff url refuses a bad --depth before it leaves the page", async () => {
  const { browser, ctx, state } = rig((method) => (method === "Page.navigate" ? cdpError(method, "navigated") : undefined));
  state.opened.add("TARGET");
  const error = await cmdDiff(ctx, ["url", "https://a.test/", "https://b.test/", "--depth", "two"]).catch((thrown: unknown) => thrown);
  expect(browser.methods()).not.toContain("Page.navigate");
  expect(String((error as Error).message)).toContain("'two'");
});
