import { afterEach, expect, test } from "bun:test";
import { cmdA11y } from "../../src/browse/capture/audit.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("a11y refuses a second word before it opens the first address", async () => {
  const { browser, ctx } = rig((method) => (method === "Page.navigate" ? new Error("opened") : undefined));
  for (const argv of [["a.test", "b.test"], ["a.test", "#main"], ["--tags", "wcag2a", "a.test", "wcag2aa"]]) {
    const error = await cmdA11y(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe("Usage: ardia browse a11y [url] [--tags t1,t2] [--selector css]");
  }
  expect(browser.sent).toEqual([]);
  await expect(cmdA11y(ctx, ["a.test"])).rejects.toThrow("opened");
});
