import assert from "node:assert/strict";
import { CHROME_PRESETS, travel, kitchen, research } from "../workspaces.mjs";
import { url } from "../seed.mjs";

export default {
  spaces: [{ ...travel, pages: travel.pages.filter(site => site.key !== "trails") }, kitchen, research],
  chrome: CHROME_PRESETS.arcSidebar,
  tileCheck: "skip",
  poster: 3.9,
  clipAlt: "Coastal Walks opens in the Madeira pin, then the pin returns to the island guide.",
  async setup({ call }) {
    const result = await call("apply", { ops: [{ op: "tab.pin", tabs: ["madeira"], as: "row" }] });
    assert.ok(result.ok, JSON.stringify(result.error));
    assert.equal((await call("tabs.get", { tab: "madeira" })).pinnedUrl, url("madeira"));
  },
  async act({ call, move, sleep, sidebar }) {
    const tab = "madeira";
    await move(sidebar + 260, 480);
    await sleep(600);
    await call("tabs.navigate", { tab, url: url("trails") });
    await sleep(1150);
    const away = await call("tabs.get", { tab });
    assert.equal(away.url, url("trails"));
    assert.equal(away.pinnedUrl, url("madeira"));
    await move(104, 225, 620);
    await sleep(500);
    await call("tabs.returnToPinnedUrl", { tab });
    await move(sidebar + 146, 376, 650);
    await sleep(1300);
    assert.equal((await call("tabs.get", { tab })).url, url("madeira"));
  },
};
