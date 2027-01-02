import { afterEach, expect, test } from "bun:test";
import "../../src/browse/commands/all.ts";
import { captureOf } from "../../src/browse/capture/store.ts";
import type { Ctx } from "../../src/browse/commands/ctx.ts";
import { handlerOf } from "../../src/browse/commands/index.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import type { Result } from "../../src/browse/daemon/render.ts";
import { COMMANDS } from "../../src/browse/help-text.ts";
import { runLocal } from "../../src/browse/local.ts";
import { SUBCOMMAND_FLAGS } from "../../src/browse/subcommand-flags.ts";
import { cleanup, emit, rig, scratchDir, tick } from "./capture-helpers.ts";

afterEach(cleanup);

const LOGPOINT = "Usage: ardia browse logpoint list | rm <id>... | clear | scripts";
const STREAM = "Usage: ardia browse stream enable [--port N] [--input] [--url-file PATH] | disable | status";
const TRACE = "Usage: ardia browse trace start [--categories c1,c2] | stop [path]";
const PROFILER = "Usage: ardia browse profiler start [--categories c1,c2] | stop [path]";
const SESSION = "Usage: ardia browse session | info | list | id [--scope cwd|worktree] [--prefix p]";

type Form = { words: [string, ...string[]]; flags?: string[]; usage: string };

const FORMS: readonly Form[] = [
  { words: ["trace", "start"], flags: ["--categories", "v8"], usage: TRACE },
  { words: ["trace", "stop", "out.json"], usage: TRACE },
  { words: ["profiler", "start"], flags: ["--categories", "v8"], usage: PROFILER },
  { words: ["profiler", "stop", "out.json"], usage: PROFILER },
  { words: ["stream", "enable"], flags: ["--input"], usage: STREAM },
  { words: ["stream", "disable"], usage: STREAM },
  { words: ["stream", "status"], usage: STREAM },
  { words: ["logpoint", "list"], usage: LOGPOINT },
  { words: ["logpoint", "clear"], usage: LOGPOINT },
  { words: ["logpoint", "scripts"], usage: LOGPOINT },
  { words: ["session", "info"], usage: SESSION },
  { words: ["session", "id"], usage: SESSION },
  { words: ["session", "list"], usage: SESSION },
  { words: ["check-layout"], usage: "Usage: ardia browse check-layout" },
  { words: ["tools"], usage: "Usage: ardia browse tools" },
  { words: ["flow", "steps"], flags: ["--all"], usage: "Usage: ardia browse flow steps [--all]" },
];

function run(ctx: Ctx, argv: readonly string[]): Promise<Result> {
  const [name, ...rest] = argv as [string, ...string[]];
  const handler = handlerOf(name);
  if (handler === undefined) throw new Error(`no handler for ${name}`);
  return handler(ctx, rest);
}

async function refusal(work: () => Promise<unknown>, shown: string): Promise<string> {
  const error = await work().catch((thrown: unknown) => thrown);
  expect(error, shown).toBeInstanceOf(Usage);
  return (error as Usage).text;
}

function harness() {
  const made = rig((method, params) => (method === "Debugger.setBreakpointByUrl" ? { breakpointId: `B${String(params["lineNumber"])}` } : undefined), {
    env: { AGENT_BROWSER_SCREENSHOT_DIR: "captures" },
  });
  const root = scratchDir();
  Object.defineProperty(made.state, "dataRoot", { value: root });
  made.state.created.add("TARGET");
  return made;
}

async function withLogpoints() {
  const made = harness();
  for (const line of [1, 2, 3]) await run(made.ctx, ["logpoint", "add", `http://127.0.0.1/a.js:${line}`, "count", "+", "1"]);
  return { ...made, page: await made.state.page() };
}

function forbidPages(ctx: Ctx): () => number {
  let lookups = 0;
  ctx.state.page = async () => {
    lookups += 1;
    throw new Error("unexpected page lookup");
  };
  return () => lookups;
}

test("logpoint clear lp1 is refused and every logpoint stays", async () => {
  const { browser, ctx, state } = await withLogpoints();
  const before = String((await run(ctx, ["logpoint", "list"])).text);
  expect(before.split("\n")).toHaveLength(3);
  const sent = browser.sent.length;
  for (const argv of [["clear", "lp1"], ["clear", "lp1", "lp2"], ["clear", "--", "lp1"], ["rm", "--", "--all", "lp1"]]) {
    expect(await refusal(() => run(ctx, ["logpoint", ...argv]), argv.join(" "))).toBe(LOGPOINT);
    expect((await run(ctx, ["logpoint", "list"])).text).toBe(before);
  }
  expect(browser.sent).toHaveLength(sent);
  expect(state.leases.has("logpoint")).toBe(true);
  expect((await run(ctx, ["logpoint", "rm", "lp1"])).text).toBe("✓ Removed lp1");
  expect((await run(ctx, ["logpoint", "clear"])).text).toBe("✓ Removed lp2, lp3");
});

test("trace, profiler, stream, logpoint, session, tools, check-layout and flow steps refuse a word too many before they touch the page", async () => {
  const covered = new Set(FORMS.filter((form) => form.words[0] === "logpoint").map((form) => form.words[1] as string));
  expect([...covered, "add", "rm"].sort()).toEqual(Object.keys(SUBCOMMAND_FLAGS["logpoint"] ?? {}).sort());
  const { browser, ctx, state } = await withLogpoints();
  await run(ctx, ["trace", "start"]);
  const capture = captureOf(state);
  const before = { ...capture, leases: [...state.leases], sent: browser.sent.length };
  const lookups = forbidPages(ctx);
  for (const { words, flags = [], usage } of FORMS) {
    const [name, ...rest] = words;
    const at = name === "flow" ? [name, ...rest] : [name];
    const after = name === "flow" ? [] : rest;
    for (const extra of [["x"], ["x", "y"], ["x", "y", "z"]]) {
      for (const argv of [
        [...words, ...extra, ...flags],
        [...at, ...flags, ...after, ...extra],
        [...at, ...flags, "--", ...after, ...extra],
      ]) {
        expect(await refusal(() => run(ctx, argv), argv.join(" "))).toBe(usage);
      }
    }
  }
  expect(lookups()).toBe(0);
  expect({ ...capture, leases: [...state.leases], sent: browser.sent.length }).toEqual(before);
});

test("session id and session list refuse extra words in the client", async () => {
  const root = scratchDir();
  const local = (args: string[]) => runLocal("session", args, root, {}, root);
  for (const args of [["id", "extra", "words"], ["id", "--prefix", "p", "extra"], ["id", "extra", "--scope", "cwd"], ["id", "--", "extra"], ["list", "extra"], ["list", "--", "extra"]]) {
    expect(await refusal(() => local(args), args.join(" "))).toBe(SESSION);
  }
  expect((await local(["id"]))?.text).toMatch(/^s-[0-9a-f]{8}$/u);
  expect((await local(["id", "--scope", "cwd", "--prefix", "work"]))?.text).toMatch(/^work-[0-9a-f]{8}$/u);
  expect((await local(["list"]))?.text).toBe("No active sessions");
});

test("an unknown stream or session subcommand gets the usage line without a page", async () => {
  const { ctx } = harness();
  const lookups = forbidPages(ctx);
  for (const [argv, usage] of [
    [["stream", "pause"], STREAM],
    [["session", "pause"], SESSION],
  ] as const) {
    expect(await refusal(() => run(ctx, argv), argv.join(" "))).toBe(usage);
  }
  expect(lookups()).toBe(0);
});

test("the usage lines are the ones --help prints", () => {
  const helped = (name: string) => (COMMANDS[name] ?? "").split("\n").map((line) => `Usage: ${line}`.toLowerCase());
  for (const { words, usage } of FORMS) expect(helped(words[0]), words.join(" ")).toContain(usage.toLowerCase());
});

test("every documented form still works", async () => {
  const { ctx, page, state } = await withLogpoints();
  expect((await run(ctx, ["logpoint"])).text).toBe((await run(ctx, ["logpoint", "list"])).text);
  expect((await run(ctx, ["logpoint", "scripts"])).data).toHaveProperty("scripts");
  expect((await run(ctx, ["logpoint", "rm", "lp1", "lp2"])).text).toBe("✓ Removed lp1, lp2");
  for (const [kind, started] of [["trace", "✓ Recording started"], ["profiler", "✓ Profiling started"]] as const) {
    for (const named of [[], ["out.json"]]) {
      expect((await run(ctx, [kind, "start", "--categories", "v8"])).text).toBe(started);
      const stopping = run(ctx, [kind, "stop", ...named]);
      await tick(5);
      emit(state, page, "Tracing.tracingComplete", {});
      const { path } = (await stopping).data as { path: string };
      if (named.length === 0) expect(path.startsWith(ctx.path("captures"))).toBe(true);
      else expect(path).toBe("out.json");
    }
  }
  for (const argv of [["stream"], ["stream", "status"]]) expect((await run(ctx, argv)).text).toBe("Streaming disabled");
  expect((await run(ctx, ["stream", "disable"])).text).toBe("✓ Streaming disabled");
  for (const argv of [["session"], ["session", "--json"], ["session", "id"], ["session", "list"]]) expect((await run(ctx, argv)).text).toBe(state.session);
  expect((await run(ctx, ["session", "info"])).data).toHaveProperty("session", state.session);
  for (const argv of [["flow", "steps"], ["flow", "steps", "--all"]]) expect((await run(ctx, argv)).data).toHaveProperty("steps", []);
});
