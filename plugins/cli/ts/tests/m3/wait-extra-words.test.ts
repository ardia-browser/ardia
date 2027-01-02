import { afterEach, expect, test } from "bun:test";
import { cmdWait } from "../../src/browse/commands/wait.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

async function expectUsage(argv: string[], expected: string): Promise<void> {
  const { browser, ctx } = rig();
  const error = await cmdWait(ctx, argv).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect((error as Usage).text).toContain(expected);
  expect(browser.sent).toEqual([]);
}

test("wait refuses a second word instead of dropping it", async () => {
  for (const argv of [
    ["2", "s"],
    ["3", "seconds"],
    ["2s", "extra"],
    ["--", "2", "s"],
    ["#list", "li"],
    ["#list", "li", "--state", "hidden"],
    ["#list", "li", "--timeout", "500"],
  ]) {
    await expectUsage(argv, `wait takes one selector or time, like 500ms, 30s or 2m, not ${argv.includes("--") ? argv.slice(1, 3).join(" ") : argv.slice(0, 2).join(" ")}`);
  }
  for (const argv of [
    ["--download", "my", "file.pdf"],
    ["--download", "--", "my", "file.pdf"],
  ]) {
    await expectUsage(argv, "--download takes one path, in quotes if it has spaces, not my file.pdf");
  }
  for (const argv of [
    ["--text", "Ready", "#a", "#b"],
    ["-t", "Ready", "--", "#a", "#b"],
    ["--regex", "Ready", "#a", "#b"],
  ]) {
    await expectUsage(argv, "wait --text/--regex takes at most one selector");
  }
  for (const [argv, extra] of [
    [["--load", "networkidle", "5000"], "5000"],
    [["-l", "networkidle", "5000"], "5000"],
    [["--load=networkidle", "5000"], "5000"],
    [["5000", "--load", "networkidle"], "5000"],
    [["--url", "**/done", "5000"], "5000"],
    [["-u", "**/done", "5000"], "5000"],
    [["5000", "--url", "**/done"], "5000"],
    [["--url", "**/done", "--", "5000"], "5000"],
    [["--fn", "window", "ready"], "ready"],
    [["-f", "window", "ready"], "ready"],
    [["--fn=window", "ready"], "ready"],
    [["--fn", "window.ready", "--isolated", "extra"], "extra"],
  ] as const) {
    await expectUsage([...argv], `wait --url, --load and --fn take one value, in quotes if it has spaces, not also ${extra}`);
  }
});

test("wait refuses extra words with bare --load before touching a page", async () => {
  for (const argv of [
    ["--load", "-5"],
    ["--load", "--timeout", "5000", "extra"],
    ["--load", "--timeout", "5000", "extra1", "extra2"],
    ["-l", "--timeout", "5000", "extra1", "extra2"],
    ["extra", "--load"],
    ["extra1", "extra2", "--load"],
    ["--load", "--", "extra"],
  ]) {
    await expectUsage(argv, "--load takes load, domcontentloaded or networkidle");
  }
});

test("wait refuses conflicting forms, incompatible modifiers, and missing targets before touching a page", async () => {
  await expectUsage(["--text", "Ready", "--regex", "Done"], "give --text or --regex, not both");
  for (const [argv, expected] of [
    [["--text", "Ready", "--url", "**/done"], "give one wait condition, not --text and --url"],
    [["--text", "Ready", "--url", "**/done", "#sel"], "give one wait condition, not --text and --url"],
    [["--url", "**/done", "--load", "networkidle"], "give one wait condition, not --url and --load"],
    [["--load", "networkidle", "--fn", "window.ready"], "give one wait condition, not --load and --fn"],
    [["--download", "--url", "**/done"], "give one wait condition, not --url and --download"],
    [["--download", "--text", "Ready"], "give one wait condition, not --text and --download"],
    [["--download", "--load"], "give one wait condition, not --load and --download"],
    [["--regex", "Ready", "--fn", "1"], "give one wait condition, not --regex and --fn"],
  ] as const) {
    await expectUsage([...argv], expected);
  }
  for (const argv of [
    ["--url", "**/done", "--state", "hidden"],
    ["--load", "networkidle", "--state", "hidden"],
    ["--fn", "window.ready", "--state", "hidden"],
    ["--download", "--state", "hidden"],
  ]) {
    await expectUsage(argv, "--state only goes with a selector");
  }
  await expectUsage(["--fn", "window.ready", "--isolated", "--main-world"], "give --isolated or --main-world, not both");
  for (const argv of [
    ["#btn", "--isolated"],
    ["500", "--isolated"],
    ["--text", "Ready", "--main-world"],
    ["--load", "--isolated"],
  ]) {
    await expectUsage(argv, "--isolated and --main-world only go with --fn");
  }
  for (const argv of [[], ["--timeout", "500"], ["--state", "hidden"]]) {
    await expectUsage(argv, "Usage: ardia browse wait");
  }
});

test("wait still accepts valid single forms", async () => {
  const { ctx } = rig();
  expect((await cmdWait(ctx, ["2"])).data).toEqual({ ms: 2, waited: "timeout" });
  expect((await cmdWait(ctx, ["2ms"])).data).toEqual({ ms: 2, waited: "timeout" });
  expect((await cmdWait(ctx, ["0.002s"])).data).toEqual({ ms: 2, waited: "timeout" });
  expect((await cmdWait(ctx, ["0"])).data).toEqual({ ms: 0, waited: "timeout" });

  const selectorRig = rig((method) => {
    if (method === "Runtime.callFunctionOn") return { result: { value: "visible" } };
    return undefined;
  });
  expect((await cmdWait(selectorRig.ctx, ["#list li"])).data).toEqual({ selector: "#list li", waited: "selector" });

  const fnMainRig = rig((method) => {
    if (method === "Runtime.evaluate") return { result: { type: "boolean", value: true } };
    return undefined;
  });
  expect((await cmdWait(fnMainRig.ctx, ["--fn", "window.ready", "--main-world"])).data).toEqual({ result: true });
  expect(fnMainRig.browser.sent.some((entry) => entry.method === "Runtime.evaluate")).toBe(true);

  const fnIsoRig = rig((method) => {
    if (method === "Page.getFrameTree") return { frameTree: { frame: { id: "F1", url: "https://example.com/", loaderId: "L1" } } };
    if (method === "Page.createIsolatedWorld") return { executionContextId: 7 };
    if (method === "Runtime.evaluate") return { result: { type: "object", objectId: "OBJ-WORLD" } };
    if (method === "Runtime.callFunctionOn") return { result: { type: "boolean", value: true } };
    return undefined;
  });
  expect((await cmdWait(fnIsoRig.ctx, ["--fn", "window.ready", "--isolated"])).data).toEqual({ result: true });
  expect(fnIsoRig.browser.sent.some((entry) => entry.method === "Runtime.callFunctionOn")).toBe(true);
});
