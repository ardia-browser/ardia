import { afterEach, expect, test } from "bun:test";
import path from "node:path";
import { cmdScreenshot } from "../../src/browse/media/commands.ts";
import { encodePng, Image } from "../../src/browse/media/png.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("--screenshot-dir wins over AGENT_BROWSER_SCREENSHOT_DIR", async () => {
  const data = Buffer.from(encodePng(new Image(1, 1, new Uint8Array(4)))).toString("base64");
  const { ctx } = rig((method) => (method === "Page.captureScreenshot" ? { data } : undefined), { env: { AGENT_BROWSER_SCREENSHOT_DIR: "from-env" } });
  const folder = async (argv: string[]) => path.dirname(((await cmdScreenshot(ctx, argv)).data as { path: string }).path);
  expect(await folder([])).toBe(ctx.path("from-env"));
  expect(await folder(["--screenshot-dir", "from-flag"])).toBe(ctx.path("from-flag"));
});
