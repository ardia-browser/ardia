import { afterEach, expect, test } from "bun:test";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { cmdHistory, cmdPushstate, cmdReload } from "../../src/browse/commands/nav.ts";
import { UnknownFlag } from "../../src/browse/commands/parse.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("back, forward, reload, and pushstate refuse extra words and unknown flags before touching the page", async () => {
  const { browser, state } = rig();
  let pageCalls = 0;
  state.page = async () => {
    pageCalls += 1;
    throw new Error("unexpected page call");
  };

  for (const command of ["back", "forward"]) {
    const ctx = new Ctx(state, {}, "/", {}, null, command);
    for (const argv of [["2"], ["-1"], ["home"], ["2", "3"], ["--", "2"]]) {
      const error = await cmdHistory(ctx, argv).catch((thrown: unknown) => thrown);
      expect(error).toBeInstanceOf(Usage);
      expect((error as Usage).text).toContain(`${command} goes one step`);
    }
    for (const argv of [["--steps", "2"], ["-n"]]) {
      const error = await cmdHistory(ctx, argv).catch((thrown: unknown) => thrown);
      expect(error).toBeInstanceOf(UnknownFlag);
      expect(error).toBeInstanceOf(Usage);
    }
  }

  const reloadCtx = new Ctx(state, {}, "/", {}, null, "reload");
  for (const argv of [["hard"], ["2"], ["-1"], ["https://example.com"], ["a", "b"], ["--", "hard"]]) {
    const error = await cmdReload(reloadCtx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe("Usage: ardia browse reload");
  }
  for (const argv of [["--hard"], ["--bypass-cache"]]) {
    const error = await cmdReload(reloadCtx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(UnknownFlag);
    expect(error).toBeInstanceOf(Usage);
  }

  const pushstateCtx = new Ctx(state, {}, "/", {}, null, "pushstate");
  for (const argv of [[], ["/a", "/b"], ["/a", "title"], ["--", "/a", "/b"]]) {
    const error = await cmdPushstate(pushstateCtx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe("Usage: ardia browse pushstate <url>");
  }
  for (const argv of [["--replace", "/a"]]) {
    const error = await cmdPushstate(pushstateCtx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(UnknownFlag);
    expect(error).toBeInstanceOf(Usage);
  }

  expect(pageCalls).toBe(0);
  expect(browser.sent).toEqual([]);
});

test("valid back, forward, reload, and pushstate arities still proceed", async () => {
  const { state } = rig();
  const reached = new Error("reached-page");
  let pageCalls = 0;
  state.page = async () => {
    pageCalls += 1;
    throw reached;
  };

  for (const command of ["back", "forward"]) {
    const ctx = new Ctx(state, {}, "/", {}, null, command);
    for (const argv of [[], ["--"]]) {
      await expect(cmdHistory(ctx, argv)).rejects.toBe(reached);
    }
  }
  const reloadCtx = new Ctx(state, {}, "/", {}, null, "reload");
  for (const argv of [[], ["--"]]) {
    await expect(cmdReload(reloadCtx, argv)).rejects.toBe(reached);
  }
  const pushstateCtx = new Ctx(state, {}, "/", {}, null, "pushstate");
  for (const argv of [["/next"], ["--", "-next"]]) {
    await expect(cmdPushstate(pushstateCtx, argv)).rejects.toBe(reached);
  }
  expect(pageCalls).toBe(8);

  const live = rig();
  live.state.opened.add("TARGET");
  const page = await live.state.page();
  page.call = async (_fn: string, args: unknown[] = []) => args[0];

  const pushed = await cmdPushstate(new Ctx(live.state, {}, "/", {}, null, "pushstate"), ["/pushed"]);
  expect(pushed.data).toEqual({ url: "/pushed" });
  expect(page.url).toBe("/pushed");

  const dashed = await cmdPushstate(new Ctx(live.state, {}, "/", {}, null, "pushstate"), ["--", "-dashed"]);
  expect(dashed.data).toEqual({ url: "-dashed" });
  expect(page.url).toBe("-dashed");
});
