import assert from "node:assert/strict";
import { devtools } from "../../../../../scripts/lib/instance.mjs";
import { CHROME_PRESETS, kitchen, studio, product } from "../workspaces.mjs";
import { mossOchre } from "../themes.mjs";
import { url } from "../seed.mjs";

export default {
  spaces: [{ ...kitchen, theme: mossOchre }, studio, product],
  chrome: CHROME_PRESETS.arcSidebar,
  settings: { showCliPill: true },
  minMotion: 0.12,
  durationMin: 4,
  durationMax: 7,
  poster: 3.15,
  clipAlt: "The live control pill appears below Sourdough Timing. Hovering over the caller reveals which program is reading the recipe.",
  async setup({ call, page }) {
    assert.equal(page.target.url, url("bread"));
    const caller = await call("caller", { caller: { name: "Recipe reader", title: "Read baking times" } });
    assert.equal(caller.ok, true);
    return { targetId: page.target.id };
  },
  async act({ call, targetId, move, width, height, sleep }) {
    await move(width - 386, height - 270);
    await sleep(530);
    const { port, token } = await call("control.devtoolsEndpoint");
    const endpoint = new URL("ws://127.0.0.1:" + port + "/devtools/page/" + encodeURIComponent(targetId));
    endpoint.searchParams.set("token", token);
    const reader = await devtools({ webSocketDebuggerUrl: endpoint.href }, { name: "Recipe reader", connectTimeout: 2000 });
    try {
      const times = await reader.eval("Array.from(document.querySelectorAll('main .row span'), span => span.innerText)");
      assert.deepEqual(times, ["08:00", "08:45", "13:30", "16:00"]);
      await sleep(750);
      await move(Math.round(width / 2) - 26, height - this.chrome.pageFrame - 28, 860);
      await sleep(1610);
      assert.equal(reader.closed, false);
      await move(width - 386, height - 270, 710);
    } finally {
      reader.close();
    }
    await sleep(1050);
  },
};
