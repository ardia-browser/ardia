import { afterEach, expect, test } from "bun:test";
import { cmdConsole, cmdErrors } from "../../src/browse/capture/console.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("console and errors refuse words, so clear without dashes isn't taken for a listing", async () => {
  const { browser, ctx } = rig();
  for (const [command, usage] of [
    [cmdConsole, "Usage: ardia browse console [--clear]"],
    [cmdErrors, "Usage: ardia browse errors [--clear] [--uncaught]"],
  ] as const) {
    for (const argv of [["clear"], ["--clear", "all"], ["--", "--clear"]]) {
      const error = await command(ctx, argv).catch((thrown: unknown) => thrown);
      expect(error).toBeInstanceOf(Usage);
      expect((error as Usage).text).toBe(usage);
    }
  }
  expect(browser.sent).toEqual([]);
  expect((await cmdConsole(ctx, ["--clear"])).text).toBe("✓ Console cleared");
  expect((await cmdErrors(ctx, ["--clear"])).text).toBe("✓ Errors cleared");
});
