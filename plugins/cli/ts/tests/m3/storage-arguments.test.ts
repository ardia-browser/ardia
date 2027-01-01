import { expect, test } from "bun:test";
import { cmdStorage } from "../../src/browse/commands/storage.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

test("remove asks for its key instead of saying it removed one", async () => {
  try {
    const { browser, ctx } = rig();
    const removed = () =>
      browser.sent
        .filter((entry) => entry.method === "Runtime.callFunctionOn" && JSON.stringify(entry.params).includes('"remove"'))
        .map((entry) => (entry.params["arguments"] as { value?: unknown }[]).map((item) => item.value).slice(-3));
    for (const current of ["TARGET", null]) {
      ctx.state.current = current;
      for (const kind of ["local", "session"]) {
        for (const [given, usage] of [[["remove"], "remove <key>"], [["set", "token"], "set <key> <value>"]] as const) {
          const error = await cmdStorage(ctx, [kind, ...given]).catch((thrown: unknown) => thrown);
          expect(error).toBeInstanceOf(Usage);
          expect((error as Usage).text).toBe(`Usage: ardia browse storage ${kind} ${usage}`);
        }
      }
    }
    ctx.state.current = "TARGET";
    expect(removed()).toEqual([]);
    for (const key of ["token", "null", ""]) expect((await cmdStorage(ctx, ["local", "remove", key])).text).toBe("✓ Done");
    expect(removed()).toEqual([["local", "remove", "token"], ["local", "remove", "null"], ["local", "remove", ""]]);
    expect((await cmdStorage(ctx, ["local", "clear"])).text).toBe("✓ Storage cleared");
  } finally {
    cleanup();
  }
});
