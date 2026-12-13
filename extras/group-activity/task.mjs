import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { promisify } from "node:util";

async function cli(args, signal) {
  const { stdout } = await promisify(execFile)("ardia", [...args, "--json"], { signal });
  return JSON.parse(stdout);
}

export async function runTask({ name, urls, plan }, work, invoke = cli) {
  if (!Array.isArray(urls) || !urls.length || !plan?.trim() || [...plan].length > 2048) {
    throw new Error("Supply URLs and a plan of up to 2048 characters.");
  }
  const session = randomUUID();
  const created = await invoke(["groups", "create", "--unpinned", "--name", name,
    ...urls.flatMap(url => ["--url", url])]);
  const { group, tabs } = created.results[0];
  const report = (op, fields = {}) => invoke(["call", "groups.activity", "--params",
    JSON.stringify({ group, session, op, ...fields })]);
  const controller = new AbortController();
  const { signal } = controller;
  const check = async (op, fields) => {
    signal.throwIfAborted();
    const { status } = await report(op, fields);
    if (status !== "working") controller.abort(new Error(status));
    signal.throwIfAborted();
  };
  await check("start", { plan });
  let timer;
  const watch = async () => {
    try {
      await check("status");
      timer = setTimeout(watch, 1000);
    } catch (error) {
      controller.abort(error);
    }
  };
  timer = setTimeout(watch, 1000);
  try {
    const result = await work({
      group, tabs, signal,
      async step(tab, action, args) {
        await check("step", { tab, action });
        return invoke(args, signal);
      },
    });
    signal.throwIfAborted();
    const { status } = await report("finish");
    if (status !== "complete") throw new Error(status);
    return result;
  } catch (error) {
    await report("stop").catch(() => {});
    throw error;
  } finally {
    controller.abort();
    clearTimeout(timer);
  }
}
