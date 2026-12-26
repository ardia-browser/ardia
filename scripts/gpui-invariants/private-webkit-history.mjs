import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../lib/gpui-source.mjs";

test("a private WebKit tab's history stays in memory and ends with its window (#16956)", () => {
  const lists = "crates/ardia-webkit/src/page_safety/private_lists.rs";
  const code = production(read(lists));
  assert.doesNotMatch(code, /std::fs|ardia_fs|opened_file|queue_history|history_folder|PathBuf|telemetry|log::/, "a private list is never written, logged or counted");
  assert.match(functionBody(production(read("crates/ardia-webkit/src/page_safety.rs")), "history_snapshot") ?? "", /if private \{\s*return None;/, "and never reaches the history files");
  assert.match(functionBody(production(read("crates/ardia-webkit/src/page/macos/leaving.rs")), "let_go_of_tab") ?? "", /private_lists::keep_as_it_closes\(delegate\);/, "a private tab that sleeps keeps its list");
  assert.match(functionBody(production(read("crates/ardia-webkit/src/page/macos/configuration.rs")), "end_private_session") ?? "", /private_lists::end_session\(base\);/, "the list goes with the private window");
});
