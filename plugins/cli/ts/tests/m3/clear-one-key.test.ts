import { afterEach, expect, test } from "bun:test";
import { cmdCookies, cmdStorage } from "../../src/browse/commands/storage.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("cookies clear and storage clear refuse a name and clear nothing", async () => {
  const { browser, ctx } = rig();
  for (const run of [
    () => cmdCookies(ctx, ["clear", "sid"]),
    () => cmdCookies(ctx, ["clear", "--domain", "example.com"]),
    () => cmdStorage(ctx, ["local", "clear", "theme"]),
    () => cmdStorage(ctx, ["session", "clear", "theme"]),
  ]) {
    const error = await run().catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toMatch(/clear takes no (name|key)/u);
  }
  expect(browser.sent).toEqual([]);
});

test("cookies clear and storage clear still clear everything on their own", async () => {
  const { browser, ctx } = rig();
  expect((await cmdCookies(ctx, ["clear"])).text).toBe("✓ Cookies cleared");
  expect(browser.methods()).toContain("Network.clearBrowserCookies");
  expect((await cmdStorage(ctx, ["local", "clear"])).text).toBe("✓ Storage cleared");
});
