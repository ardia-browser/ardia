import assert from "node:assert/strict";
import { test } from "node:test";
import { files, matches, read, ui, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

test("PDF viewer buttons have bundled glyphs when system symbols are unavailable", () => {
  const bundled = new Set(matches(read(`${ui}/primitives/icons.rs`), /^\s*\w+\s*=>\s*"([^"]+)",/gm));
  const names = new Set();
  for (const path of files("plugins/pdf-viewer/src", (path) => /\.tsx?$/.test(path))) {
    const source = withoutComments(read(path));
    for (const name of matches(source, /(?:\bicon\s*[:=]|<Icon\s+name=|\baction\("[^"]+",)\s*"([^"]+)"/g)) names.add(name);
    for (const expression of matches(source, /(?:\bicon|<Icon\s+name)=\{([^}]+)\}/g)) {
      for (const name of matches(expression, /[?:]\s*"([^"]+)"/g)) names.add(name);
    }
  }
  for (const name of ["highlighter", "rotate.left", "hourglass", "rectangle.portrait"]) assert.ok(names.has(name), name);
  assert.deepEqual([...names].filter((name) => !bundled.has(name)).sort(), [], "add missing plugin glyphs to primitives/icons.rs");
});
