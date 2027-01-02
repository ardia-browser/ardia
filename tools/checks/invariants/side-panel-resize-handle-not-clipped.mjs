import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";

const RESIZE_CURSOR = /\b(?:ResizeLeftRight|ResizeUpDown|cursor_col_resize|cursor_row_resize)\b/;
const NEGATIVE_EDGE = /\.(?:left|right|top|bottom)\(\s*(?:px\s*\()?\s*-/;
const CHILD_CALL = /\.child(?:ren)?\s*\(/g;

function statementAt(masked, code, start) {
  if (start < 0) return null;
  let depth = 0;
  for (let at = start; at < masked.length; at += 1) {
    const ch = masked[at];
    if (ch === "(" || ch === "[" || ch === "{") depth += 1;
    else if (ch === ")" || ch === "]" || ch === "}") {
      depth -= 1;
      if (depth < 0) break;
    } else if (ch === ";" && depth === 0) {
      return code.slice(start, at + 1);
    }
  }
  return null;
}

function statementStarting(code, prefix) {
  return statementAt(maskLiterals(code), code, code.indexOf(prefix));
}

function balancedCallArg(masked, code, openParen) {
  let depth = 0;
  for (let at = openParen; at < masked.length; at += 1) {
    const ch = masked[at];
    if (ch === "(" || ch === "[" || ch === "{") depth += 1;
    else if (ch === ")" || ch === "]" || ch === "}") {
      depth -= 1;
      if (depth === 0) return code.slice(openParen + 1, at);
    }
  }
  return "";
}

function overflowStatements(source) {
  const code = production(source);
  const masked = maskLiterals(code);
  const hits = [];
  for (const match of masked.matchAll(/\blet\s+(?:mut\s+)?\w+\s*(?::[^=;]+)?=/g)) {
    const stmt = statementAt(masked, code, match.index);
    if (!stmt || !/\.overflow_hidden\s*\(/.test(stmt)) continue;
    const stmtMasked = maskLiterals(stmt);
    for (const call of stmtMasked.matchAll(CHILD_CALL)) {
      const arg = balancedCallArg(stmtMasked, stmt, call.index + call[0].length - 1);
      if (RESIZE_CURSOR.test(arg) && NEGATIVE_EDGE.test(arg)) {
        hits.push(match[0].trim());
        break;
      }
    }
  }
  return hits;
}

function sidePanelResizeViolations(source) {
  const body = functionBody(production(source), "side_panel");
  const card = body ? statementStarting(body, "let panel_card =") : null;
  if (!body || !card) return ["missing side_panel panel_card definition"];
  const problems = [];
  if (!/\.overflow_hidden\s*\(/.test(card)) problems.push("panel_card no longer clips overflow");
  if (/side-panel-resize|SidePanelResize|ResizeLeftRight/.test(card)) {
    problems.push("resize handle is nested inside panel_card overflow_hidden clip");
  }
  const after = body.slice(body.indexOf(card) + card.length);
  if (!/\.id\(\s*"side-panel-resize"\s*\)/.test(after)) {
    problems.push("missing side-panel-resize handle after panel_card");
  }
  if (!/\bgap\s*\+\s*RESIZE_REACH\b/.test(after)) {
    problems.push("resize handle width does not cover split gap plus RESIZE_REACH");
  }
  if (!/\bfrom_left\b/.test(after)) {
    problems.push("resize drag does not record from_left grab offset");
  }
  if (!/\.on_drag\s*\(/.test(after) || !/\.on_drag_move\s*\(/.test(after)) {
    problems.push("resize handle is missing drag handlers");
  }
  if (!/\.child\(\s*panel_card\s*\)/.test(after) || !/\.child\(\s*resize_handle\s*\)/.test(after)) {
    problems.push("panel_card and resize_handle are not mounted as siblings");
  }
  return problems;
}

test("the extension side panel resize handle sits outside its card's overflow_hidden clip and covers the split gap (#20592)", () => {
  assert.deepEqual(sidePanelResizeViolations(read("crates/ui/src/popovers/side_panel.rs")), []);

  const dockRail = functionBody(production(read("crates/ui/src/window/dock_rails.rs")), "rail") ?? "";
  const dockElement = statementStarting(dockRail, "let element =") ?? "";
  assert.doesNotMatch(dockElement, /\.overflow_hidden\s*\(/, "dock rail wrapper must not clip its splitter");
  assert.match(dockElement, /\.child\(\s*card\s*\)/, "dock rail mounts card");
  assert.match(dockElement, /\.child\(\s*splitter\(\s*edge,\s*p\s*\)\s*\)/, "dock rail mounts splitter as sibling of card");

  const splitView = functionBody(production(read("crates/ui/src/content/split_view.rs")), "split_view") ?? "";
  const splitOverflow = splitView.indexOf(".overflow_hidden()");
  const splitHandle = splitView.indexOf("divider_handle");
  assert.ok(splitOverflow >= 0 && splitHandle > splitOverflow, "split view mounts divider handles outside pane overflow_hidden");

  const clippedHandles = rust(ui).flatMap((path) =>
    overflowStatements(read(path)).map((binding) => `${path}: ${binding}`),
  );
  assert.deepEqual(clippedHandles, [], "resize handles with negative edge offsets must sit outside overflow_hidden cards");
});

test("the side panel resize handle invariant rejects handles nested inside overflow_hidden or missing gap/grab-offset wiring (#20592)", () => {
  const real = read("crates/ui/src/popovers/side_panel.rs");
  const nestedInCard = real.replace(
    ".child(crate::primitives::plugin_surface::host_border_overlay(\n            radius, p,\n        ));",
    ".child(crate::primitives::plugin_surface::host_border_overlay(\n            radius, p,\n        ))\n        .child(div().id(\"side-panel-resize\").absolute().top_0().bottom_0().left(px(-3.)).w(px(7.)).cursor(gpui::CursorStyle::ResizeLeftRight));",
  );
  assert.notEqual(nestedInCard, real);
  assert.ok(sidePanelResizeViolations(nestedInCard).length > 0);
  assert.ok(overflowStatements(nestedInCard).length > 0);

  const missingGap = real.replace("let handle_width = gap + RESIZE_REACH;", "let handle_width = RESIZE_REACH;");
  assert.notEqual(missingGap, real);
  assert.ok(sidePanelResizeViolations(missingGap).length > 0);

  const missingGrabOffset = real.replaceAll("from_left", "offset_unused");
  assert.notEqual(missingGrabOffset, real);
  assert.ok(sidePanelResizeViolations(missingGrabOffset).length > 0);

  const syntheticBad = "fn f() { let card = div().overflow_hidden().child(div().left(px(-3.)).cursor(CursorStyle::ResizeLeftRight)); }";
  const syntheticGood = "fn f() { let card = div().overflow_hidden(); let handle = div().left(px(-3.)).cursor(CursorStyle::ResizeLeftRight); }";
  assert.equal(overflowStatements(syntheticBad).length, 1);
  assert.equal(overflowStatements(syntheticGood).length, 0);
});
