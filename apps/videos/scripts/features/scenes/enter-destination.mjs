import assert from "node:assert/strict";
import { CHROME_PRESETS, editorial, travel, studio } from "../workspaces.mjs";
import { url } from "../seed.mjs";
import { commandScene } from "./command-bar.mjs";

export default commandScene({
  spaces: [editorial, travel, studio],
  chrome: CHROME_PRESETS.arcSidebar,
  poster: 3.15,
  clipAlt: "Command and Return open Tea House Guide in a new tab and keep Kyoto Journal in the sidebar.",
  async act({ key, type, sleep, call, before, state, active }) {
    await key("cmd-l", 470);
    await type(url("teahouse"), 87);
    await sleep(940);
    await key("cmd-enter", 1460);
    assert.equal((await state()).tabs, before.tabs + 1);
    assert.equal((await active()).url, url("teahouse"));
    assert.equal((await call("tabs.get", { tab: before.activeTab })).url, url("kyoto"));
  },
});
