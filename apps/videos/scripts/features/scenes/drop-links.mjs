import assert from "node:assert/strict";
import { CHROME_PRESETS, editorial, research, product } from "../workspaces.mjs";
import { url } from "../seed.mjs";

export default {
  spaces: [{ ...editorial, tiles: editorial.tiles.slice(0, 3) }, research, product],
  chrome: CHROME_PRESETS.borderless,
  tileCheck: "skip",
  minMotion: 0.1,
  poster: 3.7,
  clipAlt: "Tea House Guide drops below the last sidebar row as a background tab while Kyoto Journal stays open.",
  async setup({ page, sidebar, height }) {
    const [x, y, h] = await page.eval(`(() => {
      const r = document.querySelector("a").getBoundingClientRect();
      return [Math.round(r.x + r.width / 2), Math.round(r.y + r.height / 2), innerHeight];
    })()`);
    return { target: [sidebar + x, y + (height - h) / 2] };
  },
  async act({ call, move, drag, sleep, target, window, sidebar }) {
    const rows = () => call("tabs.list", { window, profile: editorial.id });
    const before = await rows();
    assert.ok(!before.some(row => row.url === url("teahouse")));
    await move(sidebar + 169, 364);
    await sleep(410);
    await move(...target, 690);
    await sleep(410);
    await drag(112, 512, 1070, 430);
    await sleep(850);
    const after = await rows();
    assert.equal(after.length, before.length + 1);
    assert.equal(after.at(-1).url, url("teahouse"));
    assert.equal(after.at(-1).pinned, null);
    assert.equal(after.find(row => row.active)?.id, "kyoto");
    await move(sidebar + 136, 392, 610);
    await sleep(520);
  },
};
