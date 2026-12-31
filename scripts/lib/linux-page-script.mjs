import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const SHARED_PAGE_SCRIPT = fileURLToPath(new URL("../../crates/engine/src/page_script.js", import.meta.url));

export function linuxPageScript(generator, input = SHARED_PAGE_SCRIPT) {
  const python = ["python3", "python"].find((name) => spawnSync(name, ["-I", "-c", ""]).status === 0) ?? "python3";
  const dir = mkdtempSync(join(tmpdir(), "ardia-linux-page-script-"));
  try {
    const header = join(dir, "page_script.h");
    execFileSync(python, ["-I", "-B", fileURLToPath(generator), "--input", input, "--output", header], { encoding: "utf8", stdio: ["ignore", "ignore", "pipe"] });
    return /R"ardia_page\(([\s\S]*)\)ardia_page"/.exec(readFileSync(header, "utf8").replaceAll("\r\n", "\n"))[1];
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

export function linuxPageScriptFile(generator) {
  const dir = mkdtempSync(join(tmpdir(), "ardia-linux-page-script-"));
  process.on("exit", () => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, "page_script.js");
  writeFileSync(file, linuxPageScript(generator));
  return file;
}
