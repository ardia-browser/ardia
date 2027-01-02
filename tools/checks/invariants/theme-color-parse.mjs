import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const COLOR_SOURCE = "crates/theme/src/color.rs";

function checkColorParse(source) {
  const code = production(source);
  const parse = functionBody(code, "parse");
  assert.ok(parse, `${COLOR_SOURCE} must define RgbaColor::parse`);
  const lenCheck = parse.search(/text\.len\(\)\s*>\s*(?:MAX_COLOR_TEXT_LEN|\d+)/);
  const trimAt = parse.indexOf("text.trim()");
  assert.ok(
    lenCheck >= 0 && trimAt > lenCheck,
    "RgbaColor::parse must bound input length before trimming",
  );
  assert.doesNotMatch(
    parse,
    /\.get\(\s*\.\.\s*4\s*\)/,
    "RgbaColor::parse must not dispatch CSS functions on a 4-byte prefix alone",
  );

  const fn = functionBody(code, "parse_function");
  assert.ok(fn, `${COLOR_SOURCE} must define parse_function`);
  assert.match(
    fn,
    /name\.eq_ignore_ascii_case\(\s*"rgb"\s*\)/,
    "parse_function must validate exact rgb function name",
  );
  assert.match(
    fn,
    /name\.eq_ignore_ascii_case\(\s*"rgba"\s*\)/,
    "parse_function must validate exact rgba function name",
  );
  assert.doesNotMatch(
    fn,
    /\.split\(\s*','\s*\)[\s\S]*?\.collect\b/,
    "parse_function must bound comma-separated arguments instead of collecting an unbounded Vec",
  );
  for (const channel of ["r", "g", "b"]) {
    assert.match(
      fn,
      new RegExp(`\\(${channel}\\s*\\/\\s*255\\.0\\)\\.clamp\\(\\s*0\\.0\\s*,\\s*1\\.0\\s*\\)`),
      `parse_function must clamp normalized ${channel} channel to 0.0..=1.0`,
    );
  }
  assert.match(
    fn,
    /a\.clamp\(\s*0\.0\s*,\s*1\.0\s*\)/,
    "parse_function must clamp alpha channel to 0.0..=1.0",
  );
}

test("RgbaColor::parse validates exact rgb/rgba names, bounds input, and clamps all channels (#20251)", () => {
  checkColorParse(read(COLOR_SOURCE));

  for (const path of rust("crates/theme/src")) {
    const code = production(read(path));
    assert.doesNotMatch(
      code,
      /\.get\(\s*\.\.\s*4\s*\)[\s\S]{0,120}"rgba"/,
      `${path} must not match rgb/rgba functions via a 4-byte prefix slice`,
    );
  }
});

test("the theme color parse invariant rejects prefix-only names, unbounded input, and unclamped channels", () => {
  const source = read(COLOR_SOURCE);

  assert.throws(
    () => checkColorParse(source.replace("if text.len() > MAX_COLOR_TEXT_LEN {\n            return None;\n        }", "")),
    assert.AssertionError,
  );
  assert.throws(
    () => checkColorParse(source.replace("parse_function(text)", 'match text.get(..4) { Some("rgba") => parse_function(text), _ => None }')),
    assert.AssertionError,
  );
  assert.throws(
    () => checkColorParse(source.replace('!name.eq_ignore_ascii_case("rgb") && !name.eq_ignore_ascii_case("rgba")', "name.is_empty()")),
    assert.AssertionError,
  );
  assert.throws(
    () => checkColorParse(source.replace("(r / 255.0).clamp(0.0, 1.0)", "r / 255.0")),
    assert.AssertionError,
  );
  assert.throws(
    () => checkColorParse(source.replace("(g / 255.0).clamp(0.0, 1.0)", "g / 255.0")),
    assert.AssertionError,
  );
  assert.throws(
    () => checkColorParse(source.replace("(b / 255.0).clamp(0.0, 1.0)", "b / 255.0")),
    assert.AssertionError,
  );
});
