import assert from "node:assert/strict";
import { mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { noPwsh, pwshEnv, pwshOutput } from "./pwsh.mjs";

test("pwsh keeps no startup profile, which starts at the same time tear and then crash on (#20370)", { skip: noPwsh || (process.platform === "win32" && "XDG_CACHE_HOME moves the cache only off Windows") }, (t) => {
  const cache = mkdtempSync(join(tmpdir(), "pwsh-cache-"));
  t.after(() => rmSync(cache, { recursive: true, force: true }));
  const env = { ...process.env, XDG_CACHE_HOME: cache };
  assert.equal(pwshOutput(["-NoProfile", "-Command", "Write-Output $env:XDG_CACHE_HOME"], { env }).trim(), cache);
  assert.deepEqual(readdirSync(cache, { recursive: true }).filter((name) => name.includes("StartupProfileData")), []);
});

test("a failed pwsh says its status and both outputs, instead of handing its crash text to a parser", { skip: noPwsh }, () => {
  assert.throws(
    () => pwshOutput(["-NoProfile", "-Command", "Write-Output 'half a result'; [Console]::Error.WriteLine('the reason'); exit 3"]),
    ({ message }) => /ended with 3/.test(message) && /half a result/.test(message) && /the reason/.test(message),
  );
});

test("the caller's environment reaches pwsh beside the switch", () => {
  const { DOTNET_MultiCoreJitMinNumCpus: limit, ...rest } = pwshEnv({ ONLY: "this" });
  assert.deepEqual(rest, { ONLY: "this" });
  assert.ok(parseInt(limit, 16) > 4096, "the runtime reads it as hexadecimal, and leaves the profile alone below that many CPUs");
});
