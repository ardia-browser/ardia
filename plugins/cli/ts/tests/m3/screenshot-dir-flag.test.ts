import { afterEach, expect, test } from "bun:test";
import path from "node:path";
import { cmdScreenshot } from "../../src/browse/media/commands.ts";
import { defaultPath } from "../../src/browse/media/paths.ts";
import { encodePng, Image } from "../../src/browse/media/png.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

function fakePngBase64(): string {
  return Buffer.from(encodePng(new Image(1, 1, new Uint8Array(4)))).toString("base64");
}

test("defaultPath and screenshot fall back to AGENT_BROWSER_SCREENSHOT_DIR when --screenshot-dir is unset", async () => {
  const data = fakePngBase64();
  const { ctx } = rig((method) => (method === "Page.captureScreenshot" ? { data } : undefined), {
    env: { AGENT_BROWSER_SCREENSHOT_DIR: "from-env" },
  });
  ctx.options["screenshot_dir"] = null;
  expect(path.dirname(defaultPath(ctx, "png"))).toBe(ctx.path("from-env"));
  const result = await cmdScreenshot(ctx, []);
  expect(path.dirname((result.data as { path: string }).path)).toBe(ctx.path("from-env"));
});

test("subcommand --screenshot-dir overrides AGENT_BROWSER_SCREENSHOT_DIR", async () => {
  const data = fakePngBase64();
  const { ctx } = rig((method) => (method === "Page.captureScreenshot" ? { data } : undefined), {
    env: { AGENT_BROWSER_SCREENSHOT_DIR: "from-env" },
  });
  const result = await cmdScreenshot(ctx, ["--screenshot-dir", "from-flag"]);
  expect(path.dirname((result.data as { path: string }).path)).toBe(ctx.path("from-flag"));
});

test("global --screenshot-dir in ctx.options overrides AGENT_BROWSER_SCREENSHOT_DIR", async () => {
  const data = fakePngBase64();
  const { ctx } = rig((method) => (method === "Page.captureScreenshot" ? { data } : undefined), {
    env: { AGENT_BROWSER_SCREENSHOT_DIR: "from-env" },
  });
  ctx.options["screenshot_dir"] = "from-global-flag";
  expect(path.dirname(defaultPath(ctx, "png"))).toBe(ctx.path("from-global-flag"));
  const result = await cmdScreenshot(ctx, []);
  expect(path.dirname((result.data as { path: string }).path)).toBe(ctx.path("from-global-flag"));
});
