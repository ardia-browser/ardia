import assert from "node:assert/strict";
import { CHROME_PRESETS, editorial, product, research } from "../workspaces.mjs";
import { sidebarWidth } from "./sidebar-width.mjs";

export default {
  spaces: [editorial, product, research],
  chrome: CHROME_PRESETS.topToolbar,
  settings: { balancedTopApps: true },
  tileCheck: "skip",
  durationMin: 4,
  durationMax: 7,
  poster: 2.65,
  clipAlt: "Six Editorial tiles expand in two rows as the sidebar widens, then shrink back beside Kyoto Journal.",
  async act({ call, move, sleep, drag, sidebar }) {
    assert.equal((await call("settings.get", { keys: ["balancedTopApps"] })).balancedTopApps, true);
    await move(120, 170);
    await sleep(440);
    await move(sidebar, 165, 610);
    await drag(sidebar + 114, 165, 880);
    await sleep(910);
    assert.ok(await sidebarWidth(call) >= sidebar + 100);
    await drag(sidebar, 165, 850);
    await sleep(700);
    assert.ok(Math.abs(await sidebarWidth(call) - sidebar) <= 2);
    await move(420, 295, 570);
    await sleep(300);
  },
};
