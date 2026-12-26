import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

import { OfflineError, patchedUblock } from "../../../scripts/lib/ublock-pinned.mjs";

const SCRIPTS = {
  ardiacore: new URL("../scripts/ubo.sh", import.meta.url),
  gpui: new URL("../../../crates/ardia-app/resources/ubo.sh", import.meta.url),
};

const ghdocBlockOf = (script) => /^ghdoc_table = r'''\n([\s\S]*?)^'''$/m.exec(script)?.[1];
const uboPatchOf = (script) => /^UBO_PATCH="(\d+)"/m.exec(script)?.[1];

function loadGhdoc(script, { fetchImpl, cached, staticNetFilteringEngine, sfp, CompiledListWriter } = {}) {
  const rawSource = ghdocBlockOf(script);
  assert.ok(rawSource, "ubo.sh has the ghdoc_table block");
  const source = rawSource.replace(
    "const ardiaGhDocMagic = 'ghdoc1';",
    `const ardiaGhDocMagic = 'ghdoc1-${uboPatchOf(script)}';`,
  );
  const written = [];
  const io = {
    async fromCache(key) {
      return cached?.[key];
    },
    async toCache(key, value) {
      written.push({ key, value });
    },
  };
  const vAPI = {
    getURL: (rel) => `chrome-extension://test/${rel}`,
    webextFlavor: { env: [] },
  };
  const µb = {
    availableFilterLists: {
      "urlhaus-1": { off: false, entryCount: 3000, entryUsedCount: 3000 },
    },
  };
  const context = vm.createContext({
    µb,
    io,
    vAPI,
    fetch: fetchImpl ?? (async () => ({ ok: false })),
    Uint32Array,
    Uint8Array,
    Promise,
    Number,
    Math,
    String,
    Set,
    Array,
    staticNetFilteringEngine,
    sfp,
    CompiledListWriter,
    getTrustedTokens: () => new Set(["trusted"]),
  });
  vm.runInContext(source, context, { timeout: 5000 });
  return { µb, written };
}

const scripts = Object.fromEntries(Object.entries(SCRIPTS).map(([name, url]) => [name, readFileSync(url, "utf8")]));

test("both ubo.sh copies ship the same URLhaus GitHub document table patch", () => {
  assert.equal(ghdocBlockOf(scripts.gpui), ghdocBlockOf(scripts.ardiacore));
  for (const [name, script] of Object.entries(scripts)) {
    assert.match(script, /def prebuild_urlhaus\(\):/, name);
    assert.match(script, /await µb\.ardiaGhDocRestore\(\);/, name);
    assert.match(script, /µb\.ardiaGhDocTest\(fctxt\.url\)/, name);
    assert.match(script, /µb\.loadFilterLists\(\)\.then\(\( \) => µb\.ardiaGhDocRestore\(\)\)/, name);
    assert.ok(script.includes("const ardiaGhDocMagic = 'ghdoc1-%s';\" % (sys.argv[3] if len(sys.argv) > 3 else '0')"), name);
    assert.match(script, /this\.ardiaBadFilterLines = new Set\(\);/, name);
    assert.match(script, /this\.ardiaBadFilterGen = \(this\.ardiaBadFilterGen \| 0\) \+ 1;/, name);
    assert.match(script, /ardiaBadFilterLines: Array\.from\(this\.ardiaBadFilterLines \|\| \[\]\)/, name);
    assert.ok(script.includes("this.ardiaBadFilterLines = new Set(selfie.ardiaBadFilterLines);"), name);
  }
});

test("dynamic extraction compacts GitHub document rules and preserves all other filters", () => {
  const { µb, written } = loadGhdoc(scripts.gpui);
  const raw = [
    "! Title: Malicious URL Blocklist",
    "||github.com/MalwareUser/BadRepo/raw/main/drop.exe^$document",
    "||raw.githubusercontent.com/MalwareUser/BadRepo/main/payload.zip^$document",
    "||github.com/MalwareUser/BadRepo/raw/main/drop.exe^$document",
    "||github.com/Wildcard*/repo^$document",
    "||github.com/Sub^Path^$document",
    "@@||github.com/MalwareUser/BadRepo/raw/main/drop.exe^$document",
    "||evil.example/malware.exe^$document",
  ].join("\n");

  const kept = µb.ardiaGhDocCompile(raw, "urlhaus-1");
  assert.equal(µb.ardiaGhDoc.count, 2);
  assert.equal(µb.ardiaGhDoc.table.length, 8);
  assert.equal(written.length, 1);
  assert.equal(written[0].key, "compiled/ardia-ghdoc-urlhaus-1");
  assert.equal(written[0].value.count, 2);
  assert.ok(!kept.includes("/drop.exe^$document\n||raw.githubusercontent.com"));
  assert.ok(kept.includes("||github.com/Wildcard*/repo^$document"));
  assert.ok(kept.includes("||github.com/Sub^Path^$document"));
  assert.ok(kept.includes("@@||github.com/MalwareUser/BadRepo/raw/main/drop.exe^$document"));
  assert.ok(kept.includes("||evil.example/malware.exe^$document"));
  assert.equal(µb.ardiaGhDocCompile(raw, "easylist"), raw);
});

test("URL matching respects case folding, subdomains, separators, ports, and off state", () => {
  const { µb } = loadGhdoc(scripts.gpui);
  µb.ardiaGhDocExtract([
    "||github.com/BadActor/Kit/blob/main/run.sh^$document",
    "||raw.githubusercontent.com/BadActor/Kit/main/bin.dat^$document",
  ].join("\n"));

  assert.equal(
    µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh"),
    "||github.com/badactor/kit/blob/main/run.sh^$document",
  );
  assert.equal(
    µb.ardiaGhDocTest("HTTP://GITHUB.COM/BADACTOR/KIT/BLOB/MAIN/RUN.SH?download=1#top"),
    "||github.com/badactor/kit/blob/main/run.sh^$document",
  );
  assert.equal(
    µb.ardiaGhDocTest("https://gist.github.com/BadActor/Kit/blob/main/run.sh/extra"),
    "||github.com/badactor/kit/blob/main/run.sh^$document",
  );
  assert.equal(
    µb.ardiaGhDocTest("https://raw.githubusercontent.com/BadActor/Kit/main/bin.dat"),
    "||raw.githubusercontent.com/badactor/kit/main/bin.dat^$document",
  );

  assert.equal(µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh.txt"), "");
  assert.equal(µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh-old"), "");
  assert.equal(µb.ardiaGhDocTest("https://github.com:443/BadActor/Kit/blob/main/run.sh"), "");
  assert.equal(µb.ardiaGhDocTest("https://user@github.com/BadActor/Kit/blob/main/run.sh"), "");
  assert.equal(µb.ardiaGhDocTest("https://github.com.evil.example/BadActor/Kit/blob/main/run.sh"), "");
  assert.equal(µb.ardiaGhDocTest("https://notgithub.com/BadActor/Kit/blob/main/run.sh"), "");
  assert.equal(µb.ardiaGhDocTest("https://github.com/torvalds/linux"), "");

  µb.availableFilterLists["urlhaus-1"].off = true;
  assert.equal(µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh"), "");
  µb.ardiaGhDocSyncCounts();
  assert.equal(µb.ardiaGhDoc, null);
});

test("restore validates cached tables, falls back to prebuilt binary, and syncs counts once", async () => {
  const { µb: donor } = loadGhdoc(scripts.gpui);
  donor.ardiaGhDocExtract("||github.com/Bad/One^$document\n||github.com/Bad/Two^$document");
  const validBin = donor.ardiaGhDoc.table.buffer.slice(0);

  const { µb } = loadGhdoc(scripts.gpui, {
    cached: {
      "compiled/ardia-ghdoc-urlhaus-1": { magic: "ghdoc1", table: new Uint32Array(4), count: 999 },
    },
    fetchImpl: async () => ({ ok: true, arrayBuffer: async () => validBin }),
  });

  await µb.ardiaGhDocRestore();
  assert.equal(µb.ardiaGhDoc.count, 2);
  assert.equal(µb.availableFilterLists["urlhaus-1"].entryCount, 3002);
  assert.equal(µb.availableFilterLists["urlhaus-1"].entryUsedCount, 3002);

  µb.ardiaGhDocSyncCounts();
  assert.equal(µb.availableFilterLists["urlhaus-1"].entryCount, 3002);
});

test("patched uBlock Origin prebuilds ardia-ghdoc.bin and matches bundled GitHub rules", async (t) => {
  let built;
  try {
    built = await patchedUblock(SCRIPTS.gpui);
  } catch (error) {
    if (error instanceof OfflineError) return t.skip(error.message);
    throw error;
  }
  try {
    const binPath = new URL("assets/thirdparties/urlhaus-filter/ardia-ghdoc.bin", built.ext);
    const txtPath = new URL("assets/thirdparties/urlhaus-filter/urlhaus-filter-online.txt", built.ext);
    assert.equal(existsSync(binPath), true, "ardia-ghdoc.bin is generated");
    const bin = readFileSync(binPath);
    assert.equal(bin.byteLength % 16, 0, "table is 16-byte aligned");
    const count = bin.byteLength / 16;
    assert.ok(count > 100_000, `expected >100k prebuilt GitHub rules, got ${count}`);
    const txt = readFileSync(txtPath, "utf8");
    assert.ok(txt.startsWith("! ardia-ghdoc: prebuilt\n"), "urlhaus text is marked prebuilt");
    assert.ok(!txt.includes("\n||github.com/"), "standard github.com $document rules moved to binary table");

    const { µb } = loadGhdoc(scripts.gpui, {
      fetchImpl: async () => ({
        ok: true,
        arrayBuffer: async () => bin.buffer.slice(bin.byteOffset, bin.byteOffset + bin.byteLength),
      }),
    });
    await µb.ardiaGhDocRestore();
    assert.equal(µb.ardiaGhDoc.count, count);
    assert.equal(µb.ardiaGhDocTest("https://github.com/torvalds/linux"), "");
  } finally {
    built.remove();
  }
});

test("an authoritative empty extraction persists, and a bundled recompile replaces a live table", async () => {
  const { µb, written } = loadGhdoc(scripts.gpui);
  µb.ardiaGhDocCompile("! Title: refreshed list\n||example.com/ad.js^$document", "urlhaus-1");
  assert.equal(µb.ardiaGhDoc.count, 0);
  assert.equal(written.length, 1);
  assert.equal(written[0].value.count, 0);
  assert.equal(written[0].value.table.length, 0);

  const magic = `ghdoc1-${uboPatchOf(scripts.gpui)}`;
  const { µb: restored } = loadGhdoc(scripts.gpui, {
    cached: { "compiled/ardia-ghdoc-urlhaus-1": { magic, table: new Uint32Array(0), count: 0 } },
    fetchImpl: async () => ({ ok: false }),
  });
  await restored.ardiaGhDocRestore();
  assert.equal(restored.ardiaGhDoc.count, 0);

  const { µb: donor } = loadGhdoc(scripts.gpui);
  donor.ardiaGhDocExtract("||github.com/Bad/One^$document");
  const validBin = donor.ardiaGhDoc.table.buffer.slice(0);
  const { µb: live } = loadGhdoc(scripts.gpui, {
    fetchImpl: async () => ({ ok: true, arrayBuffer: async () => validBin }),
  });
  live.ardiaGhDocExtract("||github.com/Live/Only^$document");
  assert.equal(live.ardiaGhDoc.count, 1);
  assert.equal(live.ardiaGhDocTest("https://github.com/Bad/One"), "");
  live.ardiaGhDocCompile("! ardia-ghdoc: prebuilt\n! Title: urlhaus\n", "urlhaus-1");
  await new Promise((resolve) => setTimeout(resolve, 0));
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(live.ardiaGhDoc.count, 1);
  assert.equal(live.ardiaGhDocTest("https://github.com/Bad/One"), "||github.com/bad/one^$document");
});

test("a $badfilter rule cancels its compacted URLhaus rule through the compiled BAD probe", async () => {
  const badRule = "||github.com/badactor/kit/blob/main/run.sh^$document,badfilter";
  class AstFilterParser {
    constructor() {}
    parse(line) { this.raw = line; }
    isFilter() { return true; }
    isNetworkFilter() { return true; }
    finish() {}
  }
  class Writer {
    constructor() { this.blocks = new Map(); }
    select(id) {
      if (this.blocks.has(id) === false) this.blocks.set(id, []);
      this.block = this.blocks.get(id);
    }
    push(args) { this.block.push(JSON.stringify(args)); }
  }
  const staticNetFilteringEngine = {
    ardiaBadFilterLines: new Set([JSON.stringify([badRule])]),
    MAX_TOKEN_LENGTH: 128,
    createCompiler() {
      return {
        start() {},
        finish() {},
        compile(parser, writer) {
          writer.select("NETWORK_FILTERS:BAD");
          writer.push([parser.raw]);
        },
      };
    },
  };
  const { µb } = loadGhdoc(scripts.gpui, {
    staticNetFilteringEngine,
    sfp: { AstFilterParser },
    CompiledListWriter: Writer,
  });
  µb.ardiaGhDocExtract([
    "||github.com/BadActor/Kit/blob/main/run.sh^$document",
    "||github.com/BadActor/Kit/blob/main/safe.sh^$document",
  ].join("\n"));
  assert.equal(µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh"), "");
  assert.equal(
    µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/safe.sh"),
    "||github.com/badactor/kit/blob/main/safe.sh^$document",
  );
  staticNetFilteringEngine.ardiaBadFilterLines.clear();
  await µb.ardiaGhDocRestore();
  assert.equal(
    µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh"),
    "||github.com/badactor/kit/blob/main/run.sh^$document",
  );
  staticNetFilteringEngine.ardiaBadFilterLines.add(JSON.stringify([badRule]));
  staticNetFilteringEngine.ardiaBadFilterGen = (staticNetFilteringEngine.ardiaBadFilterGen | 0) + 1;
  await µb.ardiaGhDocRestore();
  assert.equal(µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh"), "");
  staticNetFilteringEngine.ardiaBadFilterLines = new Set();
  staticNetFilteringEngine.ardiaBadFilterGen = (staticNetFilteringEngine.ardiaBadFilterGen | 0) + 1;
  assert.equal(
    µb.ardiaGhDocTest("https://github.com/BadActor/Kit/blob/main/run.sh"),
    "||github.com/badactor/kit/blob/main/run.sh^$document",
  );
});

test("a stale bundled load cannot overwrite a newer live extraction", async () => {
  const { µb: donor } = loadGhdoc(scripts.gpui);
  donor.ardiaGhDocExtract("||github.com/Bad/One^$document");
  const validBin = donor.ardiaGhDoc.table.buffer.slice(0);
  let release;
  const gate = new Promise((resolve) => { release = resolve; });
  const { µb } = loadGhdoc(scripts.gpui, {
    fetchImpl: async () => {
      await gate;
      return { ok: true, arrayBuffer: async () => validBin };
    },
  });
  const pending = µb.ardiaGhDocLoadPrebuilt();
  await new Promise((resolve) => setTimeout(resolve, 0));
  µb.ardiaGhDocExtract("||github.com/Live/Only^$document");
  release();
  assert.equal(await pending, false);
  assert.equal(µb.ardiaGhDoc.count, 1);
  assert.equal(
    µb.ardiaGhDocTest("https://github.com/Live/Only"),
    "||github.com/live/only^$document",
  );
  assert.equal(µb.ardiaGhDocTest("https://github.com/Bad/One"), "");
});

test("a restore waits for the bundled table and the bundled table replaces the saved live one", async () => {
  const { µb: donor } = loadGhdoc(scripts.gpui);
  donor.ardiaGhDocExtract("||github.com/Bad/One^$document");
  const bin = donor.ardiaGhDoc.table.buffer.slice(0);
  const stale = { magic: `ghdoc1-${uboPatchOf(scripts.gpui)}`, table: new Uint32Array([1, 2, 3, 4]), count: 1 };
  let arrive;
  const { µb, written } = loadGhdoc(scripts.gpui, {
    cached: { "compiled/ardia-ghdoc-urlhaus-1": stale },
    fetchImpl: () => new Promise((resolve) => { arrive = resolve; }),
  });
  µb.ardiaGhDocExtract("! ardia-ghdoc: prebuilt\n");
  const restored = µb.ardiaGhDocRestore();
  await new Promise((resolve) => setImmediate(resolve));
  arrive({ ok: true, arrayBuffer: async () => bin });
  await restored;
  assert.equal(µb.ardiaGhDocTest("https://github.com/Bad/One"), "||github.com/bad/one^$document");
  assert.equal(written.at(-1).value.table.join(), new Uint32Array(bin).join());
});
