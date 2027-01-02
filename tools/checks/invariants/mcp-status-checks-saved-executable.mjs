import assert from "node:assert/strict";
import { test } from "node:test";
import { read, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const INSTALL = "plugins/cli/ts/src/mcp/install.ts";
const COMMAND = "plugins/cli/ts/src/mcp/command.ts";

function tsFunctionBody(source, name) {
  const code = withoutComments(source, "file.ts");
  const match = new RegExp(`(?:export\\s+)?function\\s+${name}\\s*\\(`).exec(code);
  assert.ok(match, `missing function ${name}`);
  let at = match.index + match[0].length - 1;
  let parens = 0;
  let quote = null;
  for (; at < code.length; at += 1) {
    const ch = code[at];
    if (quote !== null) {
      if (ch === "\\") at += 1;
      else if (ch === quote) quote = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") quote = ch;
    else if (ch === "(") parens += 1;
    else if (ch === ")" && --parens === 0) break;
  }
  const open = code.indexOf("{", at + 1);
  assert.ok(open >= 0, `missing body for ${name}`);
  let depth = 0;
  quote = null;
  for (let cursor = open; cursor < code.length; cursor += 1) {
    const ch = code[cursor];
    if (quote !== null) {
      if (ch === "\\") cursor += 1;
      else if (ch === quote) quote = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") quote = ch;
    else if (ch === "{") depth += 1;
    else if (ch === "}" && --depth === 0) return code.slice(open, cursor + 1);
  }
  assert.fail(`unclosed body for ${name}`);
}

function violations(installSource, commandSource) {
  const found = [];
  const outcomeBody = tsFunctionBody(installSource, "outcomeLine");
  if (!/\bmissingCommand\s*\(/.test(outcomeBody)) found.push("outcomeLine must call missingCommand(");
  if (/\bwindows\s*&&\s*missingCommand\s*\(/.test(outcomeBody)) found.push("outcomeLine must not gate missingCommand on windows");
  if (!/\bwindows\s*&&\s*isBareName\s*\(/.test(outcomeBody)) found.push("outcomeLine must keep bare-name check scoped to windows");
  if (/\bexistsSync\s*\(/.test(outcomeBody)) found.push("outcomeLine must not call existsSync(");
  if (/\bwindowsProgram\s*\(/.test(outcomeBody)) found.push("outcomeLine must not call windowsProgram(");

  const missingBody = tsFunctionBody(commandSource, "missingCommand");
  if (!/\bisWindowsFile\b/.test(missingBody)) found.push("missingCommand must use isWindowsFile");
  if (!/\bisPosixExecutable\b/.test(missingBody)) found.push("missingCommand must use isPosixExecutable");
  if (!/\bwindowsExtensions\s*\(/.test(missingBody)) found.push("missingCommand must call windowsExtensions(");
  if (!/\bQUOTED\b/.test(missingBody)) found.push("missingCommand must check QUOTED");
  if (/\bexistsSync\s*\(/.test(missingBody)) found.push("missingCommand must not call existsSync(");
  if (/\bwindowsProgram\s*\(/.test(missingBody)) found.push("missingCommand must not call windowsProgram(");

  const posixBody = tsFunctionBody(commandSource, "isPosixExecutable");
  if (!/\.isFile\s*\(\s*\)/.test(posixBody)) found.push("isPosixExecutable must check isFile()");
  if (!/0o111/.test(posixBody)) found.push("isPosixExecutable must check 0o111");
  if (!/\bX_OK\b/.test(posixBody)) found.push("isPosixExecutable must check X_OK");

  const launcherBody = tsFunctionBody(commandSource, "launcherFor");
  if (!/\bisWindowsFile\b/.test(launcherBody)) found.push("launcherFor must default to isWindowsFile");
  if (/\bwindowsProgram\s*\(/.test(launcherBody)) found.push("launcherFor must not call windowsProgram(");

  return found;
}

test("mcp status checks saved executables across platforms without existsSync or semicolon splitting", () => {
  assert.deepEqual(violations(read(INSTALL), read(COMMAND)), []);
});

test("the mcp status executable check rejects missing, windows-only, existsSync, and semicolon-splitting regressions", () => {
  const install = read(INSTALL);
  const command = read(COMMAND);
  assert.ok(violations(install.replace("missingCommand(", "Boolean("), command).some((item) => item.includes("must call missingCommand")));
  assert.ok(violations(install.replace("!bare && missingCommand(", "windows && missingCommand("), command).some((item) => item.includes("must not gate missingCommand on windows")));
  assert.ok(violations(install.replace("const missing =", "fs.existsSync(command); const missing ="), command).some((item) => item.includes("outcomeLine must not call existsSync")));
  assert.ok(violations(install, command.replace("if (exists(command))", "if (windowsProgram(command))")).some((item) => item.includes("missingCommand must not call windowsProgram")));
  assert.ok(violations(install, command.replace("accessSync(file, fsConstants.X_OK);", "")).some((item) => item.includes("must check X_OK")));
  assert.ok(violations(install, command.replace("windowsExtensions(check.pathext)", "WINDOWS_EXTENSIONS")).some((item) => item.includes("must call windowsExtensions")));
  assert.ok(violations(install, command.replace("QUOTED.exec(command)", "null")).some((item) => item.includes("must check QUOTED")));
  assert.ok(violations(install, command.replace("if (!isFile(launcher))", "if (windowsProgram(\"ardia.exe\", folder) === null)")).some((item) => item.includes("launcherFor must not call windowsProgram")));
  assert.ok(violations(install, command.replace("installed.isFile ?? isWindowsFile", "installed.isFile ?? (() => false)")).some((item) => item.includes("launcherFor must default to isWindowsFile")));
});
