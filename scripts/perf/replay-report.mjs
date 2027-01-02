import { gunzipSync } from "node:zlib";
import { REPLAY_READ_LIMITS, replayEvents } from "../../apps/site/src/data/telemetry.ts";

async function stored(res, limit) {
  const parts = [];
  let size = 0;
  for await (const part of res.body ?? []) {
    size += part.length;
    if (size > limit) return null;
    parts.push(part);
  }
  return Buffer.concat(parts);
}

function unpacked(bytes, { name, gzipped }, limit) {
  if (!gzipped) return bytes.length > limit ? null : bytes;
  try {
    return gunzipSync(bytes, { maxOutputLength: limit });
  } catch (error) {
    if (error.code === "ERR_BUFFER_TOO_LARGE") return null;
    throw new Error(`replays: ${name} is not valid gzip`);
  }
}

function recorded(body, name) {
  try {
    return replayEvents(body.toString("utf8"));
  } catch {
    throw new Error(`replays: ${name} is not a list of recorded events`);
  }
}

export async function collectEvents(files, open, limits = REPLAY_READ_LIMITS) {
  const events = [];
  let left = limits.session;
  let loaded = 0;
  for (const file of files) {
    const limit = Math.min(limits.chunk, left);
    if (limit <= 0) break;
    const bytes = await stored(await open(file), limits.stored);
    const body = bytes && unpacked(bytes, file, limit);
    if (!body) break;
    const chunk = recorded(body, file.name);
    if (events.length + chunk.length > limits.events) break;
    left -= body.length;
    for (const event of chunk) events.push(event);
    loaded++;
  }
  return { events: events.sort((a, b) => a.timestamp - b.timestamp), loaded };
}

const ESCAPES = { "<": "\\u003c", ">": "\\u003e", "&": "\\u0026", "\u2028": "\\u2028", "\u2029": "\\u2029" };
const json = (value) => JSON.stringify(value).replace(/[<>&\u2028\u2029]/g, (char) => ESCAPES[char]);
const text = (value) => String(value).replace(/[<>&]/g, (char) => `&#${char.charCodeAt(0)};`);
const script = (source) => source.replace(/<\/(script)/gi, "<\\/$1").replace(/<!--/g, "<\\!--");
const style = (source) => source.replace(/<\/(style)/gi, "<\\/$1");

export const reportHtml = ({ session, chunks, events, js, css }) => `<!doctype html><html><head><meta charset="utf-8"><title>Replay ${text(session)}</title>
<style>${style(css)}</style><style>body{margin:0;padding:16px;background:#1b1a18;color:#eee;font:13px system-ui}p{margin:0 0 12px}</style></head>
<body><p>Session ${text(session)} · ${chunks} chunk(s) · ${events.length} events</p><div id="player"></div>
<script id="replay-events" type="application/json">${json(events)}</script>
<script>${script(js)}</script>
<script>
const events = JSON.parse(document.getElementById("replay-events").textContent);
const width = Math.min(window.innerWidth - 32, 1280);
const Player = rrwebPlayer.Player ?? rrwebPlayer.default ?? rrwebPlayer;
new Player({ target: document.getElementById("player"), props: { events, width, height: Math.round(width * 0.6), autoPlay: false } });
</script></body></html>`;
