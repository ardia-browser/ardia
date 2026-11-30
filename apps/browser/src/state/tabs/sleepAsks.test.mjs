import assert from "node:assert/strict";
import { test } from "node:test";

const { askToSleep, forgetSleepAsks, noteShownAgain, noteTabReady, sleepAskedNow } = await import("./sleepAsks.ts");
const { useBrowser } = await import("../browser/store.ts");
const { useToasts } = await import("../app/toasts.ts");
const { webviews } = await import("../../platform/webviews.ts");
const { sleepableBackgroundTabIds, sleepBackgroundTabs, sleepTabsFromMenu } = await import("./manualSleep.ts");
const lifecycle = await import("./tabLifecycle.ts");
const { takeTabSleepCounts } = await import("../telemetry/tabSleepCounts.ts");
const { consentToken } = await import("../telemetry/client.ts");
const { setConsentPeriod } = await import("../telemetry/consentPeriod.ts");
setConsentPeriod(true, "sleep-asks-test");

function deferredAsk(id) {
  let answer;
  let settled;
  const done = askToSleep(id, () => new Promise((resolve) => (answer = resolve)), (result) => (settled = result));
  return { answer: (keptBy) => answer(keptBy), settled: async () => (await done, settled) };
}

const settle = () => new Promise((resolve) => setImmediate(resolve));

test("an answer for a tab whose view was replaced while the ask was out never counts the replacement as asleep", async () => {
  const pending = deferredAsk("replaced");
  await settle();
  forgetSleepAsks("replaced");
  noteTabReady("replaced");
  assert.equal(sleepAskedNow("replaced"), false, "the replacement isn't held by the old ask");
  pending.answer([]);
  assert.equal(await pending.settled(), undefined, "the old ask's answer is dropped: nothing is recorded for the replacement");
});

test("an ask whose tab was forgotten is dropped even if no replacement loaded", async () => {
  const pending = deferredAsk("gone");
  await settle();
  forgetSleepAsks("gone");
  pending.answer([]);
  assert.equal(await pending.settled(), undefined);
});

test("a replacement's own ask isn't released by the old ask finishing", async () => {
  const old = deferredAsk("swap");
  await settle();
  forgetSleepAsks("swap");
  const fresh = deferredAsk("swap");
  await settle();
  old.answer([]);
  assert.equal(await old.settled(), undefined);
  assert.equal(sleepAskedNow("swap"), true, "the fresh ask still holds the tab");
  fresh.answer([]);
  assert.equal((await fresh.settled()).awakeMeanwhile, false);
  assert.equal(sleepAskedNow("swap"), false);
});

test("generations never return to a value a pending ask captured, across tabs and after cleanup", async () => {
  noteShownAgain("a");
  noteTabReady("a");
  const pending = deferredAsk("a");
  await settle();
  forgetSleepAsks("a");
  const fresh = deferredAsk("a");
  await settle();
  noteShownAgain("b");
  noteTabReady("a");
  pending.answer([]);
  fresh.answer([]);
  assert.equal(await pending.settled(), undefined);
  const after = await fresh.settled();
  assert.equal(after.awakeMeanwhile, true, "the replacement became ready while its own ask was out");
  assert.equal(after.openedMeanwhile, false);
});

const S = () => useBrowser.getState();

function setupWindowWithTabs(...hosts) {
  S().hydrate({});
  useToasts.setState({ toasts: {} });
  const w = S().createWindow({ url: `https://${hosts[0]}.com/` });
  const ids = [S().windows[w].tabIds[0]];
  for (const h of hosts.slice(1)) ids.push(S().newTab(w, { url: `https://${h}.com/` }));
  return { w, ids };
}

function attachViews(ids, refusals = {}, discarded = []) {
  const asked = [];
  webviews.clear();
  for (const id of ids) {
    webviews.set(id, {
      sleepIfHidden: async (seconds) => (asked.push([id, seconds]), refusals[id] ?? []),
      discard: async () => (discarded.push(id), "discarded"),
    });
  }
  return asked;
}

test("sleepableBackgroundTabIds excludes active tab, visible split panes, already-sleeping tabs, WebKit tabs, unloaded tabs, other profiles, and exceptTabId", () => {
  const { w, ids } = setupWindowWithTabs("active", "split", "regular", "pinned", "asleep", "webkit", "noview", "kept");
  const [active, split, regular, pinned, asleep, webkit, noview, kept] = ids;
  S().activate(active);
  S().createSplit([active, split]);
  S().pinTabs([pinned], true, true);
  S().updateTab(webkit, { engine: "webkit" });
  const work = S().createProfile({ name: "Work" });
  const workTab = S().newTab(w, { url: "https://work.com/", profileId: work, background: true });
  attachViews([active, split, regular, pinned, asleep, webkit, kept, workTab]);
  lifecycle.noteDiscarded(asleep);
  assert.deepEqual(sleepableBackgroundTabIds(S(), w).sort(), [kept, pinned, regular].sort());
  assert.deepEqual(sleepableBackgroundTabIds(S(), w, kept).sort(), [pinned, regular].sort());
  assert.ok(!sleepableBackgroundTabIds(S(), w).includes(noview));
  assert.ok(!sleepableBackgroundTabIds(S(), w).includes(workTab));
  lifecycle.noteReady(asleep);
  webviews.clear();
});

test("sleepBackgroundTabs sleeps eligible tabs, leaves protected tabs awake, shows a toast with counts, and records background_sleeps_from_menu", async () => {
  const { w, ids } = setupWindowWithTabs("bg1", "bg2", "audio", "typed", "front");
  const [bg1, bg2, audio, typed, front] = ids;
  S().activate(front);
  S().updateLive(audio, { playingAudio: true });
  const asked = attachViews(ids, { [typed]: [26] });
  takeTabSleepCounts();

  const summary = await sleepBackgroundTabs(w, { from: "command", consent: consentToken() });
  assert.deepEqual(summary, { slept: 2, kept: 2 });
  assert.deepEqual(asked.map(([id]) => id).sort(), [bg1, bg2, typed].sort());
  const toast = useToasts.getState().toasts[w];
  assert.equal(toast?.title, "Slept 2 Tabs");
  assert.equal(toast?.message, "2 kept awake");
  assert.equal(toast?.icon, "moon.zzz");
  const counts = takeTabSleepCounts();
  assert.equal(counts.background_sleeps_from_menu, 1);
  assert.equal(counts.menu_sleeps_kept_awake, 2);
  assert.equal(counts.menu_sleep_kept_reason, "typedInput");

  S().updateLive(audio, { playingAudio: false });
  useToasts.setState({ toasts: {} });
  attachViews([bg1, front]);
  const clean = await sleepBackgroundTabs(w, { from: "menu", consent: consentToken() });
  assert.deepEqual(clean, { slept: 1, kept: 0 });
  assert.equal(useToasts.getState().toasts[w]?.title, "Slept 1 Tab");
  assert.equal(useToasts.getState().toasts[w]?.message, undefined);

  useToasts.setState({ toasts: {} });
  attachViews([typed, front], { [typed]: [26] });
  const allKept = await sleepBackgroundTabs(w, { from: "command", consent: consentToken() });
  assert.deepEqual(allKept, { slept: 0, kept: 1 });
  assert.equal(useToasts.getState().toasts[w]?.title, "1 Tab stayed awake");

  useToasts.setState({ toasts: {} });
  webviews.clear();
  takeTabSleepCounts();
  const none = await sleepBackgroundTabs(w, { from: "command", consent: consentToken() });
  assert.deepEqual(none, { slept: 0, kept: 0 });
  assert.equal(useToasts.getState().toasts[w], undefined);
  assert.equal(takeTabSleepCounts().background_sleeps_from_menu, 0);
});

test("sleepBackgroundTabs with a mayWrite that returns false drops the sleep instead of discarding, and the default path still sleeps the tab", async () => {
  const { w, ids } = setupWindowWithTabs("front", "back");
  const [front, back] = ids;
  S().activate(front);
  const discarded = [];
  let asked = attachViews(ids, {}, discarded);

  const refused = await sleepBackgroundTabs(w, { from: "command", consent: consentToken(), mayWrite: () => false });
  assert.deepEqual(refused, { slept: 0, kept: 0 });
  assert.deepEqual(asked, [], "the refused write never asks a tab to sleep");
  assert.deepEqual(discarded, [], "no background tab is discarded");
  assert.equal(useToasts.getState().toasts[w], undefined);

  // The write is still wanted when the ask goes out, and the caller is gone
  // by the time the tab answers, so only the check before the fallback discard refuses.
  asked = attachViews([back], { [back]: [7] }, discarded);
  const [dropped] = await sleepTabsFromMenu([back], "background", consentToken(), () => asked.length === 0);
  assert.deepEqual(dropped, { outcome: "dropped" });
  assert.deepEqual(asked, [[back, 0]]);
  assert.deepEqual(discarded, [], "the fallback discard is never reached");

  const slept = await sleepBackgroundTabs(w, { from: "command", consent: consentToken() });
  assert.deepEqual(slept, { slept: 1, kept: 0 });
  assert.deepEqual(discarded, [back], "without a predicate the tab still sleeps");
  assert.equal(useToasts.getState().toasts[w]?.title, "Slept 1 Tab");
  webviews.clear();
});
