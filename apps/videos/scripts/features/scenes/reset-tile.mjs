import assert from "node:assert/strict";
import { CHROME_PRESETS, travel, engineering, studio } from "../workspaces.mjs";
import { url } from "../seed.mjs";

const island = { ...travel, tiles: [travel.pages[0], travel.tiles[2]], pages: travel.pages.slice(2) };

export default {
  spaces: [island, engineering, studio],
  chrome: CHROME_PRESETS.borderless,
  settings: { showTabHoverMenu: false },
  tileCheck: "skip",
  durationMin: 4,
  durationMax: 7,
  poster: 3.9,
  clipAlt: "Coastal Walks opens inside the Madeira tile. A double-click brings back the island guide.",
  async setup({ call, sleep }) {
    await call("activate_tab", { tab: "madeira" });
    await sleep(850);
  },
  async act({ call, input, move, sleep, sidebar }) {
    const tab = "madeira";
    await move(sidebar + 430, 480);
    await sleep(650);
    await call("tabs.navigate", { tab, url: url("trails") });
    await sleep(1150);
    const away = await call("tabs.get", { tab });
    assert.equal(away.url, url("trails"));
    assert.equal(away.pinnedUrl, url(tab));
    const x = sidebar / 4;
    await move(x, 104, 770);
    await sleep(280);
    await input({ type: "click", x, y: 104, native: true, clicks: 2 });
    await move(sidebar + 205, 280, 650);
    await sleep(1160);
    const home = await call("tabs.get", { tab });
    assert.equal(home.url, url(tab));
    assert.equal(home.pinned, "tile");
  },
};
