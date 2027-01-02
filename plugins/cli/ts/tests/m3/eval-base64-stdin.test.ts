import { afterEach, expect, test } from "bun:test";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { cmdEval } from "../../src/browse/commands/pagejs.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("eval -b decodes a script that comes from stdin", async () => {
  const script = "document.title";
  const encoded = Buffer.from(script).toString("base64");
  for (const argv of [["-b", "--stdin"], ["-b"], ["-b", encoded]]) {
    const { browser, state } = rig((method) => (method === "Runtime.evaluate" ? { result: { type: "string", value: "Shop" } } : undefined));
    const stdin = argv.includes(encoded) ? null : `${encoded}\n`;
    await cmdEval(new Ctx(state, {}, "/", {}, stdin, "eval"), argv);
    const ran = browser.sent.filter((entry) => entry.method === "Runtime.evaluate").map((entry) => entry.params["expression"]);
    expect(ran).toEqual([script]);
  }
});

test("eval --stdin without -b runs the script as it is", async () => {
  const { browser, state } = rig((method) => (method === "Runtime.evaluate" ? { result: { type: "number", value: 2 } } : undefined));
  await cmdEval(new Ctx(state, {}, "/", {}, "1 + 1\n", "eval"), ["--stdin"]);
  expect(browser.sent.filter((entry) => entry.method === "Runtime.evaluate").map((entry) => entry.params["expression"])).toEqual(["1 + 1\n"]);
});
