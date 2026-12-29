import assert from "node:assert/strict";
import { CHROME_PRESETS, music, kitchen, product } from "../workspaces.mjs";

export default {
  spaces: [music, kitchen, product],
  chrome: CHROME_PRESETS.rightSidebar,
  tileCheck: "skip",
  durationMin: 4,
  durationMax: 7,
  minMotion: 0.45,
  poster: 2.2,
  clipAlt: "The focus ring moves from Liner Notes to Vinyl Index and back as the active pane changes.",
  async setup({ call, window, sleep }) {
    await call("splits.create", { tabs: ["liner", "vinyl"] });
    await sleep(950);
    assert.equal((await call("windows.get", { window })).activeTab, "liner");
  },
  async act({ call, window, move, click, sleep, width, height, sidebar }) {
    const column = (width - sidebar) / 4;
    const y = Math.round(height * 0.52);
    await move(Math.round(column), y);
    await sleep(770);
    await click(Math.round(3 * column), y - 105);
    await sleep(1240);
    assert.equal((await call("windows.get", { window })).activeTab, "vinyl");
    await click(Math.round(column), y + 75);
    await sleep(1550);
    assert.equal((await call("windows.get", { window })).activeTab, "liner");
    assert.deepEqual((await call("splits.list"))[0].tabs, ["liner", "vinyl"]);
  },
};
