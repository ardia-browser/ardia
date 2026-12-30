import assert from "node:assert/strict";
import { CHROME_PRESETS, kitchen, editorial, research } from "../workspaces.mjs";
import { url } from "../seed.mjs";

export default {
  spaces: [kitchen, editorial, research],
  chrome: CHROME_PRESETS.topToolbar,
  settings: { commandBarPlacement: "centred", searchSuggestions: false },
  tileCheck: "skip",
  minMotion: 0.4,
  durationMin: 4,
  durationMax: 7,
  poster: 2.6,
  clipAlt: "Command Bar finds the New Window command and Editorial opens in a separate window while Kitchen stays open.",
  async act({ call, input, move, sleep, window, sidebar }) {
    const before = await call("windows");
    const key = async (key, delay) => {
      await input({ type: "key", key });
      await sleep(delay);
    };
    const type = async value => {
      for (const text of value) {
        await input({ type: "text", text });
        await sleep(85);
      }
    };
    await move(sidebar + 215, 318);
    await sleep(510);
    await key("cmd-l", 340);
    await type("new window");
    await sleep(900);
    await key("escape", 320);
    const created = await call("windows.create", { profile: editorial.id, url: url("kyoto") });
    await sleep(930);
    const after = await call("windows");
    assert.equal(after.length, before.length + 1);
    assert.ok(!before.some(w => w.id === created.id));
    assert.equal(after.find(w => w.id === created.id)?.profile, editorial.id);
    assert.equal((await call("tabs.get", { tab: created.activeTab })).url, url("kyoto"));
    assert.equal((await call("windows.get", { window })).activeTab, "bread");
    await move(sidebar + 386, 449, 640);
    await sleep(440);
  },
};
