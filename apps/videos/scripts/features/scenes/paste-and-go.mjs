import assert from "node:assert/strict";
import { CHROME_PRESETS, editorial, music, kitchen } from "../workspaces.mjs";
import { url } from "../seed.mjs";
import { commandScene } from "./command-bar.mjs";

export default commandScene({
  spaces: [editorial, music, kitchen],
  chrome: CHROME_PRESETS.topToolbar,
  poster: 3.05,
  clipAlt: "The address menu’s Paste and Go action takes Kyoto Journal to a copied Tea House Guide link.",
  async setup({ input, sleep }) {
    const key = key => input({ type: "key", key });
    await key("cmd-l");
    await sleep(380);
    await input({ type: "text", text: url("teahouse") + "?utm_source=journal" });
    await sleep(350);
    await key("cmd-a");
    await key("cmd-c");
    await key("escape");
  },
  async act({ move, key, input, width, sidebar, sleep, active }) {
    const x = Math.round((width + sidebar) / 2);
    await move(x, 22, 820);
    await sleep(250);
    await input({ type: "click", button: "right", native: true, x, y: 22 });
    await sleep(830);
    await key("up", 290);
    await key("up", 900);
    await key("enter", 1300);
    const tab = await active();
    assert.equal(tab.id, "kyoto");
    assert.equal(tab.url, url("teahouse"));
  },
});
