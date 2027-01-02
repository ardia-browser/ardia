import { afterAll, beforeAll, describe, expect, setDefaultTimeout, test } from "bun:test";
import { type ChildProcess, spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { PROGRAM } from "./daemon-helpers.ts";

setDefaultTimeout(60_000);

const CHROME = process.env["ARDIA_M3_CHROME"];
const PORT = Number(process.env["ARDIA_M3_PORT_BASE"] ?? "9400") + 37;
const FORM = (id: string) => `<section id="${id}" role="group" tabindex="0" aria-label="${id} box">
<input placeholder="Email"><label><input type="checkbox" aria-label="Agree">Agree</label>
<button onclick="this.parentNode.classList.add('hit')"><span>Save</span></button></section>`;
const PAGE = `<!doctype html><meta charset="utf-8"><title>scopes</title>${FORM("signup")}${FORM("login")}<div id="open"></div><div id="closed"></div>
<script>for (const mode of ["open", "closed"]) {
  const button = document.createElement("button");
  button.textContent = "Save";
  button.onclick = () => document.getElementById(mode).classList.add("hit");
  document.getElementById(mode).attachShadow({ mode }).append(button);
}</script>`;

let root = "";
let chrome: ChildProcess | null = null;
let server: http.Server | null = null;
let url = "";

function answers(): Promise<boolean> {
  return new Promise((resolve) => {
    const request = http.get({ host: "127.0.0.1", port: PORT, path: "/json/version", timeout: 500, agent: false }, (response) => {
      response.resume();
      resolve(response.statusCode === 200);
    });
    request.on("error", () => resolve(false));
    request.on("timeout", () => request.destroy());
  });
}

function browse(...args: string[]): Promise<{ status: number | null; out: string }> {
  const env = { ...process.env, HOME: path.join(root, "home"), ARDIA_DATA_DIR: path.join(root, "data"), ARDIA_TELEMETRY: "off" };
  return new Promise((resolve) => {
    const child = spawn(PROGRAM, ["browse", "--port", String(PORT), "--session", "scopes", ...args], { env, cwd: root, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    child.stdout.on("data", (chunk: Buffer) => (out += chunk.toString()));
    child.stderr.on("data", (chunk: Buffer) => (out += chunk.toString()));
    child.on("close", (status) => resolve({ status, out }));
  });
}

async function hits(): Promise<string[]> {
  const counts = [];
  for (const id of ["signup", "login"]) counts.push((await browse("get", "count", `#${id}.hit`)).out.trim());
  return counts;
}

async function replayed(name: string, ...commands: string[][]): Promise<{ status: number | null; out: string }> {
  expect((await browse("open", url)).status).toBe(0);
  for (const command of commands) expect(await browse(...command)).toMatchObject({ status: 0 });
  expect(await browse("flow", "save", name, "--actions")).toMatchObject({ status: 0 });
  return browse("flow", "run", name, "--yes");
}

describe.skipIf(!CHROME)("saved --within steps against headless Chrome", () => {
  beforeAll(async () => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), "ardia-scope-"));
    fs.mkdirSync(path.join(root, "home"));
    fs.mkdirSync(path.join(root, "data"), { mode: 0o700 });
    server = http.createServer((_request, response) => response.writeHead(200, { "content-type": "text/html" }).end(PAGE));
    await new Promise<void>((resolve) => server?.listen(0, "127.0.0.1", () => resolve()));
    url = `http://127.0.0.1:${(server.address() as { port: number }).port}/`;
    chrome = spawn(CHROME as string, ["--headless", "--disable-renderer-backgrounding", "--no-first-run", `--remote-debugging-port=${PORT}`, `--user-data-dir=${path.join(root, "profile")}`, "about:blank"], {
      stdio: "ignore",
      detached: true,
    });
    const deadline = performance.now() + 30_000;
    while (performance.now() < deadline && !(await answers())) await new Promise((resolve) => setTimeout(resolve, 100));
    expect(await answers()).toBe(true);
  }, 60_000);

  afterAll(async () => {
    if (root) await browse("close");
    server?.close();
    if (chrome?.pid) {
      try {
        process.kill(-chrome.pid, "SIGKILL");
      } catch {}
    }
    if (root) fs.rmSync(root, { recursive: true, force: true });
  });

  for (const [name, command] of [
    ["css", ["click", "button", "--within", "#login"]],
    ["words", ["click", "Save", "--within", "#login"]],
    ["text", ["find", "text", "Save", "click", "--within", "#login"]],
    ["role", ["find", "role", "button", "click", "--name", "Save", "--within", "#login"]],
  ] as const) {
    test(`${name} clicks only inside its container`, async () => {
      const done = await replayed(name, [...command]);
      expect(done).toMatchObject({ status: 0 });
      expect(await hits()).toEqual(["0", "1"]);
    });
  }

  test("a step whose container was a ref is left out, and the save says so", async () => {
    expect((await browse("open", url)).status).toBe(0);
    const ref = /group "login box"[^\n]*\[ref=(e\d+)\]/u.exec((await browse("snapshot")).out)?.[1];
    expect(ref).toBeDefined();
    expect(await browse("check", "[aria-label=Agree]", "--within", `@${ref}`)).toMatchObject({ status: 0 });
    const lost = await browse("flow", "save", "ref", "--actions");
    expect(lost.status).not.toBe(0);
    expect(lost.out).toContain("--within container");
  });

  for (const mode of ["open", "closed"]) {
    test(`a button in the container's ${mode} shadow root is clicked again`, async () => {
      expect(await replayed(mode, ["find", "text", "Save", "click", "--within", `#${mode}`])).toMatchObject({ status: 0 });
      expect((await browse("get", "count", `#${mode}.hit`)).out.trim()).toBe("1");
    });
  }

  test("an XPath selector stays inside the container it is given", async () => {
    expect((await browse("open", url)).status).toBe(0);
    expect(await browse("click", "xpath=//button", "--within", "#login")).toMatchObject({ status: 0 });
    expect(await hits()).toEqual(["0", "1"]);
  });
});
