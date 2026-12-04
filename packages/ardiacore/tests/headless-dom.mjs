import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";

export const QUIET_CHROME_FLAGS = [
  "--use-mock-keychain",
  "--disable-background-networking",
  "--disable-component-update",
  "--disable-sync",
  "--no-first-run",
  "--no-default-browser-check",
];

export function dumpEnd() {
  const token = randomBytes(12).toString("hex");
  const half = token.length / 2;
  return {
    script: `document.body.append(Object.assign(document.createElement("i"), { id: "dump-end-" + ${JSON.stringify(token.slice(0, half))} + ${JSON.stringify(token.slice(half))} }));`,
    marker: `<i id="dump-end-${token}"></i></body></html>`,
  };
}

function stopTree(child) {
  if (!child.pid) return;
  if (process.platform === "win32") {
    const stopped = spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore", windowsHide: true });
    if (stopped.status !== 0) child.kill();
    return;
  }
  try {
    process.kill(-child.pid, "SIGKILL");
  } catch {
    child.kill("SIGKILL");
  }
}

export function dumpDom(chrome, args, { marker, timeoutMs = 60_000 }) {
  if (!marker) throw new Error("dumpDom needs the end marker the page writes last (see dumpEnd)");
  return new Promise((resolve, reject) => {
    const child = spawn(chrome, args, { detached: process.platform !== "win32", windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });
    let out = "";
    let err = "";
    let outcome = null;
    let closed = false;
    const settle = () => {
      if (!outcome || !closed) return;
      clearTimeout(timer);
      if (outcome.error) reject(outcome.error);
      else resolve(outcome.dom);
    };
    const end = (result) => {
      if (outcome) return;
      outcome = result;
      stopTree(child);
      child.stdout.destroy();
      child.stderr.destroy();
      settle();
    };
    const timer = setTimeout(() => {
      end({ error: new Error(`${chrome} dumped no complete document within ${timeoutMs} ms`) });
      closed = true;
      settle();
    }, timeoutMs);
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      out += chunk;
      if (out.includes(marker)) end({ dom: out });
    });
    child.stderr.on("data", (chunk) => {
      err = (err + chunk).slice(-4_000);
    });
    child.on("error", (error) => {
      end({ error });
      closed = true;
      settle();
    });
    child.on("exit", () => stopTree(child));
    child.on("close", (code, signal) => {
      if (out.includes(marker)) end({ dom: out });
      else {
        const tail = err.trim().split("\n").slice(-3).join(" | ");
        end({ error: new Error(`${chrome} exited (code ${code}, signal ${signal}) before dumping a complete document${tail ? `: ${tail}` : ""}`) });
      }
      closed = true;
      settle();
    });
  });
}
