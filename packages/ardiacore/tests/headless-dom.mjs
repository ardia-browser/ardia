import { spawn } from "node:child_process";

export const QUIET_CHROME_FLAGS = [
  "--use-mock-keychain",
  "--disable-background-networking",
  "--disable-component-update",
  "--disable-sync",
  "--no-first-run",
  "--no-default-browser-check",
];

const complete = (out) => /<\/html>\s*$/.test(out);

export function dumpDom(chrome, args, { timeoutMs = 60_000 } = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(chrome, args, { detached: true, stdio: ["ignore", "pipe", "pipe"] });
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
    const killGroup = () => {
      try {
        process.kill(-child.pid, "SIGKILL");
      } catch {}
    };
    const end = (result) => {
      if (outcome) return;
      outcome = result;
      killGroup();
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
      if (complete(out)) end({ dom: out });
    });
    child.stderr.on("data", (chunk) => {
      err = (err + chunk).slice(-4_000);
    });
    child.on("error", (error) => {
      end({ error });
      closed = true;
      settle();
    });
    child.on("exit", killGroup);
    child.on("close", (code, signal) => {
      if (complete(out)) end({ dom: out });
      else {
        const tail = err.trim().split("\n").slice(-3).join(" | ");
        end({ error: new Error(`${chrome} exited (code ${code}, signal ${signal}) before dumping a complete document${tail ? `: ${tail}` : ""}`) });
      }
      closed = true;
      settle();
    });
  });
}
