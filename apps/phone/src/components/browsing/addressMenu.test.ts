import assert from "node:assert/strict";
import { test } from "node:test";
import type { MenuAction, MenuItem, MenuSubmenu } from "../ui/Menu.tsx";
import type { BrowserTab } from "../../state/tabs/tabModels.ts";
import { addressMenuItems, closeAllConfirmation, closeAllTabsLabel, regularTabsLabel, type AddressMenuActions, type AddressMenuContext, type AddressMenuSpace } from "./addressMenuModel.ts";

function makeTab(overrides: Partial<BrowserTab> = {}): BrowserTab {
  return {
    id: "t1",
    url: "https://example.com",
    title: "Example",
    created: 1,
    lastActive: 1,
    archivedAt: null,
    position: 0,
    profileSyncId: null,
    faviconUrl: null,
    themeColorHex: null,
    snapshotFileName: null,
    origin: "typed",
    receivedKey: null,
    receivedFromDevice: null,
    pinnedKey: null,
    isPrivate: false,
    ...overrides,
  };
}

function makeActions() {
  const calls: string[] = [];
  const actions: AddressMenuActions = {
    onPasteAndGo: () => calls.push("pasteAndGo"),
    onSwitchSpace: (id) => calls.push(`switchSpace:${id}`),
    onSwitchRegular: () => calls.push("switchRegular"),
    onSwitchIncognito: () => calls.push("switchIncognito"),
    onMoveToSpace: (id, name) => calls.push(`moveToSpace:${id}:${name}`),
    onSetupSpaces: () => calls.push("setupSpaces"),
    onCloseAllTabs: () => calls.push("closeAllTabs"),
    onCloseTab: () => calls.push("closeTab"),
  };
  return { calls, actions };
}

function isAction(item: MenuItem): item is MenuAction {
  return typeof item === "object" && "onPress" in item;
}

function isSubmenu(item: MenuItem): item is MenuSubmenu {
  return typeof item === "object" && "children" in item;
}

function labels(items: readonly MenuItem[]): string[] {
  return items.map((item) => (item === "divider" ? "---" : "heading" in item ? `#${item.heading}` : item.label));
}

const SPACES: AddressMenuSpace[] = [
  { syncId: "home", name: "Personal", icon: "house", symbol: "globe", systemImage: "house" },
  { syncId: "work", name: "Work", icon: "briefcase", symbol: "laptop", systemImage: "briefcase" },
];

test("regular tab with two tabs and synced spaces shows the five Safari-style options without Voice Search", () => {
  const { calls, actions } = makeActions();
  const context: AddressMenuContext = {
    tab: makeTab({ profileSyncId: "home" }),
    spaces: SPACES,
    currentSpaceId: "home",
    tabSpaceId: "home",
    regularCount: 2,
    privateCount: 0,
    offersSync: true,
  };

  const items = addressMenuItems(context, actions);
  assert.deepEqual(labels(items), [
    "Paste and Go",
    "---",
    "Switch Spaces",
    "Move to Space",
    "---",
    "Close Both Tabs",
    "Close Tab",
  ]);

  const paste = items[0]!;
  assert.ok(isAction(paste));
  assert.equal(paste.systemImage, "doc.on.clipboard");
  paste.onPress();

  const switchMenu = items[2]!;
  assert.ok(isSubmenu(switchMenu));
  assert.equal(switchMenu.systemImage, "square.on.square");
  assert.deepEqual(labels(switchMenu.children), ["Personal", "Work", "Incognito"]);
  assert.equal(isAction(switchMenu.children[0]!) && switchMenu.children[0].checked, true);
  assert.equal(isAction(switchMenu.children[1]!) && switchMenu.children[1].checked, false);
  assert.equal(isAction(switchMenu.children[2]!) && switchMenu.children[2].checked, false);
  if (isAction(switchMenu.children[1]!)) switchMenu.children[1].onPress();
  if (isAction(switchMenu.children[2]!)) switchMenu.children[2].onPress();

  const moveMenu = items[3]!;
  assert.ok(isSubmenu(moveMenu));
  assert.equal(moveMenu.systemImage, "arrow.up.forward.square");
  assert.deepEqual(labels(moveMenu.children), ["Personal", "Work"]);
  assert.equal(isAction(moveMenu.children[0]!) && moveMenu.children[0].checked, true);
  assert.equal(isAction(moveMenu.children[1]!) && moveMenu.children[1].checked, false);
  if (isAction(moveMenu.children[0]!)) moveMenu.children[0].onPress();
  if (isAction(moveMenu.children[1]!)) moveMenu.children[1].onPress();

  const closeBoth = items[5]!;
  assert.ok(isAction(closeBoth));
  assert.equal(closeBoth.destructive, true);
  closeBoth.onPress();

  const closeTab = items[6]!;
  assert.ok(isAction(closeTab));
  assert.equal(closeTab.destructive, true);
  closeTab.onPress();

  assert.deepEqual(calls, ["pasteAndGo", "switchSpace:work", "switchIncognito", "moveToSpace:work:Work", "closeAllTabs", "closeTab"]);
});

test("unsynced regular tab shows tab count and Incognito in Switch Spaces and Spaces setup in Move to Space", () => {
  const { calls, actions } = makeActions();
  const items = addressMenuItems(
    {
      tab: makeTab(),
      spaces: [],
      currentSpaceId: null,
      tabSpaceId: null,
      regularCount: 5,
      privateCount: 1,
      offersSync: true,
    },
    actions,
  );

  assert.deepEqual(labels(items), [
    "Paste and Go",
    "---",
    "Switch Spaces",
    "Move to Space",
    "---",
    "Close All 5 Tabs",
    "Close Tab",
  ]);

  const switchMenu = items[2]!;
  assert.ok(isSubmenu(switchMenu));
  assert.deepEqual(labels(switchMenu.children), ["5 Tabs", "Incognito"]);
  assert.equal(isAction(switchMenu.children[0]!) && switchMenu.children[0].checked, true);
  assert.equal(isAction(switchMenu.children[0]!) && switchMenu.children[0].systemImage, "iphone");
  if (isAction(switchMenu.children[0]!)) switchMenu.children[0].onPress();

  const moveMenu = items[3]!;
  assert.ok(isSubmenu(moveMenu));
  assert.deepEqual(labels(moveMenu.children), ["Spaces…", "---", "5 Tabs"]);
  assert.equal(isAction(moveMenu.children[2]!) && moveMenu.children[2].checked, true);
  if (isAction(moveMenu.children[0]!)) moveMenu.children[0].onPress();

  assert.deepEqual(calls, ["switchRegular", "setupSpaces"]);
});

test("single regular tab omits Close All Tabs and keeps Close Tab", () => {
  const { actions } = makeActions();
  const items = addressMenuItems(
    {
      tab: makeTab(),
      spaces: [],
      currentSpaceId: null,
      tabSpaceId: null,
      regularCount: 1,
      privateCount: 0,
      offersSync: false,
    },
    actions,
  );

  assert.deepEqual(labels(items), [
    "Paste and Go",
    "---",
    "Switch Spaces",
    "Move to Space",
    "---",
    "Close Tab",
  ]);

  const moveMenu = items[3]!;
  assert.ok(isSubmenu(moveMenu));
  assert.deepEqual(labels(moveMenu.children), ["1 Tab"]);
});

test("private tab omits Move to Space, marks Incognito checked, and labels multi-tab close for Incognito", () => {
  const { calls, actions } = makeActions();
  const items = addressMenuItems(
    {
      tab: makeTab({ isPrivate: true }),
      spaces: SPACES,
      currentSpaceId: "home",
      tabSpaceId: null,
      regularCount: 3,
      privateCount: 2,
      offersSync: true,
    },
    actions,
  );

  assert.deepEqual(labels(items), [
    "Paste and Go",
    "---",
    "Switch Spaces",
    "---",
    "Close Incognito Tabs",
    "Close Tab",
  ]);

  const switchMenu = items[2]!;
  assert.ok(isSubmenu(switchMenu));
  assert.deepEqual(labels(switchMenu.children), ["Personal", "Work", "Incognito"]);
  assert.equal(isAction(switchMenu.children[0]!) && switchMenu.children[0].checked, false);
  assert.equal(isAction(switchMenu.children[2]!) && switchMenu.children[2].checked, true);
  if (isAction(switchMenu.children[0]!)) switchMenu.children[0].onPress();

  assert.deepEqual(calls, ["switchSpace:home"]);
});

test("labels and confirmation copy format counts cleanly for regular and Incognito tabs", () => {
  assert.equal(regularTabsLabel(0), "Tabs");
  assert.equal(regularTabsLabel(1), "1 Tab");
  assert.equal(regularTabsLabel(2), "2 Tabs");

  assert.equal(closeAllTabsLabel(2, false), "Close Both Tabs");
  assert.equal(closeAllTabsLabel(4, false), "Close All 4 Tabs");
  assert.equal(closeAllTabsLabel(2, true), "Close Incognito Tabs");

  let ran = false;
  const both = closeAllConfirmation(2, false, () => { ran = true; });
  assert.equal(both.title, "Close Both Tabs?");
  assert.equal(both.action, "Close Both Tabs");
  assert.equal(both.message, "They’ll stay in your Archive.");
  both.run();
  assert.equal(ran, true);

  const many = closeAllConfirmation(5, false, () => undefined);
  assert.equal(many.title, "Close All 5 Tabs?");
  assert.equal(many.action, "Close All 5 Tabs");

  const incognito = closeAllConfirmation(3, true, () => undefined);
  assert.equal(incognito.title, "Close Incognito Tabs?");
  assert.equal(incognito.action, "Close Incognito Tabs");
});
