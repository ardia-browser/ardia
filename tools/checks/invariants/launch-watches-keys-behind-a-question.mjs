import assert from "node:assert/strict";
import { test } from "node:test";
import { app, attributesBefore, production, read } from "../../../scripts/lib/gpui-source.mjs";

const installsInEveryBuild = (code) =>
  [...code.matchAll(/^[ \t]*crate::question_keys::install\(self\.weak\(\)\);$/gm)].some(
    (call) => attributesBefore(code.slice(0, call.index)).length === 0,
  );

test("the app watches at launch for Mac key presses behind an open question (#17966)", () => {
  const call = "    crate::question_keys::install(self.weak());\n";
  assert.ok(installsInEveryBuild(production(`fn launch() {\n${call}}\n`)));
  for (const gate of ["#[cfg(test)]", "#[cfg(debug_assertions)]"]) assert.ok(!installsInEveryBuild(production(`fn launch() {\n    ${gate}\n${call}}\n`)), gate);
  assert.ok(installsInEveryBuild(production(read(`${app}/coordinator/launch.rs`))), "launch installs the monitor in every build; its Mac harness installs one of its own, so only this sees it go missing");
});
