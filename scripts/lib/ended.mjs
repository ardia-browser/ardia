import { spawnSync } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import { hasEnded } from "./pid.mjs";
import { STUCK } from "./stuck.mjs";

const stateOf = (pid) => spawnSync("ps", ["-o", "stat=", "-p", String(pid)], { encoding: "utf8" }).stdout ?? "";

export async function ended(pid, { limit = STUCK, now = Date.now, wait = sleep, signal = (id) => process.kill(id, 0), state = stateOf } = {}) {
  if (!Number.isSafeInteger(pid) || pid <= 1) throw new Error(`${pid} is not the id of a process a test started`);
  for (const end = now() + limit; ; await wait(20)) {
    try {
      signal(pid);
    } catch (error) {
      if (error.code === "ESRCH") return true;
      throw error;
    }
    if (hasEnded(state(pid).trim())) return true;
    if (now() >= end) return false;
  }
}
