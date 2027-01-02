import assert from "node:assert/strict";
import { test } from "node:test";
import { production, read, rust, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const ENGINES = "crates/omnibox/src/engines.rs";
const BANGS = "crates/omnibox/src/bangs.rs";
const BASIC_CHECK = /(?<!\bfn )\bvalidate_engine(?:_with_color)?\b/;
const RENAMED_CHECK = /\bvalidate_engine(?:_with_color)?\s+as\b/;
const BUILT_BY_HAND = /(?<!-> )\bCustomSearchEngine\s*\{/;
const MAY_SKIP_THE_RULE = [
  "crates/mobile/src/mac_engine.rs: engine_of",
  `${ENGINES}: custom_engines_from`,
  `${ENGINES}: validate_engine`,
  `${ENGINES}: validate_engine_with_color`,
];

const named = (path, code) => rustFns(production(code)).map(({ name, body }) => ({ at: `${path}: ${name}`, body }));
const skipping = (fns) => fns
  .filter(({ body }) => (BASIC_CHECK.test(body) || BUILT_BY_HAND.test(body)) && !/\bis_bang_trigger\b/.test(body))
  .map(({ at }) => at);

test("a new search engine shortcut is one that can run as a bang (#14132)", () => {
  const paths = rust("crates");
  assert.deepEqual(paths.filter((path) => RENAMED_CHECK.test(read(path))), []);
  const fns = paths.flatMap((path) => named(path, read(path)));
  assert.deepEqual(skipping(fns).sort(), MAY_SKIP_THE_RULE);
  for (const at of [`${BANGS}: checked`, `${BANGS}: custom`, `${ENGINES}: validate_custom_engine`]) {
    assert.match(fns.find((fn) => fn.at === at)?.body ?? "", /\bis_bang_trigger\b/, at);
  }
});

test("the shortcut check sees an engine saved without the bang rule", () => {
  const seen = (body) => skipping(named("a.rs", `fn save() {\n    ${body}\n}\n`));
  for (const body of [
    "validate_engine(&name, &keyword, &url, listed, None)",
    "let check = validate_engine_with_color;",
    "list.push(CustomSearchEngine { id, name, keyword, url, brand_color: None });",
  ]) assert.deepEqual(seen(body), ["a.rs: save"], body);
  assert.deepEqual(seen('validate_custom_engine(&name, &keyword, &url, "", sites, listed, None)'), []);
  assert.match("use omnibox::engines::validate_engine as check;", RENAMED_CHECK);
});
