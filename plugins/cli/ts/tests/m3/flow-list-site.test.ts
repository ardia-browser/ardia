import { afterEach, expect, test } from "bun:test";
import { Usage } from "../../src/browse/daemon-errors.ts";
import type { Step } from "../../src/browse/flows/flowlog.ts";
import { buildFlow, runLocal, save } from "../../src/browse/flows/flows.ts";
import { cleanup, scratchDir } from "./capture-helpers.ts";

afterEach(cleanup);

function saveFlow(root: string, name: string, url: string): void {
  const step = (seq: number, replay: string[]): Step => ({ seq, command: replay, before: url, replay, url, ok: true, origins: [], unkept: [], requests: [] });
  save(root, buildFlow(name, [step(1, ["open", url]), step(2, ["click", "#go"])], {}, null, null, "", [], true)[0]);
}

function listSites(root: string, argv: string[]): string[] {
  return (runLocal(root, ["list", ...argv]).data as { flows: { site: string }[] }).flows.map((flow) => flow.site);
}

test("flow list honors --site, positional site, and no filter", () => {
  const root = scratchDir();
  saveFlow(root, "buy", "https://shop.test/");
  saveFlow(root, "read", "https://news.test/");
  expect(listSites(root, ["--site", "shop.test"])).toEqual(["shop.test"]);
  expect(listSites(root, ["--site=https://shop.test/cart"])).toEqual(["shop.test"]);
  expect(listSites(root, ["news.test"])).toEqual(["news.test"]);
  expect(listSites(root, [])).toEqual(["news.test", "shop.test"]);
});

test("flow list rejects empty, conflicting, and extra site arguments", () => {
  const root = scratchDir();
  saveFlow(root, "buy", "https://shop.test/");
  saveFlow(root, "read", "https://news.test/");
  const cases: readonly (readonly [string[], string])[] = [
    [["--site", ""], "isn't a site"],
    [["--site="], "isn't a site"],
    [["shop.test", "--site", "news.test"], "Usage: ardia browse flow list [site] | --site <site>"],
    [["shop.test", "--site", ""], "Usage: ardia browse flow list [site] | --site <site>"],
    [["shop.test", "news.test"], "Usage: ardia browse flow list [site] | --site <site>"],
  ];
  for (const [argv, message] of cases) {
    let caught: unknown;
    try {
      runLocal(root, ["list", ...argv]);
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(Usage);
    expect((caught as Usage).text).toContain(message);
  }
});
