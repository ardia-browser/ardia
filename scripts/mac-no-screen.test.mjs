import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

const displaySource = readFileSync(new URL("../third_party/gpui/gpui_macos/src/display.rs", import.meta.url), "utf8");

function rustFunction(source, signature) {
  const start = source.indexOf(signature);
  assert.notEqual(start, -1, `display.rs has ${signature}`);
  let depth = 0;
  for (let at = source.indexOf("{", start); at < source.length; at++) {
    if (source[at] === "{") depth++;
    else if (source[at] === "}" && --depth === 0) return source.slice(start, at + 1);
  }
  assert.fail(`${signature} is never closed`);
}

const appKitListingNoScreen = (lookup) => `
macro_rules! ns_string { ($text:literal) => { $text }; }
macro_rules! msg_send { [$number:expr, unsignedIntValue] => { *$number }; }

struct MainThreadMarker;
fn main_thread_marker() -> Option<MainThreadMarker> { Some(MainThreadMarker) }

struct NSArray;
impl NSArray { fn firstObject(&self) -> Option<NSScreen> { None } }

struct NSScreen;
impl NSScreen {
    fn screens(_: MainThreadMarker) -> NSArray { NSArray }
    fn deviceDescription(&self) -> NSDictionary { NSDictionary }
}

struct NSDictionary;
impl NSDictionary { fn objectForKey(&self, _: &str) -> Option<Box<u32>> { None } }

#[derive(Debug)]
struct MacDisplay(u32);
impl MacDisplay {
    ${lookup}
}

fn main() { println!("{:?}", MacDisplay::primary()); }
`;

test("with macOS listing no screen, there is no primary display and no panic", () => {
  const folder = mkdtempSync(join(tmpdir(), "ardia-mac-no-screen-"));
  try {
    const source = join(folder, "main.rs");
    const lookup = join(folder, "lookup");
    writeFileSync(source, appKitListingNoScreen(rustFunction(displaySource, "pub fn primary()")));
    const repo = new URL("..", import.meta.url);
    execFileSync("rustc", ["--edition", "2021", "-A", "warnings", "-o", lookup, source], { cwd: repo, stdio: "pipe" });
    const run = spawnSync(lookup, { encoding: "utf8" });
    assert.equal(run.status, 0, run.stderr);
    assert.equal(run.stdout.trim(), "None");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});
