import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";

function closingParen(text, open) {
  let depth = 0;
  for (let i = open; i < text.length; i += 1) {
    if (text[i] === "(") depth += 1;
    else if (text[i] === ")" && --depth === 0) return i;
  }
  return -1;
}

function sheetChains(code) {
  const chains = [];
  for (const match of code.matchAll(/Dialog::sheet\s*\(/g)) {
    let end = closingParen(code, match.index + match[0].length - 1);
    while (end >= 0) {
      const rest = code.slice(end + 1);
      const next = /^\s*\.\s*\w+\s*\(/.exec(rest);
      if (!next) break;
      end = closingParen(code, end + next[0].length);
    }
    if (end >= 0) chains.push({ start: match.index, text: code.slice(match.index, end + 1) });
  }
  return chains;
}

const MIN_FOCUS_PAD = 3;

function enoughPad(raw) {
  const expr = raw.trim();
  if (/^(?:border::FOCUS|PAD|space::(?:XS|S|SM|M|MD|ML|L|LG|XL|XXL|XXXL|HUGE))$/.test(expr)) return true;
  return /^\d+(?:\.\d*)?$/.test(expr) && Number(expr) >= MIN_FOCUS_PAD;
}

function padArg(segment, pattern) {
  const match = pattern.exec(segment);
  return match ? enoughPad(match[1]) : false;
}

function hasVerticalPad(segment) {
  return padArg(segment, /\.(?:py|p)\(\s*px\(\s*([^)]+?)\s*\)\s*\)/)
    || (padArg(segment, /\.pt\(\s*px\(\s*([^)]+?)\s*\)\s*\)/)
      && padArg(segment, /\.pb\(\s*px\(\s*([^)]+?)\s*\)\s*\)/));
}

function clippedSheetScrolls(source) {
  const code = production(source);
  const violations = [];
  let matched = 0;
  for (const chain of sheetChains(code)) {
    if (!/\.pad\(\s*0(?:\.0*)?\s*\)/.test(chain.text)) continue;
    const scroll = /\.overflow_y_scroll\s*\(\s*\)/.exec(chain.text);
    if (!scroll) continue;
    matched += 1;
    const beforeScroll = chain.text.slice(0, scroll.index);
    const afterScroll = chain.text.slice(scroll.index + scroll[0].length);
    const childMatch = /\.child\s*\(/.exec(afterScroll);
    const innerEnd = childMatch ? closingParen(afterScroll, childMatch.index + childMatch[0].length - 1) : -1;
    const childBody = innerEnd >= 0 ? afterScroll.slice(childMatch.index + childMatch[0].length, innerEnd) : "";
    const innerMods = childBody.split(/\.child\s*\(/)[0];
    const scrollMods = childMatch ? afterScroll.slice(0, childMatch.index) : afterScroll;
    if (!hasVerticalPad(scrollMods) && !hasVerticalPad(innerMods)) {
      violations.push("scroll viewport lacks inner vertical padding for focus rings");
    }
    const lastChildBefore = beforeScroll.lastIndexOf(".child(");
    const outerPart = lastChildBefore >= 0 ? beforeScroll.slice(0, lastChildBefore) : "";
    const outerPads = [...outerPart.matchAll(/\.(?:py|p)\(\s*px\(\s*([^,)]+?)\s*\)\s*\)/g)];
    const outerExpr = outerPads.at(-1)?.[1]?.trim();
    const maxMatch = /\.max_h\(\s*px\([^)]*-\s*([^)*]+?)\s*\*\s*2(?:\.0*)?\s*\)\s*\)/.exec(beforeScroll);
    if (outerExpr && maxMatch && maxMatch[1].trim() !== outerExpr) {
      violations.push(`max_h subtracts ${maxMatch[1].trim()} * 2.0 instead of outer gutter ${outerExpr}`);
    }
    if (outerExpr) {
      const bound = new RegExp(`\\blet\\s+${outerExpr.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\s*=\\s*([^;]+);`).exec(code.slice(0, chain.start));
      if (!/-\s*border::FOCUS\b/.test(bound ? bound[1] : outerExpr)) {
        violations.push(`outer vertical gutter ${outerExpr} does not reserve border::FOCUS inside the scroll viewport`);
      }
    }
  }
  return { matched, violations };
}

test("the zero-padded scrolling sheet rule rejects clipped viewports and accepts reserved focus-ring room", () => {
  const buggy = `
    fn view() {
      let max_height = sheet_max_height(800.0);
      Dialog::sheet("s", size, &p)
        .pad(0.)
        .child(div().py(px(PAD)).child(
          div().id("s-scroll").max_h(px(max_height - PAD * 2.0)).overflow_y_scroll()
            .child(div().px(px(PAD)).child(body))
        ));
    }`;
  const mismatched = `
    fn view() {
      let max_height = sheet_max_height(800.0);
      let gutter = PAD - border::FOCUS;
      Dialog::sheet("s", size, &p)
        .pad(0.)
        .child(div().py(px(gutter)).child(
          div().id("s-scroll").max_h(px(max_height - PAD * 2.0)).overflow_y_scroll()
            .child(div().px(px(PAD)).py(px(border::FOCUS)).child(body))
        ));
    }`;
  const fixed = `
    fn view() {
      let max_height = sheet_max_height(800.0);
      let gutter = PAD - border::FOCUS;
      Dialog::sheet("s", size, &p)
        .pad(0.)
        .child(div().py(px(gutter)).child(
          div().id("s-scroll").max_h(px(max_height - gutter * 2.0)).overflow_y_scroll()
            .child(div().px(px(PAD)).py(px(border::FOCUS)).child(body))
        ));
    }`;
  const innerAll = `
    fn view() {
      Dialog::sheet("s", size, &p)
        .pad(0.)
        .child(div().id("s-scroll").overflow_y_scroll().child(div().p(px(PAD)).child(body)));
    }`;
  const padded = `
    fn view() {
      Dialog::sheet("s", size, &p)
        .child(div().overflow_y_scroll().child(body));
    }`;
  const zeroPad = `
    fn view() {
      let max_height = sheet_max_height(800.0);
      let gutter = PAD - border::FOCUS;
      Dialog::sheet("s", size, &p)
        .pad(0.)
        .child(div().py(px(gutter)).child(
          div().id("s-scroll").max_h(px(max_height - gutter * 2.0)).overflow_y_scroll()
            .child(div().px(px(PAD)).py(px(0.0)).child(body))
        ));
    }`;
  const thinPad = `
    fn view() {
      let max_height = sheet_max_height(800.0);
      let gutter = PAD - border::FOCUS;
      Dialog::sheet("s", size, &p)
        .pad(0.)
        .child(div().py(px(gutter)).child(
          div().id("s-scroll").max_h(px(max_height - gutter * 2.0)).overflow_y_scroll()
            .child(div().px(px(PAD)).py(px(1.0)).child(body))
        ));
    }`;
  const addedGutter = `
    fn view() {
      let max_height = sheet_max_height(800.0);
      let gutter = PAD + border::FOCUS;
      Dialog::sheet("s", size, &p)
        .pad(0.)
        .child(div().py(px(gutter)).child(
          div().id("s-scroll").max_h(px(max_height - gutter * 2.0)).overflow_y_scroll()
            .child(div().px(px(PAD)).py(px(border::FOCUS)).child(body))
        ));
    }`;
  assert.equal(clippedSheetScrolls(buggy).matched, 1);
  assert.ok(clippedSheetScrolls(buggy).violations.length > 0);
  assert.ok(clippedSheetScrolls(mismatched).violations.length > 0);
  assert.ok(clippedSheetScrolls(zeroPad).violations.length > 0);
  assert.ok(clippedSheetScrolls(thinPad).violations.length > 0);
  assert.ok(clippedSheetScrolls(addedGutter).violations.length > 0);
  assert.deepEqual(clippedSheetScrolls(fixed), { matched: 1, violations: [] });
  assert.deepEqual(clippedSheetScrolls(innerAll), { matched: 1, violations: [] });
  assert.deepEqual(clippedSheetScrolls(padded), { matched: 0, violations: [] });
});

test("zero-padded scrolling Dialog::sheet containers reserve vertical room for focus rings (#20465)", () => {
  const checked = [];
  const violations = [];
  for (const path of rust(ui)) {
    const result = clippedSheetScrolls(read(path));
    if (result.matched > 0) checked.push(path);
    for (const problem of result.violations) violations.push(`${path}: ${problem}`);
  }
  assert.ok(checked.includes("crates/ui/src/report/sheet.rs"));
  assert.deepEqual(violations, []);
});
