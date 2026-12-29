import assert from "node:assert/strict";
import { CHROME_PRESETS, travel, studio, research } from "../workspaces.mjs";
import { settingsScene } from "./keyboard-shortcuts.mjs";

export async function showRouting({ input, sleep }) {
  const { queued } = await input(...["began", "changed", "ended"].map(phase => ({
    type: "scroll", x: 520, y: 360, dy: phase === "ended" ? 0 : -600, dx: 0, phase,
  })));
  assert.equal(queued, 3);
  await sleep(860);
}

const url = "https://field.example/atlas";

export default settingsScene({
  spaces: [travel, studio, research],
  chrome: CHROME_PRESETS.arcSidebar,
  pane: "automations",
  poster: 3.35,
  clipAlt: "A broad link rule moves below a site rule so the field atlas opens in Research.",
  async setup({ call }) {
    const broad = await call("airTraffic.addRule", { when: { kind: "contains", text: "example" }, profile: studio.id });
    await call("airTraffic.addRule", { when: { kind: "site", host: "field.example" }, profile: research.id });
    await call("airTraffic.addRule", { when: { kind: "site", host: "trails.example" }, profile: travel.id });
    assert.equal((await call("airTraffic.test", { url })).profileName, studio.name);
    return { broad: broad.id };
  },
  async act(ctx) {
    const { call, move, drag, sleep, broad, height } = ctx;
    await showRouting(ctx);
    await move(520, height - 455, 580);
    await drag(520, height - 360, 980, 420);
    await sleep(680);
    assert.equal((await call("airTraffic.rules")).rules.at(-1).id, broad);
    assert.equal((await call("airTraffic.test", { url })).profileName, research.name);
    await move(640, height - 210, 540);
    await sleep(620);
  },
});
