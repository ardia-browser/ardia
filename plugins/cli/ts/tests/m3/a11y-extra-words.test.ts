import { afterEach, expect, test } from "bun:test";
import { cmdA11y } from "../../src/browse/capture/audit.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { COMMANDS } from "../../src/browse/help-text.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("a11y refuses a second word before it looks up or opens a page", async () => {
  const { browser, ctx } = rig();
  let lookups = 0;
  const lookup = async (): Promise<never> => {
    lookups += 1;
    throw new Error("unexpected page lookup");
  };
  ctx.state.connect = lookup;
  ctx.state.page = lookup;
  for (const argv of [
    ["a.test", "b.test"],
    ["a.test", "#main"],
    ["a.test", "b.test", "c.test"],
    ["--tags", "wcag2a", "wcag2aa", "a.test"],
    ["a.test", "--selector", "#main", "b.test"],
    ["--selector=#main", "--", "a.test", "b.test"],
  ]) {
    const error = await cmdA11y(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error, argv.join(" ")).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe(`Usage: ${COMMANDS["a11y"]?.split("\n")[0]}`);
  }
  expect(lookups).toBe(0);
  expect(browser.sent).toEqual([]);
});

test("a11y still opens one address and audits the current page without one", async () => {
  const { browser, ctx } = rig((method) => (method === "Page.navigate" ? new Error("opened") : undefined));
  const opened = () => browser.sent.filter((sent) => sent.method === "Page.navigate").map((sent) => sent.params["url"]);
  await expect(cmdA11y(ctx, ["--tags", "wcag2a", "a.test", "--selector", "#main"])).rejects.toThrow("opened");
  expect(opened()).toEqual(["https://a.test"]);
  ctx.state.page = async () => {
    throw new Error("current page");
  };
  await expect(cmdA11y(ctx, ["--tags", "wcag2a"])).rejects.toThrow("current page");
  expect(opened()).toEqual(["https://a.test"]);
});
