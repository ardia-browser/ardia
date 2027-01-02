import { afterEach, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import type { Step } from "../../src/browse/flows/flowlog.ts";
import { addEpisodes } from "../../src/browse/flows/episodes.ts";
import { buildFlow, remove, runLocal, save } from "../../src/browse/flows/flows.ts";
import type { Episode } from "../../src/browse/flows/replay.ts";
import { cleanup, scratchDir } from "./capture-helpers.ts";

afterEach(cleanup);

const PAGE = "https://shop.example.com/";

function step(seq: number, replay: string[]): Step {
  return { seq, command: replay, before: PAGE, replay, url: PAGE, ok: true, origins: [], unkept: [], requests: [] };
}

test("flow rm also removes the failed runs kept for the flow", () => {
  const root = scratchDir();
  const [flow] = buildFlow("find", [step(1, ["open", PAGE]), step(2, ["click", "#go"])], {}, null, null, "", [], true);
  const failed: Episode = {
    kind: "fallback", at: "2026-12-01T00:00:00Z", flow: "find", site: "example.com", seq: 2, type: "click", intent: "click the element",
    url: PAGE, tier: null, candidate: null, fingerprint: null, tried: [], snapshot: "button Go",
  };
  save(root, flow);
  addEpisodes(root, "example.com", "find", [failed]);
  expect(runLocal(root, ["rm", "find"]).text).toBe("✓ Removed flow find for example.com");
  expect(fs.readdirSync(path.join(root, "Flows", "example.com"))).toEqual([]);
  save(root, flow);
  expect(runLocal(root, ["heal", "find"]).text).toBe("find on example.com: 0 recorded fallbacks");
  expect(runLocal(root, ["rm", "find"]).text).toBe("✓ Removed flow find for example.com");
});

test("the flow stays when its failed runs can't be removed, and the next flow rm removes both", () => {
  const root = scratchDir();
  const folder = path.join(root, "Flows", "example.com");
  fs.mkdirSync(path.join(folder, "find.episodes.json"), { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(folder, "find.json"), "{}", { mode: 0o600 });
  expect(() => remove(root, "example.com", "find")).toThrow();
  expect(fs.existsSync(path.join(folder, "find.json"))).toBe(true);
  fs.rmdirSync(path.join(folder, "find.episodes.json"));
  expect(remove(root, "example.com", "find")).toBe(true);
  expect(fs.readdirSync(folder)).toEqual([]);
  fs.writeFileSync(path.join(folder, "find.episodes.json"), "{}", { mode: 0o600 });
  expect(remove(root, "example.com", "find")).toBe(false);
  expect(fs.readdirSync(folder)).toEqual([]);
});
