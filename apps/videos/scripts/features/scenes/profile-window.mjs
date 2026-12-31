import assert from "node:assert/strict";
import { CHROME_PRESETS, kitchen, editorial, research } from "../workspaces.mjs";

export default {
  spaces: [kitchen, editorial, research],
  chrome: CHROME_PRESETS.topToolbar,
  extraEnv: { ARDIA_TEST: "appMenu" },
  extraFiles: { "menu.json.pick": "profile-window:editorial" },
  tileCheck: "skip",
  minMotion: 0.01,
  durationMin: 4,
  durationMax: 7,
  poster: 2.1,
  clipAlt: "Choosing Editorial from the Profiles menu with Option opens Editorial in a separate window while Kitchen stays open.",
  async act({ call, move, click, sleep, window, sidebar }) {
    const before = await call("windows");
    await move(sidebar + 180, 260);
    await sleep(680);
    await move(110, 26, 760);
    await sleep(580);
    await click(110, 26);
    await sleep(1400);
    const after = await call("windows");
    assert.equal(after.length, before.length + 1);
    const created = after.find(w => !before.some(prev => prev.id === w.id));
    assert.equal(created?.profile, editorial.id);
    assert.equal((await call("windows.get", { window })).activeTab, "bread");
    await move(sidebar + 240, 320, 760);
    await sleep(500);
  },
};
