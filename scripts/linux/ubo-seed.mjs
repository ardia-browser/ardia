#!/usr/bin/env node
import { existsSync, realpathSync } from "node:fs";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { launchArdia } from "./lib/ardia.mjs";
import { connectCdp, evaluate } from "./lib/cdp.mjs";
import { until } from "./lib/util.mjs";

const USAGE = `usage: node scripts/linux/ubo-seed.mjs --chrome FILE --ui DIR --blocker DIR [--timeout-ms N]

Seeds the packaged uBlock Origin so a new profile filters from its first page.
Starts chrome on a scratch profile with the blocker in DIR, waits for uBlock
Origin to fetch and compile its default lists (from the packaged copies when
offline) and save its engine, and writes that storage to
DIR/ardia-seed/storage.json. DIR/js/start.js is patched to load the
seed into an empty profile when the profile's languages select no list the seed
lacks. Run it on the staged copy package.py makes, never on the vendor copy.

  --chrome FILE     the engine's chrome executable
  --ui DIR          the shell UI bundle
  --blocker DIR     the staged uBlock Origin directory to seed
  --timeout-ms N    deadline for uBlock Origin to save its engine (default 240000)`;

export const SEED_PATH = "ardia-seed/storage.json";
const COMPONENTS = ["Main", "NetFilteringEngine", "ExtFilteringEngine"];
const INDEXED_SNAPSHOT_KEYS = COMPONENTS.map((component) => `cache/selfie/staticArdia3${component}`);

export function selfieKeys(storageSource) {
  const keys = [...storageSource.matchAll(/\bio\.toCache\('(selfie\/static[\w/-]+)',/g)].map(([, key]) => `cache/${key}`);
  return COMPONENTS.map((component) => {
    const matches = keys.filter((key) => key.endsWith(component));
    if (matches.length !== 1) throw new Error(`js/storage.js must save exactly one selfie key for ${component}`);
    return matches[0];
  });
}

const SERIALIZED = /^UOSC(?:\/lz4)?_\d+ ./s;
const POINTER = /^cache\/selfie\/[^#]+#/;

export function snapshotProblem(key, value) {
  if (typeof value !== "string" || !value) return `no ${key}`;
  if (SERIALIZED.test(value)) return null;
  if (value.startsWith(`${key}#`)) return `a pointer without its record in ${key}`;
  if (POINTER.test(value)) return `another snapshot's pointer in ${key}`;
  return `no serialized snapshot in ${key}`;
}

const registered = (registry, keys) => keys.every((key) => registry.includes(key.slice("cache/".length)));

export function captureProblems({ local, snapshots, settled, registry }, keys) {
  const problems = settled ? [] : ["uBlock Origin rewrote a snapshot during the capture"];
  if (!registered(registry, keys)) problems.push("uBlock Origin has not registered every snapshot");
  for (const key of keys) if (typeof snapshots[key] !== "string") problems.push(snapshotProblem(key, local[key]) ?? `an unreadable ${key}`);
  return problems;
}

const START_ANCHOR = "µb.isReadyPromise = (async function start() {\n    try {\n";
const SEED_LOADER = `const ardiaSeedFromPackage = async ( ) => {
    try {
        const stored = await vAPI.storage.get('version');
        if ( stored instanceof Object && stored.version !== undefined ) { return; }
        const response = await fetch('/${SEED_PATH}').catch(( ) => undefined);
        if ( response === undefined || response.ok !== true ) { return; }
        const seed = await response.json();
        if ( seed instanceof Object === false || seed.storage instanceof Object === false ) { return; }
        if ( seed.storage.version !== vAPI.app.version ) { return; }
        const selected = seed.storage.selectedFilterLists;
        if ( Array.isArray(selected) === false ) { return; }
        const assets = await fetch('/assets/assets.json').then(r => r.json());
        for ( const [ key, list ] of Object.entries(assets) ) {
            if ( list.content !== 'filters' || list.off !== true ) { continue; }
            if ( µb.listMatchesEnvironment(list) && selected.includes(key) === false ) { return; }
        }
        const snapshotKeys = ${JSON.stringify(INDEXED_SNAPSHOT_KEYS)};
        if ( snapshotKeys.some(key => Object.hasOwn(seed.storage, key)) ) {
            const s14e = await import('./s14e-serializer.js');
            const snapshots = {};
            for ( const key of snapshotKeys ) {
                const snapshot = s14e.isSerialized(seed.storage[key]) && await s14e.deserializeAsync(seed.storage[key]);
                if ( snapshot instanceof Object === false ) { return; }
                snapshots[key] = snapshot;
                delete seed.storage[key];
            }
            await cacheStorage.set(snapshots);
        }
        await vAPI.storage.set(seed.storage);
        ubolog(\`Storage seeded from the package \${Date.now()-vAPI.T0} ms after launch\`);
    } catch (reason) {
        ubolog(reason);
    }
};

`;

export function patchStart(source) {
  if (source.includes("const ardiaSeedFromPackage = ")) throw new Error("js/start.js already loads a package seed");
  if (source.split(START_ANCHOR).length !== 2) throw new Error("js/start.js no longer has exactly one start sequence to patch");
  return source.replace(START_ANCHOR, `${SEED_LOADER}${START_ANCHOR}        await ardiaSeedFromPackage();\n`);
}

export function defaultLists(assets) {
  return ["user-filters", ...Object.entries(assets).filter(([, list]) => list.content === "filters" && list.off !== true).map(([key]) => key)];
}

export function seedProblems(storage, assets, keys) {
  const problems = [];
  if (typeof storage.version !== "string" || !storage.version) problems.push("no version");
  problems.push(...keys.map((key) => snapshotProblem(key, storage[key])).filter(Boolean));
  const selected = storage.selectedFilterLists;
  if (!Array.isArray(selected)) problems.push("no selectedFilterLists");
  else {
    const wanted = new Set(defaultLists(assets));
    const extra = selected.filter((key) => !wanted.has(key));
    const missing = [...wanted].filter((key) => !selected.includes(key));
    if (extra.length) problems.push(`selects lists beyond the defaults: ${extra.join(", ")}`);
    if (missing.length) problems.push(`misses default lists: ${missing.join(", ")}`);
  }
  return problems;
}

export function seedStorage(storage, assets) {
  const lists = new Set(Object.entries(assets).filter(([, list]) => list.content === "filters").map(([key]) => key));
  const kept = {};
  for (const [key, value] of Object.entries(storage)) {
    if (key.startsWith("ardia")) continue;
    if (key.startsWith("cache/compiled/")) continue;
    if (key.startsWith("cache/") && lists.has(key.slice("cache/".length))) continue;
    kept[key] = value;
  }
  return kept;
}

const captureFor = (keys, full = false) => `(async () => {
  const keys = ${JSON.stringify(keys)};
  const s14e = await import("/js/s14e-serializer.js");
  const local = await chrome.storage.local.get(${full ? "null" : '["assetCacheRegistry", "version", ...keys]'});
  const registry = Object.keys(await s14e.deserializeAsync(local.assetCacheRegistry) ?? {});
  if (!${full}) return JSON.stringify({
    registry, version: local.version, selfie: keys.map((key) => typeof local[key] === "string" ? [local[key].length, local[key].slice(0, 128)] : [0]),
  });
  const [{ default: cacheStorage }, { default: { hiddenSettings } }] = await Promise.all([import("/js/cachestorage.js"), import("/js/background.js")]);
  const found = (await cacheStorage.get(keys)) ?? {};
  const options = { compress: hiddenSettings.cacheStorageCompression, compressThreshold: hiddenSettings.cacheStorageCompressionThreshold, multithreaded: hiddenSettings.cacheStorageMultithread };
  const snapshots = {};
  for (const key of keys) if (found[key] instanceof Object) snapshots[key] = await s14e.serializeAsync(found[key], options);
  const after = await chrome.storage.local.get(keys);
  return JSON.stringify({ local, snapshots, registry, settled: keys.every((key) => after[key] === local[key]) });
})()`;

async function blockerStorage(app, expression) {
  const target = (await app.targets()).find((t) => t.url.startsWith("chrome-extension://") && t.url.endsWith("/background.html"));
  if (!target) return null;
  const session = await connectCdp(target.webSocketDebuggerUrl, { commandTimeout: 120000 }).catch(() => null);
  if (!session) return null;
  try {
    return await evaluate(session, expression, { timeout: 120000, userGesture: false }).then((text) => JSON.parse(text));
  } finally {
    await session.close().catch(() => {});
  }
}

const saved = (summary, keys) => !!summary && registered(summary.registry, keys) && summary.selfie.every(([length]) => length > 0);
const sameSummary = (a, b) => JSON.stringify(a) === JSON.stringify(b);

export async function seed({ chrome, ui, blocker, timeoutMs = 240000, log = console.error }) {
  const startPath = join(blocker, "js/start.js");
  const assets = JSON.parse(await readFile(join(blocker, "assets/assets.json"), "utf8"));
  const keys = selfieKeys(await readFile(join(blocker, "js/storage.js"), "utf8"));
  const summary = captureFor(keys);
  await writeFile(startPath, patchStart(await readFile(startPath, "utf8")));
  await rm(join(blocker, "ardia-seed"), { recursive: true, force: true });
  const scratch = await mkdtemp(join(tmpdir(), "ardia-ubo-seed-"));
  const started = Date.now();
  let app;
  try {
    app = await launchArdia({
      executable: chrome,
      uiDir: ui,
      scratch,
      extensions: true,
      label: "ubo-seed",
      startTimeout: 60000,
      env: { LANG: "en_US.UTF-8", LANGUAGE: "en_US:en", LC_ALL: "en_US.UTF-8" },
      extraArgs: [`--ardia-content-blocker-dir=${blocker}`, "--lang=en-US"],
    });
    let last = null;
    let stable = 0;
    await until(async () => {
      const now = await blockerStorage(app, summary).catch(() => null);
      stable = saved(now, keys) && sameSummary(now, last) ? stable + 1 : 0;
      last = now;
      return stable >= 2;
    }, { timeout: timeoutMs, interval: 1000, label: "uBlock Origin to save its engine", abort: () => app.exitReason() });
    const captured = await blockerStorage(app, captureFor(keys, true));
    if (!captured) throw new Error("could not read uBlock Origin's storage");
    const storage = { ...captured.local, ...captured.snapshots };
    const problems = [...new Set([...captureProblems(captured, keys), ...seedProblems(storage, assets, keys)])];
    if (problems.length) throw new Error(`the seed is not the default list selection: ${problems.join("; ")}`);
    const kept = seedStorage(storage, assets);
    await mkdir(join(blocker, "ardia-seed"), { recursive: true });
    const text = JSON.stringify({ storage: kept });
    await writeFile(join(blocker, SEED_PATH), text);
    log(`ubo-seed: ${Object.keys(kept).length} keys, ${text.length} bytes, uBlock Origin ${storage.version}, ${Date.now() - started} ms`);
    return join(blocker, SEED_PATH);
  } finally {
    await app?.close().catch(() => {});
    await rm(scratch, { recursive: true, force: true }).catch(() => {});
  }
}

function parse(argv) {
  const options = {};
  for (let i = 0; i < argv.length; i++) {
    const name = argv[i];
    if (name === "-h" || name === "--help") return { help: true };
    const value = argv[++i];
    if (value === undefined) throw new Error(`${name} needs a value`);
    if (name === "--chrome") options.chrome = resolve(value);
    else if (name === "--ui") options.ui = resolve(value);
    else if (name === "--blocker") options.blocker = resolve(value);
    else if (name === "--timeout-ms") options.timeoutMs = Number(value);
    else throw new Error(`unknown option ${name}`);
  }
  if (!options.chrome || !options.ui || !options.blocker) throw new Error("--chrome, --ui and --blocker are required");
  if (options.timeoutMs !== undefined && !(options.timeoutMs > 0)) throw new Error("--timeout-ms must be a positive number");
  return options;
}

if (process.argv[1] && existsSync(process.argv[1]) && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let options;
  try {
    options = parse(process.argv.slice(2));
  } catch (error) {
    console.error(`${error.message}\n${USAGE}`);
    process.exit(64);
  }
  if (options.help) {
    console.log(USAGE);
    process.exit(0);
  }
  try {
    console.log(await seed(options));
    process.exit(0);
  } catch (error) {
    console.error(`ubo-seed: ${error.message}`);
    process.exit(1);
  }
}
