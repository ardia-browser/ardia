import assert from "node:assert/strict";
import { CHROME_PRESETS, travel, research, kitchen } from "../workspaces.mjs";
import { mossOchre } from "../themes.mjs";

export default {
  spaces: [{ ...travel, theme: mossOchre }, research, kitchen],
  chrome: CHROME_PRESETS.borderless,
  settings: { pageFrame: 12, roundedCorners: false },
  tileCheck: "skip",
  durationMin: 4,
  durationMax: 7,
  poster: 3.1,
  clipAlt: "The border around the Madeira guide narrows to zero, the page corners round beside the sidebar, then the frame returns.",
  async act({ call, move, sleep, sidebar, height }) {
    await move(sidebar + 120, height - 135);
    await move(sidebar + 22, height - 26, 780);
    for (const pageFrame of [8, 4, 0]) {
      const { values } = await call("settings.set", { values: { pageFrame } });
      assert.equal(values.pageFrame, pageFrame);
      await sleep(270);
    }
    await sleep(680);
    const corners = await call("settings.set", { values: { roundedCorners: true } });
    assert.equal(corners.values.roundedCorners, true);
    await sleep(1510);
    const { values } = await call("settings.set", { values: this.settings });
    assert.deepEqual(values, this.settings);
    await move(sidebar + 120, height - 135, 730);
    await sleep(580);
  },
};
