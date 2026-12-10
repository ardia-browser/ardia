import { spawnSync } from "node:child_process";
import { existsSync, realpathSync } from "node:fs";
import { resolve } from "node:path";

export const LSREGISTER = process.env.ARDIA_LSREGISTER || "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
export const INSTALLED_APP = process.env.ARDIA_INSTALLED_APP || "/Applications/Ardia.app";

const realOrResolved = (path) => {
  try {
    return realpathSync(path);
  } catch {
    return resolve(path);
  }
};

export function installedCopy(app, installed = INSTALLED_APP) {
  const real = realOrResolved(app);
  return real === realOrResolved(installed) || real.toLowerCase().startsWith("/applications/");
}

export function forgetApps(apps, { tool = LSREGISTER, installed = INSTALLED_APP, run = spawnSync, timeout = 15_000 } = {}) {
  if (!existsSync(tool)) return [];
  const forgotten = [];
  for (const app of apps) {
    if (!app || installedCopy(app, installed)) continue;
    run(tool, ["-u", app], { stdio: "ignore", timeout });
    forgotten.push(app);
  }
  if (existsSync(installed)) run(tool, ["-f", installed], { stdio: "ignore", timeout });
  return forgotten;
}
