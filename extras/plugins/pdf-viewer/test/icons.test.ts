import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const SRC = new URL("../src/", import.meta.url);
const ICONS = new URL("../../../../crates/ardia-ui/src/primitives/icons.rs", import.meta.url);

function iconsIn(source: string): string[] {
  const named = [...source.matchAll(/\bicon(?:=\{?|:)\s*([^,}\n]*)|<Icon\b[^>\n]*?\bname=\{?([^}\n]*)|\baction\("[^"]*",\s*("[^"]*")/g)];
  return named.flatMap(([, icon, name, action]) => {
    const value = (icon ?? name ?? action).split(/\s[a-z]+[a-zA-Z]*=/)[0].replace(/[=!]==\s*"[^"]*"/g, "");
    return [...value.matchAll(/"([a-z0-9]+(?:\.[a-z0-9]+)*)"/g)].map(([, found]) => found);
  });
}

test("the icon scan reads props, tables, choices and page actions", () => {
  const source = 'icon: "crop", x\n<B icon={row === "auto" ? "square.grid.2x2" : "rectangle"} label="no" />\naction("insert", "plus", run)\n<Icon name="xmark" size={9} />';
  assert.deepEqual(iconsIn(source), ["crop", "square.grid.2x2", "rectangle", "plus", "xmark"]);
});

test("Windows and Linux have a drawing for every icon the viewer uses", () => {
  const drawn = new Set([...readFileSync(ICONS, "utf8").matchAll(/^ {4}\w+ => "([^"]+)", "/gm)].map(([, name]) => name));
  const files = readdirSync(SRC, { recursive: true, encoding: "utf8" }).filter((file) => /\.tsx?$/.test(file));
  const used = new Set(files.flatMap((file) => iconsIn(readFileSync(new URL(file, SRC), "utf8"))));
  assert.ok(used.size > 20, `only found ${used.size} icons`);
  assert.deepEqual([...used].filter((name) => !drawn.has(name)).sort(), []);
});
