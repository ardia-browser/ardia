import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const workflow = fileURLToPath(new URL("../../.github/workflows/gpui.yml", import.meta.url));
let folder;

export function astGrepFolder() {
  if (folder !== undefined) return folder;
  if (spawnSync("ast-grep", ["--version"]).status === 0) return (folder = "");
  const version = /@ast-grep\/cli@([\d.]+)/.exec(readFileSync(workflow, "utf8"))[1];
  const prefix = mkdtempSync(join(tmpdir(), "ast-grep-"));
  process.on("exit", () => rmSync(prefix, { recursive: true, force: true }));
  const install = spawnSync("npm", ["install", "--ignore-scripts", "--no-save", "--no-package-lock", "--prefix", prefix, `@ast-grep/cli@${version}`], { encoding: "utf8" });
  assert.equal(install.status, 0, `ast-grep is missing and couldn't be installed; run brew install ast-grep\n${install.stderr}`);
  const packages = join(prefix, "node_modules", "@ast-grep");
  const binary = readdirSync(packages).find((name) => name.startsWith("cli-"));
  assert.ok(binary, "ast-grep has no build for this computer; run brew install ast-grep");
  return (folder = join(packages, binary));
}

export const astGrep = () => join(astGrepFolder(), "ast-grep");
