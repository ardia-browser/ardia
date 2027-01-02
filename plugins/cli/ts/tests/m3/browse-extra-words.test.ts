import { afterEach, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import "../../src/browse/commands/all.ts";
import { splitGlobals } from "../../src/browse/args.ts";
import { withSignal } from "../../src/browse/cdp/cancel.ts";
import { Ctx } from "../../src/browse/commands/ctx.ts";
import { handlerOf, OWNERS } from "../../src/browse/commands/index.ts";
import { SCRIPT_USAGE } from "../../src/browse/commands/parse.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { parseConfig } from "../../src/browse/daemon/config.ts";
import { Daemon } from "../../src/browse/daemon/server.ts";
import { commandHelp } from "../../src/browse/help.ts";
import { runLocal, scriptSource } from "../../src/browse/local.ts";
import { closeFd, takeLock } from "../../src/browse/paths.ts";
import { cmdScript } from "../../src/browse/script/script.ts";
import { roundTrip } from "../../src/browse/serve.ts";
import { AUTO_SESSION_CAP, openBrowseDir, readRegistry, writeRegistry } from "../../src/browse/session.ts";
import { dumps } from "../../src/json.ts";
import { closeDir } from "../../src/privatefs.ts";
import { Secrets } from "../../src/redact.ts";
import { Call } from "../../src/telemetry.ts";
import { cleanup, cleanups, rig, scratchDir } from "./capture-helpers.ts";
import { config, PROGRAM, quietWatchdog, scratch } from "./daemon-helpers.ts";

afterEach(cleanup);

const MOUSE = "mouse click <x> <y> [button] | dblclick <x> <y> [button] | click-batch <points> | stroke <points> | move <x> <y> | down [button] | up [button] | wheel <dy> [dx]";
const REACT = "react tree | inspect <id> | renders start|stop | suspense [--only-dynamic]";
const FIND = "find <locator> <value> [action] [text]";
const SCREENSHOT = "screenshot [selector] [path | --out path]";

type Form = { words: readonly [string, ...string[]]; flags?: readonly string[]; usage: string };

const FORMS: readonly Form[] = [
  { words: ["open", "a.test"], flags: ["--label", "work"], usage: "open [url]" },
  { words: ["click", "#a"], flags: ["--position", "1,2"], usage: "click <selector> [--position x,y | [--new-tab] [--touch]]" },
  { words: ["dblclick", "#a"], flags: ["--position", "1,2"], usage: "dblclick <selector> [--position x,y]" },
  { words: ["hover", "#a"], flags: ["--within", "#row"], usage: "hover <selector> [--position x,y]" },
  { words: ["focus", "#a"], flags: ["--within", "#row"], usage: "focus <selector>" },
  { words: ["check", "#a"], flags: ["--within", "#row"], usage: "check <selector>" },
  { words: ["uncheck", "#a"], flags: ["--within", "#row"], usage: "uncheck <selector>" },
  { words: ["scrollintoview", "#a"], flags: ["--no-humanize"], usage: "scrollintoview <selector>" },
  { words: ["highlight", "#a"], usage: "highlight <selector>" },
  { words: ["press", "#a", "Enter"], flags: ["--no-humanize"], usage: "press [selector] <key>" },
  { words: ["keydown", "a"], flags: ["--no-humanize"], usage: "keydown <key>" },
  { words: ["keyup", "a"], flags: ["--no-humanize"], usage: "keyup <key>" },
  { words: ["drag", "#a", "#b"], flags: ["--before"], usage: "drag <source> <target> [--before|--after]" },
  { words: ["download", "#a", "a.txt"], usage: "download <selector> <path>" },
  { words: ["scroll", "down", "300"], flags: ["-s", "#list"], usage: "scroll [up|down|left|right] [px] [-s <selector>]" },
  { words: ["mouse", "click", "1", "2", "left"], flags: ["--count", "2"], usage: MOUSE },
  { words: ["mouse", "dblclick", "1", "2", "left"], usage: MOUSE },
  { words: ["mouse", "move", "1", "2"], usage: MOUSE },
  { words: ["mouse", "down", "left"], usage: MOUSE },
  { words: ["mouse", "up", "left"], usage: MOUSE },
  { words: ["mouse", "wheel", "1", "2"], usage: MOUSE },
  { words: ["pdf", "a.pdf"], flags: ["--landscape"], usage: "pdf <path>" },
  { words: ["screenshot", "#a", "a.png"], flags: ["--full"], usage: SCREENSHOT },
  { words: ["screenshot", "#a"], flags: ["--out", "a.png"], usage: SCREENSHOT },
  { words: ["react", "tree"], usage: REACT },
  { words: ["react", "inspect", "1"], usage: REACT },
  { words: ["react", "renders", "start"], usage: REACT },
  { words: ["react", "renders", "stop"], usage: REACT },
  { words: ["react", "suspense"], flags: ["--only-dynamic"], usage: REACT },
  { words: ["auth", "work"], flags: ["--submit-selector", "#go"], usage: "auth login <name> [--username-selector S] [--password-selector S] [--submit-selector S]" },
  { words: ["flow", "show", "a"], usage: "flow show <name> [--site s]" },
  { words: ["flow", "rm", "a"], usage: "flow rm <name> [--site s]" },
  ...["click", "dblclick", "check", "uncheck", "hover", "focus", "text"].map((action): Form => ({ words: ["find", "text", "Save", action], flags: ["--exact"], usage: FIND })),
  { words: ["find", "text", "Save", "press", "Enter"], usage: FIND },
  { words: ["find", "text", "Save", "is", "visible"], usage: FIND },
  { words: ["find", "nth", "1", "#a", "click"], usage: FIND },
  { words: ["find", "role", "button", "Save", "click"], usage: FIND },
  { words: ["find", "Save", "click"], usage: FIND },
];

const COUNTED_BEFORE: readonly (readonly [string, ...string[]])[] = [
  ["back"], ["forward"], ["reload"], ["pushstate", "/a"], ["vitals", "a.test"], ["snapshot", "#a"], ["get", "text", "#a"], ["get", "attr", "#a", "href"],
  ["get", "url"], ["is", "visible", "#a"], ["tab", "list"], ["tab", "new", "a.test"], ["window", "new", "a.test"], ["frame", "main"], ["dialog", "dismiss"],
  ["storage", "local", "get", "k"], ["storage", "local", "clear"], ["storage", "local", "remove", "k"], ["cookies", "get"], ["cookies", "clear"],
  ["cookies", "set", "a", "b"], ["set", "viewport", "1", "2", "1"], ["set", "geo", "1", "2"], ["set", "offline", "on"], ["set", "lean", "on"],
  ["set", "motion", "instant"], ["set", "credentials", "u", "p"], ["state", "save", "a.json"], ["clipboard", "read"], ["clipboard", "copy"], ["removeinitscript", "1"],
  ["tools"], ["tool", "a", "{}"], ["links", "a"], ["session", "info"], ["a11y", "a.test"], ["console"], ["errors"], ["network", "har", "start"], ["trace", "start"],
  ["profiler", "start"], ["record", "stop"], ["stream", "status"], ["cdp", "events"], ["cdp", "wait", "Page.*"], ["perf", "trace", "a.test"], ["styles", "#a"], ["issues"],
  ["logpoint", "clear"], ["here"], ["form", "#a"], ["query", "#a"], ["check-layout"], ["diff", "snapshot"], ["diff", "url", "a.test", "b.test"], ["wait", "#a"],
  ["flow", "steps"], ["flow", "save", "a"], ["flow", "run", "a"], ["flow", "list", "a.test"], ["flow", "heal", "a"], ["script", "a.js"],
];

const TAKES_EVERY_WORD: Readonly<Record<string, string>> = {
  fill: "the text",
  type: "the text",
  keyboard: "the text",
  "edit-cell": "the cell's value",
  "fill-otp": "a code typed in groups",
  select: "values",
  upload: "files",
  eval: "the code",
  addinitscript: "the code",
  notes: "the note",
  read: "addresses",
  "read-urls": "addresses",
  text: "addresses",
  batch: "command lines",
};

function guarded(): { ctx: Ctx; touched: () => number; sent: () => number } {
  const { browser, ctx, state } = rig();
  let touches = 0;
  const refuse = async () => {
    touches += 1;
    throw new Error("unexpected browser call");
  };
  state.page = refuse;
  state.connect = refuse;
  Object.defineProperty(state, "dataRoot", { value: scratchDir() });
  return { ctx, touched: () => touches, sent: () => browser.sent.length };
}

async function refusal(ctx: Ctx, name: string, argv: readonly string[]): Promise<string> {
  const handler = handlerOf(name);
  if (handler === undefined) throw new Error(`no handler for ${name}`);
  const sub = new Ctx(ctx.state, {}, ctx.cwd, {}, null, name);
  const error = await Promise.resolve().then(() => handler(sub, [...argv])).catch((thrown: unknown) => thrown);
  expect(error, `${name} ${argv.join(" ")}`).toBeInstanceOf(Usage);
  return (error as Usage).text;
}

test("browse commands refuse a word too many before they touch the page", async () => {
  const { ctx, touched, sent } = guarded();
  for (const { words, flags = [], usage } of FORMS) {
    const [name, ...rest] = words;
    const lead = name === "flow" ? rest.slice(0, 1) : [];
    const after = rest.slice(lead.length);
    for (const extra of [["x"], ["x", "y"], ["x", "y", "z"]]) {
      for (const argv of [
        [...rest, ...extra, ...flags],
        [...lead, ...flags, ...after, ...extra],
        [...lead, ...flags, "--", ...after, ...extra],
      ]) {
        expect(await refusal(ctx, name, argv), `${name} ${argv.join(" ")}`).toBe(`Usage: ardia browse ${usage}`);
      }
    }
  }
  expect(touched()).toBe(0);
  expect(sent()).toBe(0);
});

test("every browse command either refuses a word too many or uses every word", async () => {
  const { ctx, touched, sent } = guarded();
  for (const [name, ...rest] of COUNTED_BEFORE) await refusal(ctx, name, [...rest, "x", "y"]);
  expect(touched()).toBe(0);
  expect(sent()).toBe(0);
  const counted = new Set([...FORMS.map((form) => form.words[0]), ...COUNTED_BEFORE.map((words) => words[0])]);
  for (const name of Object.keys(TAKES_EVERY_WORD)) expect(counted.has(name), name).toBe(false);
  expect([...counted, ...Object.keys(TAKES_EVERY_WORD)].sort()).toEqual(Object.keys(OWNERS).sort());
});

test("the longest documented form of each command gets past the word count", async () => {
  const { ctx } = guarded();
  for (const { words, flags = [] } of FORMS) {
    const [name, ...rest] = words;
    const handler = handlerOf(name);
    const error = await Promise.resolve().then(() => handler?.(new Ctx(ctx.state, {}, ctx.cwd, {}, null, name), [...rest, ...flags])).catch((thrown: unknown) => thrown);
    expect(error, words.join(" ")).toBeInstanceOf(Error);
    expect(error, words.join(" ")).not.toBeInstanceOf(Usage);
  }
});

type Offer = { calls: string[][]; clashes: string[][] };

function offers(usage: string): Offer {
  const tokens = usage.match(/"[^"]*"|'[^']*'|[[\]()]|[^\s[\]()]+/gu) ?? [];
  const sequence = (): Offer => {
    let found: Offer = { calls: [[]], clashes: [] };
    while (tokens.length > 0 && !["|", "]", ")", "..."].includes(tokens[0] as string)) {
      const token = tokens.shift() as string;
      const item = token === "[" || token === "(" ? choice() : { calls: [[token]], clashes: [] };
      if (token === "[") item.calls.unshift([]);
      found = {
        calls: found.calls.flatMap((before) => item.calls.map((after) => [...before, ...after])),
        clashes: [
          ...found.clashes.map((clash) => [...clash, ...(item.calls[0] as string[])]),
          ...item.clashes.map((clash) => [...(found.calls[0] as string[]), ...clash]),
        ],
      };
    }
    return found;
  };
  const choice = (): Offer => {
    const options = [sequence()];
    while (tokens[0] === "|") {
      tokens.shift();
      options.push(sequence());
    }
    const repeats = tokens[0] === "...";
    if (repeats) tokens.shift();
    tokens.shift();
    const filled = options.map((option) => option.calls.filter((call) => call.length > 0));
    const mixed = filled.flatMap((calls, at) => calls.flatMap((call) => filled.slice(at + 1).flat().map((other) => [...call, ...other])));
    return {
      calls: [...options.flatMap((option) => option.calls), ...(repeats ? mixed : [])],
      clashes: [...options.flatMap((option) => option.clashes), ...(repeats ? [] : mixed)],
    };
  };
  return choice();
}

const SAMPLES: Readonly<Record<string, string>> = {
  "<sel>": "#a",
  "<js>": "1",
  "<value...>": "x",
  "n,...": "1",
  "x,y": "1,1",
  "left|right|middle": "left",
  '"cmd args"': "get url",
  '\'["cmd","arg"]\'': '["get","url"]',
};

test.each(["addinitscript", "batch", "click", "select"])("browse %s usage offers what the command takes and separates what it refuses", async (name) => {
  const { ctx } = guarded();
  const samples: Readonly<Record<string, string>> = { ...SAMPLES, "<file>": `${scratchDir()}/out.txt` };
  const run = (words: readonly string[]) => {
    const given = words.map((word) => samples[word] ?? word);
    expect(given.filter((word) => /[<>|]/u.test(word)), "placeholders without a sample").toEqual([]);
    const [, ...argv] = splitGlobals([name, ...given]).rest;
    return Promise.resolve().then(() => handlerOf(name)?.(new Ctx(ctx.state, {}, ctx.cwd, {}, "get url", name), argv)).catch((thrown: unknown) => thrown);
  };
  const { calls, clashes } = offers((commandHelp(name).split("\n")[0] as string).slice(`ardia browse ${name} `.length));
  expect(clashes.length).toBeGreaterThan(0);
  for (const words of calls) expect(await run(words), words.join(" ")).not.toBeInstanceOf(Usage);
  for (const words of clashes) expect(await run(words), words.join(" ")).toBeInstanceOf(Usage);
});

test.each(["addinitscript", "click", "select"])("browse %s names the same alternatives in its usage error as in its help", async (name) => {
  const error = await refusal(guarded().ctx, name, []);
  expect(error).toContain(" | ");
  expect(`Usage: ${commandHelp(name)}`).toStartWith(error.replace("<selector>", "<sel>"));
});

test("auth and plugin refuse a word too many in the client", async () => {
  const root = scratchDir();
  for (const [command, words, usage] of [
    ["auth", ["list"], "auth list"],
    ["auth", ["show", "a"], "auth show <name>"],
    ["auth", ["totp", "a"], "auth totp <name>"],
    ["auth", ["delete", "a"], "auth delete <name>"],
    ["auth", ["save", "a"], "auth save <name> --url <https url> --username <u> [--password-stdin]"],
    ["plugin", ["list"], "plugin list"],
    ["plugin", ["add", "a"], "plugin add <npm-name[@version] | owner/repo[#ref]> [--name n]"],
    ["plugin", ["show", "a"], "plugin show <name>"],
    ["plugin", ["remove", "a"], "plugin remove <name>"],
    ["plugin", ["run", "a", "t"], "plugin run <name> <type> [--payload json]"],
  ] as const) {
    for (const extra of [["x"], ["x", "y"]]) {
      const error = await runLocal(command, [...words, ...extra], root, {}, root).catch((thrown: unknown) => thrown);
      expect(error, [command, ...words, ...extra].join(" ")).toBeInstanceOf(Usage);
      expect((error as Usage).text).toBe(`Usage: ardia browse ${usage}`);
    }
  }
  for (const words of [[], ["list"]]) {
    expect((await runLocal("auth", words, root, {}, root))?.text).toBe("No saved auth profiles");
    expect((await runLocal("plugin", words, root, {}, root))?.text).toBe("No plugins");
  }
});

test("script refuses a file named beside --eval or --file, also when the source comes with the request", async () => {
  const source = (args: string[]) => scriptSource(args, ".", (file) => file);
  for (const args of [["-e", "1", "a.js"], ["a.js", "--eval", "1"], ["-f", "a.js", "b.js"], ["a.js", "b.js"]]) {
    expect(() => source(args), args.join(" ")).toThrow(SCRIPT_USAGE);
  }
  const { ctx, touched } = guarded();
  const supplied = new Ctx(ctx.state, {}, ctx.cwd, {}, "return 2", "script");
  for (const args of [["-e", "1", "a.js"], ["-f", "a.js", "b.js"], ["--repl", "--reset", "-e", "1", "a.js"], ["a.js", "b.js"]]) {
    const error = await cmdScript(supplied, args).catch((thrown: unknown) => thrown);
    expect(error, args.join(" ")).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe(SCRIPT_USAGE);
  }
  expect(touched()).toBe(0);
  expect(source(["-e", "1", "-f", "missing.js"])).toBe("1");
  expect(source(["-f", "missing.js", "-e", "1"])).toBe("1");
  expect(source(["-e", "1 + 1", "--close"])).toBe("1 + 1");
  expect(source(["1 + 1"])).toBe("1 + 1");
});

test("close t2 is refused and the session stays open", async () => {
  const found = scratch();
  const daemon = quietWatchdog(new Daemon(parseConfig(dumps(config(found.data, "closewords", {}, 9), "spaced"))));
  try {
    for (const argv of [["close", "t2"], ["exit", "t2"], ["close", "--all", "t2"], ["close", "--", "t2"]]) {
      const [code, , err] = (await withSignal(null, () => daemon.execute({ argv, options: {} }))) as [number, string, string];
      expect([code, err], argv.join(" ")).toEqual([1, "✗ Usage: ardia browse close [--all]\n"]);
      expect(daemon.stopping).toBe(false);
    }
  } finally {
    daemon.releaseLock();
    closeFd(daemon.dirFd);
    found.done();
  }
});

test("close t2 and script -e code a.js are refused before they make room for an automatic session", async () => {
  const found = scratch();
  cleanups.push(() => found.done());
  const saved = { ...process.env };
  cleanups.push(() => {
    for (const name of Object.keys(process.env)) if (!(name in saved)) delete process.env[name];
    Object.assign(process.env, saved);
  });
  for (const name of ["ARDIA_SESSION", "AGENT_BROWSER_SESSION", "ARDIA_BROWSE_FOR_PLUGIN"]) delete process.env[name];
  process.env["ARDIA_BROWSE_AUTO_SESSION"] = "1";
  const dir = openBrowseDir(found.data);
  cleanups.push(() => closeDir(dir));
  const keys = Array.from({ length: AUTO_SESSION_CAP }, (_, index) => `${"ab".repeat(11)}${String(index).padStart(2, "0")}`);
  const now = Math.trunc(Date.now() / 1000);
  writeRegistry(dir.fd, { sessions: Object.fromEntries(keys.map((key, index) => [key, now - 1000 + index])), evicted: {}, reserved: {} });
  for (const key of keys) {
    const lock = takeLock(`${key}.lock`, dir.fd);
    if (lock === null) throw new Error(`couldn't hold ${key}.lock`);
    cleanups.push(() => closeFd(lock));
  }
  const before = readRegistry(dir.fd);
  for (const argv of [["close", "t2"], ["quit", "t2"], ["close", "--all", "t2"], ["script", "-e", "1", "a.js"], ["repl", "-e", "1", "a.js"]]) {
    const { found: options, rest } = splitGlobals(["--port", "9", "--data-dir", found.data, "--json", ...argv]);
    const answer = await roundTrip(options, rest, new Secrets(), new Call(argv));
    expect(JSON.parse(String(answer.get("out"))).error, argv.join(" ")).toContain(argv.includes("-e") ? SCRIPT_USAGE : "Usage: ardia browse close [--all]");
    expect(readRegistry(dir.fd)).toEqual(before);
  }
  const lines = [{ argv: ["close", "t2"] }, { argv: ["exit", "t2"] }, { argv: ["script", "-e", "1", "a.js"] }, { argv: ["script", "-e", "1", "a.js"], stdin: "return 2" }]
    .map((request, id) => `${JSON.stringify({ id, ...request })}\n`)
    .join("");
  const { stdout } = spawnSync(PROGRAM, ["browse", "--port", "9", "--data-dir", found.data, "stdio"], { input: lines, encoding: "utf8", timeout: 10_000, env: { ...process.env, ARDIA_TELEMETRY: "off" } });
  const replies = stdout.trim().split("\n").map((line) => JSON.parse(line) as Record<string, unknown>);
  expect(replies.map((reply) => [reply["id"], reply["ok"], reply["code"]])).toEqual([0, 1, 2, 3].map((id) => [id, false, "usage_error"]));
  expect(stdout).toContain("Usage: ardia browse close [--all]");
  expect(readRegistry(dir.fd)).toEqual(before);
});
