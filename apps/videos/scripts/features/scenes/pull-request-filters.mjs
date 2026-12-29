import assert from "node:assert/strict";
import { CHROME_PRESETS, engineering, research, product } from "../workspaces.mjs";
import { url } from "../seed.mjs";
import { folderFiles } from "./live-folders.mjs";

const folder = "reviews";
const changes = ["Cache API responses", "Unify event labels", "Add retry limits", "Trace cold starts", "Update schema", "Index project IDs"];
const items = changes.map((title, i) => ({
  id: "review-" + i, source: "github", title, url: url(engineering.pages[i % engineering.pages.length].key) + "#" + i,
  pr: { number: 104 - i, repo: i < 4 ? "studio/core" : "studio/data", author: "studio", draft: i % 2 === 1 },
}));

export default {
  spaces: [{ ...engineering, folder: undefined }, research, product],
  chrome: CHROME_PRESETS.borderless,
  extraFiles: folderFiles(engineering, { id: folder, name: "Pull Requests", kind: "pullRequests", sources: ["github"] }, items),
  durationMin: 4,
  durationMax: 7,
  poster: 3.45,
  minMotion: 0.5,
  clipAlt: "The Pull Requests folder narrows to ready reviews, then to changes in the core repository.",
  async act({ call, move, sleep, sidebar }) {
    const source = await call("live.items", { folder });
    assert.equal(source.items.length, changes.length);
    await move(sidebar + 148, 370);
    await sleep(500);
    await move(104, 207, 590);
    for (const query of ["draft:false", "draft:false repo:studio/core", ""]) {
      const changed = await call("live.update", { folder, query });
      assert.equal(changed.query, query);
      await sleep(780);
      await move(112, query ? 252 : 365, 460);
    }
    assert.equal((await call("live.items", { folder })).items.length, changes.length);
    await sleep(600);
  },
};
