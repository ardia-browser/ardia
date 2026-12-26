import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { exited } from "../film-flow-linux.mjs";
import { launch, pause, until } from "./app.mjs";
import { startPages } from "./pages.mjs";

const [out, side, root] = process.argv.slice(2);
for (const dir of ["raw", "logs"]) mkdirSync(join(out, dir), { recursive: true });
const size = { width: 1280, height: 800 };
const pages = await startPages();
const note = { side, scenes: {} };
const app = await launch({ root, url: pages.at("/start"), frame: [40, 40, 820, 600], size, log: join(out, "logs", `${side}.log`) });
note.version = app.hello.version;
const env = { ...process.env, DISPLAY: app.screen.display };
const X = (...args) => spawnSync("xdotool", args, { env, encoding: "utf8" }).stdout.trim();
const key = (...names) => X("key", "--clearmodifiers", "--delay", "60", ...names);
const shown = () => {
  const seen = spawnSync("xprop", ["-display", app.screen.display, "-root", "_NET_CLIENT_LIST"], { encoding: "utf8" }).stdout;
  return [...seen.matchAll(/0x[0-9a-f]+/g)].map((m) => ({ id: String(Number(m[0])), name: X("getwindowname", String(Number(m[0]))) }));
};
const inFront = () => X("getwindowname", X("getactivewindow"));
const shut = async (ids) => { for (const id of ids) spawnSync("wmctrl", ["-i", "-c", `0x${Number(id).toString(16)}`], { env }); await pause(700); };
const main = (await until("the first window", () => shown().length && shown()))[0].id;
const front = async (id) => { X("windowactivate", "--sync", id); await pause(400); };
let clock = Date.now();
const beat = async (ms) => { clock += ms; const left = clock - Date.now(); if (left < 0) (note.late ??= []).push(-left); await pause(Math.max(0, left)); };

const typed = (text) => async () => { key("ctrl+l"); await pause(500); X("type", "--delay", "25", text); await pause(1200); key("Return"); };
const windows = [
  ["Import", typed("import bookmarks")],
  ["Welcome", typed("ardia://welcome")],
  ["Plugin Inspector", async () => key("ctrl+alt+shift+p")],
];
const presses = [["Ctrl+N", "ctrl+n", "new window"], ["Ctrl+Shift+N", "ctrl+shift+n", "new private window"], ["Ctrl+,", "ctrl+comma", "Settings"], ["Ctrl+Shift+W", "ctrl+shift+w", "close this window"]];

await app.record(join(out, "raw", `${side}.mkv`));
clock = Date.now();
for (const [name, open] of windows) {
  await front(main);
  app.say(`Opening ${name}`);
  const before = new Set(shown().map((w) => w.id));
  await open();
  const made = await until(`the ${name} window`, () => shown().find((w) => !before.has(w.id)), 10_000).catch((e) => { note.scenes[name] = e.message; });
  await beat(5000);
  if (!made) { app.screen.still(join(out, "raw", `${side}-${name}-missing.png`)); continue; }
  const found = { title: made.name };
  for (const [label, chord, does] of presses) {
    await front(made.id);
    const start = new Set(shown().map((w) => w.id));
    const from = inFront();
    app.say(`${name} in front: ${label} (${does})`);
    await beat(900);
    key(...chord.split(" "));
    await beat(2200);
    const now = shown();
    const fresh = now.filter((w) => !start.has(w.id));
    const gone = !now.some((w) => w.id === made.id);
    found[label] = { from, opened: fresh.map((w) => w.name), closed: gone, front: inFront() };
    app.screen.still(join(out, "raw", `${side}-${name}-${label.replace(/\W/g, "")}.png`));
    await shut(fresh.map((w) => w.id));
    await beat(1100);
    if (gone) break;
  }
  if (shown().some((w) => w.id === made.id)) await shut([made.id]);
  await beat(900);
  note.scenes[name] = found;
}
note.reel = await app.cut();
await app.close();

try {
  const first = await launch({ root, url: "", size, log: join(out, "logs", `${side}-first-run.log`), firstRun: true });
  env.DISPLAY = app.screen.display = first.screen.display;
  const start = await until("the first-run window", () => shown().length && shown(), 30_000);
  await pause(6000);
  X("windowactivate", "--sync", shown().at(-1).id);
  const set = { start: start.map((w) => w.name), shown: shown().map((w) => w.name), front: inFront() };
  key("ctrl+n"); await pause(2500);
  set.afterCtrlN = shown().map((w) => w.name);
  key("ctrl+comma"); await pause(2500);
  set.afterCtrlComma = shown().map((w) => w.name);
  first.screen.still(join(out, "raw", `${side}-first-run.png`));
  key("ctrl+shift+q"); await pause(5000);
  set.quitByCtrlShiftQ = exited(first.child);
  note.firstRun = set;
  await first.close();
} catch (error) { note.firstRun = `failed, so nothing is known: ${error.message}`; }
console.log(`KEYS ${JSON.stringify(note)}`);
writeFileSync(join(out, `${side}.json`), JSON.stringify(note, null, 1));
pages.close();
process.exit(0);
