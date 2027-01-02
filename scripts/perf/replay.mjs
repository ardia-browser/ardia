#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { REPLAY_OBJECT, REPLAY_SESSION } from "../../apps/site/src/data/telemetry.ts";
import { clickhouse, telemetryEnv } from "../dev/telemetry-env.mjs";
import { collectEvents, reportHtml } from "./replay-report.mjs";

const PLAYER_VERSION = "2.1.6";
const PLAYER_FILES = { js: "dist/rrweb-player.umd.min.cjs", css: "dist/style.min.css" };

const args = process.argv.slice(2);
if (args[0] === "--list") {
  const days = Math.max(1, Number(args[1] ?? 2) || 2);
  const rows = await clickhouse(
    `SELECT session_id, toString(start), duration_s, chunks, pages, clicks, device_type, os, browser, country, first_url
     FROM telemetry.replay_sessions WHERE day >= today() - ${days} ORDER BY start DESC LIMIT 200`,
  );
  console.log(["session", "start (UTC)", "secs", "chunks", "pages", "clicks", "device", "os", "browser", "country", "first page"].join("\t"));
  for (const row of rows) console.log(row.join("\t"));
  process.exit(0);
}

const session = (args.find((a) => !a.startsWith("--")) ?? "").toLowerCase();
if (!REPLAY_SESSION.test(session)) {
  console.error("usage: node scripts/perf/replay.mjs <session-id> [--open]   |   node scripts/perf/replay.mjs --list [days]");
  process.exit(2);
}

const env = telemetryEnv();
const auth = { Authorization: `Bearer ${env.REPLAYS_TOKEN}` };

const [[first, last] = []] = await clickhouse(
  `SELECT toString(min(toDate(timestamp))), toString(max(toDate(timestamp))) FROM telemetry.events WHERE event = '$replay_chunk' AND session_id = '${session}'`,
);
const days = new Set();
const start = new Date(`${first && first !== "1970-01-01" ? first : new Date().toISOString().slice(0, 10)}T00:00:00Z`);
const end = new Date(`${last && last !== "1970-01-01" ? last : start.toISOString().slice(0, 10)}T00:00:00Z`);
for (let d = new Date(start); d <= new Date(end.getTime() + 86400000); d = new Date(d.getTime() + 86400000)) {
  days.add(d.toISOString().slice(0, 10));
}

const files = [];
for (const day of days) {
  const res = await fetch(`${env.REPLAYS_URL}${day}/${session}/`, { headers: { ...auth, Accept: "application/json" } });
  if (res.status === 404) continue;
  if (!res.ok) throw new Error(`replays: ${res.status} ${await res.text()}`);
  for (const entry of (await res.json()).Entries ?? []) {
    const name = entry.FullPath.split("/").pop();
    const match = REPLAY_OBJECT.exec(name);
    if (match) files.push({ seq: Number(match[1]), gzipped: Boolean(match[2]), name, url: `${env.REPLAYS_URL}${day}/${session}/${name}` });
  }
}
if (files.length === 0) {
  console.error(`No replay chunks for ${session} (looked in ${[...days].join(", ")}). Replays are kept 30 days.`);
  process.exit(1);
}
files.sort((a, b) => a.seq - b.seq);

const { events, loaded } = await collectEvents(files, async (file) => {
  const res = await fetch(file.url, { headers: auth });
  if (!res.ok) throw new Error(`replays: ${res.status} for ${file.name}`);
  return res;
});
if (loaded === 0) throw new Error(`replays: ${files[0].name} is too large to load`);
if (loaded < files.length) console.error(`This replay is too large to load whole: the report has the first ${loaded} of ${files.length} chunks.`);

const cache = join(homedir(), ".cache/ardia/rrweb-player", PLAYER_VERSION);
mkdirSync(cache, { recursive: true });
const asset = async (path) => {
  const file = join(cache, path.replaceAll("/", "_"));
  if (!existsSync(file)) {
    const res = await fetch(`https://cdn.jsdelivr.net/npm/rrweb-player@${PLAYER_VERSION}/${path}`);
    if (!res.ok) throw new Error(`rrweb-player: ${res.status} for ${path}`);
    writeFileSync(file, Buffer.from(await res.arrayBuffer()));
  }
  return readFileSync(file, "utf8");
};
const [js, css] = await Promise.all([asset(PLAYER_FILES.js), asset(PLAYER_FILES.css)]);

const out = join(tmpdir(), `ardia-replay-${session}.html`);
writeFileSync(out, reportHtml({ session, chunks: loaded, events, js, css }));
console.log(out);
if (args.includes("--open")) execFileSync("open", [out]);
