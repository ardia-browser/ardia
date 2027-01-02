import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read } from "../../../scripts/lib/gpui-source.mjs";
import { closingBrace } from "../../../scripts/lib/rust-structure.mjs";

function postalCodeArm(source) {
  const body = functionBody(production(source), "same_value");
  if (!body) return null;
  const match = /"postalCode"\s*=>\s*/.exec(body);
  if (!match) return null;
  const start = match.index + match[0].length;
  const masked = maskLiterals(body);
  if (masked[start] === "{") {
    return body.slice(start, closingBrace(masked, start) + 1);
  }
  let depth = 0;
  for (let at = start; at < masked.length; at++) {
    const ch = masked[at];
    if ("([{".includes(ch)) depth++;
    else if (")]}".includes(ch)) {
      if (depth === 0) return body.slice(start, at).trim();
      depth--;
    } else if (ch === "," && depth === 0) {
      return body.slice(start, at).trim();
    }
  }
  return body.slice(start).trim();
}

function checkPostalCodeMatch(source) {
  const arm = postalCodeArm(source);
  if (!arm) return ["same_value is missing its postalCode match arm"];
  const code = maskLiterals(arm);
  const errors = [];
  if (/\.(?:take|truncate)\s*\(\s*\d+\s*\)/.test(code)) {
    errors.push("postalCode comparison truncates values to a fixed prefix");
  }
  const fullEqCode = code.replace(
    /&?\s*\b[a-zA-Z_]\w*(?:\[\s*\.\.\d+\s*\]|\.get\(\s*\.\.\d+\s*\))\s*==\s*&?\s*\b[a-zA-Z_]\w*(?:\[\s*\.\.\d+\s*\]|\.get\(\s*\.\.\d+\s*\))/g,
    " ",
  );
  const hasDirectFullEq = /\b([a-zA-Z_]\w*)\s*==\s*(?!\1\b)([a-zA-Z_]\w*)\b/.test(fullEqCode);
  const hasCallFullEq = /\b([a-zA-Z_]\w*)\s*\(\s*([a-zA-Z_]\w*)\s*\)\s*==\s*\1\s*\(\s*(?!\2\b)([a-zA-Z_]\w*)\s*\)/.test(fullEqCode);
  if (!hasDirectFullEq && !hasCallFullEq) {
    errors.push("postalCode comparison must check full normalized values for equality");
  }
  if (/\.\.5\b|\.(?:starts_with|strip_prefix)\s*\(/.test(code)) {
    if (!/\bis_ascii_digit\b/.test(code)) {
      errors.push("postalCode prefix matching must verify codes are ASCII digits");
    }
    const lenExpr = String.raw`(?:len\(\)|chars\(\)\.count\(\))`;
    const hasMatches5Or9 = new RegExp(
      String.raw`matches!\s*\(\s*[^,]+${lenExpr}\s*,\s*5\s*\|\s*9\s*\)`,
    ).test(code);
    const hasMatchesPair = new RegExp(
      String.raw`matches!\s*\(\s*\(\s*[^,]+${lenExpr}\s*,\s*[^)]+${lenExpr}\s*\)\s*,\s*\(\s*5\s*,\s*9\s*\)\s*\|\s*\(\s*9\s*,\s*5\s*\)\s*\)`,
    ).test(code);
    const hasBothEqLengths = new RegExp(String.raw`${lenExpr}\s*==\s*5\b`).test(code) &&
      new RegExp(String.raw`${lenExpr}\s*==\s*9\b`).test(code);
    if (!hasMatches5Or9 && !hasMatchesPair && !hasBothEqLengths) {
      errors.push("postalCode prefix matching must restrict lengths to 5 and 9");
    }
    const hasDistinctLen = new RegExp(
      String.raw`(\w+)\.${lenExpr}\s*!=\s*(?!\1\b)(\w+)\.${lenExpr}`,
    ).test(code);
    const hasFiveAndNinePair = new RegExp(
      String.raw`(\w+)\.${lenExpr}\s*==\s*5\s*&&\s*(?!\1\b)(\w+)\.${lenExpr}\s*==\s*9\b`,
    ).test(code);
    if (!hasDistinctLen && !hasMatchesPair && !hasFiveAndNinePair) {
      errors.push("postalCode prefix matching must require distinct lengths (5 vs 9)");
    }
  }
  return errors;
}

test("WebKit autofill compares full postal codes and only matches 5-vs-9 US ZIP prefixes (#20655)", () => {
  assert.deepEqual(checkPostalCodeMatch(read("crates/webkit/src/autofill.rs")), []);
});

const FIXTURE = `
pub fn same_value(key: &str, a: &str, b: &str) -> bool {
    match key {
        "postalCode" => {
            let clean = |s: &str| -> String {
                s.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
            };
            let (a, b) = (clean(a), clean(b));
            let zip = [&a, &b].iter().all(|code| {
                matches!(code.len(), 5 | 9) && code.bytes().all(|c| c.is_ascii_digit())
            });
            a == b || (zip && a.len() != b.len() && a[..5] == b[..5])
        }
        _ => folded(a) == folded(b),
    }
}
`;

test("postal code invariant rejects truncation and missing ZIP guards against a fixed fixture", () => {
  assert.deepEqual(checkPostalCodeMatch(FIXTURE), []);

  const armBlock = `        "postalCode" => {
            let clean = |s: &str| -> String {
                s.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
            };
            let (a, b) = (clean(a), clean(b));
            let zip = [&a, &b].iter().all(|code| {
                matches!(code.len(), 5 | 9) && code.bytes().all(|c| c.is_ascii_digit())
            });
            a == b || (zip && a.len() != b.len() && a[..5] == b[..5])
        }`;
  const zipLine = `            let zip = [&a, &b].iter().all(|code| {
                matches!(code.len(), 5 | 9) && code.bytes().all(|c| c.is_ascii_digit())
            });`;
  const eqLine = "a == b || (zip && a.len() != b.len() && a[..5] == b[..5])";

  const mutations = [
    [
      armBlock,
      `        "postalCode" => {
            let clean = |s: &str| -> String {
                s.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
                    .chars()
                    .take(5)
                    .collect()
            };
            clean(a) == clean(b)
        }`,
    ],
    [
      armBlock,
      `        "postalCode" => {
            let clean = |s: &str| -> String {
                let mut out: String = s.chars().filter(|c| c.is_alphanumeric()).collect();
                out.truncate(5);
                out.to_lowercase()
            };
            clean(a) == clean(b)
        }`,
    ],
    [eqLine, "a.get(..5) == b.get(..5)"],
    [
      zipLine,
      `            let zip = [&a, &b].iter().all(|code| {
                matches!(code.len(), 5 | 9)
            });`,
    ],
    [eqLine, "a == b || (zip && a[..5] == b[..5])"],
    [
      zipLine,
      `            let zip = [&a, &b].iter().all(|code| {
                code.len() >= 5 && code.bytes().all(|c| c.is_ascii_digit())
            });`,
    ],
    [armBlock, ""],
  ];

  for (const [target, replacement] of mutations) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const mutated = FIXTURE.replace(target, replacement);
    assert.notEqual(mutated, FIXTURE);
    assert.ok(checkPostalCodeMatch(mutated).length > 0, `expected failure for mutation: ${replacement}`);
  }

  const validRefactors = [
    [
      `            let zip = [&a, &b].iter().all(|code| {
                matches!(code.len(), 5 | 9) && code.bytes().all(|c| c.is_ascii_digit())
            });
            a == b || (zip && a.len() != b.len() && a[..5] == b[..5])`,
      `            let digits = [&a, &b].iter().all(|code| code.chars().all(|c| c.is_ascii_digit()));
            a == b || (digits && matches!((a.len(), b.len()), (5, 9) | (9, 5)) && a.get(..5) == b.get(..5))`,
    ],
    [
      `            let (a, b) = (clean(a), clean(b));
            let zip = [&a, &b].iter().all(|code| {
                matches!(code.len(), 5 | 9) && code.bytes().all(|c| c.is_ascii_digit())
            });
            a == b || (zip && a.len() != b.len() && a[..5] == b[..5])`,
      `            let (left, right) = (clean(a), clean(b));
            let zip = [&left, &right].iter().all(|code| {
                matches!(code.len(), 5 | 9) && code.bytes().all(|c| c.is_ascii_digit())
            });
            left == right || (zip && left.len() != right.len() && left[..5] == right[..5])`,
    ],
    [
      `            let zip = [&a, &b].iter().all(|code| {
                matches!(code.len(), 5 | 9) && code.bytes().all(|c| c.is_ascii_digit())
            });
            a == b || (zip && a.len() != b.len() && a[..5] == b[..5])`,
      `            let digits = [&a, &b].iter().all(|code| code.bytes().all(|c| c.is_ascii_digit()));
            let zip_pair = (a.len() == 5 && b.len() == 9) || (b.len() == 5 && a.len() == 9);
            a == b || (digits && zip_pair && (a.starts_with(&b) || b.starts_with(&a)))`,
    ],
  ];

  for (const [target, replacement] of validRefactors) {
    assert.ok(FIXTURE.includes(target), `expected target in FIXTURE: ${target}`);
    const refactored = FIXTURE.replace(target, replacement);
    assert.deepEqual(checkPostalCodeMatch(refactored), [], `expected valid refactor to pass: ${replacement}`);
  }
});
