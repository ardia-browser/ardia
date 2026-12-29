import assert from "node:assert/strict";
import { CHROME_PRESETS, studio, travel, music } from "../workspaces.mjs";
import { url } from "../seed.mjs";

export default {
  spaces: [studio, travel, music].map(space => ({ ...space, icon: undefined })),
  chrome: CHROME_PRESETS.borderless,
  tileCheck: "skip",
  durationMin: 4,
  durationMax: 7,
  poster: 2.7,
  clipAlt: "Hide Element outlines the introduction on Form Studio. A click hides the paragraph and moves the artwork up.",
  async setup({ page, instance, sidebar, height }) {
    const point = await page.eval(`(() => {
      const p = document.querySelector("main p");
      const box = p.getBoundingClientRect();
      const x = Math.round(box.left + box.width / 2);
      const y = Math.round(box.top + box.height / 2);
      return { x, y, height: innerHeight, hit: document.elementFromPoint(x, y) === p };
    })()`);
    assert.ok(point.hit);
    return { instance, point, target: [sidebar + point.x, point.y + Math.round((height - point.height) / 2)] };
  },
  async act({ call, instance, input, move, click, sleep, target, point, sidebar }) {
    const page = await instance.page(url("form"));
    try {
      const visible = () => page.eval('!!document.querySelector("main p")?.getClientRects().length');
      assert.ok(await visible());
      await move(sidebar + 365, 361);
      await sleep(520);
      await input({ type: "key", key: "cmd-shift-h" });
      await sleep(900);
      await move(...target, 830);
      await call("tabs.input", { tab: "form", action: "move", x: point.x, y: point.y });
      await sleep(710);
      await click(...target);
      await sleep(1290);
      assert.equal(await visible(), false);
      assert.ok(await page.eval('!!document.querySelector("main svg")?.getClientRects().length'));
      await move(sidebar + 278, 398, 590);
    } finally {
      page.close();
    }
  },
};
