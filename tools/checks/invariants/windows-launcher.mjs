import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, maskLiterals, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const dispatchPath = `${app}/plugins/programs/os/dispatch.rs`;

function windowsLauncherStdioProblems(code) {
  const masked = maskLiterals(production(code));
  const mainBody = functionBody(masked, "main");
  if (!mainBody) return ["missing main"];
  const spawnAt = mainBody.search(/\bCommand::new\s*\(/);
  if (spawnAt < 0) return ["missing Command::new in main"];
  const beforeSpawn = mainBody.slice(0, spawnAt);
  const parts = [beforeSpawn];
  const seen = new Set(["main"]);
  for (const [, called] of beforeSpawn.matchAll(/\b([A-Za-z_]\w*)\s*\(/g)) {
    if (seen.has(called)) continue;
    seen.add(called);
    if (!new RegExp(`\\bfn\\s+${called}\\b[^{;]*\\{`).test(masked)) continue;
    const body = functionBody(masked, called);
    if (body) parts.push(body);
  }
  const setup = parts.join("\n");
  const problems = [];
  const call = /\bSetHandleInformation\s*\([^,]+,\s*(HANDLE_FLAG_INHERIT|1(?:_?u32)?|0x0*1(?:_?u32)?)\s*,\s*0(?:_?u32)?\s*\)/.exec(setup);
  if (!call) {
    problems.push("missing SetHandleInformation clearing HANDLE_FLAG_INHERIT before spawn");
  } else if (call[1] === "HANDLE_FLAG_INHERIT") {
    const scope = /\bconst\s+HANDLE_FLAG_INHERIT\b/.test(setup) ? setup : masked;
    if (!/\bconst\s+HANDLE_FLAG_INHERIT\s*:\s*u32\s*=\s*(?:1(?:_?u32)?|0x0*1(?:_?u32)?)\s*;/.test(scope)) {
      problems.push("HANDLE_FLAG_INHERIT must be defined as 1");
    }
  }
  for (const stream of ["stdin", "stdout", "stderr"]) {
    if (!new RegExp(`\\b(?:std::)?io::${stream}\\s*\\(\\s*\\)\\s*\\.as_raw_handle\\s*\\(\\s*\\)`).test(setup)) {
      problems.push(`missing ${stream} handle in inheritance clear`);
    }
  }
  if (/\bSetHandleInformation\s*\([^;]*\)\s*\}?\s*(?:==\s*0|!=\s*1|\?)/.test(setup)) {
    problems.push("SetHandleInformation failure must not abort launch");
  }
  return problems;
}

test("the standalone Windows launcher waits for interrupted children, clears stdio inheritance, and returns their status", () => {
  const source = read(dispatchPath);
  const launcher = maskLiterals(production(source));
  assert.match(launcher, /matches!\(event, CTRL_C_EVENT \| CTRL_BREAK_EVENT\)/);
  assert.match(functionBody(launcher, "main"), /SetConsoleCtrlHandler\(wait_for_child, 1\)[\s\S]*Command::new\(program\)[\s\S]*\.status\(\)\?[\s\S]*exit\(status\.code\(\)/);
  assert.deepEqual(windowsLauncherStdioProblems(source), []);
  const spawners = [`${app}/plugins/programs.rs`, ...rust(`${app}/plugins/programs`)]
    .filter((path) => /\bCommand::new\s*\(/.test(maskLiterals(production(read(path)))));
  assert.deepEqual(spawners, [dispatchPath], "only dispatch.rs may spawn linked Windows plugin commands directly");
});

test("the Windows launcher stdio inheritance check rejects broken setups and accepts valid ones", () => {
  const fixed = [
    "fn clear_stdio() {",
    "    const HANDLE_FLAG_INHERIT: u32 = 1;",
    "    for handle in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {",
    "        if !handle.is_null() { unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) }; }",
    "    }",
    "}",
    "fn main() -> io::Result<()> {",
    "    if unsafe { SetConsoleCtrlHandler(wait_for_child, 1) } == 0 { return Err(io::Error::last_os_error()); }",
    "    clear_stdio();",
    "    let status = Command::new(program).status()?;",
    "    std::process::exit(status.code().unwrap_or(1))",
    "}",
  ].join("\n");
  assert.deepEqual(windowsLauncherStdioProblems(fixed), []);

  const inlineValid = [
    "fn main() -> io::Result<()> {",
    "    const HANDLE_FLAG_INHERIT: u32 = 1;",
    "    for handle in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {",
    "        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };",
    "    }",
    "    if unsafe { SetConsoleCtrlHandler(wait_for_child, 1) } == 0 { return Err(io::Error::last_os_error()); }",
    "    let status = Command::new(program).status()?;",
    "    std::process::exit(status.code().unwrap_or(1))",
    "}",
  ].join("\n");
  assert.deepEqual(windowsLauncherStdioProblems(inlineValid), []);

  const unfixed = [
    "fn main() -> io::Result<()> {",
    "    if unsafe { SetConsoleCtrlHandler(wait_for_child, 1) } == 0 { return Err(io::Error::last_os_error()); }",
    "    let status = Command::new(program).status()?;",
    "    std::process::exit(status.code().unwrap_or(1))",
    "}",
  ].join("\n");
  assert.deepEqual(windowsLauncherStdioProblems(unfixed), [
    "missing SetHandleInformation clearing HANDLE_FLAG_INHERIT before spawn",
    "missing stdin handle in inheritance clear",
    "missing stdout handle in inheritance clear",
    "missing stderr handle in inheritance clear",
  ]);

  const afterSpawn = [
    "fn clear_stdio() {",
    "    const HANDLE_FLAG_INHERIT: u32 = 1;",
    "    for handle in [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {",
    "        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };",
    "    }",
    "}",
    "fn main() -> io::Result<()> {",
    "    let status = Command::new(program).status()?;",
    "    clear_stdio();",
    "    std::process::exit(status.code().unwrap_or(1))",
    "}",
  ].join("\n");
  assert.ok(windowsLauncherStdioProblems(afterSpawn).includes("missing SetHandleInformation clearing HANDLE_FLAG_INHERIT before spawn"));

  const missingStderr = fixed.replace(", io::stderr().as_raw_handle()", "");
  assert.deepEqual(windowsLauncherStdioProblems(missingStderr), ["missing stderr handle in inheritance clear"]);

  const keepsInheritFlag = fixed.replace("SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0)", "SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 1)");
  assert.deepEqual(windowsLauncherStdioProblems(keepsInheritFlag), [
    "missing SetHandleInformation clearing HANDLE_FLAG_INHERIT before spawn",
  ]);

  const keepsInheritConst = fixed.replace("SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0)", "SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)");
  assert.deepEqual(windowsLauncherStdioProblems(keepsInheritConst), [
    "missing SetHandleInformation clearing HANDLE_FLAG_INHERIT before spawn",
  ]);

  const wrongConst = fixed.replace("const HANDLE_FLAG_INHERIT: u32 = 1;", "const HANDLE_FLAG_INHERIT: u32 = 2;");
  assert.deepEqual(windowsLauncherStdioProblems(wrongConst), [
    "HANDLE_FLAG_INHERIT must be defined as 1",
  ]);

  const fatalCheck = fixed.replace(
    "unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };",
    "if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0 { return Err(io::Error::last_os_error()); }",
  );
  assert.deepEqual(windowsLauncherStdioProblems(fatalCheck), [
    "SetHandleInformation failure must not abort launch",
  ]);
});
