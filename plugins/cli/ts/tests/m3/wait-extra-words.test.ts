import { afterEach, expect, test } from "bun:test";
import { cmdWait } from "../../src/browse/commands/wait.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("wait refuses a second word instead of dropping it", async () => {
  const { browser, ctx } = rig();
  for (const argv of [["2", "s"], ["3", "seconds"], ["#list", "li"], ["#list", "li", "--state", "hidden"]]) {
    const error = await cmdWait(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain(`not ${argv.slice(0, 2).join(" ")}`);
  }
  await expect(cmdWait(ctx, ["--download", "my", "file.pdf"])).rejects.toThrow("--download takes one path, in quotes if it has spaces, not my file.pdf");
  for (const argv of [["--load", "networkidle", "5000"], ["--url", "**/done", "5000"], ["--fn", "window", "ready"]]) {
    await expect(cmdWait(ctx, argv)).rejects.toThrow(`take one value, in quotes if it has spaces, not also ${argv[2]}`);
  }
  expect(browser.sent).toEqual([]);
});

test("wait still takes one time", async () => {
  const { ctx } = rig();
  expect((await cmdWait(ctx, ["2"])).data).toEqual({ ms: 2, waited: "timeout" });
  expect((await cmdWait(ctx, ["2ms"])).data).toEqual({ ms: 2, waited: "timeout" });
});
