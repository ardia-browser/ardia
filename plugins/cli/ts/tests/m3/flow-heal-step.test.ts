import { afterEach, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import { Usage } from "../../src/browse/daemon-errors.ts";
import type { Step } from "../../src/browse/flows/flowlog.ts";
import { buildFlow, HEAL_FLAGS, load, runLocal, save, validate } from "../../src/browse/flows/flows.ts";
import { cleanup, scratchDir } from "./capture-helpers.ts";

afterEach(cleanup);

const PAGE = "https://shop.example.com/";
const SITE = "example.com";

function savedFlow(): string {
  const root = scratchDir();
  const step = (seq: number, command: string[], replay: string[]): Step => ({ seq, command, before: PAGE, replay, url: PAGE, ok: true, origins: [], unkept: [], requests: [] });
  const click = step(2, ["click", "#old"], ["find", "role", "button", "click", "--name", "Find", "--exact"]);
  save(root, validate(buildFlow("find", [step(1, ["open", PAGE], ["open", PAGE]), click], {}, null, null, "", [], true)[0]));
  return root;
}

function usageOf(root: string, args: string[]): string | null {
  try {
    runLocal(root, ["heal", "find", ...args]);
    return null;
  } catch (error) {
    if (error instanceof Usage) return error.text;
    throw error;
  }
}

test("flow heal names the missing or conflicting option and changes nothing", () => {
  const root = savedFlow();
  const before = load(root, SITE, "find");
  const cases: readonly (readonly [string[], string])[] = [
    [["--selector", "#buy"], "flow heal --selector needs --step <n>, the step to fix"],
    [["--selector", ""], "flow heal --selector needs --step <n>, the step to fix"],
    [["--role", "button", "--name", "Buy"], "flow heal --role needs --step <n>, the step to fix"],
    [["--name", "Buy"], "flow heal --name needs --step <n>, the step to fix"],
    [["--apply", "--selector", "#buy"], "flow heal --selector needs --step <n>, the step to fix"],
    [["--clear", "--selector", "#buy"], "flow heal --selector needs --step <n>, the step to fix"],
    [["--patch", "fix.json", "--selector", "#buy"], "flow heal takes --patch or --selector, not both"],
    [["--patch", "fix.json", "--step", "2", "--selector", "#buy"], "flow heal takes --patch or --step, not both"],
    [["--step", "2", "--selector", "#buy", "--role", "button"], "flow heal --role <role> and --name <name> go together"],
    [["--step", "2", "--selector", "#buy", "--name", "Buy"], "flow heal --role <role> and --name <name> go together"],
    [["--step", "2", "--selector", "#buy", "--role", "", "--name", "Buy"], "flow heal --role <role> and --name <name> go together"],
    [["--step", "2"], "flow heal --step n needs --selector <sel> or --role <role> --name <name>"],
    [["--patch", ""], "Can't read the heal patch"],
  ];
  for (const [args, message] of cases) expect(usageOf(root, args)).toContain(message);
  expect(load(root, SITE, "find")).toEqual(before);
});

test("every combination of flow heal options is refused or uses each locator it was given", () => {
  const patch = path.join(scratchDir(), "fix.json");
  fs.writeFileSync(patch, JSON.stringify({ steps: [{ seq: 2, selector: "#patched" }] }));
  const values: Record<string, string[]> = {
    "--site": ["--site", SITE],
    "--step": ["--step", "2"],
    "--selector": ["--selector", "#buy"],
    "--role": ["--role", "link"],
    "--name": ["--name", "Buy"],
    "--patch": ["--patch", patch],
    "--apply": ["--apply"],
    "--clear": ["--clear"],
  };
  const flags = Object.keys(HEAL_FLAGS);
  expect(Object.keys(values).sort()).toEqual([...flags].sort());
  const root = savedFlow();
  const original = load(root, SITE, "find");
  let accepted = 0;
  for (let mask = 0; mask < 1 << flags.length; mask += 1) {
    const given = new Set(flags.filter((_, index) => mask & (1 << index)));
    save(root, structuredClone(original));
    const refused = usageOf(root, [...given].flatMap((flag) => values[flag] as string[])) !== null;
    const locators = ["--selector", "--role", "--name"].filter((flag) => given.has(flag));
    const paired = given.has("--role") === given.has("--name");
    const valid = given.has("--patch") ? !given.has("--step") && locators.length === 0 : given.has("--step") ? locators.length > 0 && paired : locators.length === 0;
    expect({ given: [...given], refused }).toEqual({ given: [...given], refused: !valid });
    const now = load(root, SITE, "find");
    if (refused || (!given.has("--patch") && !given.has("--step"))) {
      expect(now).toEqual(original);
      continue;
    }
    accepted += 1;
    const action = now["steps"][1]["action"];
    const first = given.has("--patch") ? "#patched" : given.has("--selector") ? "#buy" : null;
    if (first !== null) expect(action["candidates"][0]["value"]).toContain(first.slice(1));
    if (given.has("--role")) expect(action["fingerprint"]).toEqual({ role: "link", name: "Buy" });
  }
  expect(accepted).toBe(32);
});
