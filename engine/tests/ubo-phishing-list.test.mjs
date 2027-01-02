import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

import { OfflineError, patchedUblock } from "../../scripts/lib/ublock-pinned.mjs";

const UBO_SCRIPT = new URL("../../crates/app/resources/ubo.sh", import.meta.url);
const MAC_BRIDGE = readFileSync(new URL("../../crates/app/src/content_blocker/scripts.rs", import.meta.url), "utf8");
const PHISHING = "curben-phishing";
const DEFAULTS = ["user-filters", "easylist"];

let built;

async function shipped(t) {
  built ??= patchedUblock(UBO_SCRIPT).then(({ ext, remove }) => {
    try {
      const read = (name) => readFileSync(new URL(name, ext), "utf8");
      return { storage: read("js/storage.js"), assets: JSON.parse(read("assets/assets.json")) };
    } finally {
      remove();
    }
  });
  try {
    return await built;
  } catch (error) {
    if (!(error instanceof OfflineError)) throw error;
    return t.skip(error.message);
  }
}

function between(source, from, to) {
  const at = source.indexOf(from);
  assert.notEqual(at, -1, `storage.js has ${from.trim()}`);
  return source.slice(at, source.indexOf(to, at) + to.length);
}

function browser({ storage, assets }, { disk = {}, selected = DEFAULTS, autoUpdate = true, unreadable = false, slowWrites = false, failedSaves = 0, download = () => "evil.example" } = {}) {
  const requests = [];
  const downloads = [];
  const writes = [];
  const fresh = new Set();
  const reloads = [];
  const listeners = [];
  let timer;
  let cycle = Promise.resolve();
  const µb = {
    userSettings: { autoUpdate },
    hiddenSettings: { autoUpdatePeriod: 1, autoUpdateAssetFetchPeriod: 5, userResourcesLocation: "unset" },
    selectedFilterLists: selected.slice(),
    availableFilterLists: structuredClone(assets),
    badLists: new Map(),
    selfieManager: { destroy() {} },
    isTrustedList: () => false,
    compileFilters: (text) => text,
    extractFilterListMetadata() {},
    removeFilterList() {},
    removeCompiledFilterList() {},
    loadFilterLists: () => reloads.push([...µb.selectedFilterLists].sort()),
  };
  const io = {
    toCache() {},
    metadata: async () => Object.fromEntries(Object.keys(assets).map((assetKey) => [assetKey, { cached: fresh.has(assetKey) || undefined }])),
    updateStart() {
      const wanted = Object.keys(assets).filter((assetKey) => µb.assetObserver("before-asset-updated", { assetKey, type: assets[assetKey].content }) === true);
      const lists = wanted.filter((assetKey) => assets[assetKey].content === "filters");
      requests.push(lists.toSorted());
      const updated = [];
      for (const assetKey of lists.filter((key) => !fresh.has(key))) {
        const content = download(assetKey);
        if (!content) continue;
        updated.push(assetKey);
        downloads.push(assetKey);
        fresh.add(assetKey);
        const written = () => µb.assetObserver("after-asset-updated", { assetKey, content });
        if (slowWrites) writes.push(written);
        else written();
      }
      µb.assetObserver("after-assets-updated", { assetKeys: updated });
      for (const written of writes.splice(0)) written();
    },
  };
  const saves = [];
  const save = (values) => {
    saves.push(Object.keys(values).sort());
    Object.assign(disk, structuredClone(values));
    const changes = Object.fromEntries(Object.entries(values).map(([key, newValue]) => [key, { newValue }]));
    for (const listener of listeners) listener(changes);
  };
  const context = vm.createContext({
    µb,
    io,
    chrome: { storage: { onChanged: { addListener: (listener) => listeners.push(listener) } } },
    vAPI: {
      alarms: { clear() {}, create() {} },
      defer: { create: (run) => ({ off() {}, on: (_, value) => (timer = () => (cycle = run(value))) }) },
      storage: {
        get: async (key) => (unreadable ? undefined : vm.runInContext(`(${JSON.stringify({ [key]: disk[key] })})`, context)),
        set: async (values) => {
          if (failedSaves > 0) failedSaves -= 1;
          else save(values);
        },
      },
      webextFlavor: { soup: new Set() },
    },
    broadcast() {},
    redirectEngine: { invalidateResourcesSelfie() {} },
  });
  const scheduler = storage.slice(storage.lastIndexOf("\n{\n", storage.indexOf("const launchTimer = ")) + 1, storage.indexOf("\n}\n", storage.indexOf("µb.scheduleAssetUpdater = ")) + 3);
  vm.runInContext([between(storage, "µb.saveSelectedFilterLists = ", "\n};\n"), scheduler, between(storage, "µb.assetObserver = ", "\n};\n")].join("\n"), context);
  return {
    µb,
    disk,
    requests,
    downloads,
    reloads,
    saves,
    save,
    async update() {
      µb.scheduleAssetUpdater({ updateDelay: 1 });
      timer();
      await cycle;
    },
  };
}

test("the phishing list ships off and unpackaged, so only its own download can turn it on", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  const list = source.assets[PHISHING];
  assert.equal(list.off, true);
  assert.ok([list.contentURL].flat().every((url) => url.startsWith("https://")), "there's no packaged copy");
});

test("the first scheduled update downloads the phishing list and turns it on with one reload", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  const first = browser(source);
  await first.update();
  assert.deepEqual(first.requests, [[PHISHING, "easylist"]]);
  assert.deepEqual(first.reloads, [[PHISHING, "easylist", "user-filters"]]);
  assert.deepEqual(first.disk.selectedFilterLists.toSorted(), [PHISHING, "easylist", "user-filters"]);
  assert.equal(first.disk.ardiaPhishingListAdded, true);
  assert.deepEqual(first.saves, [["ardiaPhishingListAdded", "selectedFilterLists"]], "a failed write can't keep one without the other");
});

test("a download that is saved only after the update ends is used by the next one", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  const slow = browser(source, { slowWrites: true });
  await slow.update();
  assert.deepEqual(slow.µb.selectedFilterLists, DEFAULTS);
  await slow.update();
  assert.ok(slow.µb.selectedFilterLists.includes(PHISHING));
  assert.deepEqual(slow.reloads.at(-1), [PHISHING, "easylist", "user-filters"]);
  assert.equal(slow.downloads.filter((list) => list === PHISHING).length, 1);
});

test("a download that fails changes nothing, and the next update tries again", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  for (const failed of [undefined, ""]) {
    let answer = failed;
    const profile = browser(source, { download: () => answer });
    await profile.update();
    assert.deepEqual(profile.disk, {});
    assert.deepEqual(profile.µb.selectedFilterLists, DEFAULTS);
    answer = "evil.example";
    await profile.update();
    assert.ok(profile.µb.selectedFilterLists.includes(PHISHING));
  }
});

test("a selection that couldn't be saved is saved with its marker by the next update", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  const profile = browser(source, { failedSaves: 1 });
  await profile.update();
  assert.deepEqual(profile.disk, {});
  await profile.update();
  assert.deepEqual(profile.disk.selectedFilterLists?.toSorted(), [PHISHING, "easylist", "user-filters"]);
  assert.equal(profile.disk.ardiaPhishingListAdded, true);
});

test("the phishing list stays off once someone turns it off", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  for (const selected of [DEFAULTS, [...DEFAULTS, PHISHING]]) {
    const profile = browser(source, { selected });
    await profile.update();
    assert.equal(profile.disk.ardiaPhishingListAdded, true);
    profile.µb.saveSelectedFilterLists(DEFAULTS);
    await profile.update();
    assert.deepEqual(profile.requests.at(-1), ["easylist"]);
    const restarted = browser(source, { disk: profile.disk });
    await restarted.update();
    assert.deepEqual(restarted.requests, [["easylist"]]);
    assert.deepEqual(restarted.µb.selectedFilterLists, DEFAULTS);
  }
});

test("a list turned off in the default profile stays off in a profile that was already downloading it", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  const profile = browser(source, {
    download: () => {
      profile.save({ ardiaPhishingListAdded: true });
      return "evil.example";
    },
  });
  await profile.update();
  assert.ok(profile.requests[0].includes(PHISHING), "the download had started");
  assert.deepEqual(profile.µb.selectedFilterLists, DEFAULTS);
  assert.equal(profile.disk.selectedFilterLists, undefined);
});

test("updates turned off during the download leave the phishing list for a later update", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  let updates = false;
  const ubo = browser(source, {
    download: () => {
      ubo.µb.userSettings.autoUpdate = updates;
      return "evil.example";
    },
  });
  await ubo.update();
  assert.ok(!ubo.µb.selectedFilterLists.includes(PHISHING));
  assert.equal(ubo.disk.ardiaPhishingListAdded, undefined);
  updates = true;
  ubo.µb.userSettings.autoUpdate = true;
  await ubo.update();
  assert.ok(ubo.µb.selectedFilterLists.includes(PHISHING));
  assert.equal(ubo.disk.ardiaPhishingListAdded, true);
  assert.deepEqual(ubo.reloads.at(-1), [PHISHING, "easylist", "user-filters"]);
  assert.equal(ubo.downloads.filter((list) => list === PHISHING).length, 1, "the finished download is used");
});

test("the phishing list isn't added while updates are off or the settings can't be read", async (t) => {
  const source = await shipped(t);
  if (!source) return;
  for (const options of [{ autoUpdate: false }, { unreadable: true }]) {
    const profile = browser(source, options);
    await profile.update();
    assert.deepEqual(profile.requests, [["easylist"]]);
    assert.deepEqual(profile.µb.selectedFilterLists, DEFAULTS);
  }
});

function bridgedProfile(disk) {
  const prelude = /const PRELUDE: &str = r#"([\s\S]*?)"#;/.exec(MAC_BRIDGE)[1];
  const helpers = prelude
    .slice(0, prelude.indexOf("Promise.resolve().then(() => { if (location.origin"))
    .replace("%FAILING%", "false")
    .replace("%OFF%", '""')
    .replace("%ORIGIN%", '""')
    .replace("%LEFT%", "20000")
    .replace("%RELOAD%", "4000");
  const answers = {
    getLists: { available: { easylist: {}, [PHISHING]: { off: true } }, autoUpdate: true },
    getWhitelist: { whitelist: [] },
  };
  const messaging = { send: async (_, { what }) => answers[what] ?? {} };
  const local = {
    get: (key, done) => done(key in disk ? { [key]: disk[key] } : {}),
    set: (values, done) => done(void Object.assign(disk, values)),
  };
  const context = vm.createContext({ chrome: { storage: { local }, runtime: {} }, vAPI: { messaging }, self: { vAPI: { messaging } }, setTimeout, clearTimeout });
  return { disk, run: (expression) => vm.runInContext(`{\n${helpers}\n${expression};\n}`, context) };
}

test("a Mac profile that copies another one's lists copies that the phishing list had its turn", async () => {
  const read = JSON.parse(/pub const READ: &str = ("(?:[^"\\]|\\.)*");/.exec(MAC_BRIDGE)[1]);
  const follow = /pub const FOLLOW: &str = r#"([\s\S]*?)"#;/.exec(MAC_BRIDGE)[1];
  for (const disk of [{ ardiaPhishingListAdded: true }, {}]) {
    const settings = await bridgedProfile(disk).run(read);
    const follower = bridgedProfile({});
    await follower.run(follow.replace("%@", () => JSON.stringify(settings)));
    assert.deepEqual(follower.disk, disk);
  }
});
