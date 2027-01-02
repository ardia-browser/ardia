import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const PARSER_STEPS = ["parse", "expr", "term", "unary", "signed", "power", "postfix", "primary"];

function checkExactNumbers(source) {
  const code = production(source);
  assert.match(code, /\bNum\(Number\)/, "a number token must hold a Number, not an f64");
  for (const step of PARSER_STEPS) {
    assert.match(
      code,
      new RegExp(`fn ${step}\\((?:mut self|&mut self)\\) -> Option<Number>`),
      `${step} must return a Number, so an exact value isn't rounded between steps`,
    );
  }
  assert.match(code, /fn convert\(input: &str\) -> Option<\(Number, String\)>/, "convert must return a Number");

  const calculate = functionBody(code, "calculate");
  assert.ok(calculate, "calc.rs must define calculate");
  assert.doesNotMatch(calculate, /\bformat_number\(/, "calculate must show results with Number::display");
  assert.equal(calculate.match(/\.display\(/g)?.length, 2, "sums and conversions must both use Number::display");

  const units = /const UNITS:[^=]*=\s*&\[([\s\S]*?)\n\];/.exec(code)?.[1];
  assert.ok(units, "calc.rs must define UNITS");
  const factors = [...units.matchAll(/\(\s*"[a-z]+",\s*"[^"]+",\s*([^,]+),/g)].map((match) => match[1].trim());
  assert.equal(factors.length, units.match(/&\[/g)?.length, "every unit must have a factor this check can read");
  for (const factor of factors) {
    assert.match(factor, /^[\d_]+(?:\.[\d_]+)?(?:e-?\d+)?$/, `unit factor ${factor} must be a decimal, not a rounded quotient`);
  }
}

test("the command bar calculator keeps exact numbers up to the shown text (#17496)", () => {
  checkExactNumbers(read("crates/omnibox/src/calc.rs"));
});

test("the exact number check catches each way back to rounded digits", () => {
  const calc = read("crates/omnibox/src/calc.rs");
  for (const [from, to] of [
    ["Num(Number)", "Num(f64)"],
    ["fn expr(&mut self) -> Option<Number>", "fn expr(&mut self) -> Option<f64>"],
    ["Option<(Number, String)>", "Option<(f64, String)>"],
    ["value.display(12)", "format_number(value.to_f64(), 12)"],
    ["value.display(9)", "format_number(value.to_f64(), 9)"],
    ['"m/s", 3.6,', '"m/s", 1000.0 / 3600.0,'],
  ]) {
    assert.ok(calc.includes(from), from);
    assert.throws(() => checkExactNumbers(calc.replace(from, to)), assert.AssertionError, from);
  }
});
