import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const sync = "crates/sync/src";
const bodyOf = (path, name) => functionBody(production(read(`${sync}/${path}`)), name) ?? assert.fail(`${path} has no function ${name}: name the one that does its work now`);

test("sync drops a profile's link only where it notes the deletion (#15036)", () => {
  const drops = /\b(?:doc|meta)\s*\.profiles\s*\.(?:shift_remove|swap_remove|remove|retain|clear)\(/g;
  const found = rust(sync)
    .filter((path) => !/tests?\.rs$|\/harness\//.test(path))
    .flatMap((path) => (production(read(path)).match(drops) ?? []).map(() => path.slice(sync.length + 1)));
  assert.deepEqual(found.sort(), ["links.rs", "profile_sync.rs"], "use profile_sync::finish_retirement, or an older session uploads the profile again");
  assert.match(bodyOf("links.rs", "add_linked_profile"), /doc\.profiles\.shift_remove\(&missing\);[\s\S]*doc\.profiles\.insert\(/, "the other one only moves a link to another profile");
});

test("sync asks for the note before it links a profile, and a quit writes it (#15036)", () => {
  assert.match(bodyOf("links.rs", "link_profiles"), /profile_sync::claim_link\([\s\S]*doc\.profiles\.insert\(/);
  assert.match(bodyOf("quit.rs", "stop_by"), /settle_retired\([\s\S]*writer\.commit\(/);
});
