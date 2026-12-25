import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import type { Exited, Output, ProcessPort } from "../src/client.ts";
import { Commands, HttpStatusError, download, removeLeftovers, systemDownload } from "../src/download.ts";
import type { DownloadPorts } from "../src/download.ts";
import { joinUrl, linkTarget } from "../src/links.ts";

const PRIMER = "https://ncert.nic.in/pdf/Textbooks_Primer_Brochure/Textbooks_Primer_Brochure.pdf";
const settle = () => new Promise((done) => setImmediate(done));

function rig(fetchToFile: DownloadPorts["fetchToFile"], curl: { code: number; stdout: string } | "hangs" | "missing") {
  const outputs: Array<(event: Output) => void> = [];
  const exits: Array<(event: Exited) => void> = [];
  const spawned: Array<{ command: string; args: string[] }> = [];
  const killed: number[] = [];
  const renamed: Array<[string, string]> = [];
  const removed: string[] = [];
  const ticks: Array<() => void> = [];
  let size = 0;
  const port: ProcessPort = {
    spawn: async (command, args) => {
      if (curl === "missing") throw new Error("not found");
      spawned.push({ command, args });
      if (curl !== "hangs") {
        for (const heard of outputs) heard({ id: 7, stream: "stdout", data: curl.stdout });
        for (const heard of exits) heard({ id: 7, code: curl.code, signal: null });
      }
      return { id: 7 };
    },
    write: async () => {},
    kill: async (id) => {
      killed.push(id);
      for (const heard of exits) heard({ id, code: null, signal: 15 });
    },
    onOutput: (listener) => outputs.push(listener),
    onExit: (listener) => exits.push(listener),
  };
  const ports: DownloadPorts = {
    fetchToFile,
    mkdir: async () => {},
    rename: async (from, to) => renamed.push([from, to]),
    removeAll: async (path) => removed.push(path),
    sizes: async () => [size],
    commands: new Commands(port),
    defer: (run) => ticks.push(run),
    cancel: () => {},
  };
  return { ports, spawned, killed, renamed, removed, grow: (bytes: number) => (size = bytes), tick: async () => { ticks.pop()?.(); await settle(); await settle(); } };
}

const quiet = { wanted: () => true, onBytes: () => {} };
const unreachable = async () => {
  throw new Error("the server couldn't be reached");
};

test("a site whose certificate chain Ardia can't complete downloads through the system, still verified", async () => {
  const { ports, spawned, renamed, removed } = rig(unreachable, { code: 0, stdout: "200" });
  await download(ports, PRIMER, "/s/a.pdf", quiet);
  assert.equal(spawned.length, 1);
  const { command, args } = spawned[0];
  assert.equal(command, "/usr/bin/curl");
  assert.equal(args[0], "-q", "a curlrc can't loosen anything");
  assert.ok(!args.some((arg) => /^(?:-k|--insecure|--cacert|--proxy-insecure)$/.test(arg)));
  assert.deepEqual([args[args.indexOf("--proto") + 1], args[args.indexOf("--proto-redir") + 1]], ["=http,https", "=https"]);
  assert.equal(args[args.indexOf("--url") + 1], PRIMER);
  assert.deepEqual(renamed, [["/s/a.pdf.part/document.pdf", "/s/a.pdf"]]);
  assert.deepEqual(removed, ["/s/a.pdf.part"]);
  assert.equal(systemDownload(PRIMER, "C:\\x\\a.pdf").command, "C:\\Windows\\System32\\curl.exe");
});

test("a download that works, or that the site refused, never starts another program", async () => {
  const good = rig(async () => ({ status: 200 }), { code: 0, stdout: "200" });
  await download(good.ports, PRIMER, "/s/a.pdf", quiet);
  assert.deepEqual([good.spawned.length, good.renamed.length], [0, 1]);
  const refused = rig(async () => ({ status: 403 }), { code: 0, stdout: "200" });
  await assert.rejects(download(refused.ports, PRIMER, "/s/a.pdf", quiet), (error) => error instanceof HttpStatusError && error.status === 403 && /original viewer/.test(error.message));
  for (const message of ["the request timed out", "the document exceeds maxBytes", "the server redirected from HTTPS to HTTP, which isn't allowed"]) {
    const stopped = rig(async () => { throw new Error(message); }, { code: 0, stdout: "200" });
    await assert.rejects(download(stopped.ports, PRIMER, "/s/a.pdf", quiet), { message });
    assert.equal(stopped.spawned.length, 0, message);
    assert.deepEqual([stopped.renamed.length, stopped.removed.length], [0, 1]);
  }
});

test("when the system can't download it either, the first reason is the one shown", async () => {
  for (const curl of [{ code: 60, stdout: "000" }, { code: 6, stdout: "000" }, { code: 28, stdout: "200" }, "missing" as const]) {
    const { ports, renamed } = rig(unreachable, curl);
    await assert.rejects(download(ports, PRIMER, "/s/a.pdf", quiet), { message: "the server couldn't be reached" });
    assert.equal(renamed.length, 0);
  }
  const gone = rig(unreachable, { code: 22, stdout: "404" });
  await assert.rejects(download(gone.ports, PRIMER, "/s/a.pdf", quiet), /answered 404/);
});

test("progress follows the file, and leaving the tab stops the program", async () => {
  const { ports, killed, grow, tick, removed } = rig(unreachable, "hangs");
  let wanted = true;
  const seen: number[] = [];
  const running = download(ports, PRIMER, "/s/a.pdf", { wanted: () => wanted, onBytes: (bytes) => seen.push(bytes) });
  const ended = assert.rejects(running);
  await settle();
  await settle();
  grow(4096);
  await tick();
  assert.deepEqual(seen, [4096]);
  wanted = false;
  await tick();
  assert.deepEqual(killed, [7]);
  await ended;
  assert.equal(removed.length, 1);
});

test("a dropped connection picks up where it stopped, for as long as each try gets further", async () => {
  const exits = [18, 56, 0];
  let size = 0;
  const { ports, renamed } = rig(unreachable, { code: 0, stdout: "206" });
  let tries = 0;
  ports.sizes = async () => [size];
  ports.commands = { run: async (_command: string, args: string[]) => {
    assert.equal(args[args.indexOf("--continue-at") + 1], "-");
    size += 1000;
    return { code: exits[tries++], stdout: "206" };
  }, stop: () => {} } as unknown as Commands;
  await download(ports, PRIMER, "/s/a.pdf", quiet);
  assert.deepEqual([tries, renamed.length], [3, 1]);
  let stuck = 0;
  ports.commands = { run: async () => { stuck++; return { code: 18, stdout: "206" }; }, stop: () => {} } as unknown as Commands;
  await assert.rejects(download(ports, PRIMER, "/s/b.pdf", quiet), /kept dropping/);
  assert.equal(stuck, 2, "a try that adds nothing is the last one");
});

const curl = systemDownload("http://x/", "/x").command;

test("the real system downloader writes the file, follows no redirect to plain HTTP and reports errors", { skip: existsSync(curl) ? false : `${curl} isn't here` }, async () => {
  const dir = mkdtempSync(join(tmpdir(), "darkline-download-"));
  const body = Buffer.concat([Buffer.from("%PDF-1.7\n"), Buffer.alloc(300_000, 7)]);
  const agents: unknown[] = [];
  const server = createServer((request, response) => {
    agents.push(request.headers["user-agent"]);
    const from = Number(/bytes=(\d+)-/.exec(request.headers.range ?? "")?.[1] ?? 0);
    if (request.url === "/drops.pdf") {
      response.writeHead(from ? 206 : 200, { "content-length": body.length - from, "accept-ranges": "bytes", ...(from ? { "content-range": `bytes ${from}-${body.length - 1}/${body.length}` } : {}) });
      if (body.length - from <= 100_000) response.end(body.subarray(from));
      else response.write(body.subarray(from, from + 100_000), () => setTimeout(() => response.destroy(), 30));
    } else if (request.url === "/gone.pdf") response.writeHead(404).end("no");
    else if (request.url === "/moved.pdf") response.writeHead(302, { location: "/a.pdf" }).end();
    else response.writeHead(200, { "content-type": "application/pdf" }).end(body);
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  const base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  let next = 1;
  const outputs: Array<(event: Output) => void> = [];
  const exits: Array<(event: Exited) => void> = [];
  const ports: DownloadPorts = {
    fetchToFile: unreachable,
    mkdir: async (path) => mkdirSync(path, { recursive: true }),
    rename: async (from, to) => renameSync(from, to),
    removeAll: async (path) => rmSync(path, { recursive: true, force: true }),
    sizes: async (path) => readdirSync(path).map((name) => statSync(join(path, name)).size),
    commands: new Commands({
      spawn: async (command, args) => {
        const id = next++;
        const child = spawn(command, args);
        child.stdout.on("data", (data) => outputs.forEach((heard) => heard({ id, stream: "stdout", data: String(data) })));
        child.on("close", (code) => exits.forEach((heard) => heard({ id, code, signal: null })));
        return { id };
      },
      write: async () => {},
      kill: async () => {},
      onOutput: (listener) => outputs.push(listener),
      onExit: (listener) => exits.push(listener),
    }),
    defer: (run, ms) => setTimeout(run, ms),
    cancel: (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>),
  };
  try {
    writeFileSync(join(dir, "keep"), "");
    await download(ports, `${base}/a.pdf?x=[1]&y={2}`, join(dir, "a.pdf"), quiet);
    assert.ok(readFileSync(join(dir, "a.pdf")).equals(body));
    await download(ports, `${base}/drops.pdf`, join(dir, "d.pdf"), quiet);
    assert.ok(readFileSync(join(dir, "d.pdf")).equals(body), "three dropped connections add up to the same file");
    await assert.rejects(download(ports, `${base}/gone.pdf`, join(dir, "b.pdf"), quiet), /answered 404/);
    await assert.rejects(download(ports, `${base}/moved.pdf`, join(dir, "c.pdf"), quiet), /couldn't be reached/);
    assert.deepEqual(readdirSync(dir).sort(), ["a.pdf", "d.pdf", "keep"]);
    assert.deepEqual(new Set(agents), new Set([undefined]), "it says no more about the reader than Ardia's own downloader");
  } finally {
    server.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

test("links written loosely still open, and anything that isn't the web doesn't", () => {
  const base = "https://a.test/docs/guide.pdf?v=2";
  const web = (raw: string, from = base) => {
    const target = linkTarget(raw, from);
    return target?.kind === "web" ? target.url : null;
  };
  assert.equal(web(" https://x.test/a b\n"), "https://x.test/a b");
  assert.equal(web("HTTP://X.test"), "HTTP://X.test");
  assert.equal(web("www.x.test/a"), "https://www.x.test/a");
  assert.equal(web("x.test:8080/a"), "https://x.test:8080/a");
  assert.equal(web("//cdn.test/a"), "https://cdn.test/a");
  assert.equal(web("other.pdf"), "https://a.test/docs/other.pdf");
  assert.equal(web("../up.html#s"), "https://a.test/up.html#s");
  assert.equal(web("/root?q=1"), "https://a.test/root?q=1");
  assert.equal(web("other.pdf", "file:///x/a.pdf"), null);
  for (const raw of ["javascript:alert(1)", " java\nscript:alert(1)", "file:///etc/passwd", "data:text/html,x", "ardia://settings", "vbscript:x", "", "  "]) assert.equal(linkTarget(raw, base), null, raw);
  assert.deepEqual(linkTarget("sam@x.test", base), { kind: "copy", text: "sam@x.test" });
  assert.deepEqual(linkTarget("tel:+1-555", base), { kind: "copy", text: "+1-555" });
  assert.deepEqual(linkTarget("#page=4", base), { kind: "page", page: 3 });
  assert.equal(joinUrl("https://a.test", "x"), "https://a.test/x");
});

test("a start removes the PDFs and tiles a quit or crash left, and a missing folder doesn't stop it", async () => {
  const removed: string[] = [];
  await removeLeftovers("/data/pdf-viewer", async (path) => {
    removed.push(path);
    if (path.endsWith("documents")) throw new Error("not found");
  });
  assert.deepEqual(removed.sort(), ["/data/pdf-viewer/documents", "/data/pdf-viewer/tile-cache"]);
});
