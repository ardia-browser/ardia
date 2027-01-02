import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { gzipSync } from "node:zlib";
import { collectEvents, reportHtml } from "./replay-report.mjs";

const script = fileURLToPath(new URL("./replay.mjs", import.meta.url));
const SESSION = "00000000-0000-4000-8000-000000000001";
const DAY = "2026-12-01";
const MARKUP = "<img src=x onerror=alert(1)>";
const HOSTILE = [`</SCRIPT>${MARKUP}`, `</script>${MARKUP}`, `</ScRiPt\n>${MARKUP}`, `<!--<script>${MARKUP}`, "a\u2028b\u2029c&amp;"];
const event = (timestamp, src = "") => ({ timestamp, type: 3, data: { src } });
const body = (...events) => Buffer.from(JSON.stringify({ events }));

const scripts = (html) => [...html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script[\s/>]/gi)].map(([, attributes, text]) => ({ attributes, text }));

async function report(t, objects) {
  const root = mkdtempSync(join(tmpdir(), "ardia-replay-"));
  const server = createServer((req, res) => {
    req.resume();
    if (req.method === "POST") return void res.end(JSON.stringify({ data: [[DAY, DAY]] }));
    const [day, session, name] = new URL(req.url, "http://localhost").pathname.split("/").filter(Boolean);
    if (day !== DAY || session !== SESSION) return void res.writeHead(404).end();
    if (!name) return void res.end(JSON.stringify({ Entries: Object.keys(objects).map((key) => ({ FullPath: `/buckets/replays/${DAY}/${SESSION}/${key}` })) }));
    res.end(objects[name]);
  }).listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => {
    server.closeAllConnections();
    server.close();
    rmSync(root, { recursive: true, force: true });
  });
  const url = `http://127.0.0.1:${server.address().port}/`;
  const config = join(root, ".config/ardia");
  const cache = join(root, ".cache/ardia/rrweb-player/2.1.6");
  for (const dir of [config, cache]) mkdirSync(dir, { recursive: true });
  writeFileSync(join(config, "telemetry.env"), `CLICKHOUSE_URL=${url}\nCLICKHOUSE_USER=test\nCLICKHOUSE_PASSWORD=test\nREPLAYS_URL=${url}\nREPLAYS_TOKEN=test\n`);
  writeFileSync(join(cache, "dist_rrweb-player.umd.min.cjs"), `globalThis.rrwebPlayer = class { constructor(options) { globalThis.played = options.props.events; } }; globalThis.note = "</SCRIPT><!--";`);
  writeFileSync(join(cache, "dist_style.min.css"), "");
  const child = spawn(process.execPath, [script, SESSION], { env: { ...process.env, HOME: root, USERPROFILE: root, TMPDIR: root, TEMP: root, TMP: root } });
  let out = "";
  let err = "";
  child.stdout.on("data", (part) => (out += part));
  child.stderr.on("data", (part) => (err += part));
  const [status] = await once(child, "close");
  return { status, err, html: status === 0 ? readFileSync(out.trim(), "utf8") : "" };
}

test("recorded text stays data in the report, whatever markup it holds", async (t) => {
  const events = HOSTILE.map((src, at) => event(at, src));
  const { status, err, html } = await report(t, { "1.json": body(...events.slice(0, 2)), "2.json.gz": gzipSync(body(...events.slice(2))) });
  assert.equal(status, 0, err);
  assert.ok(!html.includes(MARKUP));
  const [data, player, start, ...others] = scripts(html);
  assert.deepEqual(others, []);
  assert.match(data.attributes, /id="replay-events" type="application\/json"/);
  assert.doesNotMatch(data.text, /[<>&\u2028\u2029]/);
  const page = {
    window: { innerWidth: 1000 },
    document: { getElementById: (id) => (id === "replay-events" ? { textContent: data.text } : {}) },
  };
  runInNewContext(`${player.text}\n${start.text}`, page);
  assert.equal(JSON.stringify(page.played), JSON.stringify(events));
  assert.equal(page.note, "</SCRIPT><!--");
});

test("the session, the player and its styles can't add markup either", () => {
  const html = reportHtml({ session: `</title>${MARKUP}`, chunks: 1, events: [], js: `"</SCRIPT >${MARKUP}<!--"`, css: `</STYLE>${MARKUP}` });
  assert.equal(scripts(html).length, 3);
  assert.equal(html.match(/<\/style/gi).length, 2);
  assert.equal(html.match(/<\/title/gi).length, 1);
  assert.ok(!html.includes("<!--"));
});

test("a chunk that unpacks to too much never reaches the report", async (t) => {
  const bomb = gzipSync(Buffer.alloc(33 * 1024 * 1024, 32));
  assert.ok(bomb.length < 64 * 1024);
  const { status, err, html } = await report(t, { "2.json.gz": bomb, "1.json": body(event(1)) });
  assert.equal(status, 0, err);
  assert.match(err, /first 1 of 2 chunks/);
  assert.equal(JSON.parse(scripts(html)[0].text).length, 1);
});

test("a plain chunk over the stored limit is refused", async (t) => {
  const { status, err } = await report(t, { "1.json": Buffer.concat([body(event(1)), Buffer.alloc(4 * 1024 * 1024, 32)]) });
  assert.notEqual(status, 0);
  assert.match(err, /1\.json is too large to load/);
});

const collect = (objects, limits) => {
  const files = Object.keys(objects).map((name) => ({ name, gzipped: name.endsWith(".gz") }));
  return collectEvents(files, async ({ name }) => new Response(objects[name]), { stored: 1000, chunk: 1000, session: 1000, events: 10, ...limits });
};

test("loading stops at each limit and keeps what came before it", async () => {
  const one = body(event(1));
  const two = body(event(3), event(2));
  const loads = async (limits, last = { "2.json": two }) => (await collect({ "1.json": one, ...last }, limits)).loaded;
  assert.deepEqual(await collect({ "1.json": one, "2.json": two }), { events: [event(1), event(2), event(3)], loaded: 2 });
  assert.equal(await loads({ stored: two.length }), 2);
  assert.equal(await loads({ stored: two.length - 1 }), 1);
  assert.equal(await loads({ chunk: two.length - 1 }), 1);
  assert.equal(await loads({ chunk: two.length - 1 }, { "2.json.gz": gzipSync(two) }), 1);
  assert.equal(await loads({ session: one.length + two.length }), 2);
  assert.equal(await loads({ session: one.length + two.length - 1 }), 1);
  assert.equal(await loads({ session: one.length + two.length - 1 }, { "2.json.gz": gzipSync(two) }), 1);
  assert.equal(await loads({ session: one.length }, { "2.json.gz": gzipSync(two) }), 1);
  assert.equal(await loads({ events: 3 }), 2);
  assert.equal(await loads({ events: 2 }), 1);
});

test("only a list of recorded events is accepted, and a refusal never repeats the recorded text", async () => {
  const wrong = ["null", "[]", "{}", '{"events":"text"}', '{"events":{"length":1}}', '{"events":[null]}', '{"events":[[]]}', '{"events":["text"]}', '{"events":[{"type":3}]}', '{"events":[{"timestamp":1}]}', '{"events":[{"timestamp":"1","type":3}]}', '{"events":[{"timestamp":1e999,"type":3}]}', '{"events":[{"timestamp":1,"type":"3"}]}', "\u001b[31mtext"];
  for (const text of wrong) await assert.rejects(collect({ "1.json": text }), { message: "replays: 1.json is not a list of recorded events" }, text);
  await assert.rejects(collect({ "1.json.gz": "text" }), { message: "replays: 1.json.gz is not valid gzip" });
});
