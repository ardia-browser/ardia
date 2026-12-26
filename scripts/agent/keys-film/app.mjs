import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { connectControlSocket } from "../film-flow-lib.mjs";
import { exited, linuxEnvironment, stop, whenPrinted } from "../film-flow-linux.mjs";
import { run, savePng } from "./screen.mjs";

export const pause = (ms) => new Promise((done) => setTimeout(done, ms));
export async function until(what, check, timeoutMs = 15_000, everyMs = 100) {
  const deadline = Date.now() + timeoutMs;
  let last;
  for (;;) {
    try {
      last = await check();
      if (last) return last;
    } catch (error) {
      last = error.message;
    }
    if (Date.now() > deadline) throw new Error(`gave up waiting for ${what} (last: ${JSON.stringify(last)})`);
    await pause(everyMs);
  }
}

function session(url, frame) {
  const tab = { id: "tab-ff-1", windowId: "w1", profileId: "default", url, title: "", favicon: null, pinned: false, muted: false, zoom: 1, customTitle: null, customIcon: null, pinnedUrl: null, openerId: null, createdAt: Date.now(), lastActiveAt: Date.now() };
  return { version: 2, profiles: { default: { id: "default", name: "Personal", color: "plum", icon: null, createdAt: 1 } }, profileOrder: ["default"],
    windows: [{ id: "w1", profileId: "default", incognito: false, sidebarOpen: true, frame, createdAt: 1, tabIds: [tab.id], activeTabIds: { default: tab.id } }],
    windowOrder: ["w1"], focusedWindowId: "w1", tabs: [tab], groups: [], splits: [], closedTabs: [], closedWindows: [], closedGroups: [], cleanedTabs: [],
    settings: { appearance: "light", tabLayout: "sidebar", addressBar: "toolbar", cliControl: true, restoreSession: true, warnBeforeQuitting: false, warnBeforeClosingWindow: false, warnBeforeClosingLastTab: false, memorySaver: false, openLinksInLittleArdia: true, littleArdiaShortcutFromAnyApp: true } };
}

async function x11Screen(size) {
  const xvfb = spawn("Xvfb", ["-displayfd", "1", "-screen", "0", `${size.width}x${size.height}x24`, "-nolisten", "tcp", "-wr"], { stdio: ["ignore", "pipe", "ignore"] });
  const display = `:${(await whenPrinted(xvfb, xvfb.stdout, /\d+\n/, "Xvfb")).trim()}`;
  const X = (...args) => run("xdotool", args, { env: { ...process.env, DISPLAY: display } }).trim();
  spawnSync("xsetroot", ["-display", display, "-solid", "#b9c0cb"]);
  const manager = spawn(process.env.WINDOW_MANAGER ?? "openbox", [], { env: { ...process.env, DISPLAY: display }, stdio: "ignore" });
  await pause(1500);
  return {
    env: (dataDir) => linuxEnvironment({ ARDIA_DATA_DIR: dataDir }, display), flags: ["--ozone-platform=x11"], display, X,
    still: (path) => savePng(display, { x: 0, y: 0, ...size }, path),
    move: ({ x, y }) => X("mousemove", String(x), String(y)), down: () => X("mousedown", "1"), up: () => X("mouseup", "1"),
    recorder: (path) => spawn("ffmpeg", ["-hide_banner", "-loglevel", "error", "-y", "-f", "x11grab", "-draw_mouse", "0", "-framerate", "30", "-video_size", `${size.width}x${size.height}`, "-i", `${display}+0,0`, "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-pix_fmt", "yuv420p", path], { stdio: "ignore" }),
    close: async () => { manager.kill(); xvfb.kill(); await pause(300); },
  };
}

export async function launch({ root, url, frame, size, log, firstRun = false }) {
  const screen = await x11Screen(size);
  const dataDir = mkdtempSync(join(homedir(), "ff-"));
  for (const [name, value] of Object.entries({ "session.json": session(url, frame), "onboarding.json": { version: 1, completedAt: 1 }, "telemetry.json": { sharing: false, installId: null, decidedAt: 1, askDoneAt: 1 } })) if (!firstRun || name === "telemetry.json") writeFileSync(join(dataDir, name), JSON.stringify(value));
  const env = screen.env(dataDir);
  delete env.ARDIA_BACKGROUND;
  mkdirSync(env.HOME, { recursive: true, mode: 0o700 });
  const limited = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";
  const flags = [...(firstRun ? [] : ["--no-onboarding"]), "--disable-features=MediaRouter", "--password-store=basic", ...screen.flags, ...(existsSync(limited) && readFileSync(limited, "utf8").trim() === "1" ? ["--no-sandbox"] : [])];
  const out = openSync(log, "w");
  const child = spawn(join(root, "bin/ardia"), flags, { env, detached: true, stdio: ["ignore", out, out] });
  const app = { child, env, dataDir, flags, screen, captions: [], seq: 1, at: { x: 20, y: 20 }, recording: null };
  app.call = (method, params = {}) => app.client.request(app.seq++, method, params);
  app.glide = async (to, ms = 500) => {
    const from = app.at;
    const steps = Math.max(1, Math.round(ms / 40));
    for (let n = 1; n <= steps; n += 1) {
      const t = 1 - (1 - n / steps) ** 2;
      screen.move({ x: Math.round(from.x + (to.x - from.x) * t), y: Math.round(from.y + (to.y - from.y) * t) });
      await pause(15);
    }
    app.at = to;
  };
  app.click = async () => {
    screen.down();
    await pause(70);
    screen.up();
  };
  app.record = async (path) => {
    app.recording = screen.recorder(path);
    await until("the recording to begin", () => existsSync(path), 15_000);
    app.startMs = Date.now();
  };
  app.say = (text) => app.captions.push({ at: (Date.now() - app.startMs) / 1000, text });
  app.cut = async () => {
    const length = (Date.now() - app.startMs) / 1000;
    await stop(app.recording, "SIGINT");
    app.recording = null;
    return { captions: app.captions, length };
  };
  app.close = async () => {
    if (app.recording) await stop(app.recording, "SIGINT");
    if (app.client) await app.call("quit").catch(() => {});
    app.client?.close();
    for (let n = 0; n < 50 && !exited(child); n += 1) await pause(100);
    try {
      process.kill(-child.pid, "SIGKILL");
    } catch {}
    await screen.close();
  };
  if (firstRun) return app;
  try {
    const socket = join(dataDir, "ArdiaControl.sock");
    app.client = await until("the control socket", async () => existsSync(socket) && connectControlSocket(socket), 90_000);
    app.hello = await app.call("hello", { protocol: 4 });
    await until("a started window", async () => {
      const status = await app.call("status");
      return status.started && status.windows >= 1;
    }, 60_000);
    return app;
  } catch (error) {
    try {
      screen.still(log.replace(/\.log$/, "-launch-failed.png"));
    } catch {}
    await app.close();
    throw error;
  }
}
