import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdir, mkdtemp, realpath, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const [binary, ...options] = process.argv.slice(2);
if (!binary || options.some((option) => !["--main-only", "--no-sandbox"].includes(option))) {
  console.error("Usage: node scripts/build/linux/smoke-site-data-logout.mjs <Ardia launcher or Chromium executable> [--main-only] [--no-sandbox]");
  process.exit(2);
}

const cookieName = "ardia_logout_probe";
const storageKey = "ardia_logout_probe";
const nonce = randomUUID();
const executable = await realpath(binary);
const scratch = await mkdtemp(join(tmpdir(), "ardia-site-data-"));
const profile = join(scratch, "profile");
const config = join(scratch, "config");
const data = join(scratch, "data");
const cache = join(scratch, "cache");
const appData = join(scratch, "ardia");
const ownChildren = new Set();
let acknowledge;
let phase;
let writtenOnce = false;
const server = createServer((request, response) => {
  const url = new URL(request.url, "http://127.0.0.1");
  const hasCookie = request.headers.cookie?.split(/;\s*/).includes(`${cookieName}=${nonce}`) === true;
  response.setHeader("Cache-Control", "no-store");
  if (url.pathname === "/write" || url.pathname === "/read") {
    const write = url.pathname === "/write";
    if (url.pathname !== phase || (write && writtenOnce)) {
      response.writeHead(409).end();
      return;
    }
    if (write) {
      writtenOnce = true;
      response.setHeader("Set-Cookie", `${cookieName}=${nonce}; Path=/; Max-Age=3600; HttpOnly; SameSite=Strict`);
    }
    response.setHeader("Content-Type", "text/html; charset=utf-8");
    response.end(`<!doctype html><script>
      const key = ${JSON.stringify(storageKey)};
      const nonce = ${JSON.stringify(nonce)};
      if (${write}) localStorage.setItem(key, nonce);
      fetch("/observed?phase=" + ${JSON.stringify(url.pathname)} + "&storage=" + (localStorage.getItem(key) === nonce));
    </script>`);
  } else if (url.pathname === "/observed") {
    response.writeHead(204).end();
    if (url.searchParams.get("phase") === phase) {
      acknowledge?.({ cookie: hasCookie, storage: url.searchParams.get("storage") === "true" });
    }
  } else {
    response.writeHead(404).end();
  }
});

function signal(child, name, group) {
  if (!ownChildren.has(child)) throw new Error("Refusing to signal a process not started by this check");
  try {
    process.kill(group ? -child.pid : child.pid, name);
  } catch (error) {
    if (error.code !== "ESRCH") throw error;
  }
}

function bounded(promise, milliseconds, message) {
  let timer;
  const timeout = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error(message)), milliseconds);
  });
  return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
}

async function waitForGroupExit(child) {
  const deadline = performance.now() + 1000;
  while (performance.now() < deadline) {
    try {
      process.kill(-child.pid, 0);
    } catch (error) {
      if (error.code === "ESRCH") return;
      throw error;
    }
    await delay(25);
  }
  signal(child, "SIGKILL", true);
}

async function launch(path) {
  phase = path;
  const observed = new Promise((resolve) => { acknowledge = resolve; });
  const child = spawn(executable, [
    "--headless=new",
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--disable-background-networking",
    ...(options.includes("--no-sandbox") ? ["--no-sandbox"] : []),
    `http://127.0.0.1:${server.address().port}${path}`,
  ], { detached: true, stdio: ["ignore", "ignore", "inherit"], env: {
    ...process.env,
    ARDIA_BACKGROUND: "1",
    ARDIA_DATA_DIR: appData,
    XDG_CONFIG_HOME: config,
    XDG_DATA_HOME: data,
    XDG_CACHE_HOME: cache,
  } });
  if (child.pid !== undefined) ownChildren.add(child);
  const exited = new Promise((resolve, reject) => {
    child.once("error", reject);
    child.once("exit", (code, name) => resolve({ code, name }));
  });
  const earlyExit = exited.then(({ code, name }) => {
    throw new Error(`Browser exited before ${path}: ${code ?? name}`);
  });
  try {
    const result = await bounded(Promise.race([observed, earlyExit]), 25_000, `No probe reply at ${path}`);
    return { child, exited, result };
  } finally {
    acknowledge = undefined;
  }
}

try {
  await Promise.all([profile, config, data, cache, appData].map((folder) => mkdir(folder)));
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const written = await launch("/write");
  if (!written.result.cookie || !written.result.storage) throw new Error("Synthetic changes never reached the live browser");
  const group = !options.includes("--main-only");
  await delay(300);
  signal(written.child, "SIGTERM", group);
  if (group) signal(written.child, "SIGHUP", true);
  await bounded(written.exited, 15_000, "Browser did not finish the shutdown check");
  await waitForGroupExit(written.child);
  ownChildren.delete(written.child);
  const reopened = await launch("/read");
  console.log(JSON.stringify({ mode: group ? "process-group" : "main-process", persisted: reopened.result }));
  if (!reopened.result.cookie || !reopened.result.storage) process.exitCode = 1;
  signal(reopened.child, "SIGTERM", false);
  await bounded(reopened.exited, 15_000, "Reopened browser did not exit");
  await waitForGroupExit(reopened.child);
  ownChildren.delete(reopened.child);
} finally {
  for (const child of ownChildren) signal(child, "SIGKILL", true);
  server.closeAllConnections();
  await new Promise((resolve) => server.close(resolve));
  await rm(scratch, { recursive: true, force: true });
}
