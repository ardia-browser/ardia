import { afterEach, expect, test } from "bun:test";
import { cmdNetwork } from "../../src/browse/capture/network.ts";
import { captureOf } from "../../src/browse/capture/store.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("network refuses words its subcommands would leave out", async () => {
  const { browser, ctx } = rig();
  for (const [argv, usage] of [
    [["requests", "api"], "Usage: ardia browse network requests [--reload] [--filter p]"],
    [["request", "R1", "R2"], "Usage: ardia browse network request <requestId>"],
    [["har", "start", "out.har"], "Usage: ardia browse network har start [--content text|all|none] | har stop [path]"],
    [["har", "stop", "a.har", "b.har"], "Usage: ardia browse network har start [--content text|all|none] | har stop [path]"],
    [["route", "*api*", '{"a":1}'], "Usage: ardia browse network route <url> [--abort | --body <json>]"],
    [["unroute", "*a*", "*b*"], "Usage: ardia browse network unroute [url]"],
  ] as const) {
    const error = await cmdNetwork(ctx, [...argv]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toStartWith(usage);
  }
  expect(browser.sent).toEqual([]);
  await cmdNetwork(ctx, ["route", "*a*", "--abort"]);
  await cmdNetwork(ctx, ["route", "*b*", "--abort"]);
  await cmdNetwork(ctx, ["unroute", "*a*"]);
  expect(captureOf(ctx.state).routes.map((route) => route.pattern)).toEqual(["*b*"]);
  expect((await cmdNetwork(ctx, ["har", "start"])).text).toBe("✓ HAR recording started");
  expect((await cmdNetwork(ctx, ["har", "stop", "out.har"])).data).toEqual({ path: "out.har", entries: 0 });
});
