import assert from "node:assert/strict";
import { test } from "node:test";
import { files, quoted, read } from "../../../scripts/lib/gpui-source.mjs";

const APP = "crates/app/src/control_events.rs";
const RULES = "crates/state/src/automation_rules/events.rs";
const CLI = "plugins/cli/ts/src/events.ts";
const NOT_FOR_PLUGINS = ["notification.shown", "permission.prompted", "password.prompted", "menu.opened", "challenge.shown", "challenge.cleared"];

const listed = (path, declaration) => {
  const found = new RegExp(`\\bconst ${declaration} = &?\\[([^\\]]*)\\]`).exec(read(path));
  assert.ok(found, `${path} declares ${declaration}`);
  const names = quoted(found[1]);
  assert.ok(names.length > 0, `${declaration} in ${path} names events`);
  assert.equal(new Set(names).size, names.length, `${declaration} in ${path} names each event once`);
  return names;
};
const rustList = (path, name) => listed(path, `${name}: &\\[&str\\]`);
const cliList = (name) => listed(CLI, `${name}(?:: readonly string\\[\\])?`);
const sorted = (names) => [...names].sort();
const ticked = (text) => [...text.matchAll(/`([^`]+)`/g)].map(([, name]) => name);

const events = rustList(RULES, "AUTOMATION_EVENTS");
const namedOnly = rustList(APP, "NAMED_ONLY");
const decides = rustList(RULES, "DECIDE_EVENTS");

const eventRows = (path) => {
  const table = /^\| Event \|.*\n\|[ -|]+\n((?:\|.*\n)+)/m.exec(read(path));
  assert.ok(table, `${path} has a table of events`);
  return table[1].trim().split("\n").map((row) => row.split("|")[1]);
};

test("the app's socket and its hooks.json reader share one list of events (#21078)", () => {
  assert.match(read(APP), /^pub use state::automation_rules::AUTOMATION_EVENTS as EVENTS;$/m);
  assert.deepEqual(namedOnly.filter((name) => !events.includes(name)), []);
});

test("the ardia command takes exactly the events the app sends (#21078)", () => {
  assert.deepEqual(cliList("EVENTS"), events);
  assert.deepEqual(sorted(cliList("NAMED_ONLY_EVENTS")), sorted(namedOnly));
  assert.deepEqual(sorted(cliList("DECIDE_EVENTS")), sorted(decides));
  assert.deepEqual(sorted([...cliList("TAB_IDLE_EVENTS"), ...cliList("USER_IDLE_EVENTS")]), sorted(rustList(RULES, "IDLE_EVENTS")));
});

test("the ardia command keeps one list of events (#21078)", () => {
  const copies = files("plugins/cli/ts/src", (path) => path.endsWith(".ts") && path !== CLI).filter((path) => {
    const names = new Set(quoted(read(path)));
    return events.filter((name) => names.has(name)).length > 5;
  });
  assert.deepEqual(copies, []);
});

test("ardia events --help, the docs and the spec name the same events (#21078)", () => {
  const { description } = JSON.parse(read("plugins/cli/ts/src/argparse-specs.json")).parsers.common["ardia events"];
  const [, offered, excepted] = /EVENT is one of:\n {2}([^\n]+)\n\(default: all of them, except ([^)]+), which come only when named\)/.exec(description);
  assert.deepEqual(offered.split(", "), events);
  assert.deepEqual(sorted(excepted.split(/, | and /)), sorted(namedOnly));
  for (const path of ["apps/docs/docs/cli/events.md", "spec/automation.md"]) assert.deepEqual(sorted(eventRows(path).flatMap(ticked)), sorted(events), path);
  assert.deepEqual(sorted(eventRows("spec/automation.md").filter((cell) => cell.includes("*")).flatMap(ticked)), sorted(namedOnly));
  for (const [path, sentence] of [
    ["apps/docs/docs/cli/events.md", /^(`[^\n]+) come only when you name them, never by default\./m],
    ["apps/docs/docs/cli/reference.md", /every event except ([^\n]+?), which come only when named\./],
  ]) {
    const found = sentence.exec(read(path));
    assert.ok(found, `${path} says which events come only when named`);
    assert.deepEqual(sorted(ticked(found[1])), sorted(namedOnly), path);
  }
});

test("a plugin's manifest can hook every event but the ones kept from plugins (#21078)", () => {
  const schema = JSON.parse(read("plugins/cli/ts/assets/plugin.schema.json"));
  const lists = [];
  const visit = (node) => {
    if (node === null || typeof node !== "object") return;
    if (Array.isArray(node.enum) && node.enum.includes("tab.opened")) lists.push(node.enum);
    Object.values(node).forEach(visit);
  };
  visit(schema);
  assert.ok(lists.length > 0, "the schema lists the events a plugin can hook");
  const allowed = sorted(events.filter((name) => !NOT_FOR_PLUGINS.includes(name)));
  for (const names of lists) assert.deepEqual(sorted(names.filter((name) => !decides.includes(name))), allowed);
});
