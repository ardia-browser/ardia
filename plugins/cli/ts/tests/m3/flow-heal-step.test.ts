import { afterEach, expect, test } from "bun:test";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { buildFlow, load, runLocal, save, validate } from "../../src/browse/flows/flows.ts";
import { cleanup, scratchDir } from "./capture-helpers.ts";

afterEach(cleanup);

test("flow heal asks for --step when it gets a new locator without one", () => {
  const root = scratchDir();
  const url = "https://shop.example.com/";
  const step = { before: url, url, ok: true, origins: [], unkept: [], requests: [] };
  const click = { ...step, seq: 2, command: ["click", "#old"], replay: ["find", "role", "button", "click", "--name", "Find", "--exact"] };
  const [flow] = buildFlow("find", [{ ...step, seq: 1, command: ["open", url], replay: ["open", url] }, click] as never, {}, null, null, "", [], true);
  save(root, validate(flow));
  const before = load(root, "example.com", "find");
  for (const given of [["--selector", "#buy"], ["--role", "button", "--name", "Buy"], ["--apply", "--selector", "#buy"]]) {
    expect(() => runLocal(root, ["heal", "find", ...given])).toThrow(Usage);
    expect(() => runLocal(root, ["heal", "find", ...given])).toThrow("needs --step <n>");
  }
  expect(load(root, "example.com", "find")).toEqual(before);
  expect(runLocal(root, ["heal", "find"]).text).toContain("0 recorded fallbacks");
});
