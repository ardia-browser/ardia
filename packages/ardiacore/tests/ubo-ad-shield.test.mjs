import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import vm from "node:vm";

import { CHROMIUM, CHROMIUM_MISSING } from "../../../scripts/lib/test-chromium.mjs";
import { OfflineError, patchedUblock, pinnedUblock } from "../../../scripts/lib/ublock-pinned.mjs";
import { dumpDom, dumpEnd, QUIET_CHROME_FLAGS } from "./headless-dom.mjs";

const SCRIPTS = {
  ardiacore: new URL("../scripts/ubo.sh", import.meta.url),
  gpui: new URL("../../../crates/ardia-app/resources/ubo.sh", import.meta.url),
};
const UBO_PATCHES = { ardiacore: "55", gpui: "55" };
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
      CHROMIUM,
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
    assert.match(script, /compiledMagic: 175,/, `${name}: cached lists recompile with the fixes`);
    assert.match(script, /selfieMagic: 176,/, `${name}: the engine selfie is rebuilt with the fixes`);
    assert.match(script, new RegExp(`^UBO_PATCH="${UBO_PATCHES[name]}"$`, "m"), `${name}: vendored copies get re-patched`);
  }
});

test("only uBlock filters gains the Ad-Shield fixes for gumtree.com", () => {
  const { withFixes, fixes } = loadListFixes(scripts.gpui);
  const added = [...fixes.get("ublock-filters")];
  assert.ok(added.some((line) => line.startsWith("gumtree.com##html > ins[style*=\"left:-9999px\"][style*=\"top:-9999px\"]:style(")));
  assert.ok(added.some((line) => line.startsWith("gumtree.com##+js(nostif,")));
  const upstream = "||html-load.com^\ngumtree.com##+js(rmnt, script, /HTMLIFrameElement|JSON\\[|_contentWindow/, excludes, self.__next)";
  const compiled = withFixes(upstream, "ublock-filters");
  assert.ok(compiled.startsWith(`${upstream}\n`), "the list's own rules come first and stay as they were");
  assert.deepEqual(compiled.split("\n").slice(2).filter(Boolean), added);
  for (const other of ["easylist", "user-filters", undefined]) assert.equal(withFixes(upstream, other), upstream);
  assert.equal(withFixes(undefined, "ublock-filters"), undefined);
  assert.ok(added.every((line) => !withFixes(upstream, "easyprivacy").includes(line)));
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

test("Ad-Shield's bait check sees blocking under the generic hides and passes with the fix", { skip: CHROMIUM_MISSING, timeout: 120_000 }, async (t) => {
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

const FILTER_DATA_PAGE_SIZE = 65536;
const PLAIN_UNIT_SLOTS = 4;
const BUCKET_SLOTS = 4;
const LINK_SLOTS = 2;
const BUCKETED_PAIR_SLOTS = 2 * PLAIN_UNIT_SLOTS + BUCKET_SLOTS + 3 * LINK_SLOTS;
const PACKED_FILTERS = ["/abcdefg/a", "/abcdefg/b", "/abcdefg/c", "/qqaaa/x", "/qqbaa/x", "/rrbaa[0-9]/", "/abcdefg[0-9]x/$~image,removeparam=zz", "/abcdefg[0-9]x/$~image"];
const PACKED_PATHS = ["/abcdefg/a", "/abcdefg/b", "/abcdefg/c", "/qqaaa/x", "/rrbaa7/", "/abcdefg5x?zz=1&k=2", "/zyxwvut/y", "/abcdefg/d"];

const typedViews = (value) =>
  ArrayBuffer.isView(value) ? [value] : value instanceof Map ? [...value.values()].flatMap(typedViews) : value instanceof Object ? Object.values(value).flatMap(typedViews) : [];

async function assertPackedSelfie(js, name) {
  const load = (file) => import(pathToFileURL(join(js, `${file}.js`)).href);
  const { default: engine } = await load("static-net-filtering");
  const { FilteringContext } = await load("filtering-context");
  const { CompiledListReader, CompiledListWriter } = await load("static-filtering-io");
  const { AstFilterParser } = await load("static-filtering-parser");
  const { serialize, deserialize } = await load("s14e-serializer");
  const context = new FilteringContext();
  const add = (lines) => {
    const writer = new CompiledListWriter();
    const parser = new AstFilterParser({ maxTokenLength: engine.MAX_TOKEN_LENGTH, trustedSource: true, canFilterResponseBody: true });
    const compiler = engine.createCompiler(parser);
    compiler.start(writer);
    for (const line of lines) {
      parser.parse(line);
      assert.ok(compiler.compile(parser, writer), line);
    }
    compiler.finish(writer);
    parser.finish();
    engine.fromCompiled(new CompiledListReader(writer.toString()));
    engine.freeze();
  };
  const observe = (paths) =>
    paths.map((path) => {
      context.setURL(`https://reader.example${path}`).setType("script").setDocOriginFromURL("https://first.example").setTabOriginFromURL("https://first.example");
      const decision = engine.matchRequest(context);
      const log = decision === 0 ? null : engine.toLogData();
      const modifiers = (engine.matchAndFetchModifiers(context, "removeparam") ?? []).map((modifier) => [modifier.result, modifier.value, modifier.logData()]);
      return [decision, log, modifiers];
    });

  for (const wasm of [false, true]) {
    const label = `${name} ${wasm ? "WASM" : "JS"}`;
    if (wasm) assert.ok(await engine.enableWASM((path) => WebAssembly.compile(readFileSync(`${path}.wasm`)), `${js}/wasm/`), label);
    engine.reset();
    add(PACKED_FILTERS);
    const before = observe(PACKED_PATHS);
    assert.deepEqual(before.map(([decision]) => decision), [1, 1, 1, 1, 1, 1, 0, 0], label);
    assert.deepEqual(before[5][2].map(([, value]) => value), ["zz"], label);

    const saved = engine.toSelfie();
    assert.deepEqual(typedViews(saved).filter((view) => view.byteLength !== view.buffer.byteLength), [], `${label}: the selfie carries no spare buffer`);
    assert.equal(saved.filterData[1], 0, label);
    assert.ok(saved.filterData.length < 4096, label);
    const legacy = structuredClone(saved);
    legacy.filterData[1] = 1;
    assert.equal(engine.fromSelfie(legacy), false, `${label}: a selfie with a lost bucket write is rejected`);
    assert.ok(engine.fromSelfie(deserialize(serialize(saved))), label);
    assert.deepEqual(observe(PACKED_PATHS), before, `${label}: a stored selfie decides and logs the same`);

    const bucketed = ["/zyxwvut/a", "/zyxwvut/b"];
    engine.reset();
    add(bucketed);
    const broken = engine.toSelfie();
    const [bucket] = broken.bitsToBucket.get(0).values();
    assert.equal(broken.filterData[bucket + 2], 2, label);
    const collection = broken.filterData[bucket + 1];
    const head = broken.filterData[collection + 1];
    broken.filterData[collection + 1] = broken.filterData[head + 1];
    assert.equal(engine.fromSelfie(broken), false, `${label}: reject a lost link even when the bucket count survived`);

    for (const [growth, firstLostGap] of [["FilterBucket.create", BUCKET_SLOTS], ["FilterCollection.unshift", BUCKET_SLOTS + LINK_SLOTS]]) {
      const grows = `${label}: filter data growing inside ${growth}`;
      const room = FILTER_DATA_PAGE_SIZE - saved.filterData.length - 2 * PLAIN_UNIT_SLOTS;
      const gap = firstLostGap + ((room - firstLostGap) % 2);
      const pads = (room - gap) % PLAIN_UNIT_SLOTS === 0 ? [] : ["/tuvwxzz/a", "/tuvwxzz/b"];
      const fillCount = (room - gap - (pads.length ? BUCKETED_PAIR_SLOTS : 0)) / PLAIN_UNIT_SLOTS;
      const fills = Array.from({ length: fillCount }, (_, i) => `/qt${String(i).padStart(5, "0")}/x`);
      assert.ok(engine.fromSelfie(structuredClone(saved)), grows);
      const accepted = engine.acceptedCount;
      add([...pads, ...fills, ...bucketed]);
      assert.equal(engine.acceptedCount, accepted + pads.length + fills.length + bucketed.length, grows);
      const appended = [...pads, fills[0], fills.at(-1), ...bucketed];
      const after = observe(appended);
      assert.deepEqual(after.map(([decision]) => decision), appended.map(() => 1), `${grows} keeps every appended filter`);
      assert.deepEqual(observe(PACKED_PATHS), before, grows);

      const grown = structuredClone(engine.toSelfie());
      assert.equal(grown.filterData[1], 0, `${grows} saves no lost bucket write`);
      assert.ok(engine.fromSelfie(grown), grows);
      assert.deepEqual([observe(PACKED_PATHS), observe(appended)], [before, after], `${grows} reloads the same`);
    }
  }
}

const SNAPSHOT_POINTER = "ardiaSnapshotGeneration";
const SNAPSHOT_RECORD = /^cache\/selfie\/static/;

function snapshotRunner(js, name) {
  const read = (file) => readFileSync(join(js, `${file}.js`), "utf8");
  const between = (source, from, to) => {
    const start = source.indexOf(from);
    const end = source.indexOf(to, start);
    assert.ok(start >= 0 && end > start, `${name}: ${from.trim()}`);
    return source.slice(start, end + to.length);
  };
  const cacheSource = read("cachestorage").replace(/^import .*$/gm, "").replace("export default cacheStorage;", "return cacheStorage;");
  const storage = read("storage");
  assert.match(storage, /^import cacheStorage from '\.\/cachestorage\.js';$/m, name);
  const start = read("start");
  const managed = [
    between(storage, "{\n    const loadedListKeys = [];", "        return loadingPromise;\n    };\n}\n"),
    between(storage, "    // As of 2018-05-31:", "µb.selfieManager = { load, create, destroy };\n").replace(/^/, "{\n") + "}\n",
    "let lastVersionInt = 0;\nlet thisVersionInt = 0;",
    between(start, "const onVersionReady = ", "\n};\n"),
    between(start, "const onCacheSettingsReady = ", "\n};\n"),
    between(start, "const ardiaSeedFromPackage = ", "\n};\n"),
    `const readMagicNumbers = () => ${between(start, "cacheStorage.getMagicNumbers()", "onCacheSettingsReady(bin);\n            })")};`,
    "return { ardiaSeedFromPackage, onVersionReady, readMagicNumbers };",
  ].join("\n");
  const s14e = {
    isSerialized: (data) => typeof data === "string" && data.startsWith("packed:"),
    serializeAsync: async (data) => `packed:${JSON.stringify(data)}`,
    deserializeAsync: async (data) => JSON.parse(data.slice("packed:".length)),
  };
  const quiet = () => {};
  const idle = async () => {
    for (let i = 0; i < 40; i++) await new Promise((done) => setImmediate(done));
  };

  function launch(disk, { quitAfter = Infinity, faults = {}, version = "2", selfieMagic = 176, onWrite = quiet, seed } = {}) {
    let writes = 0;
    const write = (apply) => {
      if (writes >= quitAfter) return false;
      writes += 1;
      apply();
      onWrite(writes);
      return true;
    };
    const answer = (value) => new Promise((done) => setImmediate(() => writes < quitAfter && done(value)));
    const each = (keys, apply) => new Promise((done) => setImmediate(() => {
      if (keys.every((key) => write(() => apply(key)))) done();
    }));
    const local = {
      get: (wanted) => answer(Object.fromEntries([...disk.local].filter(([key]) => wanted === null || [wanted].flat().includes(key)))),
      set: async (bin) => faults.overwrite && SNAPSHOT_POINTER in bin ? Promise.reject(new Error("storage.local is read-only")) : each(Object.keys(bin), (key) => disk.local.set(key, bin[key])),
      remove: async (keys) => faults.removal ? Promise.reject(new Error("storage.local is read-only")) : each([keys].flat(), (key) => disk.local.delete(key)),
    };
    let queue = Promise.resolve();
    const transaction = () => {
      const tx = { objectStore: () => table };
      const work = [];
      const request = (result) => {
        const req = {};
        work.push(() => req.onsuccess?.({ target: { result: result() } }));
        return req;
      };
      const table = {
        get: (key) => request(() => structuredClone(disk.idb.get(key))),
        openKeyCursor() {
          const keys = [...disk.idb.keys()];
          const req = {};
          const step = () => req.onsuccess({ target: { result: keys.length ? { key: keys[0], continue: () => (keys.shift(), step()) } : null } });
          work.push(step);
          return req;
        },
        put: (entry) => work.push(() => write(() => disk.idb.set(entry.key, structuredClone(entry)))),
        delete: (key) => work.push(() => write(() => disk.idb.delete(key))),
      };
      queue = queue.then(() => new Promise((done) => setImmediate(() => {
        if (faults.transaction) tx.onabort();
        else if (work.every((run) => run() !== false) && writes < quitAfter) tx.oncomplete();
        done();
      })));
      return tx;
    };
    const indexedDB = {
      open() {
        const req = { error: "down" };
        setImmediate(() => {
          if (faults.open === "error") req.onerror();
          else if (faults.open !== "hangs") req.onsuccess({ target: { result: { transaction } } });
        });
        return req;
      },
    };
    let saveScheduled = false;
    const timer = { off: quiet, offon: () => (saveScheduled = true) };
    const engine = { ext: null, net: null };
    const part = (which) => ({
      toSelfie: () => ({ rev: engine[which] }),
      fromSelfie: (selfie) => ((engine[which] = selfie.rev), true),
      reset: () => (engine[which] = null),
      freeze: quiet,
    });
    const vAPI = {
      app: { version, intFromVersion: Number },
      T0: 0,
      webextFlavor: { env: ["chromium"] },
      alarms: { clear: quiet, create: quiet },
      defer: { create: () => timer, once: () => new Promise((done) => setImmediate(done)) },
      net: { unsuspend: quiet },
      Net: { canSuspend: () => false },
      storage: { ...local, get: (key) => faults.firstRead && key === "version" ? Promise.resolve() : local.get(key) },
    };
    const µb = {
      hiddenSettings: { selfieDelayInSeconds: 3, cacheStorageCompressionThreshold: 65536 },
      systemSettings: { compiledMagic: 175, selfieMagic },
      userSettings: {},
      listMatchesEnvironment: () => false,
      inMemoryFilters: [],
      availableFilterLists: {},
      selectedFilterLists: ["easylist"],
      selfieIsInvalid: false,
      loadRedirectResources: async () => true,
      getAvailableLists: async () => ({ easylist: {} }),
      getCompiledFilterList: async (assetKey) => ({ assetKey, content: disk.local.get("lists") }),
      applyCompiledFilters: (rev) => ((engine.ext = rev), (engine.net = rev)),
    };
    const cache = new Function("s14e", "ubolog", "webext", "µb", "vAPI", "indexedDB", cacheSource)(s14e, quiet, { storage: { local } }, µb, vAPI, indexedDB);
    const io = {
      async remove(pattern) {
        const keys = await cache.keys(new RegExp(pattern.source.replace("^", "^cache\\/")));
        await cache.remove([...keys]);
      },
    };
    const packaged = { "/ardia-seed/storage.json": seed, "/assets/assets.json": { easylist: { content: "filters" } } };
    const fetchPackaged = async (path) => ({ ok: packaged[path] !== undefined, json: async () => structuredClone(packaged[path]) });
    const names = ["fetch", "µb", "vAPI", "io", "cacheStorage", "ubolog", "staticExtFilteringEngine", "staticNetFilteringEngine", "redirectEngine", "staticFilteringReverseLookup", "logger", "broadcast", "filteringBehaviorChanged"];
    const hooks = new Function(...names, managed)(fetchPackaged, µb, vAPI, io, cache, quiet, part("ext"), part("net"), { freeze: quiet, invalidateResourcesSelfie: quiet }, { resetLists: quiet }, { writeOne: quiet }, quiet, quiet);
    const session = {
      cache,
      engine,
      µb,
      writes: () => writes,
      saveScheduled: () => saveScheduled,
      async start() {
        await hooks.ardiaSeedFromPackage();
        await hooks.onVersionReady((await local.get("version")).version ?? "0");
        await hooks.readMagicNumbers();
        session.fromSnapshot = await µb.selfieManager.load();
        if (!session.fromSnapshot) await µb.loadFilterLists();
      },
      async changeLists(rev) {
        await local.set({ lists: rev });
        await µb.loadFilterLists();
      },
    };
    return session;
  }

  const run = async (disk, options, actions) => {
    const session = launch(disk, options);
    session.done = false;
    Promise.resolve(actions(session)).then(() => (session.done = true));
    await idle();
    return session;
  };
  return { launch, run, idle };
}

const freshDisk = (rev = "r1") => ({ local: new Map([["lists", rev]]), idb: new Map() });
const copyDisk = (disk) => ({ local: new Map(disk.local), idb: new Map(disk.idb) });
const snapshotRecords = (disk) => [...disk.idb.keys()].filter((key) => SNAPSHOT_RECORD.test(key));
const fallbackRecords = (disk) => [...disk.local.keys()].filter((key) => SNAPSHOT_RECORD.test(key));
const startAndSave = async (session) => {
  await session.start();
  await session.µb.selfieManager.create();
};

async function assertSnapshotStore(js, name) {
  const { launch, run, idle } = snapshotRunner(js, name);
  const saved = freshDisk();
  await run(saved, {}, startAndSave);

  const assertServes = async (disk, label, expectSnapshot) => {
    const session = await run(disk, {}, (s) => s.start());
    assert.ok(session.done, `${label}: the start finishes`);
    if (expectSnapshot !== undefined) assert.equal(session.fromSnapshot, expectSnapshot, label);
    assert.deepEqual(session.engine, { ext: disk.local.get("lists"), net: disk.local.get("lists") }, `${label}: every part filters with the current lists`);
    if (!session.fromSnapshot) assert.deepEqual([snapshotRecords(disk), disk.local.has(SNAPSHOT_POINTER)], [[], false], `${label}: nothing unusable is left behind`);
  };

  assert.deepEqual(fallbackRecords(saved), [], `${name}: storage.local holds no snapshot`);
  assert.equal(snapshotRecords(saved).length, 3, name);
  await assertServes(copyDisk(saved), `${name}: a saved snapshot`, true);

  const deleted = copyDisk(saved);
  deleted.idb.clear();
  await assertServes(deleted, `${name}: IndexedDB deleted between launches`, false);
  const unpointed = copyDisk(saved);
  unpointed.local.delete(SNAPSHOT_POINTER);
  await assertServes(unpointed, `${name}: records without a pointer`, false);
  const unmarked = copyDisk(unpointed);
  for (const [key, entry] of unmarked.idb) if (SNAPSHOT_RECORD.test(key)) unmarked.idb.set(key, { key, value: { part: entry.value.part } });
  await assertServes(unmarked, `${name}: neither a pointer nor generations`, false);

  const replace = async (session) => {
    await session.start();
    await session.changeLists("r2");
    await session.µb.selfieManager.create();
  };
  const resave = async (session) => {
    await session.start();
    session.engine.ext = session.engine.net = "never published";
    await session.µb.selfieManager.create();
  };
  const editedBeforeReload = (disk) => disk.local.get("lists") === "r2" && disk.local.get(SNAPSHOT_POINTER) === saved.local.get(SNAPSHOT_POINTER);
  let quitsBeforeReload = 0;
  for (const [what, actions] of Object.entries({ replace, resave })) {
    const total = (await run(copyDisk(saved), {}, actions)).writes();
    assert.ok(total >= 4, `${name}: ${what} writes three records and a pointer`);
    for (let quitAfter = 0; quitAfter < total; quitAfter++) {
      const disk = copyDisk(saved);
      await run(disk, { quitAfter }, actions);
      if (editedBeforeReload(disk)) quitsBeforeReload++;
      else await assertServes(disk, `${name}: quit after write ${quitAfter} of a ${what}`);
    }
  }
  assert.equal(quitsBeforeReload, 1, `${name}: the reload's first write drops the snapshot of the filters before the edit`);

  for (let at = 1; at <= 4; at++) {
    const disk = freshDisk();
    let armed = false;
    const session = launch(disk, { onWrite: (n) => armed && n === armed + at && session.µb.selfieManager.destroy() });
    await session.start();
    await idle();
    armed = session.writes();
    await session.µb.selfieManager.create();
    await idle();
    assert.equal(session.µb.selfieIsInvalid, true, `${name}: invalidated at write ${at} of a save`);
    assert.deepEqual([snapshotRecords(disk), disk.local.has(SNAPSHOT_POINTER)], [[], false], `${name}: an invalidation at write ${at} outlives the save it interrupted`);
  }

  const queued = freshDisk();
  await run(queued, {}, ({ cache }) => Promise.all([cache.saveSnapshot([1, 2, 3]), cache.saveSnapshot([4, 5, 6]), cache.invalidateSnapshot()]));
  assert.deepEqual([snapshotRecords(queued), queued.local.has(SNAPSHOT_POINTER)], [[], false], `${name}: an invalidation outlives every save queued before it`);

  for (let ticks = 0, loaded = false; !loaded; ticks++) {
    const { µb } = launch(copyDisk(saved));
    const loading = µb.selfieManager.load().then((usable) => ((loaded = true), usable));
    for (let i = 0; i < ticks; i++) await new Promise((done) => setImmediate(done));
    if (loaded) break;
    µb.selfieManager.destroy();
    assert.equal(await loading, false, `${name}: an invalidation ${ticks} ticks into a load wins`);
    loaded = false;
  }

  for (const faults of [{ open: "error" }, { open: "hangs" }, { transaction: true }]) {
    const disk = freshDisk();
    const label = `${name}: ${JSON.stringify(faults)}`;
    const session = await run(disk, { faults }, startAndSave);
    assert.ok(session.done, `${label} never hangs a start or a save`);
    assert.deepEqual([snapshotRecords(disk).length, fallbackRecords(disk).length], [0, 3], `${label} saves to storage.local`);

    const written = disk.local.get(SNAPSHOT_POINTER);
    const again = await run(disk, { faults }, (s) => s.start());
    assert.deepEqual([again.fromSnapshot, again.engine, disk.local.get(SNAPSHOT_POINTER)], [true, { ext: "r1", net: "r1" }, written], `${label}: the next launch starts from the fallback and doesn't write it again`);

    const recovery = (await run(copyDisk(disk), {}, (s) => s.start())).writes();
    for (let quitAfter = 0; quitAfter <= recovery; quitAfter++) {
      const recovered = copyDisk(disk);
      await run(recovered, { quitAfter }, (s) => s.start());
      await assertServes(recovered, `${label}: recovered, quit after write ${quitAfter}`, true);
      assert.deepEqual([snapshotRecords(recovered).length, fallbackRecords(recovered)], [3, []], `${label}: one copy is left after recovery`);
    }

    const otherBuild = await run(copyDisk(disk), { faults, selfieMagic: 177 }, (s) => s.start());
    assert.equal(otherBuild.fromSnapshot, false, `${label}: a fallback in another build's format is ignored`);
    const mixed = copyDisk(disk);
    mixed.local.set(SNAPSHOT_POINTER, "another generation");
    assert.equal((await run(mixed, { faults }, (s) => s.start())).fromSnapshot, false, `${label}: a fallback the pointer doesn't name is ignored`);

    const edited = copyDisk(disk);
    await run(edited, { faults }, async (s) => (await s.start(), s.changeLists("r2")));
    assert.deepEqual(fallbackRecords(edited), [], `${label}: changed lists drop the fallback`);
    await run(edited, { faults }, startAndSave);
    assert.deepEqual((await run(edited, { faults }, (s) => s.start())).engine, { ext: "r2", net: "r2" }, `${label}: the next fallback holds the changed lists`);
    const kept = copyDisk(disk);
    await run(kept, { faults: { removal: true } }, async (s) => (await s.start(), s.changeLists("r2")));
    assert.equal(fallbackRecords(kept).length, 3, `${label}: the fallback can't be deleted`);
    await assertServes(kept, `${label}: changed lists outlive a fallback that can't be deleted`, false);
  }

  const refused = launch(copyDisk(saved), { faults: { removal: true } });
  refused.µb.selfieManager.destroy();
  assert.ok(refused.saveScheduled(), `${name}: dropped filters are saved again later`);
  await idle();
  assert.equal(await refused.µb.selfieManager.load(), false, `${name}: a pointer that cannot be removed stays invalid for the session`);

  const half = launch(freshDisk());
  let finish;
  half.µb.getCompiledFilterList = (assetKey) => new Promise((done) => (finish = () => done({ assetKey, content: "r1" })));
  const loadingLists = half.µb.loadFilterLists();
  await idle();
  await half.µb.selfieManager.create();
  assert.deepEqual(await half.cache.loadSnapshot(), [], `${name}: half-loaded lists are never saved`);
  finish();
  await loadingLists;
  await half.µb.selfieManager.create();
  assert.equal((await half.cache.loadSnapshot()).length, 3, `${name}: the finished lists are saved`);

  const legacy = freshDisk();
  legacy.local.set("version", "1");
  for (const infix of ["", "Ardia2"]) {
    for (const engine of ["Main", "ExtFilteringEngine", "NetFilteringEngine"]) {
      const key = `cache/selfie/static${infix}${engine}`;
      legacy.local.set(key, 'packed:{"rev":"old"}');
      legacy.idb.set(key, { key, value: { rev: "old" } });
    }
  }
  legacy.idb.set("selfieMagic", { key: "selfieMagic", value: 175 });
  legacy.local.set("selfieMagic", "packed:175");
  const lists = ["cache/user-filters", "cache/compiled/user-filters", "cache/compiled/easylist"];
  for (const key of lists) legacy.local.set(key, "kept");
  const seeded = copyDisk(legacy);
  seeded.idb.clear();
  const rolledBack = copyDisk(saved);
  for (const key of lists) rolledBack.local.set(key, "kept");
  rolledBack.local.set("version", "1");
  rolledBack.local.set("lists", "r2");
  rolledBack.local.set("selfieMagic", "packed:175");
  for (const disk of [legacy, seeded, rolledBack]) disk.local.set("compiledMagic", "packed:175");
  for (const engine of ["Main", "ExtFilteringEngine", "NetFilteringEngine"]) {
    const key = `cache/selfie/staticArdia2${engine}`;
    rolledBack.local.set(key, 'packed:{"rev":"old"}');
    seeded.local.delete(`cache/selfie/static${engine}`);
    seeded.idb.set(key, { key, value: { rev: "old" } });
  }
  const old = (disk) => [...disk.local.keys(), ...disk.idb.keys()].filter((key) => SNAPSHOT_RECORD.test(key) && !key.includes("Ardia3"));
  for (const [layout, before] of Object.entries({ seeded, legacy, rolledBack })) {
    for (const faults of [{}, { removal: true }, { removal: true, overwrite: true }]) {
      const upgrade = (await run(copyDisk(before), { faults }, startAndSave)).writes();
      for (let quitAfter = 0; quitAfter <= upgrade; quitAfter++) {
        const disk = copyDisk(before);
        const label = `${name}: a ${layout} upgrade with ${JSON.stringify(faults)} that quit after write ${quitAfter}`;
        await run(disk, { quitAfter, faults }, startAndSave);
        await run(disk, {}, startAndSave);
        assert.deepEqual(old(disk), [], `${label} leaves no older snapshots`);
        assert.deepEqual(lists.map((key) => disk.local.get(key)), lists.map(() => "kept"), `${label} keeps My filters and the compiled lists`);
        await assertServes(disk, label, true);
      }
    }
    for (const faults of [{ open: "error" }, { open: "hangs" }, { transaction: true }, { removal: true }]) {
      const disk = copyDisk(before);
      const label = `${name}: a ${layout} upgrade that started with ${JSON.stringify(faults)}`;
      for (let launches = 0; launches < 2; launches++) {
        const { fromSnapshot } = await run(disk, { faults }, startAndSave);
        assert.equal(fromSnapshot, launches > 0, `${label} compiles once, not at every launch`);
        if (faults.removal || layout !== "rolledBack") assert.notDeepEqual(old(disk), [], `${label} can't remove everything yet`);
      }
      await run(disk, {}, startAndSave);
      assert.deepEqual([old(disk), snapshotRecords(disk).length], [[], 3], `${label} ends with one snapshot`);
      await assertServes(disk, label, true);
    }
  }

  const newer = copyDisk(saved);
  await run(newer, { version: "3", quitAfter: 2 }, (session) => session.start());
  assert.ok(newer.local.get("version") !== "3" || !newer.local.has(SNAPSHOT_POINTER), `${name}: a new build drops the snapshot before it records its version`);
}

const PACKAGE = {
  env: ["chromium"],
  storage: {
    selectedFilterLists: ["easylist"],
    compiledMagic: "packed:175",
    selfieMagic: "packed:176",
    setting: "packaged",
    "cache/selfie/staticArdia3Main": `packed:${JSON.stringify({ magic: 176, availableFilterLists: { easylist: {} }, builtFrom: { chosen: ["easylist"], missing: [] } })}`,
    "cache/selfie/staticArdia3ExtFilteringEngine": `packed:${JSON.stringify({ rev: "packaged" })}`,
    "cache/selfie/staticArdia3NetFilteringEngine": `packed:${JSON.stringify({ rev: "packaged" })}`,
    version: "2",
  },
};

async function assertPackagedOnce(js, name) {
  const { run } = snapshotRunner(js, name);
  const seed = PACKAGE;
  const start = (session) => session.start();
  const filtering = (rev) => ({ ext: rev, net: rev });
  const starts = async (disk, actions, expected, label) => {
    const session = await run(disk, { seed }, actions);
    assert.deepEqual([session.done, session.fromSnapshot, session.engine], [true, ...expected], label);
  };

  const healthy = freshDisk();
  for (const which of ["first", "second"]) await starts(healthy, start, [true, filtering("packaged")], `${name}: a healthy ${which} start uses the packaged filters`);

  const breakages = [{ overwrite: true }, { overwrite: true, open: "error" }, { overwrite: true, open: "hangs" }, { overwrite: true, transaction: true }];
  for (const broken of breakages) {
    const label = `${name}: a packaged save lost to ${JSON.stringify(broken)}`;
    const healed = freshDisk();
    const faults = { ...broken };
    const first = await run(healed, { seed, faults }, async (s) => {
      await s.start();
      for (const fault of Object.keys(faults)) delete faults[fault];
      if (s.saveScheduled()) await s.µb.selfieManager.create();
    });
    assert.deepEqual([first.done, first.engine], [true, filtering("r1")], `${label}: the first start builds its own filters`);
    await starts(healed, start, [true, filtering("r1")], `${label}: uBlock's own save in the same start is the retry`);

    const disk = freshDisk();
    await run(disk, { seed, faults: broken }, startAndSave);
    disk.local.set("setting", "mine");
    await starts(disk, startAndSave, [false, filtering("r1")], `${label}: the second start builds again`);
    await starts(disk, start, [true, filtering("r1")], `${label}: the third start loads what the second saved`);
    assert.equal(disk.local.get("setting"), "mine", `${label}: changed settings stay`);
  }

  const mine = freshDisk();
  mine.local.set("version", "2").set("setting", "mine");
  const unread = await run(mine, { seed, faults: { firstRead: true } }, start);
  assert.deepEqual([unread.done, unread.engine], [true, filtering("r1")], `${name}: a failed first read still filters`);
  assert.equal(mine.local.get("setting"), "mine", `${name}: a failed first read never replaces the user's settings`);
}

test("both ubo.sh copies patch the pinned uBlock Origin into valid scripts", { timeout: 240_000 }, async (t) => {
  for (const [name, url] of Object.entries(SCRIPTS)) {
    let built;
    try {
      built = await patchedUblock(url);
    } catch (error) {
      if (error instanceof OfflineError) return t.skip(error.message);
      throw error;
    }
    try {
      for (const file of ["start.js", "storage.js", "cachestorage.js", "biditrie.js", "hntrie.js", "static-net-filtering.js", "s14e-serializer.js"]) execFileSync(process.execPath, ["--check", fileURLToPath(new URL(`js/${file}`, built.ext))]);
      const start = readFileSync(new URL("js/start.js", built.ext), "utf8");
      assert.ok(!start.includes("needEmergencyUpdate") && !start.includes("updateDelay: 2000") && !start.includes("fetchDelay"), `${name}: no 2s update at launch`);
      assert.equal(start.split("updateDelay: µb.hiddenSettings.autoUpdateDelayAfterLaunch * 1000").length, 3, name);
      assert.match(readFileSync(new URL("js/storage.js", built.ext), "utf8"), /io\.get\('ublock-badlists', \{ favorLocal: true \}\)/, name);
      await assertPackedSelfie(fileURLToPath(new URL("js", built.ext)), name);
      await assertSnapshotStore(fileURLToPath(new URL("js", built.ext)), name);
      await assertPackagedOnce(fileURLToPath(new URL("js", built.ext)), name);
    } finally {
      built.remove();
    }
  }
});
