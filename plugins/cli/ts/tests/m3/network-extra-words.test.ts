import { afterEach, expect, test } from "bun:test";
import { cmdNetwork, NETWORK_SUBCOMMANDS } from "../../src/browse/capture/network.ts";
import { captureOf } from "../../src/browse/capture/store.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

const HAR = "Usage: ardia browse network har start [--content text|all|none] | har stop [path]";
const ROUTE = "Usage: ardia browse network route <url> [--abort | --body <json>] [--resource-type <csv>]";
const FORMS: readonly { words: string[]; flags: string[]; usage: string }[] = [
  {
    words: ["requests"],
    flags: ["--type", "fetch"],
    usage: "Usage: ardia browse network requests [--reload] [--filter p] [--type t] [--method m] [--status 2xx] [--clear]",
  },
  { words: ["request", "R1"], flags: [], usage: "Usage: ardia browse network request <requestId>" },
  { words: ["har", "start"], flags: ["--content", "all"], usage: HAR },
  { words: ["har", "stop", "out.har"], flags: [], usage: HAR },
  { words: ["route", "*c*"], flags: ["--body", "{}"], usage: ROUTE },
  { words: ["unroute", "*a*"], flags: [], usage: "Usage: ardia browse network unroute [url]" },
];

test("every network subcommand refuses a word too many and changes nothing", async () => {
  expect([...new Set(FORMS.map((form) => form.words[0]))].sort()).toEqual(Object.keys(NETWORK_SUBCOMMANDS).sort());
  const { browser, ctx } = rig();
  await cmdNetwork(ctx, ["route", "*a*", "--abort"]);
  await cmdNetwork(ctx, ["route", "*b*", "--abort"]);
  await cmdNetwork(ctx, ["har", "start"]);
  const capture = captureOf(ctx.state);
  const before = { har: capture.har, routes: [...capture.routes], leases: [...ctx.state.leases], sent: browser.sent.length };
  let pages = 0;
  ctx.state.page = async () => {
    pages += 1;
    throw new Error("unexpected page lookup");
  };
  for (const { words, flags, usage } of FORMS) {
    const [name, ...rest] = words as [string, ...string[]];
    for (const extra of [["x"], ["x", "y"], ["x", "y", "z"]]) {
      for (const argv of [
        [...words, ...extra, ...flags],
        [name, ...flags, ...rest, ...extra],
        [name, ...flags, "--", ...rest, ...extra],
      ]) {
        const error = await cmdNetwork(ctx, argv).catch((thrown: unknown) => thrown);
        expect(error, argv.join(" ")).toBeInstanceOf(Usage);
        expect((error as Usage).text).toBe(usage);
      }
    }
  }
  expect(pages).toBe(0);
  expect({ har: capture.har, routes: capture.routes, leases: [...ctx.state.leases], sent: browser.sent.length }).toEqual(before);
});

test("network subcommands still ask for a missing or unknown word", async () => {
  const { browser, ctx } = rig();
  for (const [argv, usage] of [
    [["request"], "Usage: ardia browse network request <requestId>"],
    [["route", "--abort"], ROUTE],
    [["har"], HAR],
    [["har", "pause"], HAR],
    [["constructor"], "Unknown network subcommand: constructor"],
  ] as const) {
    const error = await cmdNetwork(ctx, [...argv]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe(usage);
  }
  expect(browser.sent).toEqual([]);
});

test("network subcommands still take every word they document", async () => {
  const { ctx } = rig(undefined, { env: { AGENT_BROWSER_SCREENSHOT_DIR: "captures" } });
  const patterns = () => captureOf(ctx.state).routes.map((route) => route.pattern);
  for (const pattern of ["*a*", "*b*", "*c*"]) await cmdNetwork(ctx, ["route", pattern, "--abort"]);
  await cmdNetwork(ctx, ["unroute", "*a*"]);
  expect(patterns()).toEqual(["*b*", "*c*"]);
  await cmdNetwork(ctx, ["unroute"]);
  expect(patterns()).toEqual([]);
  expect((await cmdNetwork(ctx, ["requests"])).text).toContain("Network capture started");
  await expect(cmdNetwork(ctx, ["request", "R1"])).rejects.toMatchObject({ code: "no_data" });
  for (const words of [["stop"], ["stop", "out.har"]]) {
    expect((await cmdNetwork(ctx, ["har", "start"])).text).toBe("✓ HAR recording started");
    expect((await cmdNetwork(ctx, ["har", ...words])).data).toMatchObject({ entries: 0, ...(words[1] === undefined ? {} : { path: words[1] }) });
  }
});
