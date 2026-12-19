import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const trackpad = join(dirname(fileURLToPath(import.meta.url)), "trackpad");
const canRun = process.platform === "darwin" && spawnSync("swift", ["--version"]).status === 0;
const NO_SUCH_WINDOW = "999999999";

function run(...args) {
  return spawnSync(trackpad, args, { encoding: "utf8", timeout: 120_000 });
}

test("help names the horizontal axis and how its sign reads", { skip: !canRun }, () => {
  const help = run("--help");
  assert.equal(help.status, 0);
  assert.match(help.stdout, /\[--horizontal\] <pid> <window-number>/);
  assert.match(help.stdout, /positive delta\s+moves the fingers right/);
});

test("a horizontal swipe parses like a vertical one and only then looks for the window", { skip: !canRun }, () => {
  const sideways = run("--horizontal", String(process.pid), NO_SUCH_WINDOW, "100", "200", "-40", "12", "end");
  assert.equal(sideways.status, 1);
  assert.match(sideways.stderr, /no window 999999999 owned by pid/);
  const momentum = run("--horizontal", String(process.pid), NO_SUCH_WINDOW, "100", "200", "40", "3", "momentum");
  assert.equal(momentum.status, 1);
  const retouch = run("--horizontal", String(process.pid), NO_SUCH_WINDOW, "1", "2", "30", "4", "retouch", "1", "2", "-30", "4");
  assert.equal(retouch.status, 1);
});

test("horizontal input is bounded exactly as vertical input is", { skip: !canRun }, () => {
  for (const args of [
    ["--horizontal", String(process.pid), NO_SUCH_WINDOW, "1", "2", "10001", "1"],
    ["--horizontal", String(process.pid), NO_SUCH_WINDOW, "1", "2", "nan", "1"],
    ["--horizontal", String(process.pid), NO_SUCH_WINDOW, "1", "2", "5", "10001"],
    ["--horizontal", String(process.pid), NO_SUCH_WINDOW, "1", "2", "5", "3", "sideways"],
    ["--horizontal", String(process.pid), NO_SUCH_WINDOW, "1", "2"],
    [String(process.pid), "--horizontal", NO_SUCH_WINDOW, "1", "2", "5", "3"],
  ]) {
    const result = run(...args);
    assert.equal(result.status, 2, `${args.join(" ")} is a usage error`);
    assert.match(result.stdout, /Posts a two-finger trackpad scroll/);
  }
});
