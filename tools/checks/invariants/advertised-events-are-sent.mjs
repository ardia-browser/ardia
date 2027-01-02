import assert from "node:assert/strict";
import { test } from "node:test";
import { maskLiterals, production, quoted, read, rust, rustFnQualifiers, rustFns } from "../../../scripts/lib/gpui-source.mjs";

const EITHER = String.raw`if [^{};]+\{\s*"([^"]+)"\s*\} else \{\s*"([^"]+)"\s*\}`;
const SENDS = [
  /\bemit(?:_in_every_scope)?\(\s*"([^"]+)"/g,
  /\bbroadcast\(\w+, vec!\[\(\s*"([^"]+)"/g,
  new RegExp(String.raw`\blet name = ${EITHER};\s*(?:\w+::)*emit(?:_in_every_scope)?\(name,`, "g"),
];
const QUEUES = [/\b(\w+)\.push\(\(\s*"([^"]+)"/g, /\b(send)\(\s*"([^"]+)"/g, new RegExp(String.raw`\b(send)\(\s*${EITHER}`, "g")];
const TEST_ONLY = new RegExp(String.raw`#\[cfg\((?:test|all\([^)]*\btest\b[^)]*\))\)\]\s*(?:#\[[^\]]*\]\s*)*(${rustFnQualifiers}fn\b|impl\b)?`, "g");
const shipped = (source) => {
  const code = maskLiterals(source);
  let kept = "";
  let from = 0;
  for (const match of code.matchAll(TEST_ONLY)) {
    if (match.index < from) continue;
    let at = match.index + match[0].length;
    for (let depth = 0; at < code.length; at += 1) {
      if ("([{".includes(code[at])) depth += 1;
      else if (")]}".includes(code[at])) depth -= 1;
      if (depth < 0 || (depth === 0 && (code[at] === ";" || code[at] === "}" || (code[at] === "," && !match[1])))) break;
    }
    kept += source.slice(from, match.index);
    from = at;
  }
  return kept + source.slice(from);
};
const found = (code, form) => {
  const masked = maskLiterals(code);
  return [...code.matchAll(form)].filter(({ index }) => masked[index] === code[index]);
};
const handedOn = (fns, fn, named) => {
  const { name } = fn;
  const body = maskLiterals(fn.body);
  const queue = named === "send" ? /\blet mut send = \|[^|]*\| \{[^;]*?\b(\w+)\.push\(\(name, data\)\)/.exec(body)?.[1] : named;
  if (new RegExp(String.raw`\bbroadcast\(\w+, ${queue}\)|\bpending_replay\s*\.insert\([^;]*\b${queue}\)`).test(body)) return true;
  const delivers = new RegExp(String.raw`(?<!\bfn )\b${name}\([\s\S]*?\b(?:broadcast\(\w+, \w+\)|note_challenge\()`);
  return new RegExp(String.raw`[;}]\s*${queue}\s*\}`).test(body) && fns.some((caller) => delivers.test(maskLiterals(caller.body)));
};
const sentBy = (source) => {
  const named = new Map([...source.matchAll(/\bconst (\w+): &str = ("[^"]+");/g)].map(([, name, event]) => [name, event]));
  const code = shipped(source).replace(/\(([A-Z_]+),/g, (whole, name) => (named.has(name) ? `(${named.get(name)},` : whole));
  const fns = rustFns(code);
  const queued = fns.flatMap((fn) => QUEUES.flatMap((form) => found(fn.body, form)).filter(([, queue]) => handedOn(fns, fn, queue)).flatMap(([, , ...events]) => events));
  return [...SENDS.flatMap((form) => found(code, form).flatMap((match) => match.slice(1))), ...queued];
};

test("every event a program can subscribe to is sent somewhere (#12437)", () => {
  const [advertised] = read("crates/state/src/automation_rules/events.rs").match(/pub const AUTOMATION_EVENTS: &\[&str\] = &\[[\s\S]*?\];/);
  const names = quoted(advertised);
  assert.ok(names.length > 30, "the list of events was found");
  const sent = new Set(rust("crates/app/src").flatMap((path) => sentBy(production(read(path)))));
  assert.deepEqual(names.filter((name) => !sent.has(name)), []);
});

test("asking about an event doesn't count as sending it", () => {
  const asks = 'if wanted("a.b") && sub.events.contains("a.b") && *name == "a.b" && matches!(name, "a.b" | "c.d") {} const SHOWN: &str = "a.b";';
  const picks = 'let name = if on { "a.b" } else { "c.d" };';
  const quoting = 'const EXAMPLE: &str = r#"emit("a.b", data);"#;';
  const tested = ['fn example<A, B>(a: A) {\n  if a { emit("a.b", data); }\n}', 'emit("a.b", data);', '{ emit("a.b", data); }'].map((item) => `#[cfg(test)]\n${item}`);
  const queue = (end, rest = "") => `${asks}\nfn fill(book: &mut Book) {\n  let mut out = Vec::new();\n  out.push((SHOWN, data));\n  ${end}\n}\n${rest}`;
  const closure = (end) => `fn fill() {\n  let mut out = Vec::new();\n  let mut send = |name, data| {\n    out.push((name, data));\n  };\n  send("a.b", data);\n  out\n}\nfn run() {\n  let all = fill();\n  ${end}\n}`;
  for (const quiet of [asks, picks, `${picks} log(name, data);`, quoting, ...tested, queue(""), queue("broadcast(book, other);"), queue("out"), queue("out", "fn run() {\n  let all = fill(book);\n}"), closure(""), queue('let note = "broadcast(book, out)";'), closure('let note = "broadcast(book, all)";')]) assert.deepEqual(sentBy(quiet), []);
  const delivered = [`${asks} emit("a.b", data);`, queue("broadcast(book, out);"), queue("book.pending_replay.insert(key, out);"), queue("out", "fn run() {\n  let all = fill(book);\n  broadcast(book, all);\n}"), closure("broadcast(book, all);")];
  for (const sends of delivered) assert.deepEqual(sentBy(sends), ["a.b"]);
  assert.deepEqual(sentBy(`${picks} events::emit(name, data);`), ["a.b", "c.d"]);
  for (const item of tested) assert.deepEqual(sentBy(`${item} fn live() { emit("c.d", data); }`), ["c.d"]);
});
