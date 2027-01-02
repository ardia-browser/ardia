import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, rustFns, state } from "../../../scripts/lib/gpui-source.mjs";

const GUARDED_UPPERCASE =
  /Key::Char\(\s*(\w+)\s*\)\s+if\s+\1\.to_uppercase\(\)\.len\(\)\s*(?:>|!=)\s*1\s*=>\s*(?:\1\.into\(\)|String::from\(\s*\1\s*\)|\1\.to_string\(\))\s*,\s*Key::Char\(\s*\1\s*\)\s*=>\s*\1\.to_uppercase\(\)\.collect\(\)/g;
const RAW_UPPERCASE = /\.to_uppercase\s*\(/;

function unguardedKeycapUppercase(code) {
  for (const name of ["mac_name", "desktop_name"]) {
    assert.ok(functionBody(code, name), `${name} moved: update this check`);
  }
  return rustFns(code)
    .filter(({ body }) => RAW_UPPERCASE.test(body.replace(GUARDED_UPPERCASE, "")))
    .map(({ name }) => name);
}

test("single-character shortcut keycaps never expand through raw to_uppercase (#20848)", () => {
  const bothRaw = `
impl Key {
    fn mac_name(self) -> String {
        match self {
            Key::Char(c) => c.to_uppercase().collect(),
        }
    }
    fn desktop_name(self) -> String {
        match self {
            Key::Char('+') => "Plus".into(),
            Key::Char(c) => c.to_uppercase().collect(),
        }
    }
}`;
  const desktopRaw = `
impl Key {
    fn mac_name(self) -> String {
        match self {
            Key::Char(c) if c.to_uppercase().len() > 1 => c.into(),
            Key::Char(c) => c.to_uppercase().collect(),
        }
    }
    fn desktop_name(self) -> String {
        match self {
            Key::Char('+') => "Plus".into(),
            Key::Char(c) => c.to_uppercase().collect(),
        }
    }
}`;
  const good = `
impl Key {
    fn mac_name(self) -> String {
        match self {
            Key::Char(c) if c.to_uppercase().len() > 1 => c.into(),
            Key::Char(c) => c.to_uppercase().collect(),
        }
    }
    fn desktop_name(self) -> String {
        match self {
            Key::Char('+') => "Plus".into(),
            Key::Char(_) => self.mac_name(),
        }
    }
}`;
  assert.deepEqual(unguardedKeycapUppercase(bothRaw), ["mac_name", "desktop_name"]);
  assert.deepEqual(unguardedKeycapUppercase(desktopRaw), ["desktop_name"]);
  assert.deepEqual(unguardedKeycapUppercase(good), []);
  assert.deepEqual(
    unguardedKeycapUppercase(production(read(`${state}/shortcuts.rs`))),
    [],
    "guard single-character keycap formatting so multi-char uppercase expansions like ß -> SS keep the key's own character",
  );
});
