import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, maskLiterals, production, read } from "../../../scripts/lib/gpui-source.mjs";

const TIDY_PATH = "crates/state/src/tidy.rs";

function tidyPinsAddressFormProblems(source) {
  const code = maskLiterals(production(source));
  const problems = [];
  if (/\b(?:PageForm|page_form|same_page_key)\b/.test(code)) {
    problems.push("tidy.rs must compare pin_home() with address_form/same_address, not PageForm/page_form/same_page_key");
  }
  const noteHome = functionBody(code, "note_home") ?? "";
  if (!/\.pin_home\s*\(\s*\)/.test(noteHome) || !/\baddress_form\s*\(/.test(noteHome)) {
    problems.push("note_home must key pin_home() with address_form");
  }
  const tidyPlan = functionBody(code, "tidy_plan_in") ?? "";
  if (!/\.pin_home\s*\(\s*\)/.test(tidyPlan) || !/\bAddressForm\b/.test(tidyPlan) || !/\baddress_form\s*\(/.test(tidyPlan)) {
    problems.push("tidy_plan_in must index and look up pin_home() with AddressForm and address_form");
  }
  const canUndo = functionBody(code, "can_undo_tidy") ?? "";
  if (!/\.pin_home\s*\(\s*\)/.test(canUndo) || !/\b(?:same_address|address_form)\s*\(/.test(canUndo)) {
    problems.push("can_undo_tidy must compare pin_home() with same_address or address_form");
  }
  return problems;
}

const GOOD_FIXTURE = `
fn note_home<'a>(homes: &mut HashMap<AddressForm<'a>, &'a TabId>, tab: &'a Tab) {
    let home = tab.pin_home();
    if !home.is_empty() {
        homes.entry(address_form(home)).or_insert(&tab.id);
    }
}

pub fn tidy_plan_in(state: &BrowserState, window: &str) {
    let mut homes: HashMap<AddressForm<'_>, &TabId> = HashMap::new();
    let home = tab.pin_home();
    let twin = homes.get(&address_form(home));
}

pub fn can_undo_tidy(state: &BrowserState, tidied: &Tidied) -> bool {
    tidied.keepers.iter().all(|(id, home)| {
        state.tab(id.as_str()).is_some_and(|t| same_address(t.pin_home(), home))
    })
}
`;

test("Tidy Pins compares pin_home() with address_form and same_address so hash routes stay distinct (#10944)", () => {
  assert.deepEqual(tidyPinsAddressFormProblems(read(TIDY_PATH)), []);
});

test("the Tidy Pins address-form invariant catches page_form, PageForm, and same_page_key regressions", () => {
  assert.deepEqual(tidyPinsAddressFormProblems(GOOD_FIXTURE), []);
  const withTestOnlyPageForm = `${GOOD_FIXTURE}\n#[cfg(test)]\nmod tests {\n    fn demo(u: &str) { let _ = page_form(u); }\n}\n`;
  assert.deepEqual(tidyPinsAddressFormProblems(withTestOnlyPageForm), []);

  const badNoteHome = GOOD_FIXTURE.replace(
    "fn note_home<'a>(homes: &mut HashMap<AddressForm<'a>, &'a TabId>, tab: &'a Tab) {\n    let home = tab.pin_home();\n    if !home.is_empty() {\n        homes.entry(address_form(home)).or_insert(&tab.id);\n    }\n}",
    "fn note_home<'a>(homes: &mut HashMap<PageForm<'a>, &'a TabId>, tab: &'a Tab) {\n    let home = tab.pin_home();\n    if !home.is_empty() {\n        homes.entry(page_form(home)).or_insert(&tab.id);\n    }\n}",
  );
  assert.ok(tidyPinsAddressFormProblems(badNoteHome).length > 0);

  const badLookup = GOOD_FIXTURE.replace("homes.get(&address_form(home))", "homes.get(&page_form(home))");
  assert.ok(tidyPinsAddressFormProblems(badLookup).length > 0);

  const badUndo = GOOD_FIXTURE.replace("same_address(t.pin_home(), home)", "same_page_key(t.pin_home(), home)");
  assert.ok(tidyPinsAddressFormProblems(badUndo).length > 0);

  const missingAddressFormInNoteHome = GOOD_FIXTURE.replace("homes.entry(address_form(home))", "homes.entry(home)");
  assert.ok(tidyPinsAddressFormProblems(missingAddressFormInNoteHome).length > 0);
});
