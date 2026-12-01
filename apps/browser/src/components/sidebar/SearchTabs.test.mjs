import assert from "node:assert/strict";
import { test } from "node:test";
import { mount } from "../../test-hooks.mjs";
globalThis.__DEV__ = false;
globalThis.require ??= (asset) => ({ uri: asset });
await import("../../test-native/index.ts");
globalThis.fetch = async () => ({ status: 503 });
const { ScrollView } = await import("react-native");
const { useBrowser } = await import("../../state/browser/store.ts");
const { setSidebarUi, useSidebarUi } = await import("../../state/sidebar/sidebarUi.ts");
const { setLive } = await import("../../state/tabs/tabLive.ts");
const telemetry = await import("../../state/telemetry/client.ts");
const { takeTabStripCounts } = await import("../../state/telemetry/tabStripCounts.ts");
const { Button, HoverSlot, ListRow, SearchField } = await import("../ui/index.ts");
const { SearchTabs } = await import("./SearchTabs.tsx");
const { listOffsetOf, SEARCH_ROW, SEARCH_MAX_ROWS, sectionHeading } = await import("./searchListGeometry.ts");

const S = () => useBrowser.getState();

function openPanel(mode, count) {
  S().hydrate({});
  S().updateSettings({ cmdClickCreatesTabGroup: false, tabLayout: "top", tabStripMode: mode });
  const w = S().createWindow({ url: "https://t0.example/" });
  const ids = [S().windows[w].tabIds[0], ...Array.from({ length: count - 1 }, (_, i) => S().newTab(w, { url: `https://t${i + 1}.example/`, background: true }))];
  S().activate(ids[0]);
  setSidebarUi({ searchTabs: w });
  const shell = mount(SearchTabs, { props: { windowId: w, windowWidth: 1200 } });
  const opened = shell.value;
  shell.unmount();
  const panel = mount(opened.type, { props: opened.props });
  return { w, ids, panel };
}

function find(node, match, out = []) {
  if (Array.isArray(node)) {
    for (const child of node) find(child, match, out);
    return out;
  }
  if (!node || typeof node !== "object") return out;
  if (match(node)) out.push(node);
  find(node.props?.children, match, out);
  return out;
}

const list = (tree) => find(tree, (n) => n.type === ScrollView)[0];
const searchField = (tree) => find(tree, (n) => n.type === SearchField)[0];
const resultRows = (tree) => find(tree, (n) => typeof n.props?.onHover === "function" && n.props?.row);
const sectionTitles = (tree) => find(tree, (n) => typeof n.props?.title === "string" && n.props?.inset !== undefined).map((n) => n.props.title);

test("hovering a row far down the list highlights it without scrolling the list", () => {
  const { panel } = openPanel("simple", 16);
  const before = list(panel.value).props.contentOffset;
  const rows = resultRows(panel.value);
  assert.ok(rows.length >= 14);
  rows[13].props.onHover();
  assert.equal(resultRows(panel.value)[13].props.selected, true);
  assert.deepEqual(list(panel.value).props.contentOffset, before);
  panel.unmount();
  setSidebarUi({ searchTabs: null });
});

test("Genius's Playing section follows audio that starts and stops while the list is open", () => {
  const { ids, panel } = openPanel("genius", 4);
  assert.equal(sectionTitles(panel.value).includes("Playing"), false);
  setLive(ids[2], { playingAudio: true });
  assert.equal(sectionTitles(panel.value)[0], "Playing");
  setLive(ids[2], { playingAudio: false });
  assert.equal(sectionTitles(panel.value).includes("Playing"), false);
  panel.unmount();
  setSidebarUi({ searchTabs: null });
});

test("scrolling to a selected row counts the section headings above it, not just the rows", () => {
  const sizes = [1, 5, 12, 3, 8];
  const heading = sectionHeading();
  assert.ok(heading > 0);
  const row = 14;
  const top = 3 * heading + row * SEARCH_ROW;
  assert.equal(listOffsetOf(sizes, row), top - (SEARCH_MAX_ROWS - 2) * SEARCH_ROW);
  assert.equal(listOffsetOf([0, 4, 6], 5), Math.max(0, 2 * heading + 5 * SEARCH_ROW - (SEARCH_MAX_ROWS - 2) * SEARCH_ROW));
  assert.equal(listOffsetOf(sizes, 0), 0);
});

test("closing an open tab from its row keeps Search Tabs open, preserves the query, records Recently Closed, and increments telemetry", () => {
  telemetry.loadChoice();
  telemetry.setSharing(true, "settings");
  takeTabStripCounts();
  const { w, ids, panel } = openPanel("simple", 4);
  searchField(panel.value).props.onChangeText("example");
  assert.equal(searchField(panel.value).props.value, "example");
  const target = resultRows(panel.value).find((n) => n.props.row.kind === "tab" && n.props.row.id === ids[2]);
  assert.ok(target);
  const mountedRow = mount(target.type, { props: target.props });
  const listRow = find(mountedRow.value, (n) => n.type === ListRow)[0];
  const hoveredTree = listRow.props.children({ hovered: true, pressed: false, selected: false });
  const slot = find(hoveredTree, (n) => n.type === HoverSlot)[0];
  assert.ok(slot);
  assert.equal(slot.props.hovered, true);
  const closeButton = slot.props.hover;
  assert.equal(closeButton.type, Button);
  assert.equal(closeButton.props.icon, "xmark");
  assert.equal(closeButton.props.tooltip, "Close Tab");
  let stopped = 0;
  const event = { stopPropagation: () => void stopped++ };
  closeButton.props.onPressIn(event);
  searchField(panel.value).props.onBlur();
  assert.equal(useSidebarUi.getState().searchTabs, w);
  closeButton.props.onPress(event);
  assert.equal(stopped, 2);
  assert.equal(S().tabs[ids[2]], undefined);
  assert.equal(S().windows[w].activeTabIds[S().windows[w].profileId], ids[0]);
  assert.equal(useSidebarUi.getState().searchTabs, w);
  assert.equal(searchField(panel.value).props.value, "example");
  assert.ok(S().closedTabs.some((c) => c.tab.url === "https://t2.example/"));
  assert.equal(takeTabStripCounts().search_tabs_closes, 1);
  mountedRow.unmount();
  panel.unmount();
  setSidebarUi({ searchTabs: null });
  telemetry.setSharing(false, "settings");
});

test("Cmd+Backspace, Ctrl+Backspace, and Ctrl+X close the selected open tab and clamp selection at the end of the open list", () => {
  const { w, ids, panel } = openPanel("simple", 4);
  const field = searchField(panel.value);
  assert.deepEqual(field.props.extraKeys, [
    { key: "Backspace", metaKey: true },
    { key: "Backspace", ctrlKey: true },
    { key: "x", ctrlKey: true },
  ]);
  assert.equal(field.props.onExtraKey({ key: "Backspace" }), false);
  assert.equal(field.props.onExtraKey({ key: "Backspace", altKey: true }), false);
  assert.equal(field.props.onExtraKey({ key: "x", metaKey: true }), false);
  assert.equal(Object.keys(S().tabs).length, 4);

  resultRows(panel.value)[3].props.onHover();
  assert.equal(resultRows(panel.value)[3].props.selected, true);
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", metaKey: true }), true);
  assert.equal(S().tabs[ids[3]], undefined);
  assert.equal(useSidebarUi.getState().searchTabs, w);
  let rows = resultRows(panel.value);
  assert.equal(rows[2].props.row.id, ids[2]);
  assert.equal(rows[2].props.selected, true);

  assert.equal(searchField(panel.value).props.onExtraKey({ key: "x", ctrlKey: true }), true);
  assert.equal(S().tabs[ids[2]], undefined);
  rows = resultRows(panel.value);
  assert.equal(rows[1].props.row.id, ids[1]);
  assert.equal(rows[1].props.selected, true);

  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", ctrlKey: true }), true);
  assert.equal(S().tabs[ids[1]], undefined);
  rows = resultRows(panel.value);
  assert.equal(rows[0].props.row.id, ids[0]);
  assert.equal(rows[0].props.selected, true);

  panel.unmount();
  setSidebarUi({ searchTabs: null });
});

test("Recently Closed rows render no close button and ignore keyboard close", () => {
  const { ids, panel } = openPanel("simple", 3);
  S().closeTab(ids[2]);
  const closedIndex = resultRows(panel.value).findIndex((n) => n.props.row.kind === "closed");
  assert.ok(closedIndex >= 0);
  const closedRow = resultRows(panel.value)[closedIndex];
  closedRow.props.onHover();
  const mountedRow = mount(closedRow.type, { props: resultRows(panel.value)[closedIndex].props });
  const listRow = find(mountedRow.value, (n) => n.type === ListRow)[0];
  const hoveredTree = listRow.props.children({ hovered: true, pressed: false, selected: true });
  assert.equal(find(hoveredTree, (n) => n.type === HoverSlot).length, 0);
  assert.equal(find(hoveredTree, (n) => n.type === Button).length, 0);
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", metaKey: true }), false);
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "x", ctrlKey: true }), false);
  assert.equal(S().closedTabs.length, 1);
  mountedRow.unmount();
  panel.unmount();
  setSidebarUi({ searchTabs: null });
});

test("closing a Playing tab in Genius mode clamps selection across duplicate section rows", () => {
  const { ids, panel } = openPanel("genius", 3);
  setLive(ids[2], { playingAudio: true });
  const rows = resultRows(panel.value);
  const lastOpenIndex = rows.findLastIndex((n) => n.props.row.kind === "tab");
  assert.equal(rows[lastOpenIndex].props.row.id, ids[2]);
  rows[lastOpenIndex].props.onHover();
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", metaKey: true }), true);
  assert.equal(S().tabs[ids[2]], undefined);
  const after = resultRows(panel.value);
  const selectedRow = after.find((n) => n.props.selected);
  assert.ok(selectedRow);
  assert.equal(selectedRow.props.row.kind, "tab");
  assert.equal(selectedRow.props.row.id, ids[1]);
  panel.unmount();
  setSidebarUi({ searchTabs: null });
});

test("last-tab confirmation keeps the selection on cancel and counts only a confirmed close", async (t) => {
  const stub = await import("../../test-native/index.ts");
  const confirm = stub.shellNativeModules.ArdiaDialogs.confirm;
  let asked = 0;
  let confirmed = false;
  stub.shellNativeModules.ArdiaDialogs.confirm = () => (asked++, Promise.resolve({ confirmed, suppressed: false }));
  telemetry.loadChoice();
  telemetry.setSharing(true, "settings");
  takeTabStripCounts();
  const { w, panel } = openPanel("simple", 3);
  t.after(() => {
    stub.shellNativeModules.ArdiaDialogs.confirm = confirm;
    panel.unmount();
    setSidebarUi({ searchTabs: null });
    telemetry.setSharing(false, "settings");
  });
  S().updateSettings({ warnBeforeClosingLastTab: true });
  const other = S().createWindow({ url: "https://other-window.example/" });
  const otherTab = S().windows[other].tabIds[0];
  setSidebarUi({ searchTabs: w });
  const index = resultRows(panel.value).findIndex((n) => n.props.row.kind === "tab" && n.props.row.id === otherTab);
  assert.ok(index > 0);
  resultRows(panel.value)[index].props.onHover();
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", metaKey: true }), true);
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(asked, 1);
  assert.ok(S().tabs[otherTab]);
  const selectedRow = resultRows(panel.value).find((n) => n.props.selected);
  assert.equal(selectedRow?.props.row.id, otherTab);
  assert.equal(takeTabStripCounts().search_tabs_closes, 0);

  confirmed = true;
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", metaKey: true }), true);
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(asked, 2);
  assert.equal(S().tabs[otherTab], undefined);
  assert.equal(takeTabStripCounts().search_tabs_closes, 1);
});

test("deferred close keeps a newer selection made while confirmation is pending", async (t) => {
  const stub = await import("../../test-native/index.ts");
  const confirm = stub.shellNativeModules.ArdiaDialogs.confirm;
  let resolveConfirm;
  stub.shellNativeModules.ArdiaDialogs.confirm = () =>
    new Promise((resolve) => {
      resolveConfirm = resolve;
    });
  telemetry.loadChoice();
  telemetry.setSharing(true, "settings");
  takeTabStripCounts();
  const { w, ids, panel } = openPanel("simple", 3);
  t.after(() => {
    stub.shellNativeModules.ArdiaDialogs.confirm = confirm;
    panel.unmount();
    setSidebarUi({ searchTabs: null });
    telemetry.setSharing(false, "settings");
  });
  S().updateSettings({ warnBeforeClosingLastTab: true });
  const other = S().createWindow({ url: "https://other-window.example/" });
  const otherTab = S().windows[other].tabIds[0];
  setSidebarUi({ searchTabs: w });
  const index = resultRows(panel.value).findIndex((n) => n.props.row.kind === "tab" && n.props.row.id === otherTab);
  assert.ok(index > 1);
  resultRows(panel.value)[index].props.onHover();
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", metaKey: true }), true);
  assert.equal(typeof resolveConfirm, "function");
  assert.ok(S().tabs[otherTab]);

  searchField(panel.value).props.onArrow(-1);
  searchField(panel.value).props.onArrow(-1);
  assert.equal(resultRows(panel.value).find((n) => n.props.selected)?.props.row.id, ids[1]);

  resolveConfirm({ confirmed: true, suppressed: false });
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(S().tabs[otherTab], undefined);
  assert.equal(resultRows(panel.value).find((n) => n.props.selected)?.props.row.id, ids[1]);
  assert.equal(takeTabStripCounts().search_tabs_closes, 1);
});

test("deferred close keeps a newer selection below the closed row on that row", async (t) => {
  const stub = await import("../../test-native/index.ts");
  const confirm = stub.shellNativeModules.ArdiaDialogs.confirm;
  let resolveConfirm;
  stub.shellNativeModules.ArdiaDialogs.confirm = () =>
    new Promise((resolve) => {
      resolveConfirm = resolve;
    });
  const { w, panel } = openPanel("simple", 2);
  t.after(() => {
    stub.shellNativeModules.ArdiaDialogs.confirm = confirm;
    panel.unmount();
    setSidebarUi({ searchTabs: null });
  });
  S().updateSettings({ warnBeforeClosingLastTab: true });
  const windows = ["first", "second", "third"].map((name) => S().createWindow({ url: `https://${name}-window.example/` }));
  const others = windows.map((id) => S().windows[id].tabIds[0]);
  setSidebarUi({ searchTabs: w });
  const rowIds = () => resultRows(panel.value).map((n) => n.props.row.id);
  const [otherTab, belowTab, lastTab] = others.sort((a, b) => rowIds().indexOf(a) - rowIds().indexOf(b));
  const index = rowIds().indexOf(otherTab);
  const belowIndex = rowIds().indexOf(belowTab);
  assert.ok(index >= 0 && belowIndex > index && rowIds().indexOf(lastTab) > belowIndex);
  resultRows(panel.value)[index].props.onHover();
  assert.equal(searchField(panel.value).props.onExtraKey({ key: "Backspace", metaKey: true }), true);
  assert.equal(typeof resolveConfirm, "function");

  resultRows(panel.value)[belowIndex].props.onHover();
  assert.equal(resultRows(panel.value).find((n) => n.props.selected)?.props.row.id, belowTab);

  resolveConfirm({ confirmed: true, suppressed: false });
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(S().tabs[otherTab], undefined);
  assert.ok(S().tabs[belowTab]);
  assert.equal(resultRows(panel.value).find((n) => n.props.selected)?.props.row.id, belowTab);
});
