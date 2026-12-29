import assert from "node:assert/strict";
import { CHROME_PRESETS, kitchen, editorial, research } from "../workspaces.mjs";

export default {
  spaces: [kitchen, editorial, research],
  chrome: CHROME_PRESETS.topToolbar,
  tileCheck: "skip",
  durationMin: 4,
  durationMax: 7,
  poster: 3.1,
  clipAlt: "Holding Option in the Profiles menu selects Editorial for a separate window while the Kitchen recipe stays open.",
  async act({ call, input, move, sleep, window, sidebar }) {
    const before = await call("windows");
    const key = async (key, delay) => {
      await input({ type: "key", key });
      await sleep(delay);
    };
    await move(sidebar + 215, 318);
    await sleep(510);
    await key("cmd-shift-m", 830);
    await key("alt-down", 720);
    await key("alt-down", 1120);
    await key("alt-enter", 930);
    const after = await call("windows");
    assert.equal(after.length, before.length + 1);
    assert.ok(after.some(w => w.profile === editorial.id && !before.some(old => old.id === w.id)));
    assert.equal((await call("windows.get", { window })).activeTab, "bread");
    await move(sidebar + 386, 449, 640);
    await sleep(440);
  },
};
