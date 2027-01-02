import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "bun:test";
import "../libc-loaded.ts";
import { parseCommand } from "../../src/commands.ts";
import type { Context } from "../../src/runner.ts";
import { FakeArdia } from "../fake-ardia.ts";

test("tabs move asks where to move the tabs when no place is given", async () => {
  const folder = fs.mkdtempSync(path.join("/tmp", "tm-"));
  const ardia = await new FakeArdia(path.join(folder, "ArdiaControl.sock")).start();
  ardia.replies.set("apply", () => ({ ok: true, results: [{ op: "tab.move", tabs: ["tab-1"] }], tabs: [] }));
  const said: string[] = [];
  const context = {
    say: async (text: string) => void said.push(text),
    complain: (text: string) => void said.push(text),
    committed: () => {},
    noteCount: () => {},
    noteErrorCode: () => {},
  } as unknown as Context;
  const move = async (...argv: string[]) => {
    said.length = 0;
    const route = parseCommand(["tabs", "move", "tab-1", ...argv, "--data-dir", folder]);
    assert.ok(route);
    return [await route.command.run(context), ...said];
  };
  try {
    const refused = [1, "ardia tabs move: give --group, --top, --before, --after, --window or --profile"];
    assert.deepEqual(await move(), refused);
    for (const flag of ["--group", "--before", "--after", "--window", "--profile"]) assert.deepEqual(await move(flag, ""), refused);
    assert.equal(ardia.of("apply").length, 0);
    for (const place of [["--top"], ["--group", "g-1"], ["--before", "tab-2"], ["--after", "tab-2"], ["--window", "w-2"], ["--profile", "Work"]]) {
      assert.deepEqual(await move(...place), [0, "moved tab-1"]);
    }
    assert.equal(ardia.of("apply").length, 6);
  } finally {
    await ardia.stop();
    fs.rmSync(folder, { recursive: true, force: true });
  }
});
