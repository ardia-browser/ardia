import { afterEach, expect, test } from "bun:test";
import { cmdConsole, cmdErrors } from "../../src/browse/capture/console.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

const COMMANDS = [
  { run: cmdConsole, flags: ["--clear"], usage: "Usage: ardia browse console [--clear]", cleared: "✓ Console cleared" },
  { run: cmdErrors, flags: ["--clear", "--uncaught"], usage: "Usage: ardia browse errors [--clear] [--uncaught]", cleared: "✓ Errors cleared" },
] as const;

test("console and errors refuse extra words before they look up the page", async () => {
  const { browser, ctx } = rig();
  let pages = 0;
  ctx.state.page = async () => {
    pages += 1;
    throw new Error("unexpected page lookup");
  };
  for (const { run, flags, usage } of COMMANDS) {
    for (const argv of [["clear"], ["clear", "all"], ["--", "--clear"], ...flags.flatMap((flag) => [[flag, "all"], ["all", flag]])]) {
      const error = await run(ctx, argv).catch((thrown: unknown) => thrown);
      expect(error, argv.join(" ")).toBeInstanceOf(Usage);
      expect((error as Usage).text).toBe(usage);
    }
  }
  expect(pages).toBe(0);
  expect(browser.sent).toEqual([]);
});

test("console and errors still take every option they document", async () => {
  const { ctx } = rig();
  for (const { run, cleared } of COMMANDS) {
    expect((await run(ctx, [])).data).toHaveProperty("dropped", 0);
    expect((await run(ctx, ["--clear"])).text).toBe(cleared);
  }
  expect((await cmdErrors(ctx, ["--uncaught"])).text).toBe("(no uncaught errors)");
});
