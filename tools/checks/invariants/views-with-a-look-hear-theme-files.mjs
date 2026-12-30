import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, read, rust, ui } from "../../../scripts/lib/gpui-source.mjs";

const STILL_DEAF = [
  `${ui}/import/mod.rs`,
  `${ui}/little_search.rs`,
];
const REFRESH = /\blook\s*\.\s*refresh\s*\(/;
const LINK = /\bHostLink::new\s*\(((?:[^()]|\([^()]*\))*)\)/g;

const subscribes = (code) => [...code.matchAll(LINK)].some(([, link]) => /\bHostTopics::PLUGINS\b/.test(link));

test("a view that keeps a Look subscribes to theme file edits, which arrive only as HostTopics::PLUGINS", () => {
  const sources = new Map(rust(ui).map((path) => [path, maskLiterals(production(read(path)))]));
  const viewOf = (path) => {
    const steps = path.slice(ui.length + 1).replace(/(?:\/mod)?\.rs$/, "").split("/");
    const modules = steps.map((_, above) => steps.slice(0, steps.length - above).join("/"));
    return modules.flatMap((module) => [`${ui}/${module}.rs`, `${ui}/${module}/mod.rs`])
      .find((file) => sources.get(file)?.includes("HostLink::new(")) ?? path;
  };
  const views = new Map();
  for (const [path, code] of sources) views.set(viewOf(path), `${views.get(viewOf(path)) ?? ""}\n${code}`);
  const deaf = [...views].filter(([, code]) => REFRESH.test(code) && !subscribes(code)).map(([view]) => view);
  assert.deepEqual(
    deaf.sort(),
    STILL_DEAF,
    "add HostTopics::PLUGINS to the view's HostLink and refresh its look in that handler, or take a fixed view off STILL_DEAF",
  );
});
