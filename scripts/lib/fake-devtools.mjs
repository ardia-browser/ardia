import { createHash } from "node:crypto";
import http from "node:http";

function frame(text) {
  const body = Buffer.from(text);
  const head = body.length < 126 ? Buffer.from([0x81, body.length]) : Buffer.from([0x81, 126, body.length >> 8, body.length & 255]);
  return Buffer.concat([head, body]);
}

function readFrames(buffer) {
  const messages = [];
  let at = 0;
  while (buffer.length - at >= 6) {
    let length = buffer[at + 1] & 127;
    let offset = at + 2;
    if (length === 126) {
      length = buffer.readUInt16BE(offset);
      offset += 2;
    }
    if (buffer.length < offset + 4 + length) break;
    const mask = buffer.subarray(offset, offset + 4);
    const payload = Buffer.from(buffer.subarray(offset + 4, offset + 4 + length).map((byte, index) => byte ^ mask[index % 4]));
    if ((buffer[at] & 15) === 1) messages.push(payload.toString());
    at = offset + 4 + length;
  }
  return { messages, rest: buffer.subarray(at) };
}

export async function silentDevtools({ userAgent, targets = [{ id: "t1", type: "page", url: "about:blank" }], answers = {}, crashOn = null } = {}) {
  const seen = [];
  const sockets = new Set();
  const server = http.createServer((req, res) => {
    const { port } = server.address();
    const body = req.url === "/json/version"
      ? { Browser: "Mock/1", "User-Agent": userAgent, webSocketDebuggerUrl: `ws://127.0.0.1:${port}/browser` }
      : targets.map((target) => ({ ...target, webSocketDebuggerUrl: `ws://127.0.0.1:${port}/${target.id}` }));
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify(body));
  });
  server.on("upgrade", (req, socket) => {
    sockets.add(socket);
    socket.on("error", () => {});
    const accept = createHash("sha1").update(`${req.headers["sec-websocket-key"]}258EAFA5-E914-47DA-95CA-C5AB0DC85B11`).digest("base64");
    socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
    let pending = Buffer.alloc(0);
    socket.on("data", (chunk) => {
      const { messages, rest } = readFrames(Buffer.concat([pending, chunk]));
      pending = rest;
      for (const text of messages) {
        const { id, method, params } = JSON.parse(text);
        seen.push(method);
        if (method === crashOn) {
          crashOn = null;
          socket.end(frame(JSON.stringify({ method: "Inspector.targetCrashed" })));
          continue;
        }
        const results = { "Target.createTarget": { targetId: "t1" }, "Target.closeTarget": { success: true }, "Page.enable": {}, "Inspector.enable": {}, "Page.navigate": { frameId: "f1" }, ...answers };
        if (!(method in results)) continue;
        const answer = (result) => socket.write(frame(JSON.stringify({ id, result })));
        const result = typeof results[method] === "function" ? results[method](seen, params) : results[method];
        if (result instanceof Promise) result.then(answer);
        else answer(result);
      }
    });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return {
    port: server.address().port,
    seen,
    close: () => {
      for (const socket of sockets) socket.destroy();
      return new Promise((done) => server.close(done));
    },
  };
}
