import { afterEach, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import { UnknownFlag } from "../../src/browse/commands/parse.ts";
import { cmdCookies, cmdState, cmdStorage } from "../../src/browse/commands/storage.ts";
import { BrowseError, Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig, scratchDir } from "./capture-helpers.ts";

afterEach(cleanup);

const TAB_STATES = [
  { label: "open tab", current: "TARGET", attached: null },
  { label: "no tab", current: null, attached: null },
  { label: "borrowed tab", current: "TARGET", attached: "TARGET" },
] as const;

function caught(promise: Promise<unknown>): Promise<unknown> {
  return promise.then(
    () => undefined,
    (thrown: unknown) => thrown,
  );
}

test("cookies clear and storage clear refuse a name and clear nothing", async () => {
  const { browser, ctx } = rig();
  for (const run of [
    () => cmdCookies(ctx, ["clear", "sid"]),
    () => cmdCookies(ctx, ["clear", "--domain", "example.com"]),
    () => cmdStorage(ctx, ["local", "clear", "theme"]),
    () => cmdStorage(ctx, ["session", "clear", "theme"]),
  ]) {
    const error = await run().catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toMatch(/clear takes no (name|key)/u);
  }
  expect(browser.sent).toEqual([]);
});

test("cookies, storage, and state reject unexpected args and flags before page lookup", async () => {
  for (const tab of TAB_STATES) {
    const { browser, ctx } = rig();
    ctx.state.current = tab.current;
    ctx.state.attached = tab.attached;
    let pageCalls = 0;
    const originalPage = ctx.state.page.bind(ctx.state);
    ctx.state.page = async (target?: string | null, forDialog?: boolean) => {
      pageCalls += 1;
      return await originalPage(target, forDialog);
    };

    const cookieRefusals: readonly (readonly [string[], RegExp | string, boolean?])[] = [
      [["clear", "sid"], /cookies clear takes no name or options/u],
      [["clear", "a", "b"], /cookies clear takes no name or options/u],
      [["clear", "-1"], /cookies clear takes no name or options/u],
      [["clear", "--", "--domain"], /cookies clear takes no name or options/u],
      [["clear", "--domain", "example.com"], /cookies clear takes no name or options/u],
      [["clear", "--url", "https://example.com"], /cookies clear takes no name or options/u],
      [["clear", "--path", "/"], /cookies clear takes no name or options/u],
      [["clear", "--httpOnly"], /cookies clear takes no name or options/u],
      [["clear", "--secure"], /cookies clear takes no name or options/u],
      [["clear", "--sameSite", "Lax"], /cookies clear takes no name or options/u],
      [["clear", "--expires", "1700000000"], /cookies clear takes no name or options/u],
      [["clear", "--curl", "cookies.txt"], /cookies clear takes no name or options/u],
      [["clear", "--unknown"], /Unknown flag: --unknown/u, true],
      [["get", "sid"], /cookies get takes no name or options/u],
      [["get", "a", "b"], /cookies get takes no name or options/u],
      [["get", "--", "--domain"], /cookies get takes no name or options/u],
      [["get", "--domain", "example.com"], /cookies get takes no name or options/u],
      [["get", "--url", "https://example.com"], /cookies get takes no name or options/u],
      [["get", "--httpOnly"], /cookies get takes no name or options/u],
      [["--domain", "example.com"], /cookies get takes no name or options/u],
      [["--curl", "cookies.txt"], /cookies get takes no name or options/u],
      [["get", "--unknown"], /Unknown flag: --unknown/u, true],
      [["set"], "Usage: ardia browse cookies set <name> <value> [--url|--domain|--path|--httpOnly|--secure|--sameSite|--expires]"],
      [["set", "sid"], "Usage: ardia browse cookies set <name> <value> [--url|--domain|--path|--httpOnly|--secure|--sameSite|--expires]"],
      [["set", "sid", "val", "extra"], "Usage: ardia browse cookies set <name> <value> [--url|--domain|--path|--httpOnly|--secure|--sameSite|--expires]"],
      [["set", "sid", "val", "--domain", "example.com", "extra"], "Usage: ardia browse cookies set <name> <value> [--url|--domain|--path|--httpOnly|--secure|--sameSite|--expires]"],
      [["set", "sid", "val", "--unknown"], /Unknown flag: --unknown/u, true],
      [["set", "--curl", "cookies.txt", "sid", "val"], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", "cookies.txt", "--httpOnly"], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", "cookies.txt", "--secure"], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", "cookies.txt", "--path", "/"], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", "cookies.txt", "--url", "https://example.com"], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", "cookies.txt", "--sameSite", "Lax"], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", "cookies.txt", "--expires", "1700000000"], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", ""], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
      [["set", "--curl", "   "], "Usage: ardia browse cookies set --curl <file> [--domain <domain>]"],
    ];

    for (const [argv, expected, isUnknownFlag] of cookieRefusals) {
      const error = await caught(cmdCookies(ctx, argv));
      expect(error, `${tab.label}: cookies ${JSON.stringify(argv)}`).toBeInstanceOf(Usage);
      if (isUnknownFlag) expect(error).toBeInstanceOf(UnknownFlag);
      const text = (error as Usage).text;
      if (typeof expected === "string") expect(text).toBe(expected);
      else expect(text).toMatch(expected);
    }

    for (const kind of ["local", "session"] as const) {
      const storageRefusals: readonly (readonly [string[], RegExp | string, boolean?])[] = [
        [[kind, "clear", "theme"], `storage ${kind} clear takes no key, because it empties the whole store; use storage ${kind} remove <key> for one key`],
        [[kind, "clear", "a", "b"], `storage ${kind} clear takes no key, because it empties the whole store; use storage ${kind} remove <key> for one key`],
        [[kind, "clear", "-1"], `storage ${kind} clear takes no key, because it empties the whole store; use storage ${kind} remove <key> for one key`],
        [[kind, "clear", "--", "--domain"], `storage ${kind} clear takes no key, because it empties the whole store; use storage ${kind} remove <key> for one key`],
        [[kind, "clear", "--domain", "example.com"], /Unknown flag: --domain/u, true],
        [[kind, "remove", "k1", "k2"], `Usage: ardia browse storage ${kind} remove <key>`],
        [[kind, "remove", "k1", "--", "k2"], `Usage: ardia browse storage ${kind} remove <key>`],
        [[kind, "remove", "k1", "--domain", "example.com"], /Unknown flag: --domain/u, true],
        [[kind, "get", "k1", "k2"], `Usage: ardia browse storage ${kind} get [key]`],
        [[kind, "get", "a", "b", "c"], `Usage: ardia browse storage ${kind} get [key]`],
        [[kind, "get", "--domain", "example.com"], /Unknown flag: --domain/u, true],
        [[kind, "delete", "theme"], `Usage: ardia browse storage ${kind} [get [key] | set <key> <value> | clear | remove <key>]`],
        [[kind, "list", "extra"], `Usage: ardia browse storage ${kind} [get [key] | set <key> <value> | clear | remove <key>]`],
        [[kind, "k1", "k2"], `Usage: ardia browse storage ${kind} [get [key] | set <key> <value> | clear | remove <key>]`],
      ];

      for (const [argv, expected, isUnknownFlag] of storageRefusals) {
        const error = await caught(cmdStorage(ctx, argv));
        expect(error, `${tab.label}: storage ${JSON.stringify(argv)}`).toBeInstanceOf(Usage);
        if (isUnknownFlag) expect(error).toBeInstanceOf(UnknownFlag);
        const text = (error as Usage).text;
        if (typeof expected === "string") expect(text).toBe(expected);
        else expect(text).toMatch(expected);
      }
    }

    const stateRefusals: readonly (readonly [string[], RegExp | string, boolean?])[] = [
      [[], "Usage: ardia browse state save|load <path>"],
      [["save"], "Usage: ardia browse state save|load <path>"],
      [["load"], "Usage: ardia browse state save|load <path>"],
      [["save", "a.json", "b.json"], "Usage: ardia browse state save|load <path>"],
      [["load", "a.json", "b.json"], "Usage: ardia browse state save|load <path>"],
      [["clear", "a.json"], "Usage: ardia browse state save|load <path>"],
      [["reset", "a.json"], "Usage: ardia browse state save|load <path>"],
      [["save", "a.json", "--domain", "example.com"], /Unknown flag: --domain/u, true],
    ];

    for (const [argv, expected, isUnknownFlag] of stateRefusals) {
      const error = await caught(cmdState(ctx, argv));
      expect(error, `${tab.label}: state ${JSON.stringify(argv)}`).toBeInstanceOf(Usage);
      if (isUnknownFlag) expect(error).toBeInstanceOf(UnknownFlag);
      const text = (error as Usage).text;
      if (typeof expected === "string") expect(text).toBe(expected);
      else expect(text).toMatch(expected);
    }

    expect(pageCalls, tab.label).toBe(0);
    expect(browser.sent, tab.label).toEqual([]);
  }
});

test("unknown cookies operations return Usage on owned and borrowed tabs", async () => {
  for (const tab of [
    { label: "owned", attached: null },
    { label: "borrowed", attached: "TARGET" },
  ] as const) {
    const { browser, ctx } = rig();
    await ctx.state.page();
    browser.sent.length = 0;
    ctx.state.attached = tab.attached;
    for (const argv of [["remove", "sid"], ["eat"]]) {
      const error = await caught(cmdCookies(ctx, argv));
      expect(error, `${tab.label}: ${JSON.stringify(argv)}`).toBeInstanceOf(Usage);
      expect((error as BrowseError).code).not.toBe("borrowed_tab");
      expect((error as Usage).text).toMatch(/Unknown cookies operation: (remove|eat)/u);
    }
    expect(browser.sent, tab.label).toEqual([]);
  }
});

test("cookies clear and storage clear still clear everything on their own", async () => {
  const { browser, ctx } = rig();
  expect((await cmdCookies(ctx, ["clear"])).text).toBe("✓ Cookies cleared");
  expect(browser.methods()).toContain("Network.clearBrowserCookies");
  expect((await cmdStorage(ctx, ["local", "clear"])).text).toBe("✓ Storage cleared");
});

test("valid cookies, storage, and state commands still succeed", async () => {
  const cookieCalls: Record<string, unknown>[] = [];
  const storageCalls: unknown[][] = [];
  let setCookiesPayload: unknown = null;
  const dir = scratchDir("ardia-storage-valid-");
  const curlFile = path.join(dir, "cookies.txt");
  const stateFile = path.join(dir, "state.json");
  fs.writeFileSync(curlFile, "Cookie: alpha=1; beta=2", "utf8");

  const { ctx } = rig((method, params) => {
    if (method === "Network.getCookies") return { cookies: [{ name: "sid", value: "abc" }] };
    if (method === "Network.getAllCookies") return { cookies: [{ name: "sid", value: "abc", domain: "example.com", path: "/" }] };
    if (method === "Network.clearBrowserCookies") return {};
    if (method === "Network.setCookie") {
      cookieCalls.push(params);
      return { success: true };
    }
    if (method === "Network.setCookies") {
      setCookiesPayload = params["cookies"];
      return {};
    }
    if (method === "Runtime.callFunctionOn") {
      const decl = String(params["functionDeclaration"] ?? "");
      if (decl.includes("ardiaBrowse.storage")) {
        const args = Array.isArray(params["arguments"])
          ? (params["arguments"] as { value?: unknown }[]).map((item) => (Object.hasOwn(item, "value") ? item.value : null))
          : [];
        storageCalls.push(args);
        if (decl.includes("'get'") || args[1] === "get") return { result: { type: "object", value: { theme: "dark" } } };
        return { result: { type: "undefined" } };
      }
    }
    return undefined;
  });

  expect((await cmdCookies(ctx, [])).text).toBe("sid=abc");
  expect((await cmdCookies(ctx, ["get"])).text).toBe("sid=abc");
  expect((await cmdCookies(ctx, ["clear"])).text).toBe("✓ Cookies cleared");
  expect((await cmdCookies(ctx, ["set", "sid", "val"])).data).toEqual({ set: "sid" });
  expect((await cmdCookies(ctx, ["set", "sid", "--max-output=1"])).data).toEqual({ set: "sid" });
  expect(cookieCalls.at(-1)?.["value"]).toBe("--max-output=1");
  expect(
    (await cmdCookies(ctx, [
      "set",
      "sid",
      "val",
      "--domain",
      "example.com",
      "--path",
      "/app",
      "--httpOnly",
      "--secure",
      "--sameSite",
      "lax",
      "--expires",
      "1700000000",
    ])).data,
  ).toEqual({ set: "sid" });
  expect(cookieCalls.at(-1)).toMatchObject({
    name: "sid",
    value: "val",
    domain: "example.com",
    path: "/app",
    httpOnly: true,
    secure: true,
    sameSite: "Lax",
  });
  expect((await cmdCookies(ctx, ["set", "--curl", curlFile])).text).toBe("✓ Set 2 cookies");
  expect((await cmdCookies(ctx, ["set", "--curl", curlFile, "--domain", "example.com"])).text).toBe("✓ Set 2 cookies");
  expect(cookieCalls.at(-1)).toEqual({ name: "beta", value: "2", domain: "example.com" });

  for (const kind of ["local", "session"] as const) {
    expect((await cmdStorage(ctx, [kind, "clear"])).text).toBe("✓ Storage cleared");
    expect((await cmdStorage(ctx, [kind, "get"])).text).toBe("theme: dark");
    expect((await cmdStorage(ctx, [kind, "get", "theme"])).text).toBe("theme: dark");
    expect((await cmdStorage(ctx, [kind, "theme"])).text).toBe("theme: dark");
    expect((await cmdStorage(ctx, [kind, "remove", "theme"])).text).toBe("✓ Done");
    expect((await cmdStorage(ctx, [kind, "set", "note", "hello", "world"])).data).toEqual({ set: "note" });
    expect(storageCalls.at(-1)).toEqual([kind, "set", "note", "hello world"]);
  }

  expect((await cmdState(ctx, ["save", stateFile])).text).toBe(`✓ State saved to ${stateFile}`);
  expect(fs.existsSync(stateFile)).toBe(true);
  expect((await cmdState(ctx, ["load", stateFile])).text).toBe(`✓ State loaded from ${stateFile}`);
  expect(Array.isArray(setCookiesPayload)).toBe(true);
});
