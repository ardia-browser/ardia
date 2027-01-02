import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read, rust, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const ENGINES = "crates/omnibox/src/engines.rs";
const BANGS = "crates/omnibox/src/bangs.rs";
const MAC_ENGINE = "crates/mobile/src/mac_engine.rs: engine_of";

const BASIC_CHECK = /(?<!\bfn )\bvalidate_engine(?:_with_color)?\s*\(/;
const RULE = /\bis_bang_trigger\b/;
const OWN_RULE = /\bcontains\(\s*(?:'!'|"!"|\[[^\]]*'!'[^\]]*\])\s*\)/;

const named = (path, code) => rustFns(production(code)).map(({ name, body }) => ({ at: `${path}: ${name}`, body }));
const unchecked = (fns) => fns.filter(({ body }) => BASIC_CHECK.test(body) && !RULE.test(body)).map(({ at }) => at);

test("a new search engine shortcut is one that can run as a bang (#14132)", () => {
  const fns = ["crates", "mobile"].flatMap(rust).flatMap((path) => named(path, read(path)));
  assert.deepEqual(unchecked(fns).sort(), [MAC_ENGINE, `${ENGINES}: validate_engine`]);
  const body = (at) => fns.find((fn) => fn.at === at)?.body ?? "";
  for (const at of [`${BANGS}: checked`, `${BANGS}: custom`, `${ENGINES}: validate_custom_engine`]) assert.match(body(at), RULE, at);
  const ownRules = fns.filter(({ at, body }) => (at.startsWith("crates/omnibox/src/") || BASIC_CHECK.test(body)) && OWN_RULE.test(body));
  assert.deepEqual(ownRules.map(({ at }) => at), [`${BANGS}: may_match`]);
});

test("the shortcut check sees an engine saved without the bang rule", () => {
  const save = "fn save() {\n    validate_engine(&name, &keyword, &url, listed, None)\n}\n";
  assert.deepEqual(unchecked(named("a.rs", save)), ["a.rs: save"]);
  assert.deepEqual(unchecked(named("a.rs", save.replace("    v", "    is_bang_trigger(&keyword);\n    v"))), []);
  assert.deepEqual(unchecked(named("a.rs", save.replace("validate_engine(", "validate_custom_engine("))), []);
  for (const own of ["k.contains('!')", "k.contains(['!', ' '])"]) assert.match(own, OWN_RULE);
});
