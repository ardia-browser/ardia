import assert from "node:assert/strict";
import { CHROME_PRESETS, editorial, engineering, studio } from "../workspaces.mjs";
import { url } from "../seed.mjs";

export default {
  spaces: [{ ...editorial, tiles: editorial.tiles.slice(0, 3) }, engineering, studio],
  chrome: CHROME_PRESETS.softGlow,
  tileCheck: "skip",
  poster: 3.5,
  clipAlt: "The Kyoto Journal pin adopts Tea House Guide as its saved address.",
  async setup({ call }) {
    const result = await call("apply", { ops: [{ op: "tab.pin", tabs: ["kyoto"], as: "row" }] });
    assert.ok(result.ok, JSON.stringify(result.error));
  },
  async act({ call, move, sleep, sidebar }) {
    const tab = "kyoto";
    await move(sidebar + 310, 354);
    await sleep(550);
    await call("tabs.navigate", { tab, url: url("teahouse") });
    await sleep(1150);
    const before = await call("tabs.get", { tab });
    assert.equal(before.url, url("teahouse"));
    assert.equal(before.pinnedUrl, url("kyoto"));
    await move(96, 262, 600);
    await sleep(750);
    await call("tabs.setPinnedUrl", { tab });
    await sleep(740);
    const after = await call("tabs.get", { tab });
    assert.equal(after.pinnedUrl, before.url);
    assert.equal(after.pinned, "row");
    await move(sidebar + 130, 366, 580);
    await sleep(560);
  },
};
