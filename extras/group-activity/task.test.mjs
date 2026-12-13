import { test } from "node:test";
import assert from "node:assert/strict";
import { runTask } from "./task.mjs";

const config = { name: "Reading", urls: ["https://example.org"], plan: "Read the title" };
const read = ({ tabs, step }) => step(tabs[0], "Read title", ["call", "tabs.get", "-p", "tab=t"]);

function fixture(phase) {
  const calls = [];
  async function invoke(args) {
    if (args[0] === "groups") return { results: [{ group: "g", tabs: ["t"] }] };
    if (args[1] === "tabs.get") {
      calls.push("read");
      return { title: "Example" };
    }
    const { op, group, tab } = JSON.parse(args[3]);
    assert.equal(group, "g");
    if (op === "step") assert.equal(tab, "t");
    calls.push(op);
    return { status: op === "step" ? phase : op === "finish" ? "complete" : "working" };
  }
  return { calls, invoke };
}

test("reports the actual tab and finishes after the CLI returns", async () => {
  const { calls, invoke } = fixture("working");
  assert.equal((await runTask(config, read, invoke)).title, "Example");
  assert.deepEqual(calls, ["start", "step", "read", "finish"]);
});

for (const phase of ["stopped", "dismissed"]) {
  test(phase + " prevents the next CLI action", async () => {
    const { calls, invoke } = fixture(phase);
    await assert.rejects(runTask(config, read, invoke), new RegExp(phase));
    assert.deepEqual(calls, ["start", "step", "stop"]);
  });
}

test("worker errors stop the task", async () => {
  const { calls, invoke } = fixture("working");
  await assert.rejects(runTask(config, async () => { throw new Error("failed"); }, invoke), /failed/);
  assert.deepEqual(calls, ["start", "stop"]);
});

test("a refused completion cannot turn takeover into success", async () => {
  const { invoke } = fixture("working");
  await assert.rejects(runTask(config, read, async args => {
    if (args[1] === "groups.activity" && JSON.parse(args[3]).op === "finish") {
      return { status: "stopped" };
    }
    return invoke(args);
  }), /stopped/);
});

test("invalid plans fail before opening tabs", async () => {
  await assert.rejects(runTask({ ...config, plan: " " }, read, assert.fail), /plan/);
});
