import assert from "node:assert/strict";
import { test } from "node:test";
import { app, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const MAC_PHRASE = /\b(?:on your Mac|this Mac)\b/i;
const RUST_TOKEN = /(?:\bb)?'(?:\\(?:x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f_]+\}|.)|[^'\\\n])'|\b(?:b|c)?r(#*)"([\s\S]*?)"\1|(?:\b[bc])?"((?:\\[\s\S]|[^"\\])*)"/gu;
const MACOS_ONLY_FILE = /(?:^|\/)macos\.rs$/;

const KNOWN_CONTROL_OPS_MAC_STRINGS = [
  "crates/app/src/control_ops/files.rs: An absolute path on this Mac, at most 1024 bytes",
  "crates/app/src/control_ops/sync.rs: profile {profile}'s open tabs are {} on this Mac, and the sync commit is still waiting to finish.",
  "crates/app/src/control_ops/sync.rs: profile {profile}'s open tabs are {} on this Mac, but other devices weren't told yet because the change didn't save to sync.",
  "crates/app/src/control_ops/sync.rs: {} is marked for removal on this Mac, but the mark couldn't be saved, so it may come back after Ardia restarts.",
];

function hardcodedMacStrings(entries) {
  const found = [];
  for (const [path, text] of entries) {
    if (MACOS_ONLY_FILE.test(path)) continue;
    const code = production(text);
    for (const match of code.matchAll(RUST_TOKEN)) {
      const literal = match[2] ?? match[3];
      if (literal == null) continue;
      if (MAC_PHRASE.test(literal)) found.push(`${path}: ${literal}`);
    }
  }
  return found.sort();
}

test("control_ops never adds hardcoded Mac-only copy on cross-platform paths (#20649)", () => {
  assert.deepEqual(
    hardcodedMacStrings([
      [
        "crates/app/src/control_ops/char_quote.rs",
        `fn f() { let q = '"'; let _ = "Saved on this Mac."; }\nfn g() { let q = b'"'; let _ = "Stays on your Mac."; }\nfn h() { let s = '\\''; let _ = "Still on this Mac."; }`,
      ],
      [
        "crates/app/src/control_ops/extensions.rs",
        'fn f() { let _ = "The extension\'s folder stays on your Mac."; }',
      ],
      [
        "crates/app/src/control_ops/sample.rs",
        'fn f() { let _ = "Saved on this Mac."; let _ = r#"Path on This Mac"#; }',
      ],
      [
        "crates/app/src/control_ops/clean.rs",
        'fn f() { let _ = EXTENSION_FOLDER_STAYS; }\n#[cfg(test)]\nmod tests {\n    fn t() { let _ = "on your Mac"; let _ = "this Mac"; }\n}',
      ],
      [
        "crates/app/src/control_ops/menus/macos.rs",
        'fn f() { let _ = "Only on this Mac."; }',
      ],
    ]),
    [
      "crates/app/src/control_ops/char_quote.rs: Saved on this Mac.",
      "crates/app/src/control_ops/char_quote.rs: Stays on your Mac.",
      "crates/app/src/control_ops/char_quote.rs: Still on this Mac.",
      "crates/app/src/control_ops/extensions.rs: The extension's folder stays on your Mac.",
      "crates/app/src/control_ops/sample.rs: Path on This Mac",
      "crates/app/src/control_ops/sample.rs: Saved on this Mac.",
    ],
  );

  const sources = rust(`${app}/control_ops`);
  assert.ok(sources.length >= 20, "found control_ops Rust sources");
  assert.deepEqual(
    hardcodedMacStrings(sources.map((path) => [path, read(path)])),
    KNOWN_CONTROL_OPS_MAC_STRINGS,
    "use state::platform_copy instead of hardcoding 'on your Mac' or 'this Mac' in crates/app/src/control_ops/; shrink KNOWN_CONTROL_OPS_MAC_STRINGS when #7456 or follow-ups fix remaining sites",
  );

  const ext = production(read(`${app}/control_ops/extensions.rs`));
  assert.match(ext, /\bstate::platform_copy\b/);
  assert.match(ext, /\b(?:EXTENSION_FOLDER_STAYS|extension_folder_stays\s*\()/);
});
