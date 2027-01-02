import { expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import "../libc-loaded.ts";
import type { Option, Spec } from "../../src/argv.ts";
import { parseCommand } from "../../src/commands.ts";
import type { Context } from "../../src/runner.ts";
import { GROUP_SPECS, TAB_SPECS } from "../../src/workspace-cli.ts";
import { FakeArdia } from "../fake-ardia.ts";

type Outcome = { status: number; said: string[]; complaints: string[]; ops: unknown[] };
type Run = (...argv: string[]) => Promise<Outcome>;

async function withArdia(body: (run: Run) => Promise<void>): Promise<void> {
  const folder = fs.mkdtempSync(path.join("/tmp", "tm-"));
  const ardia = await new FakeArdia(path.join(folder, "ArdiaControl.sock")).start();
  ardia.replies.set("apply", (params) => ({ ok: true, results: params?.ops, tabs: [] }));
  const run: Run = async (...argv) => {
    const said: string[] = [];
    const complaints: string[] = [];
    const context = {
      say: async (text: string) => void said.push(text),
      complain: (text: string) => void complaints.push(text),
      committed: () => {},
      noteCount: () => {},
      noteErrorCode: () => {},
    } as unknown as Context;
    const sent = ardia.requests.length;
    const route = parseCommand([...argv, "--data-dir", folder]);
    if (route === undefined) throw new Error(`not parsed: ${argv.join(" ")}`);
    const status = await route.command.run(context);
    const ops = ardia.requests.slice(sent).flatMap(({ method, params }) => (method === "apply" ? (params?.ops as unknown[]) : [method]));
    return { status, said, complaints, ops: ops.filter((op) => op !== "hello") };
  };
  try {
    await body(run);
  } finally {
    await ardia.stop();
    fs.rmSync(folder, { recursive: true, force: true });
  }
}

const places = (spec: Spec | undefined): Option[] => (spec?.options ?? []).filter((option) => !["data_dir", "json"].includes(option.dest));
const argsOf = (option: Option): string[] => [option.names[0] as string, ...(option.kind === "value" ? [option.choices?.[0] ?? "x-1"] : [])];

const NEEDS_A_CHANGE: readonly (readonly [string[], Spec | undefined])[] = [
  [["tabs", "move", "tab-1"], TAB_SPECS.move],
  [["groups", "move", "g-1"], GROUP_SPECS.move],
  [["groups", "update", "g-1"], GROUP_SPECS.update],
];

test("a move or update that changes nothing is refused unsent and names every option that would change something", async () => {
  await withArdia(async (run) => {
    for (const [argv, spec] of NEEDS_A_CHANGE) {
      const refused = await run(...argv);
      expect(refused).toEqual({ status: 1, said: [], complaints: [expect.stringContaining(`ardia ${argv[0]} ${argv[1]}: give --`)], ops: [] });
      const named = [...(refused.complaints[0] ?? "").matchAll(/--[a-z-]+/g)].map(([name]) => name);
      expect(named.sort()).toEqual(places(spec).map((option) => option.names[0] as string).sort());
      for (const option of places(spec)) {
        const done = await run(...argv, ...argsOf(option));
        expect({ option: option.names[0], status: done.status, complaints: done.complaints, sent: done.ops.length }).toEqual({ option: option.names[0], status: 0, complaints: [], sent: 1 });
      }
    }
  });
});

test("tabs move sends each place as before and refuses an empty group alone", async () => {
  await withArdia(async (run) => {
    const cases: readonly (readonly [string[], Record<string, string | null>])[] = [
      [["--top"], { group: null }],
      [["--group", "Work"], { group: "Work" }],
      [["--before", "tab-2"], { before: "tab-2" }],
      [["--after", "g-1"], { after: "g-1" }],
      [["--window", "w-2"], { window: "w-2" }],
      [["--profile", "Work"], { profile: "Work" }],
      [["--top", "--after", "g-1"], { after: "g-1", group: null }],
      [["--group", "", "--window", "w-2"], { window: "w-2" }],
    ];
    for (const [place, fields] of cases) {
      expect(await run("tabs", "move", "tab-1", ...place)).toEqual({ status: 0, said: ["moved tab-1"], complaints: [], ops: [{ op: "tab.move", tabs: ["tab-1"], ...fields }] });
    }
    const refused = { status: 1, said: [], complaints: ["ardia tabs move: give --group, --top, --before, --after, --window or --profile"], ops: [] };
    expect(await run("tabs", "move", "tab-1", "tab-2")).toEqual(refused);
    expect(await run("tabs", "move", "tab-1", "--group", "")).toEqual(refused);
  });
});
