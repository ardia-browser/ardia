import assert from "node:assert/strict";
import { CHROME_PRESETS, research, travel, studio } from "../workspaces.mjs";
import { applyTabs } from "./top-apps.mjs";
import { warmProfiles } from "./profile-swipe.mjs";

export default {
  spaces: [{ ...research, pages: [...research.pages, travel.pages[1]] }, { ...travel, pages: travel.pages.filter(site => site.key !== "trails") }, studio],
  chrome: CHROME_PRESETS.borderless,
  settings: { warnBeforeMovingTabsToProfile: false, showTabHoverMenu: false },
  tileCheck: "switch",
  durationMin: 4,
  durationMax: 7,
  poster: 4.15,
  clipAlt: "Coastal Walks leaves Research and opens in the Travel sidebar alongside the Madeira guide.",
  async setup(ctx) {
    await warmProfiles(ctx, travel, research);
    await ctx.call("activate_tab", { tab: "trails" });
    await ctx.sleep(700);
  },
  async act({ call, window, move, click, sleep, sidebar, height }) {
    const tab = "trails";
    assert.equal((await call("tabs.get", { tab })).profile, research.id);
    await move(420, 405);
    await sleep(530);
    await move(115, 460, 630);
    await applyTabs(call, { op: "tab.move", tabs: [tab], profile: travel.id, window });
    await sleep(870);
    assert.equal((await call("tabs.get", { tab })).profile, travel.id);
    await click(sidebar / 2, height - 22);
    await move(sidebar / 2, height - 126, 410);
    await sleep(770);
    assert.equal((await call("windows.get", { window })).profile, travel.id);
    await call("activate_tab", { tab });
    await move(sidebar + 180, 410, 610);
    await sleep(1050);
    assert.equal((await call("windows.get", { window })).activeTab, tab);
  },
};
