import { afterEach, expect, test } from "bun:test";
import { cmdSet } from "../../src/browse/commands/settings.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("set offline and set media refuse a word they don't know and change nothing", async () => {
  const { browser, ctx } = rig();
  for (const argv of [["offline", "onn"], ["offline", "on", "typo"], ["media", "drak"], ["media", "dark", "reduce-motion"]]) {
    const error = await cmdSet(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain(argv[0] === "offline" ? "set offline on|off" : `not ${argv.at(-1)}`);
  }
  expect(browser.sent).toEqual([]);
});

test("set offline and set media still take every word they list", async () => {
  const { ctx } = rig((method) => (/^(Emulation|Network)\./u.test(method) ? {} : undefined));
  for (const [word, offline] of [["on", true], ["TRUE", true], ["1", true], ["off", false], ["false", false], ["0", false]] as const) {
    expect((await cmdSet(ctx, ["offline", word])).data).toEqual({ offline });
  }
  expect((await cmdSet(ctx, ["offline"])).data).toEqual({ offline: true });
  for (const scheme of ["dark", "light", "no-preference"]) {
    expect((await cmdSet(ctx, ["media", scheme, "reduced-motion"])).data).toEqual({
      features: [{ name: "prefers-color-scheme", value: scheme }, { name: "prefers-reduced-motion", value: "reduce" }],
    });
  }
  expect((await cmdSet(ctx, ["media"])).data).toEqual({ features: [] });
});
