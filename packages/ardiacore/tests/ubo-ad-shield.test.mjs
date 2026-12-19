import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import vm from "node:vm";

import { OfflineError, pinnedUblock, verifiedZip } from "../../../scripts/lib/ublock-pinned.mjs";
import { dumpDom, dumpEnd, QUIET_CHROME_FLAGS } from "./headless-dom.mjs";

const SCRIPTS = {
  ardiacore: new URL("../scripts/ubo.sh", import.meta.url),
  gpui: new URL("../../../crates/ardia-app/resources/ubo.sh", import.meta.url),
};
const UBO_PATCHES = { ardiacore: "49", gpui: "49" };
const BAIT_CLASSES = ["advert-sidebar", "adrectangle"];
const BAIT_STYLE = "display:block;position:absolute;left:-9999px;top:-9999px;width:300px;height:250px;visibility:visible";

const listFixesOf = (script) => /^list_fixes = r'''\n([\s\S]*?)^'''$/m.exec(script)?.[1];

function loadListFixes(script) {
  const source = listFixesOf(script);
  assert.ok(source, "ubo.sh has the list_fixes block");
  const context = vm.createContext({ µb: {} });
  vm.runInContext(`${source}\nthis.fixes = ardiaListFixes;`, context, { timeout: 5000 });
  return { withFixes: context.µb.ardiaWithListFixes, fixes: context.fixes };
}

function findChromium() {
  const candidates = [process.env.ARDIA_TEST_CHROMIUM];
  const playwright = join(homedir(), "Library/Caches/ms-playwright");
  if (existsSync(playwright))
    for (const dir of readdirSync(playwright).filter((d) => d.startsWith("chromium_headless_shell-")).sort().reverse())
      candidates.push(join(playwright, dir, "chrome-headless-shell-mac-arm64/chrome-headless-shell"), join(playwright, dir, "chrome-headless-shell-mac-x64/chrome-headless-shell"));
  candidates.push(
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  );
  return candidates.find((path) => path && existsSync(path)) ?? null;
}

const chromium = findChromium();
const NO_CHROMIUM = !chromium && "no Chromium to run the bait check in (set ARDIA_TEST_CHROMIUM)";

async function baitSeenAsBlocked(userCss) {
  const dir = mkdtempSync(join(tmpdir(), "ubo-ad-shield-"));
  const end = dumpEnd();
  try {
    const page = join(dir, "run.html");
    const generic = BAIT_CLASSES.map((name) => `.${name}`).join(", ");
    writeFileSync(
      page,
      `<!doctype html><meta charset="utf-8"><style>${generic} { display: none !important; }</style><style>${userCss}</style><pre id="out"></pre><script>
const results = {};
const baits = ${JSON.stringify(BAIT_CLASSES)}.map((name) => {
  const bait = document.createElement("ins");
  bait.className = name;
  bait.setAttribute("style", ${JSON.stringify(BAIT_STYLE)});
  document.documentElement.appendChild(bait);
  return bait;
});
setTimeout(() => {
  for (const bait of baits) {
    const seen = getComputedStyle(bait);
    results[bait.className] = seen.display === "none" || seen.visibility !== "visible" || bait.offsetHeight === 0;
    bait.remove();
  }
  document.getElementById("out").textContent = JSON.stringify(results);
  ${end.script}
}, 100);
</script>`,
    );
    const dom = await dumpDom(
      chromium,
      ["--headless", "--disable-gpu", ...QUIET_CHROME_FLAGS, `--user-data-dir=${join(dir, "profile")}`, "--virtual-time-budget=2000", "--dump-dom", `file://${page}`],
      { marker: end.marker, profile: join(dir, "profile") },
    );
    const json = /<pre id="out">([^<]*)<\/pre>/.exec(dom)?.[1];
    assert.ok(json, "the bait page produced no result");
    return JSON.parse(json.replaceAll("&quot;", '"'));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

const scripts = Object.fromEntries(Object.entries(SCRIPTS).map(([name, url]) => [name, readFileSync(url, "utf8")]));

test("both ubo.sh copies ship the same list fixes and run them on every compile", () => {
  assert.equal(listFixesOf(scripts.gpui), listFixesOf(scripts.ardiacore));
  for (const [name, script] of Object.entries(scripts)) {
    assert.match(script, /"µb\.compileFilters = function\(rawText, details = \{\}\) \{\\n"\n\s+"    rawText = µb\.ardiaWithListFixes\(rawText, details\.assetKey\);\\n"\)/, name);
    assert.match(script, /compiledMagic: 174,/, `${name}: cached lists recompile with the fixes`);
    assert.match(script, /selfieMagic: 175,/, `${name}: the engine selfie is rebuilt with the fixes`);
    assert.match(script, new RegExp(`^UBO_PATCH="${UBO_PATCHES[name]}"$`, "m"), `${name}: vendored copies get re-patched`);
  }
});

test("uBlock filters gains the Ad-Shield fixes for gumtree.com and no other list changes", () => {
  const { withFixes, fixes } = loadListFixes(scripts.gpui);
  const added = [...fixes.get("ublock-filters")];
  assert.ok(added.some((line) => line.startsWith("gumtree.com##html > ins[style*=\"left:-9999px\"][style*=\"top:-9999px\"]:style(")));
  assert.ok(added.some((line) => line.startsWith("gumtree.com##+js(nostif,")));
  const upstream = "||html-load.com^\ngumtree.com##+js(rmnt, script, /HTMLIFrameElement|JSON\\[|_contentWindow/, excludes, self.__next)";
  const compiled = withFixes(upstream, "ublock-filters");
  assert.ok(compiled.startsWith(`${upstream}\n`), "the list's own rules come first and stay as they were");
  assert.deepEqual(compiled.split("\n").slice(2).filter(Boolean), added);
  for (const other of ["easylist", "easyprivacy", "user-filters", undefined]) assert.equal(withFixes(upstream, other), upstream);
  assert.equal(withFixes(undefined, "ublock-filters"), undefined);
  for (const line of added) {
    assert.ok(!line.includes("#@#") && !line.startsWith("@@"), `${line} is not an exception that lets ads through`);
    assert.ok(/^gumtree\.com##/.test(line), `${line} applies to the reported site only`);
  }
});

test("uBlock Origin's own parser takes every fix, and the bait fix ships as plain CSS that cannot lose the parse race", async (t) => {
  let ublock;
  try {
    ublock = await pinnedUblock();
  } catch (error) {
    if (error instanceof OfflineError) return t.skip(error.message);
    throw error;
  }
  try {
    const { fixes } = loadListFixes(scripts.gpui);
    const parser = new ublock.sfp.AstFilterParser({ trustedSource: true, nativeCssHas: true });
    for (const line of fixes.get("ublock-filters")) {
      parser.parse(line);
      assert.ok(parser.isFilter() && !parser.hasError() && !parser.isUnsupported(), `${line} parses`);
      assert.ok(!parser.isException(), `${line} is not an exception`);
      if (parser.isScriptletFilter()) continue;
      assert.ok(parser.isCosmeticFilter(), `${line} is a cosmetic filter`);
      const compiled = JSON.parse(parser.result.compiled);
      assert.equal(compiled.cssable, true, `${line} is injected as a stylesheet, not by a scriptlet`);
      assert.equal(compiled.action[0], "style");
    }
  } finally {
    ublock.remove();
  }
});

test("Ad-Shield's bait check sees blocking under the generic hides and passes with the fix", { skip: NO_CHROMIUM, timeout: 120_000 }, async (t) => {
  let ublock;
  try {
    ublock = await pinnedUblock();
  } catch (error) {
    if (error instanceof OfflineError) return t.skip(error.message);
    throw error;
  }
  let css;
  try {
    const { fixes } = loadListFixes(scripts.gpui);
    const parser = new ublock.sfp.AstFilterParser({ trustedSource: true, nativeCssHas: true });
    css = fixes
      .get("ublock-filters")
      .map((line) => {
        parser.parse(line);
        if (!parser.isCosmeticFilter() || parser.isScriptletFilter()) return "";
        const { selector, action } = JSON.parse(parser.result.compiled);
        return `${selector} { ${action[1]} }`;
      })
      .join("\n");
  } finally {
    ublock.remove();
  }
  assert.ok(css.trim(), "a stylesheet fix for the bait");
  const before = await baitSeenAsBlocked("");
  assert.deepEqual(Object.values(before), BAIT_CLASSES.map(() => true), "the generic hides trip the bait check, as on gumtree.com");
  const after = await baitSeenAsBlocked(css);
  assert.deepEqual(after, Object.fromEntries(BAIT_CLASSES.map((name) => [name, false])), "with the fix every bait looks like a shown ad slot");
});

test("both ubo.sh copies strip the first-run Chromium restart in js/start.js", () => {
  for (const [name, script] of Object.entries(scripts)) {
    assert.match(
      script,
      /patch\("js\/start\.js",\n\s+"        if \( lastVersionInt === 0 && vAPI\.webextFlavor\.soup\.has\('chromium'\) \) \{\\n"\n\s+"            vAPI\.app\.restart\(\);\\n"\n\s+"            return;\\n"\n\s+"        \}\\n",\n\s+""\)/,
      `${name}: strips the managed-storage first-run restart that races with webRequest`,
    );
  }
});

test("both ubo.sh copies wait out the launch delay before the first update and read the bundled badlists at startup", () => {
  for (const [name, script] of Object.entries(scripts)) {
    assert.match(script, /"        let needEmergencyUpdate = false;\\n"[\s\S]*?"            updateDelay: µb\.hiddenSettings\.autoUpdateDelayAfterLaunch \* 1000,\\n"/, `${name}: stale lists no longer cut the launch delay to 2s`);
    assert.match(script, /"            µb\.scheduleAssetUpdater\(\{ auto: true, updateDelay: 2000, fetchDelay : 1000 \}\);\\n",\n\s+"            µb\.scheduleAssetUpdater\(\{ auto: true, updateDelay: µb\.hiddenSettings\.autoUpdateDelayAfterLaunch \* 1000 \}\);\\n"\)/, `${name}: an overdue alarm at launch waits too`);
    assert.match(script, /"        this\.badLists\.size === 0 \? io\.get\('ublock-badlists', \{ favorLocal: true \}\) : false,\\n"\)/, `${name}: badlists come from the bundle, not the network`);
  }
});

function snapshotCache(source, local = new Map(), records = new Map()) {
  const faults = { indexedDB: false, local: false, deletion: false };
  const table = (tx) => ({
    get(key) {
      const request = {};
      queueMicrotask(() => (tx.failed ? request.onerror?.() : request.onsuccess?.({ target: { result: records.get(key) } })));
      return request;
    },
    put: (entry) => tx.staged.push(() => records.set(entry.key, entry)),
    delete(key) {
      if (faults.deletion) tx.failed = true;
      tx.staged.push(() => records.delete(key));
    },
    openKeyCursor() {
      const request = {};
      const keys = tx.failed ? [] : [...records.keys()];
      const step = () => queueMicrotask(() => request.onsuccess?.({ target: { result: keys.length ? { key: keys.shift(), continue: step } : null } }));
      step();
      return request;
    },
  });
  const db = {
    close() {},
    transaction() {
      const tx = { failed: faults.indexedDB, staged: [], objectStore: () => table(tx) };
      setImmediate(() => {
        if (tx.failed) return tx.onabort();
        for (const apply of tx.staged) apply();
        tx.oncomplete();
      });
      return tx;
    },
  };
  const indexedDB = {
    deleteDatabase: () => records.clear(),
    open() {
      const request = {};
      queueMicrotask(() => request.onsuccess({ target: { result: db } }));
      return request;
    },
  };
  const area = {
    async get(arg) {
      const keys = arg === null ? [...local.keys()] : typeof arg === "string" ? [arg] : Array.isArray(arg) ? arg : Object.keys(arg);
      return Object.fromEntries(keys.filter((key) => local.has(key)).map((key) => [key, local.get(key)]));
    },
    async set(bin) {
      if (faults.local) throw new Error("storage.local is down");
      for (const [key, value] of Object.entries(bin)) local.set(key, value);
    },
    async remove(arg) {
      if (faults.local) throw new Error("storage.local is down");
      for (const key of [arg].flat()) local.delete(key);
    },
    async clear() {
      local.clear();
    },
  };
  const s14e = {
    isSerialized: (text) => typeof text === "string" && text.startsWith("packed:"),
    serializeAsync: async (data) => `packed:${JSON.stringify(data)}`,
    deserializeAsync: async (text) => JSON.parse(text.slice("packed:".length)),
  };
  const body = source
    .replace(/^import .*$/gm, "")
    .replace("return api;", "return { ...api, settled: () => snapshotTail };")
    .replace("export default cacheStorage;", "return cacheStorage;");
  const cache = vm.runInThisContext(`(function (s14e, ubolog, webext, µb, indexedDB, vAPI) {${body}\n})`)(
    s14e, () => {}, { storage: { local: area } }, { hiddenSettings: {} }, indexedDB, { defer: { once: () => new Promise(() => {}) } },
  );
  return { cache, local, records, faults };
}

async function assertSnapshotCache(source, name) {
  const KEY = "cache/selfie/staticArdia3Main";
  const LIST = "cache/compiled/easylist";
  const { cache, local, records, faults } = snapshotCache(source);
  const held = () => [...records.keys()].filter((key) => key.startsWith(KEY));
  const read = async () => (await cache.get(KEY))[KEY];
  const reopen = () => snapshotCache(source, local, records).cache.get(KEY);

  await cache.set({ [KEY]: { rev: 1 }, [LIST]: "compiled" });
  assert.match(local.get(KEY), /^cache\/selfie\/staticArdia3Main#[\w-]+$/, `${name}: storage.local holds only a pointer`);
  assert.deepEqual(held(), [local.get(KEY)], `${name}: IndexedDB holds the one record the pointer names`);
  assert.deepEqual([...local.keys()].sort(), [LIST, KEY], `${name}: nothing is written under another key`);
  assert.deepEqual(await read(), { rev: 1 }, name);
  assert.equal(await cache.settled(), undefined, `${name}: the idle queue releases the last filter snapshot`);
  assert.equal(local.get(LIST), 'packed:"compiled"', `${name}: other entries keep their storage.local copy`);
  assert.equal(records.get(LIST).value, "compiled", `${name}: other entries keep their IndexedDB copy`);

  const first = local.get(KEY);
  await cache.set({ [KEY]: { rev: 2 } });
  assert.notEqual(local.get(KEY), first, `${name}: every save gets its own record`);
  assert.deepEqual(held(), [local.get(KEY)], `${name}: the replaced record is dropped`);
  assert.deepEqual(await read(), { rev: 2 }, name);

  faults.indexedDB = true;
  await cache.set({ [KEY]: { rev: 3 } });
  faults.indexedDB = false;
  assert.equal(local.get(KEY), 'packed:{"rev":3}', `${name}: a failed IndexedDB save falls back to the full storage.local copy`);
  assert.equal(held().length, 1, `${name}: the older record outlived the outage`);
  assert.deepEqual(await read(), { rev: 3 }, `${name}: a recovered IndexedDB never serves its older record`);

  await cache.set({ [KEY]: { rev: 4 } });
  faults.indexedDB = true;
  await cache.remove(KEY);
  faults.indexedDB = false;
  assert.equal(held().length, 1, `${name}: the removed record outlived the outage`);
  assert.deepEqual(await cache.get(KEY), {}, `${name}: a removed snapshot stays removed once IndexedDB recovers`);
  assert.deepEqual(await cache.get({ [KEY]: "none" }), { [KEY]: "none" }, `${name}: a missing snapshot yields the caller's default`);

  const queued = await Promise.all([
    cache.set({ [KEY]: { rev: 5 } }), cache.get(KEY), cache.remove([KEY]), cache.get(KEY),
    cache.set({ [KEY]: { rev: 6 } }), cache.clear(), cache.get(KEY),
  ]);
  assert.deepEqual([queued[1], queued[3], queued[6]], [{ [KEY]: { rev: 5 } }, {}, {}], `${name}: reads see every save, removal and clear issued before them`);

  faults.local = true;
  await cache.set({ [KEY]: { rev: 7 } });
  faults.local = false;
  assert.deepEqual(held(), [`${KEY}#invalid`], `${name}: a failed pointer write discards the unpublished data`);
  assert.deepEqual(await cache.get(KEY), {}, `${name}: a record without its pointer is never served`);
  await cache.set({ [KEY]: { rev: 8 } });
  assert.deepEqual(held(), [local.get(KEY)], `${name}: the next save drops the orphaned record`);
  records.delete(local.get(KEY));
  assert.deepEqual(await cache.get(KEY), {}, `${name}: a pointer without its record is a miss`);

  await cache.set({ [KEY]: { rev: 9 } });
  faults.local = true;
  await cache.remove(KEY);
  faults.local = false;
  assert.ok(local.has(KEY), name);
  assert.deepEqual(await cache.get(KEY), {}, `${name}: failed pointer removal still invalidates the old engine`);

  await cache.set({ [KEY]: { rev: 10 } });
  const prior = local.get(KEY);
  faults.local = true;
  await cache.set({ [KEY]: { rev: 11 } });
  faults.local = false;
  assert.equal(local.get(KEY), prior, name);
  assert.deepEqual(await cache.get(KEY), {}, `${name}: a failed replacement cannot revive the prior engine`);

  for (const action of ["replace", "remove"]) {
    faults.indexedDB = true;
    await cache.set({ [KEY]: { rev: 11 } });
    assert.deepEqual(await read(), { rev: 11 }, `${name}: the local copy works without IndexedDB`);
    faults.indexedDB = false;
    faults.local = true;
    if (action === "replace") await cache.set({ [KEY]: { rev: 12 } });
    else await cache.remove(KEY);
    faults.local = false;
    assert.equal(local.get(KEY), 'packed:{"rev":11}', name);
    assert.deepEqual(await cache.get(KEY), {}, `${name}: failed ${action} invalidates the full local copy`);
    await cache.set({ [KEY]: { rev: 12 } });
    assert.deepEqual(await read(), { rev: 12 }, name);
    assert.deepEqual(held(), [local.get(KEY)], `${name}: recovery clears the invalidation`);
  }

  for (const action of ["replace", "remove"]) {
    for (const outage of ["both stores", "storage.local"]) {
      faults.indexedDB = true;
      await cache.set({ [KEY]: { rev: 13 } });
      faults.indexedDB = outage === "both stores";
      faults.local = true;
      if (action === "replace") await cache.set({ [KEY]: { rev: 14 } });
      else await cache.remove(KEY);
      faults.local = false;
      faults.indexedDB = false;
      assert.equal(local.get(KEY), 'packed:{"rev":13}', name);
      assert.deepEqual(await cache.get(KEY), {}, `${name}: failed ${action} with ${outage} down never serves the stale local copy`);
      if (outage === "storage.local") {
        assert.deepEqual(await reopen(), {}, `${name}: the invalid local copy stays unreadable after restart`);
        faults.indexedDB = true;
        await cache.set({ [KEY]: { rev: 14 } });
        assert.deepEqual(await read(), { rev: 14 }, name);
        faults.indexedDB = false;
        assert.deepEqual(held(), [`${KEY}#invalid`], `${name}: the outage kept the older invalidation`);
        assert.deepEqual(await read(), { rev: 14 }, `${name}: a local copy saved after failed ${action} survives IndexedDB recovery`);
      }
      await cache.set({ [KEY]: { rev: 15 } });
      assert.deepEqual(await read(), { rev: 15 }, name);
      assert.deepEqual(held(), [local.get(KEY)], `${name}: the rewrite after ${outage} failed leaves only its record`);
    }
    const stale = local.get(KEY);
    faults.deletion = true;
    faults.local = true;
    if (action === "replace") await cache.set({ [KEY]: { rev: 16 } });
    else await cache.remove(KEY);
    faults.deletion = false;
    faults.local = false;
    assert.equal(local.get(KEY), stale, name);
    assert.ok(records.has(stale), name);
    assert.deepEqual(await reopen(), {}, `${name}: failed ${action} and cleanup leave an invalid pointer after restart`);
    await cache.set({ [KEY]: { rev: 17 } });
    assert.deepEqual(await reopen(), { [KEY]: { rev: 17 } }, name);
  }

  const purged = [...(await cache.keys(/^cache\/selfie\/static/))];
  assert.deepEqual(purged.sort(), [KEY, local.get(KEY)].sort(), `${name}: the invalidation purge sees the pointer and its record`);
  await cache.remove(purged);
  assert.deepEqual([local.has(KEY), held()], [false, []], `${name}: the purge empties both stores`);
}

test("both ubo.sh copies patch the pinned uBlock Origin into valid scripts", { timeout: 240_000 }, async (t) => {
  let zip;
  try {
    zip = await verifiedZip();
  } catch (error) {
    if (error instanceof OfflineError) return t.skip(error.message);
    throw error;
  }
  const dir = mkdtempSync(join(tmpdir(), "ubo-patch-"));
  try {
    for (const [name, url] of Object.entries(SCRIPTS)) {
      const vendor = join(dir, name, "vendor");
      const script = join(dir, name, "scripts/ubo.sh");
      mkdirSync(join(vendor, "ubo"), { recursive: true });
      mkdirSync(join(dir, name, "scripts"));
      copyFileSync(zip, join(vendor, "ubo", `uBlock0_${/^UBO_VERSION="([^"]+)"/m.exec(scripts[name])[1]}.chromium.zip`));
      copyFileSync(url, script);
      execFileSync("bash", [script], { env: { ...process.env, PYTHONUTF8: "1", UBO_LOCKED: "1", UBO_VENDOR_DIR: vendor }, stdio: ["ignore", "ignore", "pipe"] });
      const js = join(vendor, "ubo/ext/js");
      for (const file of ["start.js", "storage.js", "cachestorage.js"]) execFileSync(process.execPath, ["--check", join(js, file)]);
      const start = readFileSync(join(js, "start.js"), "utf8");
      assert.ok(!start.includes("needEmergencyUpdate") && !start.includes("updateDelay: 2000") && !start.includes("fetchDelay"), `${name}: no 2s update at launch`);
      assert.equal(start.split("updateDelay: µb.hiddenSettings.autoUpdateDelayAfterLaunch * 1000").length, 3, name);
      assert.match(readFileSync(join(js, "storage.js"), "utf8"), /io\.get\('ublock-badlists', \{ favorLocal: true \}\)/, name);
      assert.deepEqual([...new Set(readFileSync(join(js, "storage.js"), "utf8").match(/selfie\/static\w+/g))].sort(), ["selfie/staticArdia3ExtFilteringEngine", "selfie/staticArdia3Main", "selfie/staticArdia3NetFilteringEngine"], name);
      await assertSnapshotCache(readFileSync(join(js, "cachestorage.js"), "utf8"), name);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
