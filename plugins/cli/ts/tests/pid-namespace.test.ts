import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { BUILT_LIBC } from "./libc-loaded.ts";
import { announcePath } from "../src/browse/daemon/announce.ts";
import { controlFilePath, EndpointError, fromControl } from "../src/browse/endpoint.ts";
import { hidesPids, servedByPid } from "../src/pid-namespace.ts";

const HOST = "pid:[4026531836]";
const NESTED = "pid:[4026532201]";
const OUTSIDE_PID = 2 ** 30;
const TOKEN = "s".repeat(43);
const UNSHARE = ["--user", "--map-current-user", "--pid", "--fork", "--mount-proc"];
const FIXTURE = fileURLToPath(new URL("./fixtures/pid-namespace.ts", import.meta.url));
const namespaces = process.platform === "linux" && (process.env["GITHUB_ACTIONS"] === "true" || spawnSync("unshare", [...UNSHARE, "true"], { timeout: 20_000 }).status === 0);

test("only a Linux process with a mapped uid in a PID namespace of its own can't see the host's pids", () => {
  for (const linux of [true, false])
    for (const user of [0, 1000, 65534])
      for (const name of [HOST, NESTED, "", "pid:[x]"]) assert.equal(hidesPids(linux, user, () => name), linux && user !== 65534 && name === NESTED, `${linux} ${user} ${name}`);
  assert.equal(hidesPids(true, 1000, () => {
    throw new Error("ENOENT");
  }), false);
});

test("a peer pid of 0 passes only inside a PID namespace of its own", () => {
  for (const hidden of [true, false]) {
    for (const peer of [0, 1, 7, 42]) assert.equal(servedByPid(peer, 42, () => hidden), peer === 42 || (peer === 0 && hidden), `${peer} ${hidden}`);
  }
});

function inNamespace(mode: string, target: string): Promise<string> {
  const child = spawn("unshare", [...UNSHARE, process.execPath, FIXTURE, mode, target], { env: { ...process.env, ARDIA_TEST_LIBC: BUILT_LIBC }, stdio: ["ignore", "pipe", "inherit"], timeout: 20_000 });
  let out = "";
  child.stdout.on("data", (chunk: Buffer) => {
    out += chunk.toString("utf8");
  });
  return new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("close", () => resolve(out.trim()));
  });
}

function serveArdia(file: string): Promise<Server> {
  const server = createServer((connection) => {
    connection.on("error", () => {});
    let buffer = "";
    connection.on("data", (chunk) => {
      buffer += chunk.toString("utf8");
      for (let at = buffer.indexOf("\n"); at >= 0; at = buffer.indexOf("\n")) {
        const { id, method } = JSON.parse(buffer.slice(0, at)) as { id: number; method: string };
        buffer = buffer.slice(at + 1);
        connection.write(`${JSON.stringify({ id, result: method === "hello" ? { app: "Ardia", protocol: 4 } : { port: 9222, token: TOKEN, generation: 3 } })}\n`);
      }
    });
  });
  return new Promise((resolve) => server.listen(file, () => resolve(server)));
}

test("inside a PID namespace only the socket outside it is trusted", { skip: !namespaces }, async () => {
  const root = mkdtempSync(path.join(tmpdir(), "pidns-"));
  try {
    const file = controlFilePath(root);
    const socket = announcePath(file);
    mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
    writeFileSync(file, JSON.stringify({ port: 9222, browser: "/devtools/browser/abc-123", token: "f".repeat(32), pid: OUTSIDE_PID, generation: 3 }), { mode: 0o600 });
    assert.match(await inNamespace("ask", file), /^EndpointError: .*pid 1073741824 isn't in this PID namespace and there's no /);
    assert.match(await inNamespace("impostor", file), /^EndpointError: .*is served by another process than pid 1073741824/);
    rmSync(socket, { force: true });
    const server = await serveArdia(socket);
    try {
      const granted = `ws://127.0.0.1:9222/devtools/browser/abc-123?token=${TOKEN}`;
      assert.equal(await inNamespace("ask", file), granted);
      assert.equal(await inNamespace("reused", file), granted);
      assert.equal(await inNamespace("idle", root), `${OUTSIDE_PID}:3:/devtools/browser/abc-123`);
      if (!hidesPids()) await assert.rejects(fromControl(file, null), EndpointError);
    } finally {
      await new Promise((resolve) => server.close(resolve));
    }
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
