import { afterEach, expect, test } from "bun:test";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { cmdSet } from "../../src/browse/commands/settings.ts";
import { BrowseError, Usage } from "../../src/browse/daemon-errors.ts";
import { SOCKET_FILE } from "../../src/browse/daemon/announce.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("set rejects unknown words and extra arguments before page lookup with zero CDP calls", async () => {
  const { browser, ctx } = rig();
  let pageCalls = 0;
  const originalPage = ctx.state.page.bind(ctx.state);
  ctx.state.page = async (target?: string | null) => {
    pageCalls += 1;
    return await originalPage(target);
  };

  const cases: readonly (readonly [string[], string])[] = [
    [["offline", "onn"], "set offline on|off"],
    [["offline", "no"], "set offline on|off"],
    [["offline", ""], "set offline on|off"],
    [["offline", "on", "typo"], "set offline on|off"],
    [["media", "drak"], "set media takes dark, light, no-preference, reduced-motion, not drak"],
    [["media", "dark", "reduce-motion"], "set media takes dark, light, no-preference, reduced-motion, not reduce-motion"],
    [["media", ""], "set media takes dark, light, no-preference, reduced-motion, not "],
    [["media", "dark", "light"], "set media takes one of dark, light, no-preference, not dark and light"],
    [["lean", "bogus"], "set lean on|off"],
    [["lean", "on", "extra"], "set lean on|off"],
    [["lean", ""], "set lean on|off"],
    [["motion", "bogus"], "set motion instant|normal"],
    [["motion", "instant", "extra"], "set motion instant|normal"],
    [["viewport", "800", "600", "1.5", "extra"], "set viewport <w> <h> [scale] | reset"],
    [["geo", "52.5", "13.4", "extra"], "set geo <lat> <lng>"],
    [["geolocation", "52.5", "13.4", "extra"], "set geo <lat> <lng>"],
    [["credentials", "alice", "sk-secret", "extra"], "Usage: ardia browse set credentials <user> <pass>"],
    [["auth", "alice", "sk-secret", "extra"], "Usage: ardia browse set auth <user> <pass>"],
  ];

  for (const [argv, expected] of cases) {
    const error = await cmdSet(ctx, argv).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    const text = (error as Usage).text;
    expect(text).toContain(expected);
    if (argv[0] === "credentials" || argv[0] === "auth") {
      expect(text).not.toContain("sk-secret");
      expect(text).not.toContain("extra");
    }
  }

  expect(pageCalls).toBe(0);
  expect(browser.sent).toEqual([]);
});

test("failed set offline and set media leave prior overrides untouched", async () => {
  const { browser, ctx } = rig((method) => (/^(Emulation|Network)\./u.test(method) ? {} : undefined));
  const page = await ctx.state.page();

  await cmdSet(ctx, ["media", "dark"]);
  await cmdSet(ctx, ["offline", "on"]);
  const sentBefore = browser.sent.length;

  const mediaError = await cmdSet(ctx, ["media", "drak"]).catch((thrown: unknown) => thrown);
  expect(mediaError).toBeInstanceOf(Usage);
  const offlineError = await cmdSet(ctx, ["offline", "onn"]).catch((thrown: unknown) => thrown);
  expect(offlineError).toBeInstanceOf(Usage);

  expect(browser.sent.length).toBe(sentBefore);
  expect(page.overrides.get("Emulation.setEmulatedMedia")).toEqual({
    features: [{ name: "prefers-color-scheme", value: "dark" }],
  });
  expect(page.userMediaFeatures).toEqual([{ name: "prefers-color-scheme", value: "dark" }]);
  expect(page.overrides.get("Network.emulateNetworkConditions")).toEqual({
    offline: true,
    latency: 0,
    downloadThroughput: -1,
    uploadThroughput: -1,
  });
});

test("set offline, set media, and set lean accept all valid words and defaults", async () => {
  const { ctx } = rig((method, params) => {
    if (method === "Ardia.setLeanMode") return { enabled: Boolean(params["enabled"]) };
    if (/^(Emulation|Network)\./u.test(method)) return {};
    return undefined;
  });

  const switchCases: readonly (readonly [string, boolean])[] = [
    ["on", true],
    ["ON", true],
    ["true", true],
    ["TRUE", true],
    ["1", true],
    ["off", false],
    ["OFF", false],
    ["false", false],
    ["FALSE", false],
    ["0", false],
  ];

  for (const [word, offline] of switchCases) {
    expect((await cmdSet(ctx, ["offline", word])).data).toEqual({ offline });
  }
  expect((await cmdSet(ctx, ["offline"])).data).toEqual({ offline: true });

  for (const scheme of ["dark", "light", "no-preference"]) {
    expect((await cmdSet(ctx, ["media", scheme])).data).toEqual({
      features: [{ name: "prefers-color-scheme", value: scheme }],
    });
    expect((await cmdSet(ctx, ["media", scheme, "reduced-motion"])).data).toEqual({
      features: [
        { name: "prefers-color-scheme", value: scheme },
        { name: "prefers-reduced-motion", value: "reduce" },
      ],
    });
  }
  expect((await cmdSet(ctx, ["media", "reduced-motion"])).data).toEqual({
    features: [{ name: "prefers-reduced-motion", value: "reduce" }],
  });
  expect((await cmdSet(ctx, ["media"])).data).toEqual({ features: [] });

  for (const [word, enabled] of switchCases) {
    if (!enabled) {
      expect((await cmdSet(ctx, ["lean", word])).data).toEqual({ lean: false, mode: "unsupported" });
    } else {
      const error = await cmdSet(ctx, ["lean", word]).catch((thrown: unknown) => thrown);
      expect(error).toBeInstanceOf(BrowseError);
      expect(error).not.toBeInstanceOf(Usage);
      expect((error as BrowseError).code).toBe("lean_unsupported");
    }
  }
  const leanDefaultError = await cmdSet(ctx, ["lean"]).catch((thrown: unknown) => thrown);
  expect(leanDefaultError).toBeInstanceOf(BrowseError);
  expect(leanDefaultError).not.toBeInstanceOf(Usage);
  expect((leanDefaultError as BrowseError).code).toBe("lean_unsupported");

  if (process.platform !== "win32") {
    const tmpDir = fs.mkdtempSync(path.join("/tmp", "ardia-lean-"));
    const sockPath = path.join(tmpDir, SOCKET_FILE);
    const server = net.createServer();
    await new Promise<void>((resolve) => server.listen(sockPath, () => {
      fs.chmodSync(sockPath, 0o600);
      resolve();
    }));
    try {
      Object.defineProperty(ctx.state, "dataDir", { value: tmpDir, configurable: true });
      ctx.state.endpoint = {
        ws: "ws://127.0.0.1:9222/devtools/browser/1",
        source: "--port 9222",
        explicit: true,
        active: null,
        instance: "127.0.0.1:9222/devtools/browser/1",
      };
      for (const [word, enabled] of switchCases) {
        expect((await cmdSet(ctx, ["lean", word])).data).toEqual({ lean: enabled, mode: "engine" });
      }
      expect((await cmdSet(ctx, ["lean"])).data).toEqual({ lean: true, mode: "engine" });
    } finally {
      server.close();
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  }
});
