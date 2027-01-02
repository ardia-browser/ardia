import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";

const TOTAL_TOOLBAR_FIELD = /\.\s*toolbar\b(?!_)/;
const TOOLBAR_ROW_FIELD = /\.\s*toolbar_row\b/;
const CAPTION_ROW_SYNC = /self\.toolbar_row\s*(?:=\s*self\.toolbar|\+=\s*self\.caption_row)\s*;/;
const VERTICAL_SIDEBAR_SKIP = new Set([`${ui}/sidebar/tab_strip/peek.rs`]);

function alignmentProblems({ captionFit, scrollEdge, sidebarMod, sidebarFiles = [] }) {
  const problems = [];
  const heightFn = functionBody(captionFit, "sidebar_alignment_height");
  assert.ok(heightFn, "sidebar_alignment_height moved: update this check");
  if (TOTAL_TOOLBAR_FIELD.test(heightFn) || !TOOLBAR_ROW_FIELD.test(heightFn)) {
    problems.push("sidebar_alignment_height must read toolbar_row rather than total toolbar");
  }
  const reserveFn = functionBody(captionFit, "reserve_caption_row");
  assert.ok(reserveFn, "reserve_caption_row moved: update this check");
  if (!CAPTION_ROW_SYNC.test(reserveFn)) {
    problems.push("reserve_caption_row must keep toolbar_row synced when reserving caption_row");
  }
  const liftFn = functionBody(scrollEdge, "list_edge_lift");
  assert.ok(liftFn, "list_edge_lift moved: update this check");
  if (TOTAL_TOOLBAR_FIELD.test(liftFn) || !TOOLBAR_ROW_FIELD.test(liftFn)) {
    problems.push("list_edge_lift must gate on toolbar_row rather than total toolbar");
  }
  const dividerFn = functionBody(sidebarMod, "divider_toolbar_align");
  assert.ok(dividerFn, "divider_toolbar_align moved: update this check");
  if (TOTAL_TOOLBAR_FIELD.test(dividerFn) || !TOOLBAR_ROW_FIELD.test(dividerFn)) {
    problems.push("divider_toolbar_align must gate on toolbar_row rather than total toolbar");
  }
  for (const { path, code } of sidebarFiles) {
    if (VERTICAL_SIDEBAR_SKIP.has(path)) continue;
    if (TOTAL_TOOLBAR_FIELD.test(code)) {
      problems.push(`${path} must read layout.toolbar_row instead of layout.toolbar`);
    }
  }
  return problems;
}

test("vertical sidebar alignment reads toolbar_row instead of total toolbar height (#20758)", () => {
  const badCaptionFit = `
impl ChromeLayout {
    pub(crate) fn sidebar_alignment_height(&self, navigation: f32) -> f32 {
        (self.toolbar - self.caption_row).max(navigation)
    }
    pub(super) fn reserve_caption_row(&mut self, compact: bool, sidebar_toggle: bool) {
        self.toolbar += self.caption_row;
    }
}`;
  const goodCaptionFit = `
impl ChromeLayout {
    pub(crate) fn sidebar_alignment_height(&self, navigation: f32) -> f32 {
        (self.toolbar_row - self.caption_row).max(navigation)
    }
    pub(super) fn reserve_caption_row(&mut self, compact: bool, sidebar_toggle: bool) {
        self.toolbar += self.caption_row;
        self.toolbar_row = self.toolbar;
    }
}`;
  const badScrollEdge = `
pub fn list_edge_lift(layout: &ChromeLayout, full_toolbar_row: f32) -> f32 {
    if layout.layout != EffectiveLayout::Sidebar || layout.toolbar <= 0.0 {
        return 0.0;
    }
    toolbar_edge_lift(layout.header, layout.card.y, layout.sidebar_alignment_height(full_toolbar_row))
}`;
  const goodScrollEdge = `
pub fn list_edge_lift(layout: &ChromeLayout, full_toolbar_row: f32) -> f32 {
    if layout.layout != EffectiveLayout::Sidebar || layout.toolbar_row <= 0.0 {
        return 0.0;
    }
    toolbar_edge_lift(layout.header, layout.card.y, layout.sidebar_alignment_height(full_toolbar_row))
}`;
  const badSidebarMod = `
fn divider_toolbar_align(c: &Chrome) -> f32 {
    if c.layout.layout != state::model::EffectiveLayout::Sidebar || c.layout.toolbar <= 0.0 {
        return 0.0;
    }
    c.layout.sidebar_alignment_height(41.0)
}`;
  const goodSidebarMod = `
fn divider_toolbar_align(c: &Chrome) -> f32 {
    if c.layout.layout != state::model::EffectiveLayout::Sidebar || c.layout.toolbar_row <= 0.0 {
        return 0.0;
    }
    c.layout.sidebar_alignment_height(41.0)
}`;

  assert.equal(
    alignmentProblems({
      captionFit: badCaptionFit,
      scrollEdge: badScrollEdge,
      sidebarMod: badSidebarMod,
      sidebarFiles: [{ path: `${ui}/sidebar/other.rs`, code: "fn f(c: &Chrome) -> f32 { c.layout.toolbar }" }],
    }).length,
    5,
  );
  assert.deepEqual(
    alignmentProblems({
      captionFit: goodCaptionFit,
      scrollEdge: goodScrollEdge,
      sidebarMod: goodSidebarMod,
      sidebarFiles: [
        { path: `${ui}/sidebar/other.rs`, code: "fn f(c: &Chrome) -> f32 { c.layout.toolbar_row }" },
        { path: `${ui}/sidebar/tab_strip/peek.rs`, code: "fn f(layout: &ChromeLayout) -> f32 { layout.toolbar }" },
      ],
    }),
    [],
  );

  const sidebarFiles = rust(`${ui}/sidebar`).map((path) => ({ path, code: production(read(path)) }));
  assert.deepEqual(
    alignmentProblems({
      captionFit: production(read(`${ui}/window/caption_fit.rs`)),
      scrollEdge: production(read(`${ui}/sidebar/scroll_edge.rs`)),
      sidebarMod: production(read(`${ui}/sidebar/mod.rs`)),
      sidebarFiles,
    }),
    [],
    "vertical sidebar alignment must anchor to toolbar_row so bookmarks bar and share bar never shift the sidebar",
  );
});
