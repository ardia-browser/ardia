import { describe, expect, test } from "bun:test";
import "../libc-loaded.ts";
import "../../src/browse/commands/all.ts";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { begin, end, logOf, type Step } from "../../src/browse/flows/flowlog.ts";
import { buildFlow, cmdFlow } from "../../src/browse/flows/flows.ts";
import { Page } from "../../src/browse/state/page.ts";
import { State } from "../../src/browse/state/state.ts";

const SECRET = "-hunter2 demo";

async function recorded(argv: string[], error: Usage | null = null, ref: { role: string; name: string } | null = null): Promise<{ step: Step; shown: string; saved: string; action: Record<string, unknown> | undefined }> {
  const state = new State({ session: "pos", key: "", browseFd: null, noAutoDialog: false, pinTab: false, dataRoot: "/nonexistent" }, () => Promise.reject(new Error("unused")));
  const page = new Page(state, "T1");
  page.sessionId = "S1";
  page.url = "https://example.test/login";
  page.mainFrame = "F1";
  page.call = (async () => ({ secret: true, field: "password" })) as unknown as Page["call"];
  state.pages.set("T1", page);
  state.current = "T1";
  if (ref !== null) state.refs.set("e4", ref as never);
  const ctx = new Ctx(state, {}, process.cwd(), {}, null, "flow");
  await end(ctx, await begin(ctx, "open", ["https://example.test/login"]));
  await end(ctx, await begin(ctx, argv[0] as string, argv.slice(1)), error);
  await end(ctx, await begin(ctx, "click", ["#submit"]));
  const log = logOf(state);
  const steps = await cmdFlow(ctx, ["steps", "--all"]);
  const [flow] = buildFlow("demo", log.steps, {}, null, null, "now", log.knownSecrets(), true);
  const row = (flow as { steps: { action?: Record<string, unknown> }[] }).steps[1];
  return { step: log.steps[1] as Step, shown: `${steps.text}\n${JSON.stringify(steps.data)}`, saved: JSON.stringify(flow), action: row?.action };
}

describe("a flow never keeps a password typed into the page", () => {
  for (const [argv, replay] of [
    [["fill", "#pw", SECRET], ["fill", "#pw", SECRET]],
    [["fill", "#pw", SECRET, "--within", "#login"], ["fill", "#pw", SECRET, "--within", "#login"]],
    [["fill", "--within=#login", "#pw", SECRET], ["fill", "#pw", SECRET, "--within", "#login"]],
    [["type", "#pw", SECRET, "--within", "#login"], ["type", "#pw", SECRET, "--within", "#login"]],
    [["keyboard", "type", SECRET], ["keyboard", "type", SECRET]],
    [["find", "label", "Password", "fill", "hunter2 demo", "--within", "#login"], ["find", "label", "Password", "fill", "hunter2 demo", "--within", "#login"]],
    [["find", "Password", "fill", "hunter2 demo"], ["find", "text", "Password", "fill", "hunter2 demo"]],
  ] as const) {
    test(argv.join(" "), async () => {
      const { step, shown, saved, action } = await recorded([...argv]);
      expect(step.replay).toEqual([...replay]);
      if (replay.includes("--within" as never)) expect(action?.["within"]).toBe("#login");
      expect(step.replay?.[step.typed?.index as number]).toBe(step.typed?.value as string);
      expect(shown).not.toContain("hunter2");
      expect(saved).not.toContain("hunter2");
      if (argv[0] !== "keyboard") expect(action?.["value"]).toBe("{{password}}");
    });
  }

  test("a ref inside --within keeps the text where the replay has it", async () => {
    const { step, shown, saved, action } = await recorded(["fill", "@e4", SECRET, "--within", "#login"], null, { role: "textbox", name: "Password" });
    expect(step.replay).toEqual(["fill", 'role=textbox[name="Password"]', SECRET, "--within", "#login"]);
    expect(step.typed?.index).toBe(2);
    expect(shown + saved).not.toContain("hunter2");
    expect(action?.["value"]).toBe("{{password}}");
  });

  test("a ref with no name to find it by still hides text given as several words", async () => {
    const { step, shown, saved } = await recorded(["fill", "@e9", "hunter2", "demo"]);
    expect(step.replay).toBeNull();
    expect(shown + saved).not.toContain("hunter2");
  });

  test("a container ref with no name hides text given to find as several words", async () => {
    const { step, shown, saved, action } = await recorded(["find", "label", "Password", "fill", "hunter2", "demo", "--within", "@e9"]);
    expect(step.replay?.[step.typed?.index as number]).toBe("hunter2 demo");
    expect(action).toBeUndefined();
    expect(shown + saved).not.toContain("hunter2");
  });

  for (const argv of [
    ["fill", "#pw", SECRET, "--bogus"],
    ["type", "#pw", SECRET, "--bogus"],
    ["keyboard", "type", SECRET, "--bogus"],
    ["keyboard", "hunter2 demo"],
    ["find", "label", "Password", "fill", "hunter2 demo", "--bogus"],
    ["find", "Password", "fill", "hunter2 demo", "--bogus"],
  ]) {
    test(`${argv.join(" ")} is refused and its words aren't kept`, async () => {
      const { step, shown, saved } = await recorded(argv, new Usage("refused"));
      expect(step.command).toEqual([argv[0] as string, "<redacted>"]);
      expect(shown + saved).not.toContain("hunter2");
    });
  }

  test("a refused command that types nothing stays readable", async () => {
    const { step } = await recorded(["click", "#save", "--bogus"], new Usage("Unknown flag: --bogus"));
    expect(step.command).toEqual(["click", "#save", "--bogus"]);
  });
});
