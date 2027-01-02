import { afterEach, expect, test } from "bun:test";
import { cmdDialog, cmdFrame, cmdTab, cmdWindow } from "../../src/browse/commands/tabs.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("tab, window, frame, and dialog refuse extra words before they act", async () => {
  const { browser, ctx } = rig();
  let connected = 0;
  let pageCalls = 0;
  ctx.state.connect = async () => {
    connected += 1;
    throw new Error("unexpected browser call");
  };
  ctx.state.page = async () => {
    pageCalls += 1;
    throw new Error("unexpected browser call");
  };

  for (const argv of [
    ["clone", "t2"],
    ["clone", "--tab", "t1", "t2"],
    ["clone", "--fresh", "t2"],
    ["clone", "--foreground", "t2"],
    ["close", "t1", "t2"],
    ["focus", "t1", "t2"],
    ["new", "a.test", "b.test"],
    ["new", "--label", "work", "a.test", "b.test"],
    ["new", "--background", "a.test", "b.test"],
    ["active", "t2"],
    ["list", "t2"],
    ["list", "--profile", "work", "t2"],
    ["t1", "t2"],
    ["--show", "t1", "t2"],
    ["--", "t1", "t2"],
    ["--", "new", "a.test", "b.test"],
  ]) {
    const error = await cmdTab(ctx, argv).catch((err: unknown) => err);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toContain("Usage: ardia browse tab");
    expect((error as Usage).text).toContain("clone [--tab <tab>]");
  }

  for (const argv of [
    [],
    ["open"],
    ["new", "a.test", "b.test"],
    ["new", "a.test", "b.test", "c.test"],
    ["new", "--", "a.test", "b.test"],
  ]) {
    const error = await cmdWindow(ctx, argv).catch((err: unknown) => err);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe("Usage: ardia browse window new [url]");
  }

  for (const argv of [
    [],
    ["main", "extra"],
    ["#outer", "#inner"],
    ["@e1", "@e2"],
  ]) {
    const error = await cmdFrame(ctx, argv).catch((err: unknown) => err);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe("Usage: ardia browse frame <selector|@ref|name|url|main>");
  }

  for (const argv of [
    ["close"],
    ["dismiss", "extra"],
    ["status", "extra"],
    ["dismiss", "a", "b"],
    ["status", "a", "b"],
  ]) {
    const error = await cmdDialog(ctx, argv).catch((err: unknown) => err);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe("Usage: ardia browse dialog accept [text] | dismiss | status");
  }

  expect(connected).toBe(0);
  expect(pageCalls).toBe(0);
  expect(browser.methods()).toEqual([]);
});

test("valid tab, window, frame, and dialog arities still proceed", async () => {
  const { ctx } = rig();
  const reached = new Error("reached-connect");
  let connected = 0;
  ctx.state.connect = async () => {
    connected += 1;
    throw reached;
  };
  const validTab = [
    [],
    ["list"],
    ["list", "--profile", "work"],
    ["new"],
    ["new", "a.test"],
    ["clone"],
    ["clone", "--tab", "t2"],
    ["active"],
    ["focus"],
    ["focus", "t1"],
    ["close"],
    ["close", "t1"],
    ["t1"],
  ];
  for (const argv of validTab) {
    await expect(cmdTab(ctx, argv)).rejects.toBe(reached);
  }
  expect(connected).toBe(validTab.length);

  const windowReached = new Error("reached-window-create");
  const windowRig = rig((method) => {
    if (method === "Target.createTarget") return windowReached;
    return undefined;
  });
  for (const argv of [["new"], ["new", "https://a.test"]]) {
    await expect(cmdWindow(windowRig.ctx, argv)).rejects.toBe(windowReached);
  }
  expect(windowRig.browser.methods().filter((m) => m === "Target.createTarget")).toHaveLength(2);

  const frameRig = rig();
  const framePage = await frameRig.state.page("TARGET");
  frameRig.state.frames.set(framePage.targetId, "CHILD");
  const frameRes = await cmdFrame(frameRig.ctx, ["main"]);
  expect(frameRes.data).toEqual({ frame: "main" });
  expect(frameRig.state.frames.has(framePage.targetId)).toBe(false);

  const dialogRig = rig();
  const dialogPage = await dialogRig.state.page("TARGET");
  const emptyStatus = await cmdDialog(dialogRig.ctx, []);
  expect(emptyStatus.data).toEqual({ hasDialog: false });
  const explicitStatus = await cmdDialog(dialogRig.ctx, ["status"]);
  expect(explicitStatus.data).toEqual({ hasDialog: false });

  dialogPage.onEvent("Page.javascriptDialogOpening", { type: "confirm", message: "Proceed?", defaultPrompt: "" });
  const dismissed = await cmdDialog(dialogRig.ctx, ["dismiss"]);
  expect(dismissed.data).toEqual({ handled: "dismiss" });

  dialogPage.onEvent("Page.javascriptDialogOpening", { type: "prompt", message: "Name?", defaultPrompt: "" });
  const acceptedEmpty = await cmdDialog(dialogRig.ctx, ["accept"]);
  expect(acceptedEmpty.data).toEqual({ handled: "accept" });

  dialogPage.onEvent("Page.javascriptDialogOpening", { type: "prompt", message: "Name?", defaultPrompt: "" });
  const acceptedWords = await cmdDialog(dialogRig.ctx, ["accept", "Ada", "Lovelace"]);
  expect(acceptedWords.data).toEqual({ handled: "accept" });

  const dialogCalls = dialogRig.browser.sent.filter((entry) => entry.method === "Page.handleJavaScriptDialog").map((entry) => entry.params);
  expect(dialogCalls).toEqual([
    { accept: false },
    { accept: true },
    { accept: true, promptText: "Ada Lovelace" },
  ]);
});
