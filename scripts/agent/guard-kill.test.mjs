import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const guard = join(dirname(fileURLToPath(import.meta.url)), "guard-kill");

function verdict(command) {
  const run = spawnSync(guard, [], { input: JSON.stringify({ tool_input: { command } }), encoding: "utf8" });
  return run.status === 2 ? "blocked" : "allowed";
}

const blocked = [
  "pkill -f ardia",
  "killall Ardia",
  "pgrep -f gpui-checks | xargs kill",
  "kill $(pgrep -f scripts/agent/run)",
  "for p in $(pgrep -f 'scripts/agent/run|gpui-checks.sh'); do kill $p; done",
  "for p in $(pgrep -f cargo); do kill -TERM \"$p\"; done",
  "pids=$(pgrep -f bb-push); kill $pids",
  "ps -Ao pid,command | grep gpui | awk '{print $1}' | while read p; do kill $p; done",
  "kill -9 $(lsof -t -i :9611)",
  "lsof -t -i :9611 > /tmp/p; kill $(cat /tmp/p)",
  "kill $(lsof -ti :9611)",
  "lsof -nPti :9611 | xargs kill",
  "pids=$(pgrep -f bb-push); command kill $pids",
  "pids=$(pgrep -f bb-push); env kill $pids",
  "pids=\"$(pgrep -f bb-push)\"; kill $pids",
  "echo \"'\"; pkill -f cargo; echo \"'\"",
  "echo \"don't\"; pgrep -f 'cargo' | xargs kill",
  "LC_ALL=C pgrep -f cargo | xargs kill",
  "echo \"$(printf '(')\"; pkill -f cargo",
  "pids=\"$(pgrep -f 'worker[(]')\"; kill $pids",
  "LC_ALL=\"$(printf C)\" pgrep -f cargo | xargs kill",
];

const allowed = [
  "kill 4242",
  "kill -TERM 4242 4243",
  "pkill -P 4242",
  "pkill -P $pid",
  "pgrep -fl gpui-checks",
  "ps -Ao pid,command | grep gpui",
  "lsof -t -i :9611",
  "echo 'kill $(pgrep x)'",
  "git log --grep=kill",
  "rg pgrep scripts/agent/guard-kill; kill 4242",
  "printf '%s\\n' pgrep; kill 4242",
  "lsof -ti :9611",
  "echo \"pids are $(echo 4242)\"; kill 4242",
  "echo \"\\$(pkill -f cargo)\"",
  "echo \"x\"pkill",
  "echo \"$(printf ')')\"; kill 4242",
];

for (const command of blocked) {
  test(`blocks: ${command}`, () => assert.equal(verdict(command), "blocked"));
}

for (const command of allowed) {
  test(`allows: ${command}`, () => assert.equal(verdict(command), "allowed"));
}
