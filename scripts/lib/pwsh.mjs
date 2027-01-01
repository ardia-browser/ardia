import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";

export const pwshEnv = (env = process.env) => ({ ...env, DOTNET_MultiCoreJitMinNumCpus: "FFFF" });

export const noPwsh = spawnSync("pwsh", ["-v"], { env: pwshEnv() }).error && "needs pwsh";

export const spawnPwsh = (args, { env, ...options } = {}) => spawn("pwsh", args, { ...options, env: pwshEnv(env) });

export function runPwsh(args, { env, ...options } = {}) {
  const result = spawnSync("pwsh", args, { encoding: "utf8", ...options, env: pwshEnv(env) });
  assert.ifError(result.error);
  return result;
}

export function pwshOutput(args, options) {
  const { status, signal, stdout, stderr } = runPwsh(args, options);
  assert.equal(status, 0, `pwsh ended with ${signal ?? status}\nstderr:\n${stderr}\nstdout:\n${stdout}`);
  return stdout;
}
