import { once } from "node:events";
import { groupAlive } from "./pid.mjs";

export function killGroup(pgid) {
  try {
    process.kill(-pgid, "SIGKILL");
  } catch (error) {
    if (error.code !== "ESRCH" && error.code !== "EPERM") throw error;
  }
}

export async function endGroup(child, patience = 10_000, { now = Date.now, wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms)) } = {}) {
  if (child.pid === undefined) return;
  const running = child.exitCode === null && child.signalCode === null;
  const exited = running ? once(child, "exit") : null;
  if (running) child.kill("SIGKILL");
  let signalled = false;
  for (const deadline = now() + patience; groupAlive(child.pid); signalled = true) {
    if (signalled && now() > deadline) throw new Error(`the process group of ${child.spawnargs.join(" ").slice(0, 200)} (${child.pid}) still runs`);
    killGroup(child.pid);
    await wait(20);
  }
  await exited;
}
