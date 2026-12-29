import assert from "node:assert/strict";
import { CHROME_PRESETS, product, studio, travel } from "../workspaces.mjs";
import { url } from "../seed.mjs";
import { littleScene } from "./little-ardia.mjs";

export default littleScene({
  spaces: [product, studio, travel],
  chrome: CHROME_PRESETS.softGlow,
  page: "form",
  minMotion: 0.15,
  poster: 2.0,
  clipAlt: "The profile menu opens in Little Ardia. Form Studio moves from the Product profile to Studio while the same address stays in view.",
  async act({ call, click, input, move, sleep, width, height, window, tab }) {
    assert.equal((await call("windows.get", { window })).profile, product.id);
    await move(width - 220, Math.round(height * 0.46));
    await sleep(530);
    await click(width - 26, 19);
    await sleep(1220);
    await input({ type: "key", key: "escape" });
    await sleep(420);
    await input({ type: "key", key: "alt-cmd-right" });
    await sleep(1050);
    const changed = await call("windows.get", { window });
    assert.equal(changed.profile, studio.id);
    assert.notEqual(changed.activeTab, tab);
    assert.equal((await call("tabs.get", { tab: changed.activeTab })).url, url("form"));
    await move(width - 186, 175, 650);
    await sleep(850);
  },
});
