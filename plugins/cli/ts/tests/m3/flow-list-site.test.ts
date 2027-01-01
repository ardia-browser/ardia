import { afterEach, expect, test } from "bun:test";
import type { Step } from "../../src/browse/flows/flowlog.ts";
import { buildFlow, runLocal, save } from "../../src/browse/flows/flows.ts";
import { cleanup, scratchDir } from "./capture-helpers.ts";

afterEach(cleanup);

function saveFlow(root: string, name: string, url: string): void {
  const step = (seq: number, replay: string[]): Step => ({ seq, command: replay, before: url, replay, url, ok: true, origins: [], unkept: [], requests: [] });
  save(root, buildFlow(name, [step(1, ["open", url]), step(2, ["click", "#go"])], {}, null, null, "", [], true)[0]);
}

test("flow list --site lists only that site's flows, like flow list <site>", () => {
  const root = scratchDir();
  saveFlow(root, "buy", "https://shop.test/");
  saveFlow(root, "read", "https://news.test/");
  const sites = (argv: string[]) => (runLocal(root, ["list", ...argv]).data as { flows: { site: string }[] }).flows.map((flow) => flow.site);
  expect(sites(["--site", "shop.test"])).toEqual(["shop.test"]);
  expect(sites(["--site=https://shop.test/cart"])).toEqual(["shop.test"]);
  expect(sites(["news.test"])).toEqual(["news.test"]);
  expect(sites([])).toEqual(["news.test", "shop.test"]);
});
