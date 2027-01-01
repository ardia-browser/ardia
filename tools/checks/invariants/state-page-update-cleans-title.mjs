import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const TAB_OPS = "crates/state/src/actions/tab_ops.rs";

const FIXTURE_TAB_OPS = `use super::*;
use crate::tabs::pins::pin_address;
use omnibox::safety::clean_title;

impl Tx<'_> {
    pub(super) fn update_page(
        &mut self,
        id: &TabId,
        mut update: PageUpdate,
    ) -> Result<(), ActionError> {
        update.url = update.url.map(crate::tabs::app_new_tab_address);
        update.title = update.title.as_deref().map(clean_title);
        let tab = self.require_tab(id)?;
        let cosmetic = update.title.as_ref().is_some_and(|t| *t != tab.title);
        if cosmetic {
            self.edit_tab(id, Topics::TABS, true, |t| {
                if let Some(title) = update.title {
                    t.title = title;
                }
            })?;
        }
        Ok(())
    }
}
`;

const QUALIFIED_FIXTURE_TAB_OPS = `use super::*;

impl Tx<'_> {
    pub(super) fn update_page(
        &mut self,
        id: &TabId,
        mut update: PageUpdate,
    ) -> Result<(), ActionError> {
        update.url = update.url.map(crate::tabs::app_new_tab_address);
        update.title = update.title.as_deref().map(omnibox::safety::clean_title);
        let tab = self.require_tab(id)?;
        let cosmetic = update.title.as_ref().is_some_and(|t| *t != tab.title);
        if cosmetic {
            self.edit_tab(id, Topics::TABS, true, |t| {
                if let Some(title) = update.title {
                    t.title = title;
                }
            })?;
        }
        Ok(())
    }
}
`;

function checkPageUpdateCleansTitle(source) {
  const code = production(source);
  const importsCleanTitle =
    /\buse\s+(?:crate::)?omnibox::safety::(?:clean_title\b|\{[^}]*\bclean_title\b[^}]*\})/.test(
      code,
    );
  const body = functionBody(code, "update_page");
  assert.ok(body, `${TAB_OPS} must define update_page`);
  const cleanPattern = importsCleanTitle
    ? /\bupdate\.title\s*=\s*update\.title\b[^;]*\bclean_title\b[^;]*;/
    : /\bupdate\.title\s*=\s*update\.title\b[^;]*\b(?:crate::)?omnibox::safety::clean_title\b[^;]*;/;
  const clean = cleanPattern.exec(body);
  assert.ok(clean, "update_page must sanitize update.title with omnibox::safety::clean_title");
  const cosmetic = /\blet\s+cosmetic\s*=/.exec(body);
  const assign = /\bt\.title\s*=\s*title\s*;/.exec(body);
  assert.ok(cosmetic, "update_page must compute cosmetic after cleaning update.title");
  assert.ok(assign, "update_page must assign the cleaned title to t.title");
  assert.ok(
    clean.index < cosmetic.index && clean.index < assign.index,
    "update_page must clean update.title before comparing cosmetic and storing t.title",
  );
}

test("PageUpdate title application cleans titles before comparing or storing (#13567)", () => {
  checkPageUpdateCleansTitle(read(TAB_OPS));
});

test("PageUpdate title invariant catches missing, late, wrong-helper, unimported, and renamed mutations", () => {
  assert.doesNotThrow(() => checkPageUpdateCleansTitle(FIXTURE_TAB_OPS));
  assert.doesNotThrow(() => checkPageUpdateCleansTitle(QUALIFIED_FIXTURE_TAB_OPS));
  const cleanLine = "        update.title = update.title.as_deref().map(clean_title);\n";
  const cosmeticLine =
    "        let cosmetic = update.title.as_ref().is_some_and(|t| *t != tab.title);\n";
  const cleanAfterCosmetic = FIXTURE_TAB_OPS.replace(cleanLine, "").replace(
    cosmeticLine,
    `${cosmeticLine}${cleanLine}`,
  );
  assert.notEqual(cleanAfterCosmetic, FIXTURE_TAB_OPS);
  assert.throws(
    () => checkPageUpdateCleansTitle(cleanAfterCosmetic),
    /before comparing cosmetic/,
    "clean after cosmetic check",
  );
  const mutations = [
    ["remove clean line", FIXTURE_TAB_OPS.replace(cleanLine, "")],
    [
      "wrong helper single_line",
      FIXTURE_TAB_OPS.replace("map(clean_title)", "map(single_line)"),
    ],
    [
      "unqualified call without import",
      FIXTURE_TAB_OPS.replace("use omnibox::safety::clean_title;\n", ""),
    ],
    ["renamed update_page", FIXTURE_TAB_OPS.replace("fn update_page(", "fn apply_page(")],
  ];
  for (const [label, mutated] of mutations) {
    assert.notEqual(mutated, FIXTURE_TAB_OPS, `fixture mutation did not apply: ${label}`);
    assert.throws(() => checkPageUpdateCleansTitle(mutated), assert.AssertionError, label);
  }
});
