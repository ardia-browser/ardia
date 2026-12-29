import assert from "node:assert/strict";
import { CHROME_PRESETS, engineering, product, kitchen } from "../workspaces.mjs";
import { indigoVelvet } from "../themes.mjs";

export default {
  spaces: [{ ...engineering, theme: indigoVelvet }, product, kitchen],
  chrome: CHROME_PRESETS.topToolbar,
  tileCheck: "skip",
  poster: 3.1,
  clipAlt: "The collapsed Infrastructure folder reveals its preview, filters to Service logs and opens the result.",
  async act({ call, input, move, sleep, sidebar }) {
    const logs = () => call("tabs.get", { tab: "logs" });
    assert.equal((await logs()).active, false);
    await move(sidebar + 170, 394);
    await sleep(420);
    await move(114, 118, 680);
    await sleep(1080);
    for (const text of "logs") {
      await input({ type: "text", text });
      await sleep(130);
    }
    await sleep(870);
    await input({ type: "key", key: "enter" });
    await move(sidebar + 153, 354, 600);
    await sleep(1010);
    const selected = await logs();
    assert.equal(selected.active, true);
    assert.equal(selected.group, "engineering-folder");
  },
};
