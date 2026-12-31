import assert from "node:assert/strict";
import { CHROME_PRESETS, editorial, music, kitchen } from "../workspaces.mjs";
import { url } from "../seed.mjs";
import { commandScene } from "./command-bar.mjs";

export default commandScene({
  spaces: [editorial, music, kitchen],
  chrome: CHROME_PRESETS.topToolbar,
  poster: 2.55,
  clipAlt: "The Tea House Guide address appears in the Command Bar and opens in the current Kyoto Journal tab.",
  async act({ move, key, input, width, sidebar, sleep, active }) {
    const x = Math.round((width + sidebar) / 2);
    await move(x, 28, 820);
    await key("cmd-l", 580);
    await input({ type: "text", text: url("teahouse") });
    await sleep(1160);
    await key("enter", 1480);
    const tab = await active();
    assert.equal(tab.id, "kyoto");
    assert.equal(tab.url, url("teahouse"));
  },
});
