import { describe, expect, test } from "bun:test";
import vm from "node:vm";
import "../libc-loaded.ts";
import "../../src/browse/commands/all.ts";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { FIND_ACTIONS } from "../../src/browse/commands/find.ts";
import { handlerOf } from "../../src/browse/commands/index.ts";
import { QUERY_IN } from "../../src/browse/commands/find-act.ts";
import { type Action, candidateArgv, fingerprintArgv } from "../../src/browse/flows/actions.ts";
import { begin, end, logOf, ON_ELEMENT, RECORDED } from "../../src/browse/flows/flowlog.ts";
import { buildFlow, cmdFlow, validate } from "../../src/browse/flows/flows.ts";
import { LIBRARY } from "../../src/browse/js/index.ts";
import { Page } from "../../src/browse/state/page.ts";
import { State } from "../../src/browse/state/state.ts";

type Saved = { action: Action | undefined; dropped: { id: string; why: string }[]; params: unknown[] };
type Recording = { secrets?: readonly string[]; given?: Readonly<Record<string, string>>; typedSecret?: boolean };

function context(typedSecret = false): Ctx {
  const state = new State({ session: "pos", key: "", browseFd: null, noAutoDialog: false, pinTab: false, dataRoot: "/nonexistent" }, () => Promise.reject(new Error("unused")));
  const page = new Page(state, "T1");
  page.sessionId = "S1";
  page.url = "https://example.test/";
  page.mainFrame = "F1";
  page.call = (async () => (typedSecret ? { secret: true, field: "password" } : {})) as unknown as Page["call"];
  state.pages.set("T1", page);
  state.page = async () => page;
  state.current = "T1";
  state.refs.set("e4", { role: "dialog", name: "Sign in" } as never);
  state.refs.set("e5", { role: "", name: "" } as never);
  return new Ctx(state, {}, process.cwd(), {}, null, "flow");
}

async function saved(argv: readonly string[], { secrets = [], given = {}, typedSecret = false }: Recording = {}): Promise<Saved> {
  const ctx = context(typedSecret);
  for (const [name, ...rest] of [["open", "https://example.test/"], argv, ["click", "#done"]] as [string, ...string[]][]) await end(ctx, await begin(ctx, name, rest));
  const [flow, report] = buildFlow("demo", logOf(ctx.state).steps, given, null, null, "", secrets, true) as unknown as [{ steps: { action?: Action }[]; params: unknown[] }, { dropped: Saved["dropped"] }];
  validate(flow);
  return { action: flow.steps[1]?.action, dropped: report.dropped, params: flow.params };
}

const words = (name: string) => (["fill", "type", "select"].includes(name) ? ["M"] : []);

async function takesWithin(name: string): Promise<boolean> {
  const argv = name === "find" ? ["text", "Save"] : ["#field", ...words(name)];
  try {
    await handlerOf(name)?.(context(), [...argv, "--within", " "]);
  } catch (error) {
    return String(error).includes("--within takes a container");
  }
  return false;
}

const scoped = [...ON_ELEMENT].filter((name) => name !== "scrollintoview");

describe("a saved step keeps the container it ran in", () => {
  test("every recorded command that takes --within is covered below", async () => {
    const taking = [];
    for (const name of RECORDED) if (await takesWithin(name)) taking.push(name);
    expect(taking.sort()).toEqual([...scoped, "find"].sort());
  });

  for (const name of scoped) {
    for (const argv of [[name, "#field", ...words(name)], ...(FIND_ACTIONS.includes(name) ? [["find", "placeholder", "Email", name, ...words(name)]] : [])]) {
      test(`${argv.join(" ")} --within`, async () => {
        const action = (await saved([...argv, "--within", "#login"])).action as Action;
        expect(action.within).toBe("#login");
        expect(candidateArgv(action, action.candidates[0]!, {}).slice(-2)).toEqual(["--within", "#login"]);
        expect(fingerprintArgv(action, { role: "textbox", name: "Email" }, {})?.slice(-2)).toEqual(["--within", "#login"]);
        expect((await saved(argv)).action).not.toHaveProperty("within");
      });
    }
  }

  for (const argv of [...scoped.map((name) => [name, "#field", ...words(name)]), ["find", "text", "Save", "click"], ["find", "label", "Email", "fill", "M"]]) {
    test(`${argv.join(" ")} is left out and reported when its container can't be looked up later`, async () => {
      for (const within of ["@e4", "@e5", "Loading…", `#${"x".repeat(200)}`]) {
        for (const given of [[...argv, "--within", within], [argv[0] as string, "--within", within, ...argv.slice(1)], [argv[0] as string, `--within=${within}`, ...argv.slice(1)]]) {
          const lost = await saved(given);
          expect(lost.action).toBeUndefined();
          expect(lost.dropped).toEqual([{ id: "step 2", why: expect.stringContaining("--within container") }]);
        }
      }
      expect((await saved([...argv, "--within", `#${"x".repeat(199)}`])).action?.within).toHaveLength(200);
    });
  }
});

for (const name of scoped) {
  test(`${name} @ref --within keeps the element's role and name`, async () => {
    expect((await saved([name, "@e4", ...words(name), "--within", "#login"])).action).toMatchObject({ candidates: [{ by: "role", value: "dialog", name: "Sign in" }], within: "#login" });
  });
}

for (const within of ["Use {{name}} here", "row with hunter2pass", "https://example.test/a?b=secret123456789012345678901234"]) {
  test(`a container a flow can't keep as given is reported: ${within}`, async () => {
    for (const argv of [["click", "button"], ["fill", "#q", "boots"]]) {
      const lost = await saved([...argv, "--within", within], { secrets: ["hunter2pass"], given: { name: "account" } });
      expect(lost.action).toBeUndefined();
      expect(lost.dropped).toEqual([{ id: "step 2", why: expect.stringContaining("--within container") }]);
      expect(JSON.stringify(lost)).not.toContain("hunter2pass");
    }
  });
}

for (const secret of [true, false]) {
  test(`a container that is exactly the typed ${secret ? "password" : "value"} never follows its param`, async () => {
    for (const argv of [["fill", "#q", "hunter2"], ["find", "label", "Search", "type", "hunter2"]]) {
      const lost = await saved([...argv, "--within", "hunter2"], { typedSecret: secret });
      expect(lost.action).toBeUndefined();
      expect(lost.dropped).toHaveLength(1);
      expect(JSON.stringify(lost)).not.toContain("hunter2");
      if (secret) expect(lost.params).toEqual([]);
      expect((await saved([...argv, "--within", "#login"], { typedSecret: secret })).action).toMatchObject({ within: "#login", value: expect.stringMatching(/^\{\{\w+\}\}$/u) });
    }
  });
}

test("an option's value that reads --within is that option's value", async () => {
  const named = await saved(["find", "role", "button", "click", "--name", "--within"]);
  expect(named.action).toMatchObject({ candidates: [{ by: "role", value: "button", name: "--within" }] });
  expect(named.action).not.toHaveProperty("within");
  expect(named.dropped).toEqual([]);
  expect((await saved(["find", "role", "button", "click", "--name", "--within", "--within", "#login"])).action).toMatchObject({ candidates: [{ name: "--within" }], within: "#login" });
});

test("a step left out for its own selector doesn't blame the container", async () => {
  expect(await saved(["click", "#ember1234", "--within", "#login"])).toMatchObject({ action: undefined, dropped: [] });
});

test("a step whose element and container are both lost refs leaves no action", async () => {
  const lost = await saved(["select", "--within", "@e5", "@e9", "M"]);
  expect(lost.action).toBeUndefined();
  expect(lost.dropped).toHaveLength(1);
});

for (const within of ["@e5", "Use {{unknown}} here", "Loading…"]) {
  test(`the only step says why it was left out when nothing is left to save: ${within}`, async () => {
    const ctx = context();
    for (const [name, ...rest] of [["open", "https://example.test/"], ["click", "button", "--within", within]] as [string, ...string[]][]) await end(ctx, await begin(ctx, name, rest));
    await expect(cmdFlow(ctx, ["save", "demo", "--actions"])).rejects.toMatchObject({ code: "nothing_to_save", text: expect.stringContaining("left out step 2: a flow can't keep its --within container") });
    expect(() => buildFlow("demo", logOf(ctx.state).steps, {}, null, null, "", [], false)).not.toThrow("step 2");
  });
}

test("the reason survives when the step sent a POST, and when the other steps can't be saved either", async () => {
  for (const other of [null, ["click", "#ember1234"]]) {
    const ctx = context();
    for (const [name, ...rest] of [["open", "https://example.test/"], ["click", "button", "--within", "@e5"], ...(other ? [other] : [])] as [string, ...string[]][]) await end(ctx, await begin(ctx, name, rest));
    logOf(ctx.state).steps[1]?.unkept.push("POST");
    await expect(cmdFlow(ctx, ["save", "demo", "--actions"])).rejects.toMatchObject({ code: "nothing_to_save", text: expect.stringContaining("left out step 2") });
  }
});

type Fake = { name: string; parentNode: Fake | null; host?: Fake; shadowRoot?: Fake; children: Fake[]; querySelectorAll: (css: string) => Fake[]; getAttribute: (attribute: string) => string | null };

function fake(name: string, children: Fake[] = [], shadow: Fake | null = null): Fake {
  const node: Fake = {
    name,
    parentNode: null,
    children,
    querySelectorAll: (css) => children.flatMap((child) => [...(css === "*" || child.name ? [child] : []), ...child.querySelectorAll(css)]),
    getAttribute: (attribute) => (attribute === "aria-label" ? name : null),
  };
  for (const child of children) child.parentNode = node;
  if (shadow) {
    node.shadowRoot = shadow;
    shadow.host = node;
  }
  return node;
}

function inPage(source: string, ...args: unknown[]): Fake[] {
  const sandbox = vm.createContext({ args });
  vm.runInContext(LIBRARY, sandbox);
  return [...(vm.runInContext(`(${source})(...args)`, sandbox) as Fake[])];
}

describe("a selector inside a container", () => {
  test("counts matches in the container's own, nested and closed shadow roots once each", () => {
    const closed = fake("", [fake("closed")]);
    const closedHost = fake("");
    closed.host = closedHost;
    const container = fake("", [fake("light"), fake("", [], fake("", [fake("nested")])), closedHost], fake("", [fake("own")]));
    expect(inPage(QUERY_IN, "role=button", container, closed).map((el) => el.name).sort()).toEqual(["closed", "light", "nested", "own"]);
    expect(inPage(QUERY_IN, "role=button", fake("", [fake("light")])).map((el) => el.name)).toEqual(["light"]);
  });
});
