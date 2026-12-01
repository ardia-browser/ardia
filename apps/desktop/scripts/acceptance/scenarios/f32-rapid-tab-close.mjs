import assert from "node:assert/strict";
import { startBrowser } from "../lib/flows.mjs";
import { sessionSeed } from "../lib/seed.mjs";
import { pause, until } from "../lib/util.mjs";

const CLICKS = 4;
const GAPS_MS = [150, 250];
const TABS = CLICKS * GAPS_MS.length + 2;
const SETTLE_MS = 300;

const closeButtonRect = `(() => {
  const button = [...document.querySelectorAll('[role="button"][aria-label^="Close Tab"]')].find((node) => node.getBoundingClientRect().width > 0);
  if (!button) return null;
  const r = button.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
})()`;

const underPointer = (x, y) => `(() => {
  const node = document.elementFromPoint(${x}, ${y});
  return node?.closest("[aria-label]")?.getAttribute("aria-label") ?? node?.tagName ?? null;
})()`;

const renaming = `[...document.querySelectorAll("input")].some((field) => field.placeholder === "Tab name" || field.placeholder.startsWith("Acceptance page"))`;

export default {
  id: "F32",
  issue: 4902,
  title: "Rapid clicks on a sidebar row's close button close tabs and never start a rename",
  deadline: 120000,
  async run(t) {
    const urls = Array.from({ length: TABS }, (_, index) => t.fixtures.url.page(index + 1, "rapid-close"));
    const session = sessionSeed({ windows: [{ id: "main", urls }] });
    Object.values(session.tabs).forEach((tab, index) => (tab.title = `Acceptance page ${index + 1}`));
    const { shell } = await startBrowser(t, { session });
    const state = () => shell.state(`const w = s.windows[windowId]; return { open: w.tabIds.length, active: w.activeTabIds[w.profileId], titles: w.tabIds.map((id) => s.tabs[id].title) };`);

    for (const [round, gapMs] of GAPS_MS.entries()) {
      await t.check(`${CLICKS} clicks ${gapMs} ms apart on a still pointer close ${CLICKS} tabs, switch to none and never rename`, async () => {
        const before = await state();
        const row = await until(() => shell.rectByText(`Acceptance page ${round * CLICKS + 1}`), { timeout: 15000, label: "the first tab row" });
        await shell.session.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: row.x, y: row.y });
        const target = await until(() => shell.eval(closeButtonRect), { timeout: 5000, label: "the hovered row's close button" });
        await shell.session.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: target.x, y: target.y });
        await pause(SETTLE_MS);
        const trail = [];
        for (let click = 1; click <= CLICKS; click++) {
          trail.push({ click, under: await shell.eval(underPointer(target.x, target.y)), open: (await state()).open });
          await shell.session.send("Input.dispatchMouseEvent", { type: "mousePressed", x: target.x, y: target.y, button: "left", clickCount: click, buttons: 1 });
          await shell.session.send("Input.dispatchMouseEvent", { type: "mouseReleased", x: target.x, y: target.y, button: "left", clickCount: click, buttons: 0 });
          await pause(gapMs);
        }
        await t.evidence(`trail-${gapMs}ms`, trail);
        await pause(400);
        const after = await state();
        const renamed = await shell.eval(renaming);
        await t.screenshot(shell, `after-rapid-close-${gapMs}ms`);
        assert.equal(renamed, false, "a rapid click after a close must not open the rename field");
        assert.equal(after.active, before.active, "a rapid click after a close must not switch to (and load) the row that slid under the pointer");
        const closed = before.titles.filter((title) => !after.titles.includes(title));
        const expected = Array.from({ length: CLICKS }, (_, index) => `Acceptance page ${round * CLICKS + index + 1}`);
        assert.deepEqual(closed, expected, `${CLICKS} clicks on the close button must close the ${CLICKS} rows that passed under the pointer`);
        return { closed, active: after.active, trail: trail.map((step) => step.under).join(", ") };
      });
    }

    await t.check("a double-click on a row's title still starts a rename", async () => {
      const row = await until(() => shell.rectByText(`Acceptance page ${TABS - 1}`), { timeout: 5000, label: "a remaining tab row" });
      await shell.mouse(row.x, row.y, { clickCount: 1 });
      await shell.mouse(row.x, row.y, { clickCount: 2 });
      await until(() => shell.eval(renaming), { timeout: 3000, label: "the rename field" });
      await shell.key("Escape", { code: "Escape", keyCode: 27 });
      return { renamed: true };
    });
  },
};
