import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { connectControlSocket } from "../scripts/agent/film-flow-lib.mjs";

const [app, label, display, runs, outDir] = process.argv.slice(2);
const single = process.env.ONE_WINDOW === "1";
const out = resolve(outDir, `${label}-${display}`);
mkdirSync(out, { recursive: true });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const say = (text) => { console.log(text); appendFileSync(join(out, "log.txt"), `${text}\n`); };
const colours = { docs: "#c23b22", news: "#1f6f3f", mail: "#224fc2" };
const server = http.createServer((req, res) => {
  const name = req.url.replace(/^\/|\.html.*$/g, "") || "docs";
  res.setHeader("content-type", "text/html");
  res.end(`<title>${name}</title><body style="background:${colours[name] ?? "#888"};color:#fff;font:60px sans-serif">${name}</body>`);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${server.address().port}`;
const url = (name) => `${base}/${name}.html`;

function session() {
  const tab = (id, name) => ({ id, windowId: "w1", profileId: "default", url: url(name), title: name, favicon: null, pinned: false, muted: false, zoom: 1,
    customTitle: null, customIcon: null, pinnedUrl: url(name), openerId: null, createdAt: 1, lastActiveAt: 1 });
  return { version: 2,
    profiles: { default: { id: "default", name: "Personal", color: "plum", icon: null, createdAt: 1 }, work: { id: "work", name: "Work", color: "blue", icon: null, createdAt: 2 } },
    profileOrder: ["default", "work"],
    windows: [{ id: "w1", profileId: "default", incognito: false, sidebarOpen: true, frame: [40, 40, 620, 700], createdAt: 1, tabIds: ["ta"], activeTabIds: { default: "ta" } }],
    windowOrder: ["w1"], focusedWindowId: "w1", tabs: [{ ...tab("ta", "docs"), pin: { as: "row" } }],
    groups: [], splits: [],
    closedTabs: [], closedWindows: [], closedGroups: [], cleanedTabs: [],
    settings: { onboardingCompleted: true, tabLayout: "sidebar", warnBeforeClosingWindow: false, warnBeforeQuitting: false, warnBeforeClosingLastTab: false, warnBeforeMovingTabsToProfile: false, cliControl: true, newTabOpens: "commandBar" } };
}

async function launch(data) {
  const env = { ...process.env, ARDIA_DATA_DIR: data, RUST_LOG: "info", ARDIA_TEST_INPUT: "1" };
  if (process.platform === "darwin") {
    const args = ["-g", "-n", "--env", "ARDIA_BACKGROUND=1", "--env", `ARDIA_DATA_DIR=${data}`, "--env", "ARDIA_TEST_INPUT=1", "--stdout", join(out, "app.log"), "--stderr", join(out, "app.log"), app];
    const opened = spawnSync("open", args, { encoding: "utf8" });
    if (opened.status !== 0) throw new Error(`open failed: ${opened.stderr}`);
    return { stop: () => spawnSync("pkill", ["-f", `${app}/Contents/MacOS/`]) };
  }
  const log = join(out, "app.log");
  const [command, args] = process.platform === "win32"
    ? [join(app, "Ardia.exe"), ["--no-onboarding"]]
    : [join(app, "ardia"), ["--no-onboarding", "--password-store=basic", ...(display === "x11" ? ["--ozone-platform=x11"] : ["--ozone-platform=wayland", "--ardia-shared-wayland-display"])]];
  if (process.platform === "linux") { env.HOME = join(data, "home"); mkdirSync(env.HOME, { mode: 0o700 }); }
  const { openSync } = await import("node:fs");
  const fd = openSync(log, "a");
  const child = spawn(command, args, { env, stdio: ["ignore", fd, fd], detached: process.platform !== "win32" });
  return { stop: () => process.platform === "win32" ? spawnSync("taskkill", ["/T", "/F", "/PID", String(child.pid)]) : (() => { try { process.kill(-child.pid, "SIGTERM"); } catch {} })() };
}

function socketOf(data) {
  if (process.platform !== "win32") return existsSync(join(data, "ArdiaControl.sock")) ? join(data, "ArdiaControl.sock") : null;
  const file = join(data, "ardia.pipes");
  if (!existsSync(file)) return null;
  const slot = readFileSync(file, "utf8").split(/\r?\n/).map((l) => l.trim()).find((l) => l.length === 32);
  const pipe = slot && readdirSync("\\\\.\\pipe\\").find((name) => name.includes("ardia-control-") && name.endsWith(`-${slot}`));
  return pipe ? `\\\\.\\pipe\\${pipe}` : null;
}

const nodes = (list) => list.flatMap((n) => n.type === "group" || n.tabs || n.items || n.children ? [n, ...nodes(n.items ?? n.tabs ?? n.children ?? [])] : [n]);
const leafUrls = (n) => (n.url ? [n.url] : nodes(n.items ?? n.tabs ?? n.children ?? []).filter((x) => x.url).map((x) => x.url)).map((u) => u.replace(base, "").replace(".html", ""));
let raw = 0;
async function read(ask, tag) {
  const tree = await ask("workspace", {});
  if (raw++ === 0) writeFileSync(join(out, "workspace.json"), JSON.stringify(tree, null, 1));
  const session = {};
  for (const w of tree.windows) for (const s of w.spaces ?? w.profiles ?? []) {
    const folder = [...s.pinned, ...s.tabs].filter((n) => /reading/i.test(n.name ?? "")).map((n) => `${s.pinned.includes(n) ? "pinned" : "plain"} folder [${leafUrls(n)}]${JSON.stringify(n).includes('"split') ? " split" : ""}`);
    const loose = [...s.pinned, ...s.tabs].filter((n) => !/reading/i.test(n.name ?? "")).flatMap((n) => leafUrls(n)).filter(Boolean);
    session[`${tree.windows.indexOf(w) + 1}/${s.profileName}`] = [...folder, ...loose.map((u) => `loose ${u}`)];
  }
  say(`  ${tag}: ${JSON.stringify(session)}`);
  return session;
}

function shot(name) {
  const file = join(out, `${name}.png`);
  const done = process.platform === "darwin" ? null
    : process.platform === "win32" ? spawnSync("ffmpeg", ["-v", "error", "-y", "-f", "gdigrab", "-i", "desktop", "-frames:v", "1", file])
      : display === "wayland" ? spawnSync("grim", [file]) : spawnSync("ffmpeg", ["-v", "error", "-y", "-f", "x11grab", "-i", process.env.DISPLAY, "-frames:v", "1", file]);
  if (done && done.status !== 0) say(`  no picture ${name}: ${done.error?.message ?? done.stderr}`);
}

let failed = 0, crashes = 0;
for (let n = 1; n <= Number(runs); n++) {
  const data = mkdtempSync(join(process.platform === "win32" ? tmpdir() : homedir(), ".gpp-"));
  chmodSync(data, 0o700);
  writeFileSync(join(data, "session.json"), JSON.stringify(session()));
  writeFileSync(join(data, "telemetry.json"), JSON.stringify({ choice: "off", decided: true }));
  writeFileSync(join(data, "onboarding.json"), JSON.stringify({ version: 1, completedAt: 1 }));
  const running = await launch(data);
  const problems = [];
  let film = null;
  try {
    let client, id = 0;
    for (const end = Date.now() + 90_000; !client; await wait(300)) {
      if (Date.now() > end) throw new Error("no control socket in 90 s");
      const path = socketOf(data);
      if (path) client = await connectControlSocket(path).catch(() => null);
    }
    const ask = (method, params) => client.request(++id, method, params, 30_000);
    await ask("hello", { protocol: 4 });
    for (const end = Date.now() + 60_000; ; await wait(300)) {
      const s = await ask("status", {}).catch(() => ({}));
      if (s.started && s.windows >= 1) break;
      if (Date.now() > end) throw new Error("not started in 60 s");
    }
    await wait(2500);
    if (display === "x11" && n === 1) film = spawn("ffmpeg", ["-v", "error", "-y", "-f", "x11grab", "-framerate", "30", "-i", process.env.DISPLAY, "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "20", join(out, "film.mp4")], { stdio: ["pipe", "inherit", "inherit"] });
    say(`run ${n}`);
    const chord = process.platform === "darwin" ? "cmd" : "ctrl";
    const press = (window, ...actions) => ask("input", { window, actions });
    const step = async (tag) => { await wait(2500); shot(`run${n}-${tag}`); return read(ask, tag); };
    const check = (ok, what) => { if (!ok) problems.push(what); };
    const whole = (rows) => rows.length === 1 && rows[0] === "pinned folder [/docs,/news] split";
    const folderOf = async (index) => {
      const tree = await ask("workspace", {});
      for (const sp of tree.windows[index].spaces) for (const g of [...sp.pinned, ...sp.tabs]) if (g.name === "Reading") return { id: g.id, profile: sp.profile, tabs: g.items };
      return null;
    };
    const pinned = await ask("apply", { ops: [{ op: "tab.pin", tabs: ["ta"], as: "row" }] });
    if (pinned.error) throw new Error(`pinning failed: ${JSON.stringify(pinned).slice(0, 300)}`);
    if (!single) await ask("windows.create", { profile: "default" });
    await wait(3000);
    const start = await step("1-start");
    for (const w of single ? [1] : [1, 2]) check(start[`${w}/Personal`]?.includes("loose /docs"), `1: window ${w} doesn't show Docs`);
    const focused = await ask("windows.focus", { window: "w1" }).catch((e) => ({ error: e.message }));
    await wait(1500);
    say(`  focus window 1: ${JSON.stringify(focused)} ${JSON.stringify((await ask("workspace", {})).windows.map((w) => [w.id, w.focused, w.activeTab]))}`);
    await ask("tabs.focus", { tab: "ta" }).catch(() => ask("apply", { ops: [{ op: "tab.activate", tab: "ta" }] }));
    await wait(1200);
    const inWork = async () => (await ask("workspace", {})).windows[0].spaces.some((x) => x.profile === "work" && JSON.stringify(x).includes("docs.html"));
    for (let row = 0; !single && row <= 1 && !(await inWork()); row++) {
      for (const extra of (await ask("workspace", {})).windows[0].spaces.flatMap((x) => [...x.pinned, ...x.tabs]).filter((t) => t.id && t.id !== "ta" && t.type === "tab"))
        await ask("apply", { ops: [{ op: "tab.close", tabs: [extra.id] }] }).catch(() => {});
      await ask("apply", { ops: [{ op: "tab.activate", tab: "ta" }] });
      await wait(1000);
      await press("w1", { type: "key", key: `${chord}-t` });
      await wait(1500);
      await press("w1", { type: "text", text: "Move Tab to Work" });
      await wait(1500);
      for (let k = 0; k < row; k++) { await press("w1", { type: "key", key: "down" }); await wait(200); }
      shot(`run${n}-command-bar-${row}`);
      await press("w1", { type: "key", key: "enter" });
      await wait(2500);
      say(`  command bar row ${row}: ${(await inWork()) ? "moved Docs to Work" : "something else"}`);
    }
    const away = await step("2-docs-in-work");
    const from = single ? "default" : "work", at = single ? "1/Personal" : "1/Work";
    if (!away[at]?.includes("loose /docs")) throw new Error(`the command bar didn't move Docs: ${JSON.stringify(away)}`);
    say(`  after the move, window 1 shows Personal: ${JSON.stringify(away["1/Personal"] ?? null)}, window 2 shows Personal: ${JSON.stringify(away["2/Personal"])}`);
    let tree = await ask("workspace", {});
    const docs = tree.windows[0].spaces.find((x) => x.profile === from).pinned.concat(tree.windows[0].spaces.find((x) => x.profile === from).tabs).find((t) => t.url?.includes("docs"));
    await press("w1", { type: "key", key: `${chord}-t` });
    await wait(1500);
    await press("w1", { type: "text", text: url("news") });
    await wait(1500);
    await press("w1", { type: "key", key: "enter" });
    await wait(2500);
    tree = await ask("workspace", {});
    const mine = tree.windows[0].spaces.find((x) => x.profile === from);
    const pane = mine.pinned.concat(mine.tabs).find((t) => t.url?.includes("news"));
    if (!pane) throw new Error(`News didn't open: ${JSON.stringify(mine).slice(0, 500)}`);
    const made = await ask("apply", { ops: [{ op: "group.create", tabs: [docs.id, pane.id], name: "Reading", pinned: true }] });
    await wait(800);
    await ask("splits.create", { tabs: [docs.id, pane.id], orientation: "horizontal" });
    const ready = await step("3-folder-in-work");
    if (!whole(ready[at] ?? [])) throw new Error(`the folder wasn't made: ${JSON.stringify(ready)} ${JSON.stringify(made).slice(0, 300)}`);
    for (const [to, name, tag] of single ? [["work", "Work", "4-to-work"], ["default", "Personal", "5-to-personal"], ["work", "Work", "6-to-work"]] : [["default", "Personal", "4-back-in-personal"], ["work", "Work", "5-in-work-again"], ["default", "Personal", "6-back-again"]]) {
      const folder = await folderOf(0);
      if (!folder) { problems.push(`${tag}: window 1 has no Reading folder left to move`); break; }
      const answer = await ask("apply", { ops: [{ op: "group.move", group: folder.id, profile: to }] }).catch((e) => ({ error: e.message }));
      if (answer.error) problems.push(`${tag}: ${answer.error}`);
      const now = await step(tag);
      const rows = now[`1/${name}`] ?? [];
      check(rows.includes("pinned folder [/docs,/news] split"), `${tag}: window 1 shows ${JSON.stringify(rows)} in ${name}, not the whole folder with its split`);
      const open = Object.values(now).flat().join(" ");
      for (const page of ["/docs", "/news"]) check(open.includes(page), `${tag}: ${page} is gone from every window`);
    }
    client.close();
  } catch (error) { problems.push(String(error.message ?? error)); }
  if (film) { film.stdin.write("q"); await Promise.race([new Promise((r) => film.on("exit", r)), wait(10_000)]); }
  const died = existsSync(join(out, "app.log")) && readFileSync(join(out, "app.log"), "utf8").split("destroyed before its role object").length - 1;
  if (died > crashes) { problems.push("CRASH: surface was destroyed before its role object"); crashes = died; }
  running.stop();
  await wait(3000);
  rmSync(data, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  say(problems.length ? `  RESULT run ${n} BROKEN: ${problems.join(" | ")}` : `  RESULT run ${n} WHOLE`);
  failed += problems.length ? 1 : 0;
}
say(`SUMMARY ${label} ${display}: ${Number(runs) - failed} whole, ${failed} broken`);
server.close();
process.exit(0);
