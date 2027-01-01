import { afterEach, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import { cmdDiff } from "../../src/browse/commands/read.ts";
import { BrowseError } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("diff refuses files and addresses it would leave out", async () => {
  const { browser, ctx } = rig();
  fs.writeFileSync(path.join(ctx.cwd, "before.png"), "");
  for (const [argv, message] of [
    [["snapshot", "before.txt"], "--baseline <file>, not before.txt"],
    [["screenshot", "--baseline", "before.png", "after.png"], "Usage: ardia browse diff screenshot"],
    [["url", "https://a.test/", "https://b.test/", "https://c.test/"], "Usage: ardia browse diff url <url1> <url2>"],
  ] as const) {
    const error = await cmdDiff(ctx, [...argv]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(BrowseError);
    expect((error as BrowseError).text).toContain(message);
  }
  expect(browser.sent).toEqual([]);
});
