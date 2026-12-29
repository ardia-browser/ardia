import assert from "node:assert/strict";
import { CHROME_PRESETS, music, studio, kitchen } from "../workspaces.mjs";
import { littleScene } from "./little-ardia.mjs";

export default littleScene({
  spaces: [music, studio, kitchen],
  chrome: CHROME_PRESETS.borderless,
  page: "liner",
  poster: 1.8,
  clipAlt: "Liner Notes shrinks under a short pinch and springs back. A deeper pinch dismisses the Little Ardia window.",
  async act({ call, input, move, sleep, width, height, window }) {
    const x = Math.round(width / 2);
    const y = Math.round(height / 2);
    const pinch = async delta => {
      const send = (phase, delta = 0) => input({ type: "pinch", x, y, phase, delta });
      await send("began");
      for (let i = 0; i < 20; i++) {
        await send("changed", delta / 20);
        await sleep(36);
      }
      await sleep(270);
      await send("ended");
    };
    await move(x, y);
    await sleep(1040);
    await pinch(-0.18);
    await sleep(1190);
    assert.equal((await call("windows.get", { window })).kind, "little");
    await pinch(-0.32);
    await sleep(480);
    assert.ok(!(await call("windows")).some(w => w.id === window));
  },
});
