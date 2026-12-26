import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import vm from "node:vm";
import { inflateRawSync } from "node:zlib";

import { OfflineError, patchedUblock } from "../../../scripts/lib/ublock-pinned.mjs";

const UBO_SCRIPTS = {
  ardiacore: new URL("../scripts/ubo.sh", import.meta.url),
  gpui: new URL("../../../crates/ardia-app/resources/ubo.sh", import.meta.url),
};
const UBOL_CONVERTER = fileURLToPath(new URL("../../../crates/ardia-app/resources/ubol-webkit.py", import.meta.url));
const ANDROID_LISTS = fileURLToPath(new URL("../../../packages/phone/android/src/main/java/com/ardia/blocking/FilterLists.kt", import.meta.url));

const EASYPRIVACY_WATCH_HISTORY_FIXES = [
  "@@||bifrost-api.hotstar.com^$domain=hotstar.com|jiohotstar.com",
  "@@||t2.hulu.com^$domain=hulu.com",
  "@@||vortex.hulu.com^$domain=hulu.com",
];

const EASYPRIVACY_SAMPLE = [
  "||bifrost-api.hotstar.com^",
  "||hotstar.com/v1/identify",
  "||hotstar.com/v1/track",
  "||logs.hotstar.com^",
  "||t2.hulu.com^",
  "||vortex.hulu.com^",
  "||hulu.com/metricsconfig",
].join("\n");

const CASES = [
  { url: "https://bifrost-api.hotstar.com/v1/events", doc: "https://www.hotstar.com/in/shows/1", allowed: true },
  { url: "https://bifrost-api.hotstar.com/v1/events", doc: "https://www.jiohotstar.com/in/shows/1", allowed: true },
  { url: "https://bifrost-api.hotstar.com/v1/events", doc: "https://thirdparty.example/page", allowed: false },
  { url: "https://www.hotstar.com/v1/identify", doc: "https://www.hotstar.com/in/shows/1", allowed: false },
  { url: "https://www.hotstar.com/v1/track", doc: "https://www.hotstar.com/in/shows/1", allowed: false },
  { url: "https://logs.hotstar.com/event", doc: "https://www.hotstar.com/in/shows/1", allowed: false },
  { url: "https://t2.hulu.com/v1/beacon", doc: "https://www.hulu.com/watch/1", allowed: true },
  { url: "https://vortex.hulu.com/v1/events", doc: "https://www.hulu.com/watch/1", allowed: true },
  { url: "https://t2.hulu.com/v1/beacon", doc: "https://thirdparty.example/page", allowed: false },
  { url: "https://vortex.hulu.com/v1/events", doc: "https://thirdparty.example/page", allowed: false },
  { url: "https://www.hulu.com/metricsconfig", doc: "https://www.hulu.com/watch/1", allowed: false },
];

const listFixesSource = (script) => /^list_fixes = r'''\n([\s\S]*?)^'''$/m.exec(script)?.[1];

function loadUboListFixes(script) {
  const source = listFixesSource(script);
  assert.ok(source, "ubo.sh has the list_fixes block");
  const context = vm.createContext({ µb: {} });
  vm.runInContext(`${source}\nthis.fixes = ardiaListFixes;`, context, { timeout: 5000 });
  return { withFixes: context.µb.ardiaWithListFixes, fixes: context.fixes };
}

function hostMatchesDomainEntry(host, entry) {
  const lowered = host.toLowerCase();
  if (entry.startsWith("*")) {
    const bare = entry.slice(1);
    return lowered === bare || lowered.endsWith(`.${bare}`);
  }
  return lowered === entry;
}

function evaluateWebKitRules(rules, requestUrl, docUrl) {
  const docHost = new URL(docUrl).hostname.toLowerCase();
  const ordered = [...rules].sort((a, b) => a.priority - b.priority || Number(a.exception) - Number(b.exception));
  let blocked = false;
  for (const entry of ordered) {
    const trigger = entry.rule.trigger;
    const regex = new RegExp(trigger["url-filter"], trigger["url-filter-is-case-sensitive"] ? "" : "i");
    if (!regex.test(requestUrl)) continue;
    if (trigger["if-domain"] && !trigger["if-domain"].some((domain) => hostMatchesDomainEntry(docHost, domain))) continue;
    if (trigger["unless-domain"] && trigger["unless-domain"].some((domain) => hostMatchesDomainEntry(docHost, domain))) continue;
    if (entry.rule.action.type === "block") blocked = true;
    else if (entry.rule.action.type === "ignore-previous-rules") blocked = false;
  }
  return blocked;
}

function parsePackedRules(raw) {
  const rules = [];
  for (const line of raw.split("\n")) {
    if (!line) continue;
    const tab = line.indexOf("\t");
    if (tab < 1) continue;
    const tag = line[0];
    if (tag !== "b" && tag !== "a") continue;
    const priority = Number(line.slice(1, tab).split(".")[0]);
    const rule = JSON.parse(line.slice(tab + 1));
    rules.push({ priority, exception: tag === "a", rule });
  }
  return rules;
}

test("uBlock Origin allows Hotstar and Hulu watch-history endpoints on first-party pages while keeping trackers blocked", { timeout: 120_000 }, async (t) => {
  let built;
  try {
    built = await patchedUblock(UBO_SCRIPTS.gpui);
  } catch (error) {
    if (error instanceof OfflineError) return t.skip(error.message);
    throw error;
  }
  try {
    const js = fileURLToPath(new URL("js", built.ext));
    const load = (file) => import(pathToFileURL(join(js, `${file}.js`)).href);
    const { default: engine } = await load("static-net-filtering");
    const { FilteringContext } = await load("filtering-context");
    const { CompiledListReader, CompiledListWriter } = await load("static-filtering-io");
    const { AstFilterParser } = await load("static-filtering-parser");
    const { withFixes } = loadUboListFixes(readFileSync(UBO_SCRIPTS.gpui, "utf8"));

    const compileInto = (rawText) => {
      const writer = new CompiledListWriter();
      const parser = new AstFilterParser({ maxTokenLength: engine.MAX_TOKEN_LENGTH, trustedSource: true });
      const compiler = engine.createCompiler(parser);
      compiler.start(writer);
      for (const line of rawText.split("\n")) {
        if (!line.trim()) continue;
        parser.parse(line);
        assert.ok(compiler.compile(parser, writer), line);
      }
      compiler.finish(writer);
      parser.finish();
      engine.fromCompiled(new CompiledListReader(writer.toString()));
    };

    engine.reset();
    compileInto(withFixes(EASYPRIVACY_SAMPLE, "easyprivacy"));
    engine.freeze();

    const context = new FilteringContext();
    for (const item of CASES) {
      context.setURL(item.url).setType("xmlhttprequest").setDocOriginFromURL(item.doc).setTabOriginFromURL(item.doc);
      const decision = engine.matchRequest(context);
      assert.equal(decision === 1, !item.allowed, `${item.url} from ${item.doc}: expected allowed=${item.allowed}, got decision=${decision}`);
    }

    engine.reset();
    compileInto(withFixes(EASYPRIVACY_SAMPLE, "easyprivacy"));
    compileInto("||bifrost-api.hotstar.com^$important");
    engine.freeze();
    context
      .setURL("https://bifrost-api.hotstar.com/v1/events")
      .setType("xmlhttprequest")
      .setDocOriginFromURL("https://www.hotstar.com/in/shows/1")
      .setTabOriginFromURL("https://www.hotstar.com/in/shows/1");
    assert.equal(engine.matchRequest(context), 1, "a user $important block still overrides the easyprivacy exception");
  } finally {
    built.remove();
  }
});

test("ubol-webkit.py emits scoped easyprivacy allow rules for Hotstar and Hulu watch-history endpoints", () => {
  const dir = mkdtempSync(join(tmpdir(), "ubol-watch-history-"));
  try {
    const ext = join(dir, "ext");
    const out = join(dir, "out");
    mkdirSync(join(ext, "rulesets", "main"), { recursive: true });
    mkdirSync(join(ext, "js", "scripting"), { recursive: true });
    writeFileSync(join(ext, "js", "scripting", "css-procedural-api.js"), "export {};\n");
    writeFileSync(
      join(ext, "rulesets", "ruleset-details.json"),
      JSON.stringify([{ id: "easyprivacy", enabled: true, group: "privacy", name: "EasyPrivacy" }]),
    );
    writeFileSync(
      join(ext, "rulesets", "main", "easyprivacy.json"),
      JSON.stringify([
        { id: 1, priority: 10, action: { type: "block" }, condition: { urlFilter: "||bifrost-api.hotstar.com/" } },
        { id: 2, priority: 10, action: { type: "block" }, condition: { urlFilter: "||hotstar.com/v1/identify" } },
        { id: 3, priority: 10, action: { type: "block" }, condition: { urlFilter: "||hotstar.com/v1/track" } },
        { id: 4, priority: 10, action: { type: "block" }, condition: { urlFilter: "||logs.hotstar.com/" } },
        { id: 5, priority: 10, action: { type: "block" }, condition: { urlFilter: "||t2.hulu.com/" } },
        { id: 6, priority: 10, action: { type: "block" }, condition: { urlFilter: "||vortex.hulu.com/" } },
        { id: 7, priority: 10, action: { type: "block" }, condition: { urlFilter: "||hulu.com/metricsconfig" } },
      ]),
    );

    execFileSync("python3", ["-I", UBOL_CONVERTER, ext, out, "test"], { stdio: "pipe" });
    const raw = inflateRawSync(readFileSync(join(out, "easyprivacy.rules"))).toString("utf8");
    const parsed = parsePackedRules(raw);

    for (const item of CASES) {
      const blocked = evaluateWebKitRules(parsed, item.url, item.doc);
      assert.equal(blocked, !item.allowed, `WebKit ${item.url} from ${item.doc}: expected allowed=${item.allowed}`);
    }

    const withUserImportant = [
      ...parsed,
      {
        priority: 40,
        exception: false,
        rule: {
          action: { type: "block" },
          trigger: { "url-filter": "^[^:]+://+([^:/]+\\.)?bifrost-api\\.hotstar\\.com[^a-zA-Z0-9_.%-]" },
        },
      },
    ];
    assert.equal(
      evaluateWebKitRules(withUserImportant, "https://bifrost-api.hotstar.com/v1/events", "https://www.hotstar.com/in/shows/1"),
      true,
      "a user $important block at priority 40 still overrides the easyprivacy a30 exception",
    );
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("desktop Chromium, WebKit/iPhone, and Android share the exact same scoped easyprivacy watch-history fixes", () => {
  for (const [name, url] of Object.entries(UBO_SCRIPTS)) {
    const { fixes } = loadUboListFixes(readFileSync(url, "utf8"));
    const rules = [...(fixes.get("easyprivacy") ?? [])];
    assert.deepEqual(rules, EASYPRIVACY_WATCH_HISTORY_FIXES, `${name}: ubo.sh easyprivacy fixes`);
    for (const rule of rules) {
      assert.match(rule, /^@@\|\|[a-z0-9.-]+\^\$domain=[a-z0-9.-]+(?:\|[a-z0-9.-]+)*$/, `${name}: ${rule} is host-anchored and domain-scoped`);
    }
  }

  const ubolSource = readFileSync(UBOL_CONVERTER, "utf8");
  const ubolRules = execFileSync(
    "python3",
    [
      "-I",
      "-c",
      `import ast, json, pathlib
tree = ast.parse(pathlib.Path(${JSON.stringify(UBOL_CONVERTER)}).read_text())
fixes = next(ast.literal_eval(node.value) for node in tree.body if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "ARDIA_LIST_FIXES" for t in node.targets))
out = []
for rule in fixes.get("easyprivacy", []):
    assert rule["action"] == {"type": "allow"}
    assert rule["priority"] == 30
    domains = "|".join(rule["condition"]["initiatorDomains"])
    for host in rule["condition"]["requestDomains"]:
        out.append(f"@@||{host}^$domain={domains}")
print(json.dumps(out))`,
    ],
    { encoding: "utf8" },
  );
  assert.deepEqual(JSON.parse(ubolRules), EASYPRIVACY_WATCH_HISTORY_FIXES, "ubol-webkit.py easyprivacy fixes match ubo.sh");
  assert.match(ubolSource, /network\.extend\(ARDIA_LIST_FIXES\.get\(rid, \[\]\)\)/);

  const androidSource = readFileSync(ANDROID_LISTS, "utf8");
  const androidBlock = /LIST_FIXES[\s\S]*?"easyprivacy"\s+to\s+listOf\(([\s\S]*?)\)/.exec(androidSource)?.[1];
  assert.ok(androidBlock, "Android FilterLists.kt defines LIST_FIXES for easyprivacy");
  const androidRules = [...androidBlock.matchAll(/"([^"]+)"/g)].map(([, rule]) => rule.replaceAll("\\$", "$"));
  assert.deepEqual(androidRules, EASYPRIVACY_WATCH_HISTORY_FIXES, "Android easyprivacy fixes match ubo.sh");
});
