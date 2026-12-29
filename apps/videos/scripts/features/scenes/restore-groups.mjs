import assert from "node:assert/strict";
import { CHROME_PRESETS, studio, kitchen, research } from "../workspaces.mjs";
import { url } from "../seed.mjs";

export default {
  spaces: [studio, kitchen, research],
  chrome: CHROME_PRESETS.topToolbar,
  settings: { warnBeforeClosingTabGroup: false, showTabMenuButton: true, showTabHoverMenu: false },
  tileCheck: "skip",
  minMotion: 0.4,
  poster: 3.2,
  clipAlt: "Recently Deleted Groups restores the Type studies folder and both of its pages.",
  async setup({ call }) {
    const made = await call("apply", { ops: [{
      op: "group.create", name: "Type studies", tabs: ["foundry", "identity"], pinned: false, collapsed: false,
    }] });
    assert.ok(made.ok, JSON.stringify(made.error));
    const removed = await call("apply", { ops: [{ op: "group.delete", group: made.results[0].group }] });
    assert.ok(removed.ok, JSON.stringify(removed.error));
  },
  async act({ call, window, input, move, click, sleep, sidebar }) {
    const groups = async () => (await call("workspace", { window, profile: studio.id })).windows[0].spaces[0].tabs;
    assert.ok(!(await groups()).some(row => row.name === "Type studies"));
    await move(sidebar + 141, 370);
    await sleep(450);
    await click(sidebar - 25, 210);
    await sleep(500);
    for (const key of ["down", "down", "down", "right", "right"]) {
      await input({ type: "key", key });
      await sleep(310);
    }
    await sleep(520);
    await input({ type: "key", key: "enter" });
    await move(105, 286, 570);
    await sleep(1050);
    const restored = (await groups()).find(row => row.name === "Type studies");
    assert.deepEqual(restored.items.map(row => row.url).sort(), [url("foundry"), url("identity")]);
  },
};
