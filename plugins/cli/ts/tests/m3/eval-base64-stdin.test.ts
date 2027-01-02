import { afterEach, expect, test } from "bun:test";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { cmdAddInitScript, cmdClipboard, cmdEval, cmdRemoveInitScript } from "../../src/browse/commands/pagejs.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { TypedError } from "../../src/util/exceptions.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

const TAB_STATES = [
  { label: "open tab", current: "TARGET" },
  { label: "no tab", current: null },
] as const;

function makeRig(current: string | null, script?: Parameters<typeof rig>[0]) {
  const created = rig(script);
  created.state.current = current;
  let pageCalls = 0;
  const originalPage = created.state.page.bind(created.state);
  created.state.page = async (target?: string | null, forDialog?: boolean) => {
    pageCalls += 1;
    return await originalPage(target, forDialog);
  };
  return { ...created, pageCalls: () => pageCalls };
}

function caught(promise: Promise<unknown>): Promise<unknown> {
  return promise.then(
    () => undefined,
    (thrown: unknown) => thrown,
  );
}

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

test("eval -b and --base64 decode whitespace-wrapped and UTF-8 scripts from stdin or args", async () => {
  const cases: readonly (readonly [string[], string | null, string])[] = [
    [["-b", "--stdin"], "  MSArIDE= \r\n\t ", "1 + 1"],
    [["--base64", "--stdin"], "  MSArIDE= \r\n\t ", "1 + 1"],
    [["-b"], "  MSArIDE= \r\n\t ", "1 + 1"],
    [["--base64"], "  MSArIDE= \r\n\t ", "1 + 1"],
    [["-b", "--stdin"], "MSAr\nIDE=\n", "1 + 1"],
    [["--base64", "--stdin"], "MSAr\nIDE=\n", "1 + 1"],
    [["-b"], "MSAr\nIDE=\n", "1 + 1"],
    [["--base64"], "MSAr\nIDE=\n", "1 + 1"],
    [["-b", "--stdin"], `${Buffer.from('"héllo 🌍"', "utf8").toString("base64")}\r\n`, '"héllo 🌍"'],
    [["--base64", "--stdin"], `${Buffer.from('"héllo 🌍"', "utf8").toString("base64")}\n`, '"héllo 🌍"'],
    [["-b"], ` ${Buffer.from('"héllo 🌍"', "utf8").toString("base64")} \t\n`, '"héllo 🌍"'],
    [["--base64"], `${Buffer.from('"héllo 🌍"', "utf8").toString("base64")}\n`, '"héllo 🌍"'],
    [["--base64", "MSArIDE="], null, "1 + 1"],
    [["-b", "MSAr", "IDE="], null, "1 + 1"],
  ];
  for (const [argv, stdin, expected] of cases) {
    const { browser, state } = rig((method) => (method === "Runtime.evaluate" ? { result: { type: "number", value: 2 } } : undefined));
    await cmdEval(new Ctx(state, {}, "/", {}, stdin, "eval"), argv);
    const ran = browser.sent.filter((entry) => entry.method === "Runtime.evaluate").map((entry) => entry.params["expression"]);
    expect(ran, JSON.stringify({ argv, stdin })).toEqual([expected]);
  }
});

test("eval -b --isolated --stdin dispatches decoded script via Runtime.callFunctionOn", async () => {
  const { browser, state } = rig((method, params) => {
    if (method === "Runtime.evaluate" && params["expression"] === "globalThis") return { result: { type: "object", objectId: "WORLD-1" } };
    if (method === "Runtime.callFunctionOn") return { result: { type: "number", value: 2 } };
    return undefined;
  });
  await cmdEval(new Ctx(state, {}, "/", {}, "MSArIDE=\n", "eval"), ["-b", "--isolated", "--stdin"]);
  const calls = browser.sent.filter((entry) => entry.method === "Runtime.callFunctionOn");
  expect(calls.length).toBe(1);
  expect((calls[0]?.params["arguments"] as { value: string }[]).map((item) => item.value)).toEqual(["1 + 1"]);
});

test("eval handles implicit stdin and ignores stdin when a positional script is given without --stdin", async () => {
  const implicit = rig((method) => (method === "Runtime.evaluate" ? { result: { type: "number", value: 2 } } : undefined));
  await cmdEval(new Ctx(implicit.state, {}, "/", {}, "1 + 1\n", "eval"), []);
  expect(implicit.browser.sent.filter((entry) => entry.method === "Runtime.evaluate").map((entry) => entry.params["expression"])).toEqual(["1 + 1\n"]);

  const positional = rig((method) => (method === "Runtime.evaluate" ? { result: { type: "number", value: 2 } } : undefined));
  await cmdEval(new Ctx(positional.state, {}, "/", {}, "ignored", "eval"), ["1 + 1"]);
  expect(positional.browser.sent.filter((entry) => entry.method === "Runtime.evaluate").map((entry) => entry.params["expression"])).toEqual(["1 + 1"]);
});

test("eval rejects invalid base64 before touching a page", async () => {
  const badInputs: readonly (readonly [string, string, RegExp])[] = [
    ["A", "Error", /Invalid base64-encoded string/u],
    ["abcde\n", "Error", /Invalid base64-encoded string/u],
    ["MSArIDE\n", "Error", /^Incorrect padding$/u],
    ["MQ=", "Error", /^Incorrect padding$/u],
    ["MQ===\n", "Error", /^Incorrect padding$/u],
    ["MSArIDE==", "Error", /^Incorrect padding$/u],
    ["AAAA=", "Error", /^Incorrect padding$/u],
    ["=", "Error", /^Incorrect padding$/u],
    ["not-base64!\n", "Error", /^Non-base64 digit found$/u],
    ["!!!==", "Error", /^Non-base64 digit found$/u],
    ["MSAr!IDE=", "Error", /^Non-base64 digit found$/u],
    ["Zm9v=YmFy\n", "Error", /^Excess data after padding$/u],
    ["MQ==AAAA", "Error", /^Excess data after padding$/u],
    ["/w==\n", "UnicodeDecodeError", /invalid UTF-8/u],
  ];
  for (const tab of TAB_STATES) {
    for (const [input, errorType, pattern] of badInputs) {
      const variants: readonly (readonly [string[], string | null])[] = [
        [["-b", "--stdin"], input],
        [["-b"], input],
        [["-b", input], null],
      ];
      for (const [argv, stdin] of variants) {
        const { browser, state, pageCalls } = makeRig(tab.current);
        const error = await caught(cmdEval(new Ctx(state, {}, "/", {}, stdin, "eval"), [...argv]));
        expect(error, `${tab.label} ${JSON.stringify({ argv, stdin })}`).toBeInstanceOf(TypedError);
        expect((error as TypedError).type).toBe(errorType);
        expect((error as TypedError).message).toMatch(pattern);
        expect(pageCalls()).toBe(0);
        expect(browser.sent).toEqual([]);
      }
    }
  }
});

test("eval rejects conflicting flags, invalid timeout, and missing script before touching a page", async () => {
  const encoded = Buffer.from("1 + 1").toString("base64");
  const cases: readonly (readonly [string[], string | null, RegExp])[] = [
    [["--stdin", "1 + 1"], "2 + 2", /not both/u],
    [["--stdin", "1 + 1"], null, /not both/u],
    [["-b", "--stdin", encoded], encoded, /not both/u],
    [["-b", "--stdin", encoded], null, /not both/u],
    [["--base64", "--stdin", encoded], encoded, /not both/u],
    [["--base64", "--stdin", encoded], null, /not both/u],
    [["--isolated", "--main-world", "1 + 1"], null, /not both/u],
    [["--isolated", "--main-world", "--stdin"], "1 + 1", /not both/u],
    [["--timeout", "", "1 + 1"], null, /--timeout takes/u],
    [["--timeout=", "1 + 1"], null, /--timeout takes/u],
    [["--timeout", "bad", "1 + 1"], null, /--timeout takes/u],
    [[], null, /Usage: ardia browse eval/u],
    [["-b"], null, /Usage: ardia browse eval/u],
    [["-b"], "", /Usage: ardia browse eval/u],
  ];
  for (const tab of TAB_STATES) {
    for (const [argv, stdin, pattern] of cases) {
      const { browser, state, pageCalls } = makeRig(tab.current);
      const error = await caught(cmdEval(new Ctx(state, {}, "/", {}, stdin, "eval"), [...argv]));
      expect(error, `${tab.label} ${JSON.stringify({ argv, stdin })}`).toBeInstanceOf(Usage);
      expect((error as Usage).text).toMatch(pattern);
      expect(pageCalls()).toBe(0);
      expect(browser.sent).toEqual([]);
    }
  }
});

test("addinitscript, removeinitscript, and clipboard validate args before touching a page", async () => {
  for (const tab of TAB_STATES) {
    const addCases: readonly (readonly [string[], string | null, RegExp])[] = [
      [["--stdin", "window.x = 1"], "window.y = 2", /not both/u],
      [["--stdin", "window.x = 1"], null, /not both/u],
      [[], null, /Usage: ardia browse addinitscript/u],
      [["--stdin"], "", /Usage: ardia browse addinitscript/u],
      [["--stdin"], null, /Usage: ardia browse addinitscript/u],
    ];
    for (const [argv, stdin, pattern] of addCases) {
      const { browser, state, pageCalls } = makeRig(tab.current);
      const error = await caught(cmdAddInitScript(new Ctx(state, {}, "/", {}, stdin, "addinitscript"), [...argv]));
      expect(error).toBeInstanceOf(Usage);
      expect((error as Usage).text).toMatch(pattern);
      expect(pageCalls()).toBe(0);
      expect(browser.sent).toEqual([]);
    }

    for (const argv of [[], ["1", "2"]]) {
      const { browser, state, pageCalls } = makeRig(tab.current);
      const error = await caught(cmdRemoveInitScript(new Ctx(state, {}, "/", {}, null, "removeinitscript"), argv));
      expect(error).toBeInstanceOf(Usage);
      expect((error as Usage).text).toBe("Usage: ardia browse removeinitscript <id>");
      expect(pageCalls()).toBe(0);
      expect(browser.sent).toEqual([]);
    }

    const clipboardCases: readonly (readonly [string[], string])[] = [
      [["write"], "Usage: ardia browse clipboard write <text>"],
      [["read", "extra"], "Usage: ardia browse clipboard read"],
      [["copy", "extra"], "Usage: ardia browse clipboard copy"],
      [["paste", "extra"], "Usage: ardia browse clipboard paste"],
    ];
    for (const [argv, expected] of clipboardCases) {
      const { browser, state, pageCalls } = makeRig(tab.current);
      const error = await caught(cmdClipboard(new Ctx(state, {}, "/", {}, null, "clipboard"), [...argv]));
      expect(error).toBeInstanceOf(Usage);
      expect((error as Usage).text).toBe(expected);
      expect(pageCalls()).toBe(0);
      expect(browser.sent).toEqual([]);
    }
  }
});

test("addinitscript, removeinitscript, and clipboard keep valid behavior and frob error parity", async () => {
  const addPos = rig((method) => (method === "Page.addScriptToEvaluateOnNewDocument" ? { identifier: "1" } : undefined));
  expect((await cmdAddInitScript(new Ctx(addPos.state, {}, "/", {}, null, "addinitscript"), ["window.a", "=", "1"])).data).toEqual({ identifier: "1" });
  expect(addPos.browser.sent.filter((entry) => entry.method === "Page.addScriptToEvaluateOnNewDocument").map((entry) => entry.params["source"])).toEqual(["window.a = 1"]);

  const addStdin = rig((method) => (method === "Page.addScriptToEvaluateOnNewDocument" ? { identifier: "2" } : undefined));
  expect((await cmdAddInitScript(new Ctx(addStdin.state, {}, "/", {}, "window.b = 2\n", "addinitscript"), ["--stdin"])).data).toEqual({ identifier: "2" });
  expect(addStdin.browser.sent.filter((entry) => entry.method === "Page.addScriptToEvaluateOnNewDocument").map((entry) => entry.params["source"])).toEqual(["window.b = 2\n"]);

  const rem = rig((method) => {
    if (method === "Page.addScriptToEvaluateOnNewDocument") return { identifier: "1" };
    if (method === "Page.removeScriptToEvaluateOnNewDocument") return {};
    return undefined;
  });
  await cmdAddInitScript(new Ctx(rem.state, {}, "/", {}, null, "addinitscript"), ["window.a = 1"]);
  expect((await cmdRemoveInitScript(new Ctx(rem.state, {}, "/", {}, null, "removeinitscript"), ["1"])).data).toEqual({ removed: "1" });
  expect(rem.browser.methods()).toContain("Page.removeScriptToEvaluateOnNewDocument");

  const clipWrite = rig((method, params) => {
    if (method === "Browser.setPermission") return {};
    if (method === "Runtime.evaluate" && params["expression"] === "globalThis") return { result: { type: "object", objectId: "WORLD-1" } };
    if (method === "Runtime.callFunctionOn") return { result: { type: "undefined" } };
    return undefined;
  });
  expect((await cmdClipboard(new Ctx(clipWrite.state, {}, "/", {}, null, "clipboard"), ["write", "hello", "world"])).data).toEqual({ written: true });
  const writeCalls = clipWrite.browser.sent.filter((entry) => entry.method === "Runtime.callFunctionOn");
  expect(writeCalls.length).toBe(1);
  expect((writeCalls[0]?.params["arguments"] as { value: string }[]).map((item) => item.value)).toEqual(["hello world"]);

  const clipRead = rig((method, params) => {
    if (method === "Browser.setPermission") return {};
    if (method === "Runtime.evaluate" && params["expression"] === "globalThis") return { result: { type: "object", objectId: "WORLD-1" } };
    if (method === "Runtime.callFunctionOn") return { result: { type: "string", value: "hello world" } };
    return undefined;
  });
  expect((await cmdClipboard(new Ctx(clipRead.state, {}, "/", {}, null, "clipboard"), ["read"])).data).toEqual({ text: "hello world" });

  for (const op of ["copy", "paste"] as const) {
    const clipKey = rig((method) => (method === "Input.dispatchKeyEvent" ? {} : undefined));
    expect((await cmdClipboard(new Ctx(clipKey.state, {}, "/", {}, null, "clipboard"), [op])).data).toEqual({ [op]: true });
    expect(clipKey.browser.methods().filter((m) => m === "Input.dispatchKeyEvent").length).toBe(3);
  }

  const clipFrob = rig((method) => (method === "Browser.setPermission" ? {} : undefined));
  const error = await caught(cmdClipboard(new Ctx(clipFrob.state, {}, "/", {}, null, "clipboard"), ["frob"]));
  expect(error).toBeInstanceOf(Usage);
  expect((error as Usage).text).toBe("Unknown clipboard operation: frob");
  expect(clipFrob.browser.methods().filter((m) => m === "Browser.setPermission")).toEqual(["Browser.setPermission", "Browser.setPermission"]);
});
